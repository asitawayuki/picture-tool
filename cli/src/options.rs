//! 引数から「実際にどうするか」を決める部分。
//!
//! `main` に埋め込むと、モード制限・丸め・プリセットの解決といった**分岐のある判断**が
//! 一切テストできない（引数解析から先が 1 本の手続きになる）。ここには I/O を持ち込まず、
//! 入力から出力を決めるだけにしてある。警告文は返り値で渡し、stderr へ出すのは `main`。

use picture_tool_core::exif_frame::ExifFrameConfig;
use picture_tool_core::{ConversionMode, ProcessResult, is_output_name};
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

/// `--max-width` について利用者に伝えるべきこと。
///
/// 上限は crop / pad でしか効かず、実効値は 4 の倍数へ切り捨てられる。
/// どちらも黙って起きると「指定したのに効いていない」に見えるため文言を返す。
pub fn max_width_warning(mode: ConversionMode, max_width: Option<u32>) -> Option<String> {
    let max_width = max_width?;
    if mode == ConversionMode::Quality {
        return Some(
            "--max-width is only supported with --mode crop or pad. Ignoring.".to_string(),
        );
    }
    // 切り上げると指定値を超えてしまうので必ず切り捨てる
    let effective = max_width / 4 * 4;
    if effective == max_width {
        return None;
    }
    Some(format!(
        "--max-width {} is rounded down to {} \
         (the output canvas width is always a multiple of 4).",
        max_width, effective
    ))
}

/// Exif フレームを実際に付けるか。付けない場合は理由を添える。
pub fn resolve_exif_frame(requested: bool, mode: ConversionMode) -> (bool, Option<String>) {
    if !requested {
        return (false, None);
    }
    if mode == ConversionMode::Pad {
        return (true, None);
    }
    // pad 以外には帯を置く余白が無い
    (
        false,
        Some("--exif-frame is only supported with --mode pad. Ignoring.".to_string()),
    )
}

/// 名前でプリセットを選ぶ。見つからなければ、使える名前を並べたエラーにする
///
/// 既定で代わりに変換しない。打ち間違いのまま全部を変換し、`--delete-originals` なら元も失う
pub fn select_preset(presets: Vec<ExifFrameConfig>, name: &str) -> anyhow::Result<ExifFrameConfig> {
    let mut names: Vec<String> = presets.iter().map(|p| p.name.clone()).collect();
    names.sort();
    presets.into_iter().find(|p| p.name == name).ok_or_else(|| {
        anyhow::anyhow!(
            "Preset '{name}' not found. Available presets: {}",
            names.join(", ")
        )
    })
}

/// 元ファイルを消してよいか。フレームを頼まれたのに付けられない実行では、全部の元を残す
pub fn resolve_delete_originals(
    requested: bool,
    frame_requested: bool,
    frame_applied: bool,
) -> (bool, Option<String>) {
    if requested && frame_requested && !frame_applied {
        return (
            false,
            Some(
                "The original files will be kept because --exif-frame was not applied.".to_string(),
            ),
        );
    }
    (requested, None)
}

/// 前回の出力を変換の対象から外す。（変換するもの, 外したもの）を返す
///
/// `output` は入力フォルダーから見た出力先の相対パス。入力と同じフォルダーなら空で、出力の名前の
/// ものだけを外す。中のフォルダーなら、その下を全部外す
pub fn exclude_outputs(
    files: Vec<PathBuf>,
    input: &Path,
    output: &Path,
) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let is_output = |file: &PathBuf| {
        if output.as_os_str().is_empty() {
            file.parent() == Some(input) && is_output_name(file)
        } else {
            file.starts_with(input.join(output))
        }
    };
    files.into_iter().partition(|file| !is_output(file))
}

/// 外した写真の知らせ。前回の出力とは限らない（出力先に元の写真もある場合など）ので、名前も出す
pub fn excluded_notice(input: &Path, excluded: &[PathBuf]) -> Option<String> {
    if excluded.is_empty() {
        return None;
    }
    let names = excluded.iter().map(|file| relative_name(input, file));
    Some(format!(
        "Skipped {} file(s) in the output folder that look like previous output: {}",
        excluded.len(),
        shorten(names.collect())
    ))
}

/// 名前の一覧。多ければ初めの 3 つだけにする
fn shorten(mut names: Vec<String>) -> String {
    const SHOWN: usize = 3;
    if names.len() > SHOWN {
        names.truncate(SHOWN);
        names.push("...".to_string());
    }
    names.join(", ")
}

/// 拡張子だけが違う写真の知らせ。出力の名前では、どちらから作ったかが分からない
///
/// 同じフォルダーの `X.jxl` と `X.jpg` のほか、振り分けが作る `X.jxl` と `jpeg/X.jpg` も対とみなす
pub fn same_name_warning(input: &Path, files: &[PathBuf]) -> Option<String> {
    let has_ext = |file: &Path, exts: &[&str]| {
        file.extension()
            .is_some_and(|ext| exts.iter().any(|e| ext.eq_ignore_ascii_case(e)))
    };
    let jxls: HashSet<PathBuf> = files
        .iter()
        .filter(|file| has_ext(file, &["jxl"]))
        .map(|file| file.with_extension(""))
        .collect();
    // `jpeg/X.jpg` は、上のフォルダーに `X.jxl` があるときだけ、その対として数える
    let photo = |file: &Path| -> PathBuf {
        let own = file.with_extension("");
        let above = file
            .parent()
            .filter(|dir| dir.file_name().is_some_and(|name| name == "jpeg"))
            .and_then(Path::parent)
            .zip(own.file_name())
            .map(|(dir, stem)| dir.join(stem));
        match above {
            Some(above) if has_ext(file, &["jpg", "jpeg"]) && jxls.contains(&above) => above,
            _ => own,
        }
    };
    let mut groups: BTreeMap<PathBuf, Vec<String>> = BTreeMap::new();
    for file in files {
        groups
            .entry(photo(file))
            .or_default()
            .push(relative_name(input, file));
    }
    let same: Vec<String> = groups
        .into_values()
        .filter(|names| names.len() > 1)
        .map(|mut names| {
            names.sort();
            names.join(" / ")
        })
        .collect();
    if same.is_empty() {
        return None;
    }
    let total = same.len();
    Some(format!(
        "{total} photo(s) exist in more than one format, and each file is converted separately: {}",
        shorten(same)
    ))
}

/// 結果の行に出す写真の名前。入力フォルダーからの相対パス（同じ名前の写真を見分けられるように）
pub fn relative_name(input: &Path, file: &Path) -> String {
    file.strip_prefix(input)
        .unwrap_or(file)
        .to_string_lossy()
        .into_owned()
}

/// 変換の後に知らせること。同じ警告は 1 行にまとめ、写真の名前を並べる（枚数分並ぶと、ほかの警告が埋もれる）
pub fn result_warnings(
    input: &Path,
    files: &[PathBuf],
    results: &[anyhow::Result<ProcessResult>],
) -> Vec<String> {
    let converted: Vec<(String, &ProcessResult)> = files
        .iter()
        .zip(results)
        .filter_map(|(file, result)| Some((relative_name(input, file), result.as_ref().ok()?)))
        .collect();

    // 初めに出た順
    let mut grouped: Vec<(&str, Vec<&str>)> = Vec::new();
    for (name, result) in &converted {
        for warning in &result.warnings {
            match grouped.iter_mut().find(|(message, _)| message == warning) {
                Some((_, names)) => names.push(name),
                None => grouped.push((warning, vec![name])),
            }
        }
    }
    let mut lines: Vec<String> = grouped
        .into_iter()
        .map(|(message, names)| format!("{message} ({}): {}", names.len(), names.join(", ")))
        .collect();

    let paired: Vec<String> = converted
        .iter()
        .filter_map(|(name, r)| Some(format!("{name} ({})", r.paired_jpeg.as_ref()?)))
        .collect();
    if !paired.is_empty() {
        lines.push(format!(
            "{} photo(s) with shifted colors have a JPEG of the same photo. \
             Convert that one for the right colors: {}",
            paired.len(),
            paired.join(", ")
        ));
    }
    let renamed: Vec<String> = converted
        .iter()
        .filter(|(_, r)| r.renamed)
        .map(|(name, r)| {
            let output = Path::new(&r.output_path).file_name().unwrap_or_default();
            format!("{name} → {}", output.to_string_lossy())
        })
        .collect();
    if !renamed.is_empty() {
        lines.push(format!(
            "{} photo(s) got a numbered name because the usual name was taken: {}",
            renamed.len(),
            renamed.join(", ")
        ));
    }
    lines
}

/// `--custom-text` でプリセットのテキストを上書きする。
pub fn apply_custom_text(config: &mut ExifFrameConfig, custom_text: &str) {
    if custom_text.is_empty() {
        // 既定値も空文字なので、ここで抜けないと「指定しなかった」がプリセットの
        // テキストを消してしまう
        return;
    }
    config.custom_text = custom_text.to_string();
    // 項目が off のままだと、指定したテキストがどこにも出ない
    config.items.custom_text = true;
}

/// バッチの結果の内訳
#[derive(Debug, PartialEq, Eq)]
pub struct BatchSummary {
    pub succeeded: usize,
    pub failed: usize,
    /// 下限品質でも `--max-size` に収まらなかった枚数。**失敗ではない**（出力はできている）
    pub over_limit: usize,
}

impl BatchSummary {
    /// 1 件でも変換できなければ非 0。スクリプトから失敗を検出できるようにする。
    pub fn exit_code(&self) -> std::process::ExitCode {
        if self.failed > 0 {
            std::process::ExitCode::FAILURE
        } else {
            std::process::ExitCode::SUCCESS
        }
    }
}

pub fn summarize(results: &[anyhow::Result<ProcessResult>]) -> BatchSummary {
    let mut summary = BatchSummary {
        succeeded: 0,
        failed: 0,
        over_limit: 0,
    };
    for result in results {
        match result {
            Ok(r) => {
                summary.succeeded += 1;
                if r.size_limit_exceeded {
                    summary.over_limit += 1;
                }
            }
            Err(_) => summary.failed += 1,
        }
    }
    summary
}

#[cfg(test)]
mod tests {
    use super::*;
    use picture_tool_core::exif_frame::{DisplayItems, ExifPosition, FontConfig};

    fn preset(name: &str) -> ExifFrameConfig {
        ExifFrameConfig {
            name: name.to_string(),
            position: ExifPosition::Auto,
            items: DisplayItems::default(),
            font: FontConfig::default(),
            custom_text: String::new(),
        }
    }

    fn ok(size_limit_exceeded: bool) -> anyhow::Result<ProcessResult> {
        Ok(ProcessResult {
            input_path: "/in/a.jpg".to_string(),
            output_path: "/out/a.jpg".to_string(),
            final_size_mb: 1.0,
            final_quality: Some(90),
            size_limit_exceeded,
            original_deleted: false,
            renamed: false,
            paired_jpeg: None,
            warnings: Vec::new(),
        })
    }

    // --- --max-width: crop / pad 限定、実効値は 4 の倍数へ切り捨て ---

    #[test]
    fn max_width_is_reported_as_ignored_in_quality_mode() {
        // quality は 4:5 に変換しないので「幅」で長辺を縛れない。
        // 黙って無視すると「指定したのに効かない」に見える
        let warning = max_width_warning(ConversionMode::Quality, Some(1000))
            .expect("quality モードでは無視することを伝える");
        assert!(warning.contains("crop"), "使えるモードを示す: {warning}");
        assert!(warning.contains("pad"), "使えるモードを示す: {warning}");
    }

    #[test]
    fn max_width_reports_the_value_it_was_rounded_down_to() {
        let warning = max_width_warning(ConversionMode::Crop, Some(1002))
            .expect("切り捨てが起きたことを伝える");
        assert!(warning.contains("1002"), "指定値を示す: {warning}");
        assert!(warning.contains("1000"), "実効値を示す: {warning}");
    }

    #[test]
    fn max_width_says_nothing_when_it_is_already_a_multiple_of_four() {
        assert_eq!(max_width_warning(ConversionMode::Crop, Some(1000)), None);
    }

    #[test]
    fn max_width_rounds_down_at_the_smallest_accepted_value() {
        // 下限は 4。5 は 4 へ落ちる（切り上げると指定値を超えてしまう）
        let warning = max_width_warning(ConversionMode::Pad, Some(5)).expect("5 は 4 へ落ちる");
        assert!(
            warning.contains("rounded down to 4 ("),
            "実効値を示す: {warning}"
        );
    }

    #[test]
    fn max_width_says_nothing_when_it_was_not_given() {
        // 指定していないモードの組み合わせで「無視した」と言わない
        assert_eq!(max_width_warning(ConversionMode::Quality, None), None);
        assert_eq!(max_width_warning(ConversionMode::Crop, None), None);
    }

    // --- Exif フレーム: pad 限定 ---

    #[test]
    fn exif_frame_is_applied_only_in_pad_mode() {
        let (enabled, warning) = resolve_exif_frame(true, ConversionMode::Pad);
        assert!(enabled);
        assert_eq!(warning, None);
    }

    #[test]
    fn exif_frame_is_dropped_with_a_reason_outside_pad_mode() {
        for mode in [ConversionMode::Crop, ConversionMode::Quality] {
            let (enabled, warning) = resolve_exif_frame(true, mode);
            assert!(!enabled, "{mode:?} では余白が無いので描けない");
            let warning = warning.expect("落としたことを伝える");
            assert!(warning.contains("pad"), "使えるモードを示す: {warning}");
        }
    }

    #[test]
    fn exif_frame_says_nothing_when_it_was_not_requested() {
        assert_eq!(
            resolve_exif_frame(false, ConversionMode::Crop),
            (false, None)
        );
    }

    // --- プリセットの選択 ---

    #[test]
    fn select_preset_returns_the_one_that_matches_the_name() {
        let config = select_preset(vec![preset("default"), preset("film")], "film").unwrap();
        assert_eq!(config.name, "film");
    }

    /// 打ち間違いのまま既定のフレームで変換を始めない
    #[test]
    fn a_missing_preset_is_an_error_that_lists_the_available_names() {
        let error = select_preset(vec![preset("film"), preset("default")], "flim").unwrap_err();
        assert_eq!(
            error.to_string(),
            "Preset 'flim' not found. Available presets: default, film"
        );
    }

    // --- --delete-originals ---

    #[test]
    fn originals_are_kept_when_the_requested_frame_cannot_be_applied() {
        let (delete, warning) = resolve_delete_originals(true, true, false);
        assert!(!delete);
        assert!(warning.is_some(), "残すことを伝える");

        // フレームを頼んでいない、または付けられるなら、頼まれたとおりに消す
        assert_eq!(resolve_delete_originals(true, false, false), (true, None));
        assert_eq!(resolve_delete_originals(true, true, true), (true, None));
        assert_eq!(resolve_delete_originals(false, true, false), (false, None));
    }

    // --- 変換の対象 ---

    fn paths(names: &[&str]) -> Vec<PathBuf> {
        names.iter().map(PathBuf::from).collect()
    }

    #[test]
    fn previous_outputs_are_not_converted_again() {
        let input = Path::new("in");
        // 入力と同じフォルダーへ出すなら、直下の出力の名前だけを外す
        let files = paths(&[
            "in/a.jpg",
            "in/a_processed.jpg",
            "in/a_processed_1.jpg",
            "in/sub/b_processed.jpg",
        ]);
        assert_eq!(
            exclude_outputs(files, input, Path::new("")),
            (
                paths(&["in/a.jpg", "in/sub/b_processed.jpg"]),
                paths(&["in/a_processed.jpg", "in/a_processed_1.jpg"])
            )
        );
        // 中のフォルダーへ出すなら、その下は名前によらず外す。名前の頭が同じだけのフォルダーは残す
        let files = paths(&["in/a_processed.jpg", "in/out/x.jpg", "in/out2/y.jpg"]);
        assert_eq!(
            exclude_outputs(files, input, Path::new("out")),
            (
                paths(&["in/a_processed.jpg", "in/out2/y.jpg"]),
                paths(&["in/out/x.jpg"])
            )
        );
    }

    #[test]
    fn skipped_files_are_named() {
        let input = Path::new("in");
        assert_eq!(excluded_notice(input, &[]), None);
        // 走査で得るパスと同じく OS の区切りでつなぐ（Windows の表示は `s\c`）
        let c = Path::new("s").join("c");
        let files = [Path::new("a"), Path::new("b"), &c, Path::new("d")].map(|p| input.join(p));
        let notice = excluded_notice(input, &files).unwrap();
        assert!(notice.starts_with("Skipped 4 file(s)"), "{notice}");
        assert!(
            notice.ends_with(&format!(": a, b, {}, ...", c.display())),
            "{notice}"
        );
    }

    #[test]
    fn photos_that_differ_only_in_format_are_reported() {
        let input = Path::new("in");
        let warning = same_name_warning(
            input,
            &paths(&["in/a.jxl", "in/a.jpg", "in/b.jpg", "in/sub/b.jxl"]),
        )
        .expect("同じ名前の対を知らせる");
        assert!(warning.starts_with("1 photo(s)"), "{warning}");
        assert!(warning.ends_with(": a.jpg / a.jxl"), "{warning}");
        assert_eq!(
            same_name_warning(input, &paths(&["in/b.jpg", "in/sub/b.jxl"])),
            None
        );
    }

    /// 振り分けのルートに `-r` を付けたとき。`jpeg` フォルダーの JPEG は、上の JPEG XL と同じ写真
    #[test]
    fn sorted_pairs_are_reported() {
        let input = Path::new("in");
        let warning = same_name_warning(
            input,
            &paths(&[
                "in/261123/a.jxl",
                "in/261123/jpeg/a.JPG",
                "in/261123/jpeg/b.jpg",
            ]),
        )
        .expect("jpeg フォルダーの対を知らせる");
        assert!(warning.starts_with("1 photo(s)"), "{warning}");
        assert!(
            warning.ends_with(&format!(
                ": {} / {}",
                Path::new("261123/a.jxl").display(),
                Path::new("261123/jpeg/a.JPG").display()
            )),
            "{warning}"
        );
        // 上に JPEG XL が無い・別のフォルダーの下・JPEG でないものは、対ではない
        for files in [
            ["in/a.jpg", "in/jpeg/a.jpg"],
            ["in/a.jxl", "in/other/a.jpg"],
            ["in/a.jxl", "in/jpeg/a.png"],
            ["in/x/a.jxl", "in/jpeg/a.jpg"],
        ] {
            assert_eq!(same_name_warning(input, &paths(&files)), None, "{files:?}");
        }
    }

    #[test]
    fn the_same_warning_is_reported_once_with_the_photo_names() {
        let with = |edit: fn(&mut ProcessResult)| {
            let mut result = ok(false).unwrap();
            edit(&mut result);
            Ok(result)
        };
        let files = paths(&[
            "in/a.jxl",
            "in/broken.jpg",
            "in/b.jxl",
            "in/c.jpg",
            "in/d.jpg",
        ]);
        let results = [
            with(|r| {
                r.warnings = vec!["hdr".into()];
                r.paired_jpeg = Some("jpeg/a.jpg".into());
            }),
            Err(anyhow::anyhow!("broken")),
            with(|r| r.warnings = vec!["other".into(), "hdr".into()]),
            with(|r| {
                r.renamed = true;
                r.output_path = "out/c_processed_1.jpg".into();
            }),
            ok(false),
        ];
        let lines = result_warnings(Path::new("in"), &files, &results);
        assert_eq!(lines[..2], ["hdr (2): a.jxl, b.jxl", "other (1): b.jxl"]);
        assert_eq!(lines.len(), 4, "{lines:?}");
        assert!(lines[2].starts_with("1 photo(s)"), "{}", lines[2]);
        assert!(lines[2].ends_with(": a.jxl (jpeg/a.jpg)"), "{}", lines[2]);
        assert!(lines[3].starts_with("1 photo(s)"), "{}", lines[3]);
        assert!(
            lines[3].ends_with(": c.jpg → c_processed_1.jpg"),
            "{}",
            lines[3]
        );
        assert_eq!(
            result_warnings(Path::new("in"), &files[4..], &results[4..]),
            Vec::<String>::new()
        );
    }

    // --- 結果の行 ---

    #[test]
    fn results_name_photos_relative_to_the_input_folder() {
        let file = Path::new("in").join("sub").join("a.jpg");
        assert_eq!(
            Path::new(&relative_name(Path::new("in"), &file)),
            Path::new("sub").join("a.jpg")
        );
        assert_eq!(
            relative_name(Path::new("."), &Path::new(".").join("a.jpg")),
            "a.jpg"
        );
    }

    // --- --custom-text ---

    #[test]
    fn custom_text_overrides_the_preset_and_turns_the_item_on() {
        // 上書きしても表示項目が off のままだと、指定したテキストがどこにも出ない
        let mut config = preset("film");
        config.custom_text = "old".to_string();
        config.items.custom_text = false;

        apply_custom_text(&mut config, "Shot on film");

        assert_eq!(config.custom_text, "Shot on film");
        assert!(config.items.custom_text);
    }

    #[test]
    fn custom_text_leaves_the_preset_alone_when_it_was_not_given() {
        // 既定値は空文字なので、「指定しなかった」を上書きと区別する必要がある
        let mut config = preset("film");
        config.custom_text = "from preset".to_string();
        config.items.custom_text = true;

        apply_custom_text(&mut config, "");

        assert_eq!(config.custom_text, "from preset");
        assert!(config.items.custom_text);
    }

    // --- 結果の集計と終了コード ---

    #[test]
    fn a_batch_without_failures_exits_zero() {
        let summary = summarize(&[ok(false), ok(false)]);
        assert_eq!(
            summary,
            BatchSummary {
                succeeded: 2,
                failed: 0,
                over_limit: 0
            }
        );
        assert_eq!(summary.exit_code(), std::process::ExitCode::SUCCESS);
    }

    #[test]
    fn a_single_failure_makes_the_whole_run_exit_non_zero() {
        // 呼び出し側（シェルスクリプト）が失敗を検出できるようにする
        let summary = summarize(&[ok(false), Err(anyhow::anyhow!("Failed to open image"))]);
        assert_eq!(
            summary,
            BatchSummary {
                succeeded: 1,
                failed: 1,
                over_limit: 0
            }
        );
        assert_eq!(summary.exit_code(), std::process::ExitCode::FAILURE);
    }

    #[test]
    fn exceeding_the_size_limit_is_counted_but_is_not_a_failure() {
        // 下限品質でも収まらなかった場合でも出力はできている。
        // 変換できなかった訳ではないので終了コードは 0 のまま
        let summary = summarize(&[ok(true)]);
        assert_eq!(
            summary,
            BatchSummary {
                succeeded: 1,
                failed: 0,
                over_limit: 1
            }
        );
        assert_eq!(summary.exit_code(), std::process::ExitCode::SUCCESS);
    }

    #[test]
    fn an_empty_batch_exits_zero() {
        let summary = summarize(&[]);
        assert_eq!(
            summary,
            BatchSummary {
                succeeded: 0,
                failed: 0,
                over_limit: 0
            }
        );
        assert_eq!(summary.exit_code(), std::process::ExitCode::SUCCESS);
    }
}
