//! LrC が書き出した JPEG XL を今の読み込みと同じ経路で 8bit の sRGB にし、同じ写真の LrC の JPEG
//! （HDR オフ・sRGB の ICC つき）と画素ごとに比べる（`signed mean` は JXL − JPEG の符号つき平均で、偏りの有無を見る参考値）（撮影日での振り分けの前提の確認用）。
//!
//! 使い方: `cargo run --release -p picture-tool-core --example sdr_compare -- <jxl> <jpg> [<side_by_side.png>]`
//! 3 つ目を渡すと、左に JPEG・右に JXL から作った画像を 1/4 に縮めて並べた PNG を書く（目視用）。
//!
//! - JXL: `core/src/decode/mod.rs` の `open_with_warnings` が JPEG XL に対してすることと同じく、
//!   jxl-oxide の `JxlDecoder`（`image` 経由）で読み、色管理はしない。8bit 化は `to_rgb8`。
//!   example は非公開 API を呼べないので、コンテナはそのまま jxl-oxide に渡す（画素は変わらない）。
//! - JPEG: `ImageDecoder::icc_profile` の ICC を `color::is_srgb` と同じ基準（原色と白色点が
//!   `new_srgb()` と各成分 0.002 以内）で判定する。sRGB なら `to_srgb` は何もしない。sRGB でなければ
//!   変換せずに中止する（比べる意味が変わるため）。
//! - 出力: チャンネルごとの差の絶対値の平均・99 パーセンタイル・最大（8bit の段階）。
//!   寸法が違えば差を取らずに両方の寸法を出して終わる（終了コード 2）。
//!   差が合格の値（平均 2 以下かつ 99 パーセンタイル 10 以下）を超えたら終了コード 1。

use image::{DynamicImage, ImageDecoder, ImageReader};
use jxl_oxide::integration::JxlDecoder;
use moxcms::{ColorProfile, Xyzd};
use std::fs::File;
use std::io::BufReader;
use std::process::ExitCode;

const MAX_MEAN: f64 = 2.0;
const MAX_P99: u8 = 10;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (jxl, jpg, png) = match args.as_slice() {
        [a, b] => (a, b, None),
        [a, b, c] => (a, b, Some(c.as_str())),
        _ => {
            eprintln!("usage: sdr_compare <jxl> <jpg> [<side_by_side.png>]");
            return ExitCode::from(64);
        }
    };
    match run(jxl, jpg, png) {
        Ok(code) => code,
        Err(e) => {
            println!("  ERROR: {e:#}");
            ExitCode::from(3)
        }
    }
}

fn is_srgb(profile: &ColorProfile) -> bool {
    let srgb = ColorProfile::new_srgb();
    let close = |a: Xyzd, b: Xyzd| {
        (a.x - b.x).abs() <= 0.002 && (a.y - b.y).abs() <= 0.002 && (a.z - b.z).abs() <= 0.002
    };
    profile.is_matrix_shaper()
        && close(profile.red_colorant, srgb.red_colorant)
        && close(profile.green_colorant, srgb.green_colorant)
        && close(profile.blue_colorant, srgb.blue_colorant)
        && close(profile.white_point, srgb.white_point)
}

fn run(jxl: &str, jpg: &str, png: Option<&str>) -> anyhow::Result<ExitCode> {
    println!("=== {} vs {}", short(jxl), short(jpg));
    let jxl_img = {
        let decoder = JxlDecoder::new(BufReader::new(File::open(jxl)?))?;
        println!("  jxl color_type: {:?}", decoder.color_type());
        DynamicImage::from_decoder(decoder)?.to_rgb8()
    };
    let jpg_img = {
        let mut decoder = ImageReader::open(jpg)?
            .with_guessed_format()?
            .into_decoder()?;
        match decoder.icc_profile()? {
            None => println!("  jpg ICC: none (treated as sRGB)"),
            Some(icc) => {
                let profile =
                    ColorProfile::new_from_slice(&icc).map_err(|e| anyhow::anyhow!("{e}"))?;
                let srgb = is_srgb(&profile);
                println!("  jpg ICC: {} bytes, is_srgb={srgb}", icc.len());
                anyhow::ensure!(srgb, "the JPEG's ICC is not sRGB; to_srgb would convert it");
            }
        }
        DynamicImage::from_decoder(decoder)?.to_rgb8()
    };
    println!(
        "  size: jxl {}x{}, jpg {}x{}",
        jxl_img.width(),
        jxl_img.height(),
        jpg_img.width(),
        jpg_img.height()
    );
    if jxl_img.dimensions() != jpg_img.dimensions() {
        println!("  DIMENSIONS DIFFER; no diff taken");
        return Ok(ExitCode::from(2));
    }
    if let Some(png) = png {
        let (w, h) = (jxl_img.width() / 4, jxl_img.height() / 4);
        let small = |img: &image::RgbImage| {
            image::imageops::resize(img, w, h, image::imageops::FilterType::Triangle)
        };
        let mut sheet = image::RgbImage::new(w * 2, h);
        image::imageops::replace(&mut sheet, &small(&jpg_img), 0, 0);
        image::imageops::replace(&mut sheet, &small(&jxl_img), i64::from(w), 0);
        sheet.save(png)?;
        println!("  wrote {} (left: JPEG, right: JXL)", short(png));
    }
    let mut hist = [[0u64; 256]; 3];
    let mut signed = [0i64; 3];
    for (a, b) in jxl_img.pixels().zip(jpg_img.pixels()) {
        for c in 0..3 {
            hist[c][a.0[c].abs_diff(b.0[c]) as usize] += 1;
            signed[c] += i64::from(a.0[c]) - i64::from(b.0[c]);
        }
    }
    let n = u64::from(jxl_img.width()) * u64::from(jxl_img.height());
    let mut pass = true;
    for (c, name) in ["R", "G", "B"].into_iter().enumerate() {
        let sum: u64 = hist[c].iter().enumerate().map(|(d, k)| d as u64 * k).sum();
        let mean = sum as f64 / n as f64;
        let mut cum = 0u64;
        let p99 = (0..256)
            .find(|&d| {
                cum += hist[c][d];
                cum * 100 >= n * 99
            })
            .unwrap() as u8;
        let max = (0..256).rev().find(|&d| hist[c][d] > 0).unwrap();
        println!(
            "  {name}: mean={mean:.4} p99={p99} max={max} (signed mean jxl-jpg={:+.4})",
            signed[c] as f64 / n as f64
        );
        pass &= mean <= MAX_MEAN && p99 <= MAX_P99;
    }
    println!("  verdict: {}", if pass { "PASS" } else { "FAIL" });
    Ok(ExitCode::from(u8::from(!pass)))
}

/// 出力に場所が出ないよう、ファイル名だけにする
fn short(p: &str) -> &str {
    p.rsplit('/').next().unwrap_or(p)
}
