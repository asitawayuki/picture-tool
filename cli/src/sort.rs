//! `picture-tool sort`: 撮影日での振り分け（spec §10）
//!
//! 出力の分担: 移った写真は stdout、残った写真・理由・警告は stderr。
//! 終了コードは 1 枚でも受け箱に残れば 1（[`sort_exit_code`]）。

use anyhow::Result;
use clap::Args;
use picture_tool_core::sort::{
    KeepReason, SortAction, SortConfig, SortItem, SortReport, execute_sort, plan_sort,
};
use std::io::{IsTerminal, Write};
use std::path::PathBuf;
use std::process::ExitCode;

#[derive(Args, Debug)]
pub struct SortArgs {
    /// 受け箱（JPEG XL を置くフォルダー）
    #[arg(long)]
    pub inbox: PathBuf,

    /// 振り分け先のルート（`yymmdd` フォルダーをここに作る）
    #[arg(long)]
    pub root: PathBuf,

    /// この時刻（時）より前の撮影は前日のフォルダーへ入れる (0-23)
    #[arg(long, default_value = "4", value_parser = clap::value_parser!(u8).range(0..=23))]
    pub cutoff_hour: u8,

    /// 配布用 JPEG の品質 (1-100)
    #[arg(long, default_value = "90", value_parser = clap::value_parser!(u8).range(1..=100))]
    pub quality: u8,

    /// 行き先に同名の写真があれば上書きする（古い版は OS のゴミ箱へ）
    #[arg(long)]
    pub overwrite: bool,

    /// 計画だけを表示し、何も書かない
    #[arg(long)]
    pub dry_run: bool,
}

/// 対の JPEG が JPEG XL より 1 時間を超えて古い
const OLDER_PAIR: &str = "older paired jpeg";
/// 行き先の古い版にだけ★・タイトル・コメントが付いている
const DROPS_METADATA: &str = "drops rating/title/comment";

/// 計画の 1 行（タブ区切り）: 名前・撮影日時（無ければ `-`）・行き先（`yymmdd` か `inbox`）・
/// `move` / `generate`・状態（`overwrite`・[`OLDER_PAIR`]・[`DROPS_METADATA`]・残す理由・空。
/// 2 つ以上なら `, ` で区切る）
pub fn plan_line(item: &SortItem) -> String {
    let taken_at = item.taken_at.as_deref().unwrap_or("-");
    let (destination, action, state) = match &item.action {
        SortAction::Move {
            folder,
            jpeg,
            overwrite,
        } => (
            folder.as_str(),
            match jpeg {
                picture_tool_core::sort::JpegSource::Paired => "move",
                picture_tool_core::sort::JpegSource::Generate => "generate",
            },
            [
                (*overwrite, "overwrite"),
                (item.drops_metadata, DROPS_METADATA),
                (item.stale_pair, OLDER_PAIR),
            ]
            .into_iter()
            .filter_map(|(applies, text)| applies.then_some(text))
            .collect::<Vec<_>>()
            .join(", "),
        ),
        SortAction::Keep { reason } => ("inbox", "move", keep_reason_text(reason)),
    };
    format!(
        "{}\t{taken_at}\t{destination}\t{action}\t{state}",
        item.jxl_name
    )
}

pub fn keep_reason_text(reason: &KeepReason) -> String {
    match reason {
        KeepReason::NoCaptureDate => "no capture date".into(),
        KeepReason::Unreadable { message } => format!("unreadable: {message}"),
        KeepReason::AmbiguousPair { candidates } => {
            format!("ambiguous pair: {}", candidates.join(", "))
        }
        KeepReason::HdrWithoutPair => "hdr without a paired jpeg".into(),
        KeepReason::NameCollision { others } => format!("name collision: {}", others.join(", ")),
        KeepReason::OverwriteNotApproved => "would overwrite (use --overwrite)".into(),
        KeepReason::TrashUnavailable { message } => {
            format!("recycle bin unavailable: {message}")
        }
        KeepReason::ChangedAfterPlan => {
            "changed by another app during the sort (run it again)".into()
        }
        KeepReason::Failed { message } => format!("failed: {message}"),
    }
}

/// 1 枚でも受け箱に残った（`kept`）か着手しなかった（`not_started`）なら 1。警告だけなら 0
pub fn sort_exit_code(report: &SortReport) -> ExitCode {
    if report.kept.is_empty() && report.not_started.is_empty() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

/// 対になる JPEG XL の無い JPEG は動かさない。黙って残すと、受け箱を空にしたときに失う
fn print_orphans(names: &[String]) {
    if names.is_empty() {
        return;
    }
    eprintln!(
        "{} JPEG(s) stay in the inbox: no JPEG XL with the same name",
        names.len()
    );
    for name in names {
        eprintln!("  {name}");
    }
}

pub fn run(args: &SortArgs) -> Result<ExitCode> {
    let config = SortConfig {
        cutoff_hour: args.cutoff_hour,
        quality: args.quality,
    };
    let plan = plan_sort(&args.inbox, &args.root, &config)?;

    if args.dry_run {
        for item in &plan.items {
            println!("{}", plan_line(item));
        }
        print_orphans(&plan.orphan_jpegs);
        return Ok(ExitCode::SUCCESS);
    }

    // 変換と同じく、リダイレクト先では `\r` の上書きが効かないので端末のときだけ出す
    let interactive = std::io::stderr().is_terminal();
    let on_progress = move |current: usize, total: usize, _path: &std::path::Path| -> bool {
        if interactive {
            let mut stderr = std::io::stderr().lock();
            let _ = write!(stderr, "\rSorting... {current}/{total}");
            let _ = stderr.flush();
        }
        true // CLI版はキャンセルなし
    };
    let report = execute_sort(&plan, &config, args.overwrite, Some(Box::new(on_progress)))?;
    if interactive {
        eprintln!("\r\x1b[K");
    }

    for photo in &report.moved {
        let how = match photo.jpeg {
            picture_tool_core::sort::JpegSource::Paired => "move",
            picture_tool_core::sort::JpegSource::Generate => "generate",
        };
        let note = if photo.overwrote { " (overwrote)" } else { "" };
        println!("{} → {} ({how}){note}", photo.jxl_name, photo.folder);
        for warning in &photo.warnings {
            eprintln!("  Warning: {warning}");
        }
    }
    for photo in &report.kept {
        eprintln!(
            "{} stays in the inbox: {}",
            photo.jxl_name,
            keep_reason_text(&photo.reason)
        );
        for warning in &photo.warnings {
            eprintln!("  Warning: {warning}");
        }
    }
    for name in &report.not_started {
        eprintln!("{name} stays in the inbox: not started");
    }
    print_orphans(&report.orphan_jpegs);
    for warning in &report.warnings {
        eprintln!("Warning: {warning}");
    }
    // stdout は移った写真だけに使う（README）。集計は stderr
    eprintln!(
        "\nSorted: {} moved, {} stayed",
        report.moved.len(),
        report.kept.len() + report.not_started.len()
    );
    Ok(sort_exit_code(&report))
}

#[cfg(test)]
mod tests {
    use super::*;
    use picture_tool_core::sort::{
        KeepReason, KeptPhoto, MovedPhoto, SortConfig, SortReport, plan_sort,
    };
    use std::fs;
    use std::path::Path;

    const BASE: &[u8] = include_bytes!("../../core/tests/fixtures/sort_base.jxl");

    fn boxed(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
        [&(8 + body.len() as u32).to_be_bytes()[..], kind, body].concat()
    }

    /// `DateTimeOriginal` だけを持つ最小の TIFF（ビッグエンディアン）
    fn tiff_with_date(date: &str) -> Vec<u8> {
        let mut t = b"MM\0*\0\0\0\x08".to_vec();
        // IFD0: ExifIFD へのポインタ 1 件（オフセット 26）
        t.extend([0, 1, 0x87, 0x69, 0, 4, 0, 0, 0, 1, 0, 0, 0, 26, 0, 0, 0, 0]);
        // Exif IFD: DateTimeOriginal（ASCII 20 バイト、オフセット 44）
        t.extend([0, 1, 0x90, 0x03, 0, 2, 0, 0, 0, 20, 0, 0, 0, 44, 0, 0, 0, 0]);
        t.extend(date.as_bytes());
        t.push(0);
        t
    }

    /// `sort_base.jxl` のコードストリームを、撮影日（あれば）の Exif 付きのコンテナにする
    fn jxl(date: Option<&str>) -> Vec<u8> {
        let mut out = boxed(b"JXL ", b"\x0d\x0a\x87\x0a");
        out.extend(boxed(b"ftyp", b"jxl \0\0\0\0jxl "));
        if let Some(date) = date {
            out.extend(boxed(
                b"Exif",
                &[&[0u8; 4][..], &tiff_with_date(date)].concat(),
            ));
        }
        out.extend(boxed(b"jxlc", BASE));
        out
    }

    fn write(dir: &Path, name: &str, bytes: &[u8]) {
        fs::create_dir_all(dir).unwrap();
        fs::write(dir.join(name), bytes).unwrap();
    }

    fn lines_of(inbox: &Path, root: &Path) -> Vec<String> {
        let plan = plan_sort(inbox, root, &SortConfig::default()).unwrap();
        plan.items.iter().map(plan_line).collect()
    }

    #[test]
    fn plan_lines_show_destination_and_action() {
        let dir = tempfile::tempdir().unwrap();
        let (inbox, root) = (dir.path().join("inbox"), dir.path().join("root"));
        // 23:41 は切り替え時刻（4 時）より後なので撮影日そのまま
        write(&inbox, "A.jxl", &jxl(Some("2026:11:23 23:41:00")));
        write(&inbox, "A.jpg", b"\xff\xd8\xff\xd9");
        write(&root.join("261123"), "A.jxl", b"old");
        write(&root.join("261123"), "A.jpg", b"old");
        write(&inbox, "B.jxl", &jxl(None));
        write(&inbox, "C.jxl", &jxl(Some("2026:11:24 10:00:00")));

        let mut lines = lines_of(&inbox, &root);
        lines.sort();
        assert_eq!(
            lines,
            vec![
                "A.jxl\t2026-11-23 23:41:00\t261123\tmove\toverwrite",
                "B.jxl\t-\tinbox\tmove\tno capture date",
                "C.jxl\t2026-11-24 10:00:00\t261124\tgenerate\t",
            ]
        );
    }

    #[test]
    fn plan_lines_show_the_marks_after_overwrite() {
        let dir = tempfile::tempdir().unwrap();
        let (inbox, root) = (dir.path().join("inbox"), dir.path().join("root"));
        fs::create_dir_all(&root).unwrap();
        write(&inbox, "A.jxl", &jxl(Some("2026:11:23 23:41:00")));
        let mut item = plan_sort(&inbox, &root, &SortConfig::default())
            .unwrap()
            .items
            .remove(0);
        let state = |item: &SortItem| plan_line(item).split('\t').next_back().unwrap().to_string();
        item.stale_pair = true;
        assert_eq!(state(&item), "older paired jpeg");
        if let SortAction::Move { overwrite, .. } = &mut item.action {
            *overwrite = true;
        }
        item.drops_metadata = true;
        assert_eq!(
            state(&item),
            "overwrite, drops rating/title/comment, older paired jpeg"
        );
    }

    fn kept(reason: KeepReason) -> KeptPhoto {
        KeptPhoto {
            jxl_name: "X.jxl".into(),
            reason,
            warnings: vec![],
        }
    }

    fn moved(warnings: Vec<String>) -> MovedPhoto {
        MovedPhoto {
            jxl_name: "Y.jxl".into(),
            folder: "261123".into(),
            jpeg: picture_tool_core::sort::JpegSource::Generate,
            overwrote: false,
            warnings,
        }
    }

    #[test]
    fn exit_code_is_one_when_any_photo_stays() {
        let code = |r: &SortReport| format!("{:?}", sort_exit_code(r));
        let zero = format!("{:?}", ExitCode::SUCCESS);
        let one = format!("{:?}", ExitCode::FAILURE);

        let empty = SortReport::default();
        assert_eq!(code(&empty), zero, "対象 0 枚は成功");

        let ok_with_warning = SortReport {
            moved: vec![moved(vec!["w".into()])],
            warnings: vec!["w".into()],
            ..Default::default()
        };
        assert_eq!(code(&ok_with_warning), zero, "警告だけなら成功");

        let one_kept = SortReport {
            moved: vec![moved(vec![])],
            kept: vec![kept(KeepReason::NoCaptureDate)],
            ..Default::default()
        };
        assert_eq!(code(&one_kept), one);

        let cancelled = SortReport {
            not_started: vec!["Z.jxl".into()],
            ..Default::default()
        };
        assert_eq!(code(&cancelled), one, "着手しなかった写真が残れば失敗");
    }

    #[test]
    fn keep_reasons_read_as_specified() {
        let cases = [
            (KeepReason::NoCaptureDate, "no capture date"),
            (
                KeepReason::Unreadable {
                    message: "bad".into(),
                },
                "unreadable: bad",
            ),
            (
                KeepReason::AmbiguousPair {
                    candidates: vec!["a.jpg".into(), "a.jpeg".into()],
                },
                "ambiguous pair: a.jpg, a.jpeg",
            ),
            (KeepReason::HdrWithoutPair, "hdr without a paired jpeg"),
            (
                KeepReason::NameCollision {
                    others: vec!["A.jxl".into()],
                },
                "name collision: A.jxl",
            ),
            (
                KeepReason::OverwriteNotApproved,
                "would overwrite (use --overwrite)",
            ),
            (
                KeepReason::TrashUnavailable {
                    message: "m".into(),
                },
                "recycle bin unavailable: m",
            ),
            (
                KeepReason::ChangedAfterPlan,
                "changed by another app during the sort (run it again)",
            ),
            (
                KeepReason::Failed {
                    message: "m".into(),
                },
                "failed: m",
            ),
        ];
        for (reason, text) in cases {
            assert_eq!(keep_reason_text(&reason), text);
        }
    }
}
