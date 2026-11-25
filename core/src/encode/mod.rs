//! 出力 JPEG のエンコード（spec 2026-10-20「エンコーダ」）。
//!
//! 本番の出力もサムネイル・プレビューも [`encode_jpeg`] を通す。違いは [`Embed`] だけで、
//! サムネイル・プレビューは webview に表示するだけなので ICC も Exif も埋め込まない（[`Embed::NONE`]）。
//!
//! エンコーダは `jpeg-encoder` 0.7.1 を取り込んだ `jpeg/`（`picture_tool_jpeg`）を使う
//! （spec 2026-10-28「JPEG 書き出しのメモリ削減」）。表を最適化するために溜めるシンボル列は
//! 1 画素あたり [`SYMBOL_BYTES_PER_100_PIXELS`]（`c`）を上限とし、超えたら 2 パスで書く（出力は変わらない）。
//! 出力は [`JpegBytes`]（塊の列）に書く。pad は縮小後のキャンバスを作らず、[`PaddedRgb`] を渡して
//! エンコーダが行ごとに引く。
//!
//! `jpeg-encoder` の `Encoder::new` の既定（品質 90 未満で 4:2:0・色差の間引きは左上 1 画素の
//! `Nearest`・Annex K のテーブル・標準ハフマン表）には頼らず、毎回すべて明示する。

mod bytes;
mod padded;
mod quant;

pub(crate) use bytes::{JpegBytes, OUTPUT_CHUNK};
pub(crate) use padded::PaddedRgb;

use anyhow::{Context, Result, anyhow};
use picture_tool_jpeg::{
    ChromaSubsamplingMethod, ColorType, EncodeReport, Encoder, QuantizationTableType,
};

/// JPEG に埋め込むもの
pub(crate) struct Embed<'a> {
    /// ICC プロファイル本体（APP2 に分割して書く）
    pub icc: Option<&'a [u8]>,
    /// Exif の TIFF 本体（`"Exif\0\0"` は含まない）
    pub exif: Option<&'a [u8]>,
    /// XMP のパケット本体（`XMP_ID` は含まない）。Exif の後の APP1 に書く
    // Task 5 の `sort::jpeg` が使うまで本番では常に `None`。使い始めたら外す
    #[cfg_attr(not(test), allow(dead_code))]
    pub xmp: Option<&'a [u8]>,
}

impl Embed<'static> {
    /// 何も埋め込まない（サムネイル・プレビュー）
    pub(crate) const NONE: Embed<'static> = Embed {
        icc: None,
        exif: None,
        xmp: None,
    };
}

/// シンボル列（表を最適化するために溜める、符号化前の記号）の上限。100 画素あたりのバイト数
///
/// 超えたら 2 パスで書く（出力は変わらない）。値は実際の写真でシンボル列が最も大きかった
/// 3.919B/画素に 1.25 を掛けて切り上げたもの（計画の実施メモ Task 5 の計測）。
/// [`OUTPUT_BYTES_PER_100_PIXELS`] との合計（8.56B/画素）は、置き換えた見積もりの係数
/// （かつての `ENCODER_PER_PIXEL` の 12B/画素）を超えない。
pub(crate) const SYMBOL_BYTES_PER_100_PIXELS: u64 = 490;

/// 書いている回の出力の最悪。100 画素あたりのバイト数（見積もりが使う）
///
/// 色成分が独立のノイズの画像（`noise-rgb.png`、2000×2500）を品質 100 で書き出した
/// 14,611,713B ÷ 5,000,000 画素 = 2.9223B/画素に 1.25 を掛けて切り上げたもの
/// （計画の実施メモ Task 5 の計測）。理論上の上限ではない（細工した入力ならもっと大きくなりうる）
pub(crate) const OUTPUT_BYTES_PER_100_PIXELS: u64 = 366;

/// `pixels` 画素の画像のシンボル列の上限（バイト。切り捨て、`usize` に飽和）
pub(crate) fn symbol_limit(pixels: u64) -> usize {
    let bytes = u128::from(pixels) * u128::from(SYMBOL_BYTES_PER_100_PIXELS) / 100;
    usize::try_from(bytes).unwrap_or(usize::MAX)
}

/// エンコードする画素
#[derive(Clone, Copy)]
pub(crate) enum Pixels<'a> {
    /// 画素として持っている RGB
    Rgb(&'a image::RgbImage),
    /// pad のキャンバス。行をエンコーダが求めるたびに作る
    Padded(&'a PaddedRgb),
}

impl<'a> From<&'a image::RgbImage> for Pixels<'a> {
    fn from(rgb: &'a image::RgbImage) -> Self {
        Pixels::Rgb(rgb)
    }
}

impl Pixels<'_> {
    fn dimensions(self) -> (u32, u32) {
        match self {
            Pixels::Rgb(rgb) => rgb.dimensions(),
            Pixels::Padded(p) => (p.width(), p.height()),
        }
    }
}

/// 画素を品質 `quality`（1..=100）の JPEG にする
pub(crate) fn encode_jpeg(pixels: Pixels<'_>, quality: u8, embed: &Embed) -> Result<JpegBytes> {
    encode_jpeg_with_report(pixels, quality, embed).map(|(bytes, _)| bytes)
}

/// [`encode_jpeg`] に、2 パスに入ったかとシンボル列の大きさを添えて返す
pub(crate) fn encode_jpeg_with_report(
    pixels: Pixels<'_>,
    quality: u8,
    embed: &Embed,
) -> Result<(JpegBytes, EncodeReport)> {
    let (width, height) = pixels.dimensions();
    let limit = symbol_limit(u64::from(width) * u64::from(height));
    encode_with_limit(pixels, quality, embed, limit)
}

/// 上限なしで書く（計測用。`measure_encode` の `unlimited`）
pub(crate) fn encode_jpeg_with_report_unlimited(
    pixels: Pixels<'_>,
    quality: u8,
    embed: &Embed,
) -> Result<(JpegBytes, EncodeReport)> {
    encode_with_limit(pixels, quality, embed, usize::MAX)
}

/// シンボル列の上限 `limit`（バイト）を指定して書く。テストが上限を変えるために分けてある
fn encode_with_limit(
    pixels: Pixels<'_>,
    quality: u8,
    embed: &Embed,
    limit: usize,
) -> Result<(JpegBytes, EncodeReport)> {
    let (width, height) = pixels.dimensions();
    let too_large = || anyhow!("Image of {width}x{height} is too large to encode as JPEG");
    let w = u16::try_from(width).map_err(|_| too_large())?;
    let h = u16::try_from(height).map_err(|_| too_large())?;

    let tables = quant::quant_tables(quality);
    let mut bytes = JpegBytes::new();
    let mut encoder = Encoder::new(&mut bytes, quality);
    encoder.set_quantization_tables(
        QuantizationTableType::Custom(Box::new(tables.luma)),
        QuantizationTableType::Custom(Box::new(tables.chroma)),
    );
    encoder.set_sampling_factor(quant::sampling(quality));
    encoder.set_chroma_subsampling_method(ChromaSubsamplingMethod::Average);
    encoder.set_optimized_huffman_tables(true);
    encoder.set_symbol_limit(limit);
    if let Some(icc) = embed.icc {
        encoder
            .add_icc_profile(icc)
            .context("Failed to embed ICC profile")?;
    }
    if let Some(exif) = embed.exif {
        encoder
            .add_exif_metadata(exif)
            .context("Failed to embed EXIF")?;
    }
    if let Some(xmp) = embed.xmp {
        encoder
            .add_app_segment(1, [crate::metadata::xmp::XMP_ID, xmp].concat())
            .context("Failed to embed XMP")?;
    }
    let report = match pixels {
        Pixels::Rgb(rgb) => encoder.encode_with_report(rgb.as_raw(), w, h, ColorType::Rgb),
        // 寸法は上で u16 に収まると確かめてある（`PaddedRgb` の `ImageBuffer` はそれを前提にする）
        Pixels::Padded(p) => encoder.encode_image_with_report(p),
    }
    .context("Failed to encode JPEG")?;
    Ok((bytes, report))
}

/// サイズ制限を満たす JPEG バイト列
pub(crate) struct EncodedJpeg<B = JpegBytes> {
    pub bytes: B,
    /// 実際に採用した品質
    pub quality: u8,
    /// `max_bytes` を満たせたか（false なら下限品質でも超過している）
    pub within_limit: bool,
}

/// 探索が出力の大きさを知るための trait（テストが偽の出力を使えるように）
pub(crate) trait ByteLen {
    fn byte_len(&self) -> usize;
}

impl ByteLen for JpegBytes {
    fn byte_len(&self) -> usize {
        self.len()
    }
}

/// 品質の下限。Task 3 で決めた値（これより低いとブロック歪みが目立つ）
pub(crate) const MIN_QUALITY: u8 = 28;

/// サイズ制限を満たす最大の品質で、メモリ上で JPEG にエンコードする
///
/// ディスクへの書き出しは確定した1回分だけを呼び出し元が行う。
/// 試行のたびに書いて消す方式は往復の I/O を生み、一時ファイル名の衝突源でもあった。
pub(crate) fn encode_within_size_limit(
    pixels: Pixels<'_>,
    initial: u8,
    max_bytes: usize,
    embed: &Embed,
) -> Result<EncodedJpeg> {
    search_quality(initial, MIN_QUALITY, max_bytes, |q| {
        encode_jpeg(pixels, q, embed)
    })
}

/// `max_bytes` 以下に収まる最大の品質を探す
///
/// 初期品質を 1 回試し、超えたら初回の出力を手放して `[floor, initial - 1]` を二分探索する。
/// 探索中に同時に生きる出力は、採用候補と今エンコード中の 1 本の 2 本まで。
/// エンコード回数は最悪でも `1 + ceil(log2(initial - floor + 1))`（収まる品質が
/// `initial - floor` 通りと「どれも収まらない」の計 `initial - floor + 1` 通りを区別するため）。
/// 初期品質が下限以下のときは初期品質を 1 回だけ試す。
///
/// サイズが品質に対して単調でないと「最大」とは限らないが、
/// `within_limit == true` の結果が `max_bytes` 以下であることは常に守る。
/// どれも収まらなければ下限の結果を `within_limit == false` で返す。
pub(crate) fn search_quality<B: ByteLen>(
    initial: u8,
    floor: u8,
    max_bytes: usize,
    mut encode: impl FnMut(u8) -> Result<B>,
) -> Result<EncodedJpeg<B>> {
    let bytes = encode(initial)?;
    if bytes.byte_len() <= max_bytes {
        return Ok(EncodedJpeg {
            bytes,
            quality: initial,
            within_limit: true,
        });
    }
    if initial <= floor {
        return Ok(EncodedJpeg {
            bytes,
            quality: initial,
            within_limit: false,
        });
    }
    // 初回は収まらなかったので、二分探索の前に手放す（探索の間に生きる出力を 2 本に限る）。
    // 結果として返しうるのは下限の出力か、収まった候補だけ
    drop(bytes);

    let mut best: Option<(u8, B)> = None;
    // どれも収まらないとき、最後に試すのは必ず下限（hi が lo を下回るのは mid == lo を試した後）
    let mut floor_bytes: Option<B> = None;
    let (mut lo, mut hi) = (floor, initial - 1);
    while lo <= hi {
        let mid = lo + (hi - lo) / 2;
        let bytes = encode(mid)?;
        if bytes.byte_len() <= max_bytes {
            best = Some((mid, bytes));
            lo = mid + 1;
        } else {
            if mid == floor {
                floor_bytes = Some(bytes);
            }
            hi = mid - 1;
        }
    }

    Ok(match best {
        Some((quality, bytes)) => EncodedJpeg {
            bytes,
            quality,
            within_limit: true,
        },
        None => EncodedJpeg {
            bytes: floor_bytes.ok_or_else(|| anyhow!("下限品質のエンコードが行われなかった"))?,
            quality: floor,
            within_limit: false,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::rc::Rc;

    /// 大きさだけを持つ偽の出力。生きている数を数える
    struct Fake {
        len: usize,
        alive: Rc<Cell<usize>>,
    }

    impl Fake {
        fn new(len: usize, alive: &Rc<Cell<usize>>) -> Self {
            alive.set(alive.get() + 1);
            Fake {
                len,
                alive: Rc::clone(alive),
            }
        }
    }

    impl Drop for Fake {
        fn drop(&mut self) {
            self.alive.set(self.alive.get() - 1);
        }
    }

    impl ByteLen for Fake {
        fn byte_len(&self) -> usize {
            self.len
        }
    }

    /// 品質 q で `size(q)` バイトを返す偽のエンコーダで探索し、呼ばれた品質も返す
    fn run(
        initial: u8,
        floor: u8,
        max: usize,
        size: impl Fn(u8) -> usize,
    ) -> (EncodedJpeg<Fake>, Vec<u8>) {
        let mut calls = Vec::new();
        let alive = Rc::new(Cell::new(0));
        let r = search_quality(initial, floor, max, |q| {
            calls.push(q);
            Ok(Fake::new(size(q), &alive))
        })
        .unwrap();
        (r, calls)
    }

    fn linear(q: u8) -> usize {
        q as usize * 1000
    }

    #[test]
    fn initial_quality_that_fits_is_used_with_one_encode() {
        let (r, calls) = run(90, 20, 90_000, linear);
        assert_eq!((r.quality, r.within_limit), (90, true));
        assert_eq!(calls, vec![90]);
    }

    #[test]
    fn picks_the_highest_quality_that_fits() {
        let (r, _) = run(90, 20, 73_500, linear);
        assert_eq!((r.quality, r.within_limit), (73, true));
        assert_eq!(r.bytes.byte_len(), 73_000);
    }

    #[test]
    fn encode_count_is_logarithmic() {
        let (_, calls) = run(90, 20, 73_500, linear);
        assert!(calls.len() <= 8, "{} 回: {calls:?}", calls.len());
    }

    #[test]
    fn encode_count_bound_holds_when_gap_is_a_power_of_two() {
        // initial 90, floor 26: 差 64。結果は 64 通り + 「収まらない」= 65 通り → 1 + ceil(log2 65) = 8
        for max in [1, 26_000, 27_000, 89_000] {
            let (r, calls) = run(90, 26, max, linear);
            assert!(calls.len() <= 8, "max {max}: {} 回: {calls:?}", calls.len());
            if max == 1 {
                assert_eq!((r.quality, r.within_limit), (26, false));
            }
            if max == 27_000 {
                assert_eq!((r.quality, r.within_limit), (27, true));
            }
        }
    }

    #[test]
    fn floor_result_is_written_when_nothing_fits() {
        let (r, _) = run(90, 20, 1, linear);
        assert_eq!((r.quality, r.within_limit), (20, false));
        assert_eq!(r.bytes.byte_len(), 20_000);
    }

    #[test]
    fn initial_below_floor_encodes_once() {
        let (r, calls) = run(10, 20, 1, linear);
        assert_eq!((r.quality, r.within_limit), (10, false));
        assert_eq!(calls, vec![10]);
    }

    #[test]
    fn result_fits_even_if_sizes_are_not_monotonic() {
        // q=50 だけ巨大。どの上限でも within のときは上限以下
        let size = |q: u8| if q == 50 { 1_000_000 } else { linear(q) };
        for max in [1, 20_000, 49_500, 60_000, 73_500, 89_000] {
            let (r, _) = run(90, 20, max, size);
            if r.within_limit {
                assert!(r.bytes.byte_len() <= max, "max {max}");
            }
        }
    }

    #[test]
    fn search_never_holds_more_than_the_candidate_while_encoding() {
        let alive = Rc::new(Cell::new(0usize));
        let mut starts = Vec::new();
        // 初回(90)は上限を超え、その後に収まる回と超える回が続く
        let r = search_quality(90, 20, 73_500, |q| {
            starts.push((q, alive.get()));
            Ok(Fake::new(linear(q), &alive))
        })
        .unwrap();
        // 前提: 3 回以上呼ばれ、収まる結果に落ち着く（収まる回と超える回の両方を通った）
        assert!(starts.len() >= 3, "{starts:?}");
        assert!(r.within_limit);
        // 各回の開始時点で生きているのは採用候補だけ（0 か 1）
        for (q, n) in &starts {
            assert!(*n <= 1, "品質 {q} の開始時に生きている数が {n}: {starts:?}");
        }
    }

    /// 上流 `jpeg-encoder` を本番と同じ設定で使った出力（比較の基準。期待値を自前で計算しない）
    fn upstream(rgb: &image::RgbImage, quality: u8, embed: &Embed) -> Vec<u8> {
        use jpeg_encoder as up;
        let tables = quant::quant_tables(quality);
        let (w, h) = rgb.dimensions();
        let mut bytes = Vec::new();
        let mut encoder = up::Encoder::new(&mut bytes, quality);
        encoder.set_quantization_tables(
            up::QuantizationTableType::Custom(Box::new(tables.luma)),
            up::QuantizationTableType::Custom(Box::new(tables.chroma)),
        );
        // 品質 50 未満は 4:2:0、以上は 4:4:4（spec 2026-10-20）
        encoder.set_sampling_factor(if quality < 50 {
            up::SamplingFactor::F_2_2
        } else {
            up::SamplingFactor::F_1_1
        });
        encoder.set_chroma_subsampling_method(up::ChromaSubsamplingMethod::Average);
        encoder.set_optimized_huffman_tables(true);
        if let Some(icc) = embed.icc {
            encoder.add_icc_profile(icc).unwrap();
        }
        if let Some(exif) = embed.exif {
            encoder.add_exif_metadata(exif).unwrap();
        }
        encoder
            .encode(rgb.as_raw(), w as u16, h as u16, up::ColorType::Rgb)
            .unwrap();
        bytes
    }

    /// 決定的な擬似ノイズ入りの画像（`smooth` なら滑らかな勾配）
    fn test_image(w: u32, h: u32, smooth: bool) -> image::RgbImage {
        image::RgbImage::from_fn(w, h, |x, y| {
            if smooth {
                image::Rgb([(x * 255 / w.max(1)) as u8, (y * 255 / h.max(1)) as u8, 128])
            } else {
                let n = x.wrapping_mul(2654435761) ^ y.wrapping_mul(40503);
                image::Rgb([(n >> 3) as u8, (n >> 11) as u8, (n >> 19) as u8])
            }
        })
    }

    #[test]
    fn production_settings_match_upstream() {
        let icc = vec![7u8; 3000];
        let exif = b"MM\0*\0\0\0\x08\0\0\0\0\0\0".to_vec();
        let with = Embed {
            icc: Some(&icc),
            exif: Some(&exif),
            xmp: None,
        };
        for (w, h) in [(1, 1), (17, 33), (640, 427)] {
            let img = test_image(w, h, false);
            for q in [20, 49, 50, 90, 100] {
                for embed in [&Embed::NONE, &with] {
                    let got = encode_jpeg((&img).into(), q, embed).unwrap().into_vec();
                    assert!(
                        got == upstream(&img, q, embed),
                        "{w}x{h} q{q} icc={}",
                        embed.icc.is_some()
                    );
                }
            }
        }
    }

    #[test]
    fn large_photo_like_image_stays_in_one_pass() {
        let img = test_image(640, 427, true);
        let pixels = u64::from(img.width()) * u64::from(img.height());
        let (bytes, report) = encode_jpeg_with_report((&img).into(), 90, &Embed::NONE).unwrap();
        // 前提: 本番の上限では 1 パスに収まる
        assert!(!report.two_pass, "symbol_bytes={}", report.symbol_bytes);
        assert!(symbol_limit(pixels) >= report.symbol_bytes);
        // 上限 0 では 2 パスになり、出力は上流と同じ
        let (limited, report0) = encode_with_limit((&img).into(), 90, &Embed::NONE, 0).unwrap();
        assert!(report0.two_pass);
        let limited = limited.into_vec();
        assert!(limited == upstream(&img, 90, &Embed::NONE));
        assert!(bytes.into_vec() == limited);
    }

    #[test]
    fn symbol_limit_is_bytes_per_100_pixels_floored_and_saturating() {
        assert_eq!(symbol_limit(0), 0);
        assert_eq!(symbol_limit(100), SYMBOL_BYTES_PER_100_PIXELS as usize);
        assert_eq!(symbol_limit(300), 3 * SYMBOL_BYTES_PER_100_PIXELS as usize);
        assert_eq!(
            symbol_limit(1),
            (SYMBOL_BYTES_PER_100_PIXELS / 100) as usize
        );
        assert!(symbol_limit(u64::MAX) >= symbol_limit(1 << 40));
    }

    /// JPEG の SOS より前の APP1 の中身を順に返す
    fn app1_segments(jpeg: &[u8]) -> Vec<Vec<u8>> {
        assert_eq!(&jpeg[..2], [0xFF, 0xD8]);
        let mut out = Vec::new();
        let mut at = 2;
        while jpeg[at + 1] != 0xDA {
            assert_eq!(jpeg[at], 0xFF);
            let len = usize::from(u16::from_be_bytes([jpeg[at + 2], jpeg[at + 3]]));
            if jpeg[at + 1] == 0xE1 {
                out.push(jpeg[at + 4..at + 2 + len].to_vec());
            }
            at += 2 + len;
        }
        out
    }

    #[test]
    fn xmp_is_written_as_an_app1_after_exif() {
        let img = test_image(16, 16, true);
        let exif = b"MM\0*\0\0\0\x08\0\0\0\0\0\0".to_vec();
        let packet = b"<x:xmpmeta xmlns:x=\"adobe:ns:meta/\"/>".to_vec();
        let out = encode_jpeg(
            (&img).into(),
            90,
            &Embed {
                icc: None,
                exif: Some(&exif),
                xmp: Some(&packet),
            },
        )
        .unwrap()
        .into_vec();
        let segments = app1_segments(&out);
        assert_eq!(
            segments,
            [
                [&b"Exif\0\0"[..], &exif].concat(),
                [crate::metadata::xmp::XMP_ID, &packet].concat(),
            ]
        );
    }

    #[test]
    fn an_xmp_over_the_segment_limit_is_an_error() {
        let img = test_image(8, 8, true);
        let encode = |len: usize| {
            let packet = vec![b' '; len];
            encode_jpeg(
                (&img).into(),
                90,
                &Embed {
                    icc: None,
                    exif: None,
                    xmp: Some(&packet),
                },
            )
        };
        // 前提: 上限ちょうどは書ける
        assert!(encode(crate::metadata::xmp::MAX_XMP_PACKET_LEN).is_ok());
        assert!(encode(crate::metadata::xmp::MAX_XMP_PACKET_LEN + 1).is_err());
        assert_eq!(crate::metadata::xmp::MAX_XMP_PACKET_LEN, 65_504);
    }
}
