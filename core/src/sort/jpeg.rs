//! 配布用の JPEG を JPEG XL 1 枚から作る（spec §7.1・§7.3）
//!
//! フル解像度・SDR・sRGB・品質指定・サイズ上限なし。Exif は GPS・個体識別も含めて残し
//! （[`ExifPolicy::KeepAll`]）、XMP は出力の画素や Exif と食い違うプロパティを落として写す。
//! HDR の JPEG XL はここへ来ない（対の JPEG が無ければ受け箱に残す。`scan` 参照）。
//! メモリ予算は借りない。借りるのは呼び出し側（`Work::Sort`）。

use crate::decode::{self, Format, Header};
use crate::encode::{self, Embed, Pixels};
use crate::metadata::xmp::{DIVERGENT, MAX_XMP_PACKET_LEN, without_properties};
use crate::output_exif::{self, ExifPolicy, MAX_EXIF_TIFF_LEN};
use crate::{color, write_all_and_flush};
use anyhow::{Context, Result};
use std::fs::File;
use std::path::Path;

/// `jxl` を読んで、配布用の JPEG を `dest` に書く（既存の `dest` は切り詰めて上書き）。警告を返す
pub(crate) fn write_distribution_jpeg(
    jxl: &Path,
    header: &Header,
    quality: u8,
    dest: &Path,
) -> Result<Vec<String>> {
    let mut warnings = Vec::new();

    let source_exif = match output_exif::load(jxl, Format::Jxl) {
        Ok(exif) => exif,
        Err(e) => {
            warnings.push(format!(
                "Writing without EXIF: failed to read EXIF from {}: {e}",
                jxl.display()
            ));
            None
        }
    };
    let xmp = distribution_xmp(jxl, &mut warnings);

    let (img, decode_warnings) = decode::open_with_warnings(jxl, header)?;
    warnings.extend(decode_warnings);
    // 元画像を手放してから RGB8 だけでエンコードする（見積もりの区間と合わせる）
    let rgb = img.into_rgb8();

    let exif = source_exif.and_then(|src| {
        match output_exif::build(&src, rgb.width(), rgb.height(), ExifPolicy::KeepAll) {
            Ok(Some(tiff)) if tiff.len() > MAX_EXIF_TIFF_LEN => {
                warnings.push(format!(
                    "Writing without EXIF: EXIF of {} bytes does not fit in a JPEG segment",
                    tiff.len()
                ));
                None
            }
            Ok(tiff) => tiff,
            Err(e) => {
                warnings.push(format!(
                    "Writing without EXIF: failed to rebuild EXIF for {}: {e}",
                    jxl.display()
                ));
                None
            }
        }
    });

    let bytes = encode::encode_jpeg(
        Pixels::Rgb(&rgb),
        quality,
        &Embed {
            icc: Some(color::srgb_icc()),
            exif: exif.as_deref(),
            xmp: xmp.as_deref().map(str::as_bytes),
        },
    )?;
    let file =
        File::create(dest).with_context(|| format!("Failed to create: {}", dest.display()))?;
    write_all_and_flush(file, &bytes)
        .with_context(|| format!("Failed to write: {}", dest.display()))?;
    Ok(warnings)
}

/// JPEG に写す XMP（食い違うプロパティを落としたもの）。読めない・入らないときは警告して `None`
fn distribution_xmp(jxl: &Path, warnings: &mut Vec<String>) -> Option<String> {
    let raw = match decode::jxl_xmp(jxl) {
        Ok(Some(raw)) => raw,
        Ok(None) => return None,
        Err(e) => {
            warnings.push(format!(
                "Writing without XMP: failed to read XMP from {}: {e}",
                jxl.display()
            ));
            return None;
        }
    };
    let filtered = String::from_utf8(raw)
        .map_err(anyhow::Error::from)
        .and_then(|text| without_properties(&text, &DIVERGENT));
    match filtered {
        Ok(text) if text.len() > MAX_XMP_PACKET_LEN => {
            warnings.push(format!(
                "Writing without XMP: XMP of {} bytes does not fit in a JPEG segment",
                text.len()
            ));
            None
        }
        Ok(text) => Some(text),
        Err(e) => {
            warnings.push(format!(
                "Writing without XMP: failed to read XMP from {}: {e}",
                jxl.display()
            ));
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sort::test_jxl;
    use exif::{In, Reader, Tag, Value};
    use std::path::PathBuf;

    const ROTATED: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/rotated.jxl");
    const DATE: &str = "2026:11:23 23:41:00";

    /// 入力を書いて配布用 JPEG を作る。(JPEG のバイト列, 警告, 入力のヘッダ)
    fn make(jxl_bytes: &[u8], quality: u8) -> (Vec<u8>, Vec<String>, Header, tempfile::TempDir) {
        let tmp = tempfile::tempdir().unwrap();
        let jxl = tmp.path().join("in.jxl");
        std::fs::write(&jxl, jxl_bytes).unwrap();
        let (jpeg, warnings, header) = run(&jxl, quality, &tmp.path().join("out.jpg"));
        (jpeg, warnings, header, tmp)
    }

    fn run(jxl: &Path, quality: u8, dest: &PathBuf) -> (Vec<u8>, Vec<String>, Header) {
        let header = decode::probe(jxl).unwrap();
        let warnings = write_distribution_jpeg(jxl, &header, quality, dest).unwrap();
        (std::fs::read(dest).unwrap(), warnings, header)
    }

    fn contains(haystack: &[u8], needle: &[u8]) -> bool {
        haystack.windows(needle.len()).any(|w| w == needle)
    }

    fn xmp_packet(extra_props: &str, pad_to: usize) -> Vec<u8> {
        let mut s = format!(
            "<x:xmpmeta xmlns:x=\"adobe:ns:meta/\"><rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">\
             <rdf:Description xmlns:dc=\"http://purl.org/dc/elements/1.1/\" \
             xmlns:tiff=\"http://ns.adobe.com/tiff/1.0/\" \
             xmlns:crs=\"http://ns.adobe.com/camera-raw-settings/1.0/\">\
             {extra_props}</rdf:Description></rdf:RDF></x:xmpmeta>"
        );
        assert!(s.len() <= pad_to);
        s.push_str(&" ".repeat(pad_to - s.len()));
        s.into_bytes()
    }

    #[test]
    fn the_jpeg_has_the_full_resolution_and_orientation() {
        let (jpeg, _, header, _t) = make(&std::fs::read(ROTATED).unwrap(), 90);
        // 前提: 向き付きの入力で、縦横が入れ替わる向きであること（寸法が向き適用後であることを見る）
        assert_ne!(header.width, header.height);
        let img = image::load_from_memory(&jpeg).unwrap();
        assert_eq!((img.width(), img.height()), (header.width, header.height));
    }

    #[test]
    fn the_jpeg_carries_srgb_icc_and_all_exif() {
        let src = test_jxl::with_metadata(Some(test_jxl::exif_with_gps_and_serial(DATE)), None);
        let (jpeg, warnings, _, _t) = make(&src, 90);
        assert!(warnings.is_empty(), "{warnings:?}");
        assert!(contains(&jpeg, b"ICC_PROFILE\0"));
        assert!(contains(&jpeg, color::srgb_icc()));
        let exif = Reader::new()
            .read_from_container(&mut std::io::Cursor::new(&jpeg))
            .unwrap();
        let get = |tag| exif.get_field(tag, In::PRIMARY).map(|f| &f.value);
        assert!(matches!(get(Tag::GPSLatitude), Some(Value::Rational(v)) if v[0].num == 35));
        assert!(matches!(get(Tag::BodySerialNumber), Some(Value::Ascii(v)) if v[0] == b"SN-12345"));
        assert!(
            matches!(get(Tag::DateTimeOriginal), Some(Value::Ascii(v)) if v[0] == DATE.as_bytes())
        );
        assert!(matches!(get(Tag::Orientation), Some(Value::Short(v)) if v == &[1]));
    }

    #[test]
    fn the_jpeg_carries_xmp_without_divergent_properties() {
        let packet = xmp_packet(
            "<dc:title><rdf:Alt><rdf:li xml:lang=\"x-default\">Hello</rdf:li></rdf:Alt></dc:title>\
             <tiff:Orientation>6</tiff:Orientation><crs:Exposure2012>+0.50</crs:Exposure2012>",
            2000,
        );
        // 前提: 入力には落とされるべきプロパティが実際にある
        assert!(contains(&packet, b"tiff:Orientation"));
        let src = test_jxl::with_metadata(None, Some(&packet));
        let (jpeg, warnings, _, _t) = make(&src, 90);
        assert!(warnings.is_empty(), "{warnings:?}");
        assert!(contains(&jpeg, b"http://ns.adobe.com/xap/1.0/\0"));
        assert!(contains(&jpeg, b"dc:title"));
        assert!(contains(&jpeg, b"crs:Exposure2012"));
        assert!(!contains(&jpeg, b"tiff:Orientation"));
    }

    #[test]
    fn an_oversized_xmp_is_dropped_with_a_warning() {
        let packet = xmp_packet("<dc:title>t</dc:title>", 65_505);
        assert_eq!(packet.len(), 65_505);
        let src = test_jxl::with_metadata(None, Some(&packet));
        let (jpeg, warnings, _, _t) = make(&src, 90);
        assert_eq!(
            warnings,
            ["Writing without XMP: XMP of 65505 bytes does not fit in a JPEG segment"]
        );
        assert!(!contains(&jpeg, b"http://ns.adobe.com/xap/1.0/\0"));
        assert!(image::load_from_memory(&jpeg).is_ok());
    }

    #[test]
    fn an_xmp_at_the_segment_limit_is_kept() {
        let packet = xmp_packet("<dc:title>t</dc:title>", MAX_XMP_PACKET_LEN);
        let src = test_jxl::with_metadata(None, Some(&packet));
        let (jpeg, warnings, _, _t) = make(&src, 90);
        assert!(warnings.is_empty(), "{warnings:?}");
        assert!(contains(&jpeg, b"http://ns.adobe.com/xap/1.0/\0"));
    }

    #[test]
    fn quality_is_applied_without_a_size_limit() {
        let bytes = std::fs::read(ROTATED).unwrap();
        let (low, _, _, _t1) = make(&bytes, 50);
        let (high, _, _, _t2) = make(&bytes, 95);
        assert!(image::load_from_memory(&low).is_ok() && image::load_from_memory(&high).is_ok());
        assert!(high.len() > low.len(), "{} <= {}", high.len(), low.len());
    }

    #[test]
    fn an_existing_destination_is_overwritten() {
        let tmp = tempfile::tempdir().unwrap();
        let jxl = tmp.path().join("in.jxl");
        std::fs::copy(ROTATED, &jxl).unwrap();
        let dest = tmp.path().join("out.jpg");
        std::fs::write(&dest, vec![0u8; 10_000_000]).unwrap();
        let (jpeg, _, _) = run(&jxl, 90, &dest);
        assert!(jpeg.len() < 10_000_000);
        assert!(image::load_from_memory(&jpeg).is_ok());
    }
}
