//! IPTC（JPEG の APP13）に、保存した値と違うタイトル・コメントが残っているかを見る。
//!
//! **読むだけで、書き換えない**（`docs/superpowers/specs/2026-08-18-metadata-editing-design.md`
//! の「IPTC は書かない」）。消したつもりの文章が IPTC を読むソフトで見えることを知らせるためにある。
//!
//! 入力は利用者のファイルなので壊れていることもある。読めない所で走査を打ち切り、panic しない。

use super::atomic::scan_offset;
use super::preserve::segments;
use super::{EditableMetadata, cleaned};

const APP13: u8 = 0xED;
const PHOTOSHOP_ID: &[u8] = b"Photoshop 3.0\0";
/// Photoshop のリソースのうち、IPTC-IIM が入る番号
const IPTC_RESOURCE: u16 = 0x0404;

/// IPTC-IIM のデータセット。(レコード, 番号, 規格上の最大バイト数)
const TITLE: (u8, u8, usize) = (2, 5, 64);
const CAPTION: (u8, u8, usize) = (2, 120, 2000);

/// `saved` と違うタイトル・コメントが IPTC にあれば、その知らせ
pub(super) fn leftover(jpeg: &[u8], saved: &EditableMetadata) -> Option<String> {
    let iim = iptc_block(&jpeg[..scan_offset(jpeg).ok()?])?;
    let sets = datasets(&iim);
    let differs = |(record, number, max): (u8, u8, usize), saved: &Option<String>| {
        sets.iter()
            .filter(|set| (set.0, set.1) == (record, number))
            .any(|set| !same_text(set.2, saved.as_deref().unwrap_or(""), max))
    };
    let left: Vec<&str> = [
        (TITLE, &saved.title, "タイトル"),
        (CAPTION, &saved.comment, "コメント"),
    ]
    .into_iter()
    .filter(|(dataset, value, _)| differs(*dataset, value))
    .map(|(_, _, label)| label)
    .collect();
    (!left.is_empty()).then(|| {
        format!(
            "保存しました。ただし IPTC（別の形式の写真情報）に、保存した値と違う{}が残っています。IPTC を読むソフトではそちらが見えます。このツールは IPTC を書き換えません",
            left.join("と")
        )
    })
}

/// IPTC の値が、保存した値と同じ文章か。空の値は「残っていない」とみなす。
/// 規格の長さで切り詰められたものと、改行の書き方だけの違いも同じとみなす
fn same_text(raw: &[u8], saved: &str, max: usize) -> bool {
    let lines = |text: &str| text.replace("\r\n", "\n").replace('\r', "\n");
    // 文字の途中で切られた UTF-8 は、切れ端を落として比べる
    let text = match std::str::from_utf8(raw) {
        Ok(text) => text.to_string(),
        Err(error) if error.error_len().is_none() => {
            String::from_utf8_lossy(&raw[..error.valid_up_to()]).into_owned()
        }
        // UTF-8 でないものは Latin-1 として読む
        Err(_) => raw.iter().map(|&b| char::from(b)).collect(),
    };
    let Some(text) = cleaned(&lines(&text)) else {
        return true;
    };
    let saved = lines(saved);
    // 切り詰めは文字の境界で起きるので、上限より最大 3 バイト短い
    text == saved || (raw.len() + 3 >= max && saved.starts_with(&text))
}

/// APP13 の Photoshop リソースから IPTC-IIM の中身を取り出す。複数の APP13 に分かれていればつなぐ
fn iptc_block(head: &[u8]) -> Option<Vec<u8>> {
    let resources: Vec<u8> = segments(head)
        .ok()?
        .iter()
        .filter(|s| s.marker == APP13)
        .filter_map(|s| s.contents.strip_prefix(PHOTOSHOP_ID))
        .collect::<Vec<_>>()
        .concat();
    let mut rest = resources.as_slice();
    loop {
        // "8BIM" ・番号 2 ・名前（長さ 1 + 本体。偶数に詰める）・大きさ 4 ・中身（偶数に詰める）
        rest = rest.strip_prefix(b"8BIM")?;
        let id = u16::from_be_bytes(rest.get(..2)?.try_into().ok()?);
        let name = (1 + usize::from(*rest.get(2)?)).next_multiple_of(2);
        rest = rest.get(2 + name..)?;
        let size = u32::from_be_bytes(rest.get(..4)?.try_into().ok()?) as usize;
        rest = &rest[4..];
        let body = rest.get(..size)?;
        if id == IPTC_RESOURCE {
            return Some(body.to_vec());
        }
        rest = rest.get(size.checked_next_multiple_of(2)?..)?;
    }
}

/// IPTC-IIM を (レコード, 番号, 値) に分ける。読めない所で打ち切る
fn datasets(iim: &[u8]) -> Vec<(u8, u8, &[u8])> {
    let mut found = Vec::new();
    let mut rest = iim;
    while let [0x1C, record, number, hi, lo, tail @ ..] = rest {
        let len = usize::from(u16::from_be_bytes([*hi, *lo]));
        // 最上位ビットが立つのは 32KB を超える値の拡張形式。題とコメントでは使われない
        let Some((value, next)) = (len < 0x8000).then(|| tail.split_at_checked(len)).flatten()
        else {
            break;
        };
        found.push((*record, *number, value));
        rest = next;
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dataset(record: u8, number: u8, value: &[u8]) -> Vec<u8> {
        let len = u16::try_from(value.len()).unwrap().to_be_bytes();
        [&[0x1C, record, number][..], &len, value].concat()
    }

    fn resource(id: u16, body: &[u8]) -> Vec<u8> {
        let size = u32::try_from(body.len()).unwrap().to_be_bytes();
        let mut out = [&b"8BIM"[..], &id.to_be_bytes(), &[0, 0], &size, body].concat();
        out.resize(out.len().next_multiple_of(2), 0);
        out
    }

    /// SOI + 与えた APP13 + SOS だけの JPEG
    fn jpeg(app13: &[&[u8]]) -> Vec<u8> {
        let mut out = vec![0xFF, 0xD8];
        for body in app13 {
            let contents = [PHOTOSHOP_ID, body].concat();
            out.extend([0xFF, APP13]);
            out.extend(u16::try_from(contents.len() + 2).unwrap().to_be_bytes());
            out.extend(contents);
        }
        out.extend([0xFF, 0xDA, 0, 2]);
        out
    }

    /// 題とコメントを持つ JPEG。IPTC の前に、奇数長の別のリソースを置く
    fn with_iptc(title: &[u8], caption: &[u8]) -> Vec<u8> {
        let iim = [
            dataset(1, 90, b"\x1b%G"),
            dataset(2, 5, title),
            dataset(2, 120, caption),
        ]
        .concat();
        jpeg(&[&[resource(0x03ED, b"abc"), resource(IPTC_RESOURCE, &iim)].concat()])
    }

    fn saved(title: Option<&str>, comment: Option<&str>) -> EditableMetadata {
        EditableMetadata {
            title: title.map(str::to_string),
            comment: comment.map(str::to_string),
            rating: None,
        }
    }

    #[test]
    fn names_only_the_fields_that_still_differ() {
        let photo = with_iptc("港".as_bytes(), "山田さんと".as_bytes());
        let both = leftover(&photo, &saved(None, None)).unwrap();
        assert!(both.contains("違うタイトルとコメントが"), "{both}");
        let comment = leftover(&photo, &saved(Some("港"), None)).unwrap();
        assert!(comment.contains("違うコメントが"), "{comment}");
        let title = leftover(&photo, &saved(Some("夕方"), Some("山田さんと"))).unwrap();
        assert!(title.contains("違うタイトルが"), "{title}");
        assert_eq!(
            leftover(&photo, &saved(Some("港"), Some("山田さんと"))),
            None
        );
    }

    #[test]
    fn truncation_and_line_endings_are_not_differences() {
        // 64 バイトに収まるのは 21 文字（63 バイト）まで
        let long = "港".repeat(30);
        let cut = "港".repeat(21);
        let photo = with_iptc(cut.as_bytes(), b"a\rb");
        assert_eq!(leftover(&photo, &saved(Some(&long), Some("a\nb"))), None);
        // 文字の途中で切られた形
        let photo = with_iptc(&long.as_bytes()[..64], b"");
        assert_eq!(leftover(&photo, &saved(Some(&long), None)), None);
        // 上限に届かない短い値は、前方一致でも別の値
        let photo = with_iptc("港".as_bytes(), b"");
        assert!(leftover(&photo, &saved(Some("港の夕方"), None)).is_some());
    }

    #[test]
    fn photos_without_iptc_text_are_silent() {
        assert_eq!(leftover(&jpeg(&[]), &saved(None, None)), None);
        assert_eq!(leftover(&with_iptc(b"", b" "), &saved(None, None)), None);
    }

    #[test]
    fn iptc_split_across_segments_is_joined() {
        let block = resource(IPTC_RESOURCE, &dataset(2, 120, b"yamada"));
        let (first, second) = block.split_at(16);
        assert!(leftover(&jpeg(&[first, second]), &saved(None, None)).is_some());
    }

    /// どこで切れていても panic しない
    #[test]
    fn truncated_blocks_never_panic() {
        let iim = [dataset(2, 5, b"title"), dataset(2, 120, b"caption")].concat();
        let block = resource(IPTC_RESOURCE, &iim);
        for end in 0..block.len() {
            let _ = leftover(&jpeg(&[&block[..end]]), &saved(None, None));
        }
        for end in 0..iim.len() {
            let _ = datasets(&iim[..end]);
        }
        let huge = [&b"8BIM\x04\x04\0\0"[..], &[0xFF; 4]].concat();
        assert_eq!(leftover(&jpeg(&[&huge]), &saved(None, None)), None);
    }
}
