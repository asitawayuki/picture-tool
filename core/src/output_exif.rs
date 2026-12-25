//! 出力 JPEG に載せる Exif を、元の Exif から組み立て直す（spec 2026-10-20「Exif」）。
//!
//! 位置情報（GPS）と、撮影者や機材個体を特定しうるタグを消し、画素と食い違うタグを書き換え、
//! それ以外の本体 IFD・Exif IFD・Interop IFD のタグを残す。元のバイト列は切り貼りせず、
//! kamadak-exif の `experimental::Writer` で新しい TIFF を作る（`little_exif` は SHORT を LONG に
//! 正規化することがあるので使わない）。
//!
//! 読めない・組み立てられない・大きすぎる Exif は、呼び出し側（`process_image`）が警告にして
//! Exif なしで書く。ここでは `Err` / `None` を返すだけで、警告の文言は持たない。

use std::fs::File;
use std::io::{BufReader, Cursor};
use std::path::Path;

use anyhow::Result;
use exif::experimental::Writer;
use exif::{Context, Exif, Field, In, Reader, Tag, Value};

use crate::decode;

/// APP1 に入る TIFF 本体の上限。`jpeg-encoder` 0.7.1 の `add_app_segment` は
/// `"Exif\0\0"` の 6 バイトを足して 65,533 以下を受け付ける（doc の 65,528 とは 1 ずれている）
pub(crate) const MAX_EXIF_TIFF_LEN: usize = 65_527;

/// 撮影者や機材個体を特定しうるタグ（利用者の判断。`Copyright` は権利表示なので残す）。
/// 非標準のツールは本来と違う IFD に書くことがあるので、`OFFSET_TAG_NUMBERS` と同じく番号で照合する
const IDENTIFYING_NUMBERS: [u16; 6] = [
    0xA431, // BodySerialNumber
    0xA435, // LensSerialNumber
    0xA430, // CameraOwnerName
    0x013B, // Artist
    0x9C9D, // XPAuthor
    0xC62F, // CameraSerialNumber（DNG 由来）
];

/// 値がファイル内のオフセットであるタグ（組み立て直した TIFF の中ではどこも指さない）。
/// 本体 IFD にも Exif IFD にも置かれうるので、番号で照合する
const OFFSET_TAG_NUMBERS: [u16; 11] = [
    0x0111, // StripOffsets
    0x0117, // StripByteCounts
    0x0120, // FreeOffsets
    0x0121, // FreeByteCounts
    0x0144, // TileOffsets
    0x0145, // TileByteCounts
    0x014A, // SubIFDs
    0x0201, // JPEGInterchangeFormat
    0x0202, // JPEGInterchangeFormatLength
    0xC634, // DNGPrivateData
    0xEA1D, // OffsetSchema
];

/// TIFF のタグに入った XMP・IPTC（spec「XMP と IPTC は写さない」。LrC の XMP は位置情報を持ちうる）
const XMP_AND_IPTC: [Tag; 3] = [
    Tag(Context::Tiff, 0x02BC), // XMP
    Tag(Context::Tiff, 0x83BB), // IPTC-NAA
    Tag(Context::Tiff, 0x8649), // Photoshop の画像リソース（IPTC を含む）
];

/// これしか残らなければ Exif を書かない（spec「Exif を書かない場合」の列挙を逐語で）。
/// 書き換えたタグと、構造や形式だけを表すタグ。Interop IFD の中身もこれに数える。
/// ポインタの 2 つは kamadak-exif がフィールドとして返さないので実際には現れないが、列挙に合わせて置く
const STRUCTURAL: [Tag; 13] = [
    // 書き換えたタグ
    Tag::Orientation,
    Tag::ColorSpace,
    Tag::PixelXDimension,
    Tag::PixelYDimension,
    // 構造や形式だけを表すタグ
    Tag::ExifVersion,
    Tag::FlashpixVersion,
    Tag::XResolution,
    Tag::YResolution,
    Tag::ResolutionUnit,
    Tag::YCbCrPositioning,
    Tag::ComponentsConfiguration,
    Tag::ExifIFDPointer,
    Tag::InteropIFDPointer,
];

/// 入力の Exif を読む。無ければ `Ok(None)`、壊れている・大きすぎて取り出せないときは `Err`
///
/// JPEG XL は kamadak-exif のコンテナ判定が知らないので、Exif ボックスを自前で取り出す。
/// JPEG / PNG / WebP / AVIF（HEIF として）は `read_from_container` で読める
pub(crate) fn load(path: &Path, format: decode::Format) -> Result<Option<Exif>> {
    let parsed = if format == decode::Format::Jxl {
        match decode::jxl_exif(path)? {
            Some(tiff) => Reader::new().read_raw(tiff),
            None => {
                // 黙って捨てると、元を消したときに撮影日などが失われる
                anyhow::ensure!(
                    !decode::jxl_has_exif(path)?,
                    "the Exif box is too large or its offset is broken"
                );
                return Ok(None);
            }
        }
    } else {
        Reader::new().read_from_container(&mut BufReader::new(File::open(path)?))
    };
    match parsed {
        Ok(exif) => Ok(Some(exif)),
        Err(exif::Error::NotFound(_)) => Ok(None),
        Err(e) => Err(e.into()),
    }
}

/// Exif の残し方
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ExifPolicy {
    /// 共有用（Instagram）。位置情報と個体識別のタグを消す
    Share,
    /// 配布用。GPS と個体識別のタグも残す。ほかの除外と書き換えは `Share` と同じ
    KeepAll,
}

/// 出力用の Exif（TIFF 本体）を組み立てる。`width`/`height` は出力の寸法。
/// 消して書き換えた後に構造のタグしか残らなければ `None`
pub(crate) fn build(
    src: &Exif,
    width: u32,
    height: u32,
    policy: ExifPolicy,
) -> Result<Option<Vec<u8>>> {
    let fields: Vec<Field> = src
        .fields()
        .filter_map(|f| rewrite(f, width, height, policy))
        .collect();
    if fields
        .iter()
        .all(|f| f.tag.context() == Context::Interop || STRUCTURAL.contains(&f.tag))
    {
        return Ok(None);
    }
    let mut writer = Writer::new();
    for f in &fields {
        writer.push_field(f);
    }
    let mut out = Cursor::new(Vec::new());
    writer.write(&mut out, src.little_endian())?;
    Ok(Some(out.into_inner()))
}

/// 1 つのタグの扱い（spec「Exif」の表を上から順に）。消すなら `None`
fn rewrite(f: &Field, width: u32, height: u32, policy: ExifPolicy) -> Option<Field> {
    let tag = f.tag;
    // IFD へのポインタ（ExifIFDPointer・GPSInfoIFDPointer 等）は kamadak-exif がフィールドとして
    // 返さず、Writer が中身から作り直すので、GPS は Context で消せば足りる
    let share = policy == ExifPolicy::Share;
    let drop = (share && tag.context() == Context::Gps)
        || f.ifd_num != In::PRIMARY
        || tag == Tag::MakerNote
        || (matches!(tag.context(), Context::Tiff | Context::Exif)
            && ((share && IDENTIFYING_NUMBERS.contains(&tag.number()))
                || OFFSET_TAG_NUMBERS.contains(&tag.number())))
        || XMP_AND_IPTC.contains(&tag)
        // Writer は Unknown を書けない（spec「付随処理の失敗」: そのタグを落として組み直す）
        || matches!(f.value, Value::Unknown(..));
    if drop {
        return None;
    }
    let value = match tag {
        // 画素は回転済み。残すと二重に回る
        Tag::Orientation => Value::Short(vec![1]),
        // 出力は常に sRGB
        Tag::ColorSpace => Value::Short(vec![1]),
        Tag::PixelXDimension => dimension(&f.value, width),
        Tag::PixelYDimension => dimension(&f.value, height),
        _ => return Some(f.clone()),
    };
    Some(Field {
        tag,
        ifd_num: f.ifd_num,
        value,
    })
}

/// 元の型が SHORT で収まるなら SHORT のまま、そうでなければ LONG（Exif はどちらも許す）
fn dimension(original: &Value, v: u32) -> Value {
    match (original, u16::try_from(v)) {
        (Value::Short(_), Ok(s)) => Value::Short(vec![s]),
        _ => Value::Long(vec![v]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `fields` を `Writer` で書き、`Reader::read_raw` で読んだ `Exif`
    /// （`Exif` には公開のコンストラクタが無い）
    fn exif_of(fields: &[Field], little_endian: bool) -> Exif {
        let mut writer = Writer::new();
        for f in fields {
            writer.push_field(f);
        }
        let mut out = Cursor::new(Vec::new());
        writer.write(&mut out, little_endian).unwrap();
        Reader::new().read_raw(out.into_inner()).unwrap()
    }

    fn field(tag: Tag, value: Value) -> Field {
        Field {
            tag,
            ifd_num: In::PRIMARY,
            value,
        }
    }

    fn rational(num: u32) -> Value {
        Value::Rational(vec![exif::Rational { num, denom: 1 }])
    }

    /// spec の構造タグだけ（Interop IFD の中身を含む）
    fn structural_only() -> Vec<Field> {
        vec![
            field(Tag::Orientation, Value::Short(vec![6])),
            field(Tag::ColorSpace, Value::Short(vec![65535])),
            field(Tag::PixelXDimension, Value::Long(vec![6000])),
            field(Tag::PixelYDimension, Value::Long(vec![4000])),
            field(Tag::ExifVersion, Value::Undefined(b"0232".to_vec(), 0)),
            field(Tag::FlashpixVersion, Value::Undefined(b"0100".to_vec(), 0)),
            field(Tag::XResolution, rational(350)),
            field(Tag::YResolution, rational(350)),
            field(Tag::ResolutionUnit, Value::Short(vec![2])),
            field(Tag::YCbCrPositioning, Value::Short(vec![2])),
            field(
                Tag::ComponentsConfiguration,
                Value::Undefined(vec![1, 2, 3, 0], 0),
            ),
            field(
                Tag::InteroperabilityIndex,
                Value::Ascii(vec![b"R98".to_vec()]),
            ),
        ]
    }

    fn read(tiff: &[u8]) -> Exif {
        Reader::new().read_raw(tiff.to_vec()).unwrap()
    }

    #[test]
    fn only_structural_tags_left_means_no_exif() {
        let src = exif_of(&structural_only(), false);
        // 前提: Exif IFD と Interop IFD の中身も読み込まれている
        assert!(src.fields().any(|f| f.tag.context() == Context::Exif));
        assert!(src.fields().any(|f| f.tag.context() == Context::Interop));
        assert!(
            build(&src, 1080, 1350, ExifPolicy::Share)
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn one_descriptive_tag_is_enough_to_write() {
        let mut fields = structural_only();
        fields.push(field(Tag::Software, Value::Ascii(vec![b"Tool".to_vec()])));
        let out = build(&exif_of(&fields, false), 1080, 1350, ExifPolicy::Share).unwrap();
        let out = read(&out.expect("Software が残るのに Exif が書かれない"));
        assert!(out.get_field(Tag::Software, In::PRIMARY).is_some());
    }

    /// 消すタグが残る全部なら、それも「書かない」に数える（GPS だけの入力を空の Exif にしない）
    #[test]
    fn removed_tags_do_not_count_as_something_to_write() {
        let mut fields = structural_only();
        fields.push(field(
            Tag::GPSLatitudeRef,
            Value::Ascii(vec![b"N".to_vec()]),
        ));
        fields.push(field(Tag::Artist, Value::Ascii(vec![b"Me".to_vec()])));
        let src = exif_of(&fields, false);
        assert!(
            src.fields().any(|f| f.tag.context() == Context::Gps),
            "前提"
        );
        assert!(
            build(&src, 1080, 1350, ExifPolicy::Share)
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn offset_tags_are_removed() {
        let offsets = [
            Tag(Context::Tiff, 0x014A), // SubIFDs
            Tag(Context::Tiff, 0xC634), // DNGPrivateData
            Tag(Context::Exif, 0xEA1D), // OffsetSchema
        ];
        let mut fields = vec![field(Tag::Make, Value::Ascii(vec![b"M".to_vec()]))];
        fields.extend(offsets.map(|t| field(t, Value::Long(vec![1234]))));
        let src = exif_of(&fields, false);
        for t in offsets {
            assert!(
                src.get_field(t, In::PRIMARY).is_some(),
                "前提: 入力に {t} がある"
            );
        }
        let out = read(&build(&src, 10, 10, ExifPolicy::Share).unwrap().unwrap());
        for t in offsets {
            assert!(out.get_field(t, In::PRIMARY).is_none(), "{t} が残っている");
        }
        assert!(out.get_field(Tag::Make, In::PRIMARY).is_some());
    }

    /// 標準と違う IFD に置かれていても消す（非標準のツールは IFD0 にシリアル番号を書くことがある）
    #[test]
    fn identifying_tags_in_an_unusual_ifd_are_removed() {
        let misplaced = [
            Tag(Context::Tiff, 0xA431), // BodySerialNumber（本来は Exif IFD）
            Tag(Context::Tiff, 0xA435), // LensSerialNumber（同上）
            Tag(Context::Tiff, 0xA430), // CameraOwnerName（同上）
            Tag(Context::Exif, 0x013B), // Artist（本来は IFD0）
            Tag(Context::Exif, 0x9C9D), // XPAuthor（同上）
            Tag(Context::Exif, 0xC62F), // CameraSerialNumber（同上）
        ];
        let mut fields = vec![field(Tag::Make, Value::Ascii(vec![b"M".to_vec()]))];
        fields.extend(misplaced.map(|t| field(t, Value::Ascii(vec![b"ID-1234".to_vec()]))));
        let src = exif_of(&fields, false);
        for t in misplaced {
            assert!(
                src.get_field(t, In::PRIMARY).is_some(),
                "前提: 入力の {t} の位置にある"
            );
        }
        let out = read(&build(&src, 10, 10, ExifPolicy::Share).unwrap().unwrap());
        for t in misplaced {
            let left = out.fields().any(|f| f.tag.number() == t.number());
            assert!(!left, "{t} が残っている");
        }
        assert!(out.get_field(Tag::Make, In::PRIMARY).is_some());
    }

    #[test]
    fn xmp_and_iptc_in_tiff_tags_are_removed() {
        let mut fields = vec![field(Tag::Make, Value::Ascii(vec![b"M".to_vec()]))];
        fields.extend(XMP_AND_IPTC.map(|t| field(t, Value::Byte(b"<x:xmpmeta/>".to_vec()))));
        let src = exif_of(&fields, false);
        for t in XMP_AND_IPTC {
            assert!(
                src.get_field(t, In::PRIMARY).is_some(),
                "前提: 入力に {t} がある"
            );
        }
        let out = read(&build(&src, 10, 10, ExifPolicy::Share).unwrap().unwrap());
        for t in XMP_AND_IPTC {
            assert!(out.get_field(t, In::PRIMARY).is_none(), "{t} が残っている");
        }
    }

    /// spec: Orientation・ColorSpace・PixelX/YDimension は「元に無ければ足さない」
    #[test]
    fn rewritten_tags_are_not_added_when_absent() {
        let src = exif_of(
            &[field(Tag::Make, Value::Ascii(vec![b"M".to_vec()]))],
            false,
        );
        let out = read(&build(&src, 1080, 1350, ExifPolicy::Share).unwrap().unwrap());
        for t in [
            Tag::Orientation,
            Tag::ColorSpace,
            Tag::PixelXDimension,
            Tag::PixelYDimension,
        ] {
            assert!(out.get_field(t, In::PRIMARY).is_none(), "{t} が足された");
        }
    }

    #[test]
    fn color_space_becomes_srgb() {
        let src = exif_of(
            &[
                field(Tag::Make, Value::Ascii(vec![b"M".to_vec()])),
                // 0xFFFF = Uncalibrated（AdobeRGB の写真が持つ）
                field(Tag::ColorSpace, Value::Short(vec![0xFFFF])),
            ],
            false,
        );
        let out = read(&build(&src, 10, 10, ExifPolicy::Share).unwrap().unwrap());
        let cs = out.get_field(Tag::ColorSpace, In::PRIMARY).unwrap();
        assert_eq!(cs.value.get_uint(0), Some(1));
    }

    #[test]
    fn byte_order_follows_the_source() {
        let fields = [field(Tag::Make, Value::Ascii(vec![b"M".to_vec()]))];
        for (little_endian, sig) in [(true, b"II"), (false, b"MM")] {
            let out = build(&exif_of(&fields, little_endian), 10, 10, ExifPolicy::Share)
                .unwrap()
                .unwrap();
            assert_eq!(&out[..2], sig);
        }
    }

    /// オフセットを値に持つタグ（`StripOffsets` は `Writer` が特別扱いして入力に作れないので SubIFDs）
    const SUB_IFDS: Tag = Tag(Context::Tiff, 0x014A);

    /// 出力に GPS・個体識別・MakerNote・IFD1・オフセット・XMP・Unknown・向きが全部入る入力
    fn rich_source() -> Exif {
        let mut fields = vec![
            field(Tag::Make, Value::Ascii(vec![b"M".to_vec()])),
            field(Tag::Orientation, Value::Short(vec![6])),
            field(Tag::GPSLatitudeRef, Value::Ascii(vec![b"N".to_vec()])),
            field(
                Tag::GPSLatitude,
                Value::Rational(vec![
                    exif::Rational { num: 35, denom: 1 },
                    exif::Rational { num: 40, denom: 1 },
                    exif::Rational { num: 0, denom: 1 },
                ]),
            ),
            field(Tag::BodySerialNumber, Value::Ascii(vec![b"SN-1".to_vec()])),
            field(Tag::Artist, Value::Ascii(vec![b"Me".to_vec()])),
            field(Tag::MakerNote, Value::Undefined(vec![1, 2, 3, 4], 0)),
            field(SUB_IFDS, Value::Long(vec![1234])),
            field(
                Tag(Context::Tiff, 0x02BC),
                Value::Byte(b"<x:xmpmeta/>".to_vec()),
            ),
        ];
        fields.push(Field {
            tag: Tag::Compression,
            ifd_num: In::THUMBNAIL,
            value: Value::Short(vec![6]),
        });
        exif_of(&fields, false)
    }

    #[test]
    fn keep_all_keeps_gps_and_identifying_tags() {
        let src = rich_source();
        // 前提: 入力に 3 つとも在る
        for t in [Tag::GPSLatitude, Tag::BodySerialNumber, Tag::Artist] {
            assert!(src.get_field(t, In::PRIMARY).is_some(), "前提: {t}");
        }
        let out = read(&build(&src, 10, 10, ExifPolicy::KeepAll).unwrap().unwrap());
        for t in [Tag::GPSLatitude, Tag::BodySerialNumber, Tag::Artist] {
            assert!(out.get_field(t, In::PRIMARY).is_some(), "{t} が落ちた");
        }
    }

    #[test]
    fn keep_all_still_drops_makernote_thumbnail_and_offsets() {
        let src = rich_source();
        // 前提: 落とすべきものが入力に在る
        assert!(src.get_field(Tag::MakerNote, In::PRIMARY).is_some());
        assert!(src.get_field(SUB_IFDS, In::PRIMARY).is_some());
        assert!(
            src.get_field(Tag(Context::Tiff, 0x02BC), In::PRIMARY)
                .is_some()
        );
        assert!(
            src.fields().any(|f| f.ifd_num == In::THUMBNAIL),
            "前提: IFD1"
        );
        let out = read(&build(&src, 10, 10, ExifPolicy::KeepAll).unwrap().unwrap());
        assert!(out.get_field(Tag::MakerNote, In::PRIMARY).is_none());
        assert!(out.get_field(SUB_IFDS, In::PRIMARY).is_none());
        assert!(
            out.get_field(Tag(Context::Tiff, 0x02BC), In::PRIMARY)
                .is_none()
        );
        assert!(
            out.fields().all(|f| f.ifd_num == In::PRIMARY),
            "IFD1 が残った"
        );
        let o = out.get_field(Tag::Orientation, In::PRIMARY).unwrap();
        assert_eq!(o.value.get_uint(0), Some(1));
        assert!(out.get_field(Tag::Make, In::PRIMARY).is_some());
    }

    /// Writer が書けない型の値（Unknown）は KeepAll でも落として組み直す
    #[test]
    fn keep_all_drops_unknown_typed_values() {
        // IFD0 に Make（ASCII）と、型番号 99（未定義の型）のタグ 0x9999
        let mut tiff = b"II*\0\x08\0\0\0".to_vec();
        tiff.extend_from_slice(&2u16.to_le_bytes());
        tiff.extend_from_slice(&[0x0F, 0x01, 2, 0, 2, 0, 0, 0, b'M', 0, 0, 0]);
        tiff.extend_from_slice(&[0x99, 0x99, 99, 0, 1, 0, 0, 0, 0, 0, 0, 0]);
        tiff.extend_from_slice(&[0, 0, 0, 0]);
        let src = Reader::new().read_raw(tiff).unwrap();
        let odd = Tag(Context::Tiff, 0x9999);
        let f = src.get_field(odd, In::PRIMARY).expect("前提: 読めている");
        assert!(matches!(f.value, Value::Unknown(..)), "前提: Unknown");
        let out = read(&build(&src, 10, 10, ExifPolicy::KeepAll).unwrap().unwrap());
        assert!(out.get_field(odd, In::PRIMARY).is_none());
        assert!(out.get_field(Tag::Make, In::PRIMARY).is_some());
    }

    #[test]
    fn share_policy_is_unchanged() {
        let src = rich_source();
        let out = read(&build(&src, 10, 10, ExifPolicy::Share).unwrap().unwrap());
        for t in [
            Tag::GPSLatitude,
            Tag::GPSLatitudeRef,
            Tag::BodySerialNumber,
            Tag::Artist,
        ] {
            assert!(out.get_field(t, In::PRIMARY).is_none(), "{t} が残った");
        }
        assert!(out.get_field(Tag::Make, In::PRIMARY).is_some());
    }

    /// GPS だけが残るなら、KeepAll では書く（Share では「書かない」に数える）
    #[test]
    fn keep_all_writes_exif_that_holds_only_gps() {
        let mut fields = structural_only();
        fields.push(field(
            Tag::GPSLatitudeRef,
            Value::Ascii(vec![b"N".to_vec()]),
        ));
        let src = exif_of(&fields, false);
        assert!(build(&src, 10, 10, ExifPolicy::Share).unwrap().is_none());
        let out = build(&src, 10, 10, ExifPolicy::KeepAll).unwrap();
        assert!(
            read(&out.expect("GPS が残るのに書かれない"))
                .get_field(Tag::GPSLatitudeRef, In::PRIMARY)
                .is_some()
        );
    }

    /// 上限は jpeg-encoder 0.7.1 の実際の判定と一致する（ちょうどなら入り、1 バイト超えると拒まれる）
    #[test]
    fn max_exif_tiff_len_is_the_encoder_limit() {
        let rgb = image::RgbImage::new(8, 8);
        let encode = |len: usize| {
            let tiff = vec![0u8; len];
            crate::encode::encode_jpeg(
                (&rgb).into(),
                90,
                &crate::encode::Embed {
                    icc: None,
                    exif: Some(&tiff),
                    xmp: None,
                },
            )
        };
        assert!(encode(MAX_EXIF_TIFF_LEN).is_ok());
        assert!(encode(MAX_EXIF_TIFF_LEN + 1).is_err());
    }
}
