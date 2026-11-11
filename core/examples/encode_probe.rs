//! 1 枚ずつ JPEG にエンコードし、シンボル列と出力の大きさを 1 行で表示する。
//!
//! `c`（シンボル列の上限、1 画素あたり）の計測と、2 パスに入ったかの確認に使う。
//! 結果は `docs/superpowers/plans/2026-10-28-jpeg-encode-memory.md` の実施メモ。
//!
//! 使い方: `encode_probe [--mode crop|quality|pad] [--quality N] [--unlimited] <file>...`
//! 既定は crop・品質 90・本番の上限。
//!
//! 出力（1 ファイル 1 行）:
//! `<path> <w>x<h> file=<bytes> symbols=<bytes> per_pixel=<symbols ÷ (w×h)> output=<bytes> passes=<1|2>`

use picture_tool_core::{ConversionMode, measure_encode};
use std::path::PathBuf;
use std::process::ExitCode;

const USAGE: &str =
    "usage: encode_probe [--mode crop|quality|pad] [--quality N] [--unlimited] <file>...";

fn main() -> ExitCode {
    let mut mode = ConversionMode::Crop;
    let mut quality = 90u8;
    let mut unlimited = false;
    let mut files = Vec::new();
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--mode" => {
                mode = match args.next().as_deref() {
                    Some("crop") => ConversionMode::Crop,
                    Some("quality") => ConversionMode::Quality,
                    Some("pad") => ConversionMode::Pad,
                    _ => return usage(),
                }
            }
            "--quality" => match args.next().and_then(|v| v.parse::<u8>().ok()) {
                Some(q) if (1..=100).contains(&q) => quality = q,
                _ => return usage(),
            },
            "--unlimited" => unlimited = true,
            a if a.starts_with("--") => return usage(),
            _ => files.push(PathBuf::from(arg)),
        }
    }
    if files.is_empty() {
        return usage();
    }

    let mut failed = false;
    for path in files {
        let file_len = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        match measure_encode(&path, mode, quality, unlimited) {
            Ok(m) => {
                let pixels = f64::from(m.width) * f64::from(m.height);
                println!(
                    "{} {}x{} file={} symbols={} per_pixel={:.3} output={} passes={}",
                    path.display(),
                    m.width,
                    m.height,
                    file_len,
                    m.symbol_bytes,
                    m.symbol_bytes as f64 / pixels,
                    m.output_bytes,
                    if m.two_pass { 2 } else { 1 }
                );
            }
            Err(e) => {
                eprintln!("{}: {e:#}", path.display());
                failed = true;
            }
        }
    }
    ExitCode::from(u8::from(failed))
}

fn usage() -> ExitCode {
    eprintln!("{USAGE}");
    ExitCode::from(2)
}
