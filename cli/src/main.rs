mod options;
mod sort;

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use options::{
    apply_custom_text, exclude_outputs, excluded_notice, max_width_warning, relative_name,
    resolve_delete_originals, resolve_exif_frame, result_warnings, same_name_warning,
    select_preset, summarize,
};
use picture_tool_core::{self as core, BackgroundColor, ConversionMode, ProcessingConfig};
use std::fs;
use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Instant;

#[derive(Parser, Debug)]
#[command(
    author,
    version,
    about = "画像バッチ処理ツール - 4:5のアスペクト比に変換し、サイズ制限付きで保存",
    subcommand_negates_reqs = true,
    args_conflicts_with_subcommands = true
)]
struct Args {
    #[command(subcommand)]
    command: Option<Command>,

    /// 入力フォルダーパス。変換するのは直下の写真だけ（サブフォルダーも含めるなら --recursive）
    #[arg(short, long, required = true)]
    input: Option<PathBuf>,

    /// サブフォルダーの写真も変換する（--delete-originals の削除も及ぶ）
    #[arg(short, long, default_value = "false")]
    recursive: bool,

    /// 変換モード (crop, pad, quality)
    #[arg(short, long, default_value = "crop")]
    mode: ConversionMode,

    /// 背景色 (white, black)。pad の余白と、透過部分の塗りに使う
    #[arg(short, long, default_value = "white")]
    bg_color: BackgroundColor,

    /// 初期JPEG品質 (1-100)
    #[arg(short, long, default_value = "90", value_parser = clap::value_parser!(u8).range(1..=100))]
    quality: u8,

    /// 最大ファイルサイズ (MB, 1-1024)
    #[arg(long, default_value = "8", value_parser = clap::value_parser!(u64).range(1..=1024))]
    max_size: u64,

    /// 出力4:5キャンバスの幅の上限 (px)。無指定なら元の画素数を保つ
    #[arg(long, value_parser = clap::value_parser!(u32).range(4..=20000))]
    max_width: Option<u32>,

    /// 出力先フォルダー
    #[arg(short, long, default_value = "./")]
    output: PathBuf,

    /// 変換完了後に元ファイルを削除（頼んだとおりに作れなかった写真の元は残す: Exif フレームを付けられない・色や Exif を保てない・サイズ上限を超えた）
    #[arg(long, default_value = "false")]
    delete_originals: bool,

    /// Exifフレームを付加
    #[arg(short = 'e', long, default_value = "false")]
    exif_frame: bool,

    /// プリセット名
    #[arg(short, long, default_value = "default")]
    preset: String,

    /// プリセットJSONファイル直接指定
    #[arg(long)]
    preset_file: Option<PathBuf>,

    /// カスタムテキスト（プリセットの値を上書き）
    #[arg(long, default_value = "")]
    custom_text: String,
}

#[derive(Subcommand, Debug)]
enum Command {
    /// 受け箱の JPEG XL を撮影日のフォルダー（yymmdd）へ振り分ける
    Sort(sort::SortArgs),
}

/// 表示用のファイル名。非UTF-8やルートパスでも panic しない（S6-L12）。
fn display_name(path: &Path) -> String {
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned()
}

fn main() -> Result<ExitCode> {
    let mut args = Args::parse();
    if let Some(Command::Sort(sort_args)) = &args.command {
        return sort::run(sort_args);
    }
    // サブコマンドが無ければ `input` は clap が必須にしている
    let input = args.input.take().expect("clap requires --input");

    let mut config = ProcessingConfig {
        mode: args.mode,
        bg_color: args.bg_color,
        quality: args.quality,
        max_size_mb: args.max_size as usize,
        delete_originals: args.delete_originals,
        max_width: args.max_width,
    };

    core::validate_config(&config)?;

    // 上限を指定したのに効いていない、を黙って通さない。core は eprintln! しないので
    // 起動時に1回だけここで出す（画像ごとに出すと同じ文言が枚数分並ぶ / spec §3, §5）。
    if let Some(warning) = max_width_warning(config.mode, args.max_width) {
        eprintln!("Warning: {}", warning);
    }

    let (exif_frame_requested, warning) = resolve_exif_frame(args.exif_frame, config.mode);
    if let Some(warning) = warning {
        eprintln!("Warning: {}", warning);
    }

    let (delete_originals, warning) =
        resolve_delete_originals(args.delete_originals, args.exif_frame, exif_frame_requested);
    config.delete_originals = delete_originals;
    if let Some(warning) = warning {
        eprintln!("Warning: {}", warning);
    }

    let (exif_frame_config, exif_assets) = if exif_frame_requested {
        let dirs = core::exif_frame::AssetDirs::default();
        // --preset-file は --preset より優先する（中身をそのまま使う）
        let mut config = if let Some(ref path) = args.preset_file {
            let json = std::fs::read_to_string(path)
                .with_context(|| format!("Failed to read preset file: {}", path.display()))?;
            serde_json::from_str::<core::exif_frame::ExifFrameConfig>(&json)
                .with_context(|| format!("Failed to parse preset file: {}", path.display()))?
        } else {
            let all = core::exif_frame::preset::list_all_presets(dirs.user_presets_dir.as_deref());
            select_preset(all, &args.preset)?
        };

        apply_custom_text(&mut config, &args.custom_text);

        // アセットはバッチ全体で1回だけ構築する（画像ごとに model_map を
        // 読み直さないため）。構築時の警告は core が握りつぶさず返してくるので
        // ここで stderr に出す。
        let assets =
            core::exif_frame::ExifAssets::load(dirs).context("Failed to load exif frame assets")?;
        for warning in &assets.warnings {
            eprintln!("Warning: {}", warning);
        }

        (Some(config), Some(assets))
    } else {
        (None, None)
    };

    if !input.exists() {
        anyhow::bail!("Input folder does not exist: {}", input.display());
    }
    if !input.is_dir() {
        anyhow::bail!("Input path is not a directory: {}", input.display());
    }

    if !args.output.exists() {
        fs::create_dir_all(&args.output).with_context(|| {
            format!("Failed to create output folder: {}", args.output.display())
        })?;
        println!("Created output folder: {}", args.output.display());
    } else if !args.output.is_dir() {
        anyhow::bail!("Output path is not a directory: {}", args.output.display());
    }

    println!("Processing images in: {}", input.display());
    println!("Output folder: {}", args.output.display());

    let collected = core::collect_image_files(&input, args.recursive);
    for skipped in &collected.skipped {
        eprintln!("Warning: skipped while scanning: {}", skipped);
    }
    // 出力先が入力の中（同じフォルダーを含む）なら、前回の出力をもう一度変換しない
    let output_in_input = fs::canonicalize(&args.output)?
        .strip_prefix(fs::canonicalize(&input)?)
        .ok()
        .map(Path::to_path_buf);
    let (image_files, excluded) = match output_in_input {
        Some(output) => exclude_outputs(collected.files, &input, &output),
        None => (collected.files, Vec::new()),
    };
    if let Some(notice) = excluded_notice(&input, &excluded) {
        println!("{notice}");
    }
    if let Some(warning) = same_name_warning(&input, &image_files) {
        eprintln!("Warning: {}", warning);
    }
    let total_count = image_files.len();

    if total_count == 0 {
        println!("No image files found.");
        return Ok(ExitCode::SUCCESS);
    }

    println!("Found {} images\n", total_count);

    let start = Instant::now();

    // 大量処理で無反応に見えないよう完了件数を出す（S6-CLI-1）。
    // rayon の複数ワーカーから呼ばれるが、`\r` での上書きなので順不同でも支障はない。
    // 一件ごとの結果はバッチ完了後にまとめて出すため、ここでの出力とは混ざらない。
    // リダイレクト先では上書きが効かず制御文字がそのまま残るため端末のときだけ出す。
    let interactive = std::io::stderr().is_terminal();
    let on_progress = move |current: usize, total: usize, _path: &std::path::Path| -> bool {
        if interactive {
            let mut stderr = std::io::stderr().lock();
            let _ = write!(stderr, "\rProcessing... {}/{}", current, total);
            let _ = stderr.flush();
        }
        true // CLI版はキャンセルなし
    };

    let results = core::process_batch(
        &image_files,
        &args.output,
        &config,
        exif_frame_config.as_ref(),
        exif_assets.as_ref(),
        Some(Box::new(on_progress)),
    );

    // 進捗行を消してから結果一覧に移る
    if interactive {
        eprintln!("\r\x1b[K");
    }

    let summary = summarize(&results);

    for (i, result) in results.iter().enumerate() {
        let path = &image_files[i];
        match result {
            Ok(r) => {
                let quality_info = r
                    .final_quality
                    .map_or(String::new(), |q| format!(", quality: {}%", q));
                println!(
                    "[{}/{}] {} → {} ({:.1} MB{}) ✓",
                    i + 1,
                    total_count,
                    relative_name(&input, path),
                    display_name(Path::new(&r.output_path)),
                    r.final_size_mb,
                    quality_info
                );
            }
            Err(e) => {
                eprintln!(
                    "[{}/{}] {} ✗ Error: {:#}",
                    i + 1,
                    total_count,
                    relative_name(&input, path),
                    e
                );
            }
        }
    }

    // core は自ら出力しないので、警告の提示は呼び出し元の責務。
    for warning in result_warnings(&input, &image_files, &results) {
        eprintln!("Warning: {}", warning);
    }

    let duration = start.elapsed();

    println!(
        "\nCompleted: {} successful, {} failed",
        summary.succeeded, summary.failed
    );
    if summary.over_limit > 0 {
        eprintln!(
            "Warning: {} file(s) exceed the {} MB limit even at minimum quality",
            summary.over_limit, args.max_size
        );
    }
    println!("Total time: {:.1}s", duration.as_secs_f64());

    // 1 枚でも変換できなければ非 0 で終える。全滅しても 0 を返していたため、
    // 呼び出し側のスクリプトが失敗を検出できなかった。
    // 上限超過は「変換はできている」ので失敗に数えない。
    Ok(summary.exit_code())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Result<Args, clap::Error> {
        Args::try_parse_from(args)
    }

    #[test]
    fn the_existing_invocation_still_parses() {
        let args = parse(&["picture-tool", "-i", "in", "-o", "out"]).unwrap();
        assert!(args.command.is_none());
        assert_eq!(args.input, Some(PathBuf::from("in")));
        assert_eq!(args.output, PathBuf::from("out"));
    }

    #[test]
    fn subfolders_are_opt_in() {
        let base = ["picture-tool", "-i", "in"];
        assert!(!parse(&base).unwrap().recursive);
        assert!(
            parse(&[&base[..], &["--recursive"]].concat())
                .unwrap()
                .recursive
        );
    }

    #[test]
    fn sort_parses_without_input() {
        let args = parse(&["picture-tool", "sort", "--inbox", "a", "--root", "b"]).unwrap();
        let Some(Command::Sort(sort)) = args.command else {
            panic!("sort サブコマンドになるはず");
        };
        assert_eq!(sort.inbox, PathBuf::from("a"));
        assert_eq!(sort.root, PathBuf::from("b"));
        assert_eq!(sort.cutoff_hour, 4);
        assert_eq!(sort.quality, 90);
        assert!(!sort.overwrite);
        assert!(!sort.dry_run);
    }

    #[test]
    fn neither_input_nor_subcommand_is_an_error() {
        assert!(parse(&["picture-tool"]).is_err());
    }

    #[test]
    fn sort_options_are_range_checked() {
        let base = ["picture-tool", "sort", "--inbox", "a", "--root", "b"];
        let with = |extra: &[&'static str]| parse(&[&base[..], extra].concat());
        assert!(with(&["--cutoff-hour", "24"]).is_err());
        assert!(with(&["--cutoff-hour", "23"]).is_ok());
        assert!(with(&["--cutoff-hour", "0"]).is_ok());
        assert!(with(&["--quality", "0"]).is_err());
        assert!(with(&["--quality", "101"]).is_err());
        assert!(with(&["--quality", "100"]).is_ok());
    }
}
