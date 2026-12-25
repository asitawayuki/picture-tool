//! テスト用の JPEG XL・Exif・JPEG の組み立て（`sort` のユニットテストが共有する）

use exif::experimental::Writer;
use exif::{Field, In, Tag, Value};
use std::io::Cursor;

pub(crate) const BASE_CODESTREAM: &[u8] = include_bytes!("../../tests/fixtures/sort_base.jxl");
const HDR_PQ_FILE: &[u8] = include_bytes!("../../tests/fixtures/hdr_pq.jxl");

/// `hdr_pq.jxl`（コンテナ。`jxlc` が最後の箱）から剥がした素のコードストリーム
pub(crate) fn hdr_pq_codestream() -> &'static [u8] {
    let at = HDR_PQ_FILE.windows(4).position(|w| w == b"jxlc").unwrap();
    &HDR_PQ_FILE[at + 4..]
}

pub(crate) fn boxed(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
    [&(8 + body.len() as u32).to_be_bytes()[..], kind, body].concat()
}

/// `sort_base.jxl` のコードストリームを `ftyp`・`Exif`・`xml `・`jxlc` の箱で包む
pub(crate) fn with_metadata(exif: Option<Vec<u8>>, xmp: Option<&[u8]>) -> Vec<u8> {
    wrap_codestream(BASE_CODESTREAM, exif, xmp)
}

/// 任意のコードストリームを同じ箱で包む。`exif` は生の TIFF
pub(crate) fn wrap_codestream(
    codestream: &[u8],
    exif: Option<Vec<u8>>,
    xmp: Option<&[u8]>,
) -> Vec<u8> {
    let mut out = boxed(b"JXL ", b"\x0d\x0a\x87\x0a");
    out.extend(boxed(b"ftyp", b"jxl \0\0\0\0jxl "));
    if let Some(tiff) = exif {
        out.extend(boxed(b"Exif", &[&[0u8; 4][..], &tiff].concat()));
    }
    if let Some(xmp) = xmp {
        out.extend(boxed(b"xml ", xmp));
    }
    out.extend(boxed(b"jxlc", codestream));
    out
}

/// 絵の箱（最後の箱）を `boxes` に差し替える。撮影日などの箱はそのまま
pub(crate) fn with_codestream_boxes(exif: Vec<u8>, boxes: &[Vec<u8>]) -> Vec<u8> {
    let whole = wrap_codestream(&[], Some(exif), None);
    [&whole[..whole.len() - 8], &boxes.concat()].concat()
}

/// 長さ 0（ファイル末尾まで）の `jxlc`
pub(crate) fn to_the_end(codestream: &[u8]) -> Vec<u8> {
    [&[0u8; 4][..], b"jxlc", codestream].concat()
}

fn tiff_with(fields: &[Field]) -> Vec<u8> {
    let mut writer = Writer::new();
    for f in fields {
        writer.push_field(f);
    }
    let mut out = Cursor::new(Vec::new());
    writer.write(&mut out, false).unwrap();
    out.into_inner()
}

fn ascii(tag: Tag, text: &str) -> Field {
    Field {
        tag,
        ifd_num: In::PRIMARY,
        value: Value::Ascii(vec![text.as_bytes().to_vec()]),
    }
}

/// `DateTimeOriginal` 入りの TIFF。`None` は日付を持たない TIFF（`Make` だけ）
pub(crate) fn exif_with_date(date: Option<&str>) -> Vec<u8> {
    let mut fields = vec![ascii(Tag::Make, "TestMake")];
    if let Some(date) = date {
        fields.push(ascii(Tag::DateTimeOriginal, date));
    }
    tiff_with(&fields)
}

/// 位置情報と個体識別を含む TIFF（配布用 JPEG が全部残すことの確認用）。
/// `DateTimeOriginal`・`BodySerialNumber`・`GPSLatitude`（35 度）・`Orientation`（6）を持つ
pub(crate) fn exif_with_gps_and_serial(date: &str) -> Vec<u8> {
    tiff_with(&[
        ascii(Tag::Make, "TestMake"),
        Field {
            tag: Tag::Orientation,
            ifd_num: In::PRIMARY,
            value: Value::Short(vec![6]),
        },
        ascii(Tag::DateTimeOriginal, date),
        ascii(Tag::BodySerialNumber, "SN-12345"),
        ascii(Tag::GPSLatitudeRef, "N"),
        Field {
            tag: Tag::GPSLatitude,
            ifd_num: In::PRIMARY,
            value: Value::Rational(vec![
                exif::Rational { num: 35, denom: 1 },
                exif::Rational { num: 0, denom: 1 },
                exif::Rational { num: 0, denom: 1 },
            ]),
        },
    ])
}

/// `DateTime`（更新日時）だけを持つ TIFF
pub(crate) fn exif_with_datetime_only(date: &str) -> Vec<u8> {
    tiff_with(&[ascii(Tag::DateTime, date)])
}

/// 撮影日時のほかに、書き出した日時（`DateTime`）と時差（`OffsetTime`）を持つ TIFF
pub(crate) fn exif_with_export_time(date: &str, exported: &str, offset: Option<&str>) -> Vec<u8> {
    let mut fields = vec![
        ascii(Tag::DateTime, exported),
        ascii(Tag::DateTimeOriginal, date),
    ];
    fields.extend(offset.map(|offset| ascii(Tag::OffsetTime, offset)));
    tiff_with(&fields)
}

/// `exif`（生の TIFF）を持つ小さな JPEG
pub(crate) fn small_jpeg_with_exif(exif: &[u8]) -> Vec<u8> {
    let jpeg = small_jpeg();
    let len = u16::try_from(2 + 6 + exif.len()).unwrap().to_be_bytes();
    [
        &jpeg[..2],
        &[0xFF, 0xE1],
        &len,
        b"Exif\0\0",
        exif,
        &jpeg[2..],
    ]
    .concat()
}

/// 小さな実 JPEG（SOI から EOI まで）
pub(crate) fn small_jpeg() -> Vec<u8> {
    let img = image::RgbImage::from_pixel(4, 4, image::Rgb([200, 30, 30]));
    let mut out = Cursor::new(Vec::new());
    image::DynamicImage::ImageRgb8(img)
        .write_to(&mut out, image::ImageFormat::Jpeg)
        .unwrap();
    out.into_inner()
}
