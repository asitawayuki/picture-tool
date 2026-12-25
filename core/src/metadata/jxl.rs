//! JPEG XL の器（ISO/IEC 18181-2 のボックス）の走査、メタデータを書けない形の判定、XMP の読み書き。
//!
//! 走査が見るのは各ボックスの見出し（と `brob` の中身の種類）だけで、中身を読むのは `xml ` だけ。
//! 見出しの読み方は [`crate::decode::isobmff::read_header`] を共有する。
//!
//! 設計: `docs/superpowers/specs/2026-12-10-jxl-metadata-editing-design.md`

use crate::decode::isobmff;
use crate::decode::jxl::{CONTAINER_SIGNATURE, MAX_XMP_LEN};
use crate::metadata::exif::ExifSide;
use crate::metadata::xmp::{self, MAX_XMP_PACKET_LEN, XmpSide};
use crate::metadata::{EditableMetadata, MetadataRead, assemble, xmp_unwritable};
use anyhow::{Context, bail};
use std::io::{self, Cursor, Read, Seek, SeekFrom};

/// 走査するボックス数の上限。超えたら壊れているとみなす（小さいボックスを並べた細工で、
/// 1 枚ごとに大量の seek を起こさせない）。LrC の書き出しは 6 個
pub(super) const MAX_BOXES: usize = 1024;

/// ファイル内の 1 つのボックスの位置
pub(super) struct BoxSpan {
    pub kind: [u8; 4],
    /// `brob` のときだけ中身の種類（本体が 4 バイト未満なら None）
    pub brob_inner: Option<[u8; 4]>,
    /// 見出しの先頭
    pub start: u64,
    /// 中身の先頭
    pub body_start: u64,
    /// 次のボックスの先頭（長さ 0 のボックスはファイル末尾）
    pub end: u64,
}

impl BoxSpan {
    /// 種類が `kind`、または中身が `kind` の `brob`
    fn holds(&self, kind: &[u8; 4]) -> bool {
        self.kind == *kind || self.brob_inner == Some(*kind)
    }
}

/// 書けない理由
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Refusal {
    Bare,
    Broken,
    MultipleXmp,
    CompressedXmp,
    TooLargeXmp,
    TooLargeForJpeg,
    JpegReconstruction,
}

impl Refusal {
    /// 書けないが、XMP は読める
    pub(super) fn still_readable(self) -> bool {
        matches!(self, Self::TooLargeForJpeg | Self::JpegReconstruction)
    }

    /// 保存を中止する理由と、読み取りの `unwritable` に使う文面
    pub(super) fn message(self) -> &'static str {
        match self {
            Self::Bare => {
                "この JPEG XL はメタデータを入れる器（コンテナ）を持たないため保存できません"
            }
            Self::Broken => {
                "この JPEG XL は途中で切れているか、ボックスの並びが壊れているため保存できません"
            }
            Self::MultipleXmp => {
                "この JPEG XL は XMP を 2 つ以上持っていて、どれに書くか決められないため保存できません"
            }
            Self::CompressedXmp => {
                "この JPEG XL の XMP は圧縮されていて、このツールでは読み書きできないため保存できません"
            }
            Self::TooLargeXmp => {
                "この JPEG XL の XMP は 1MiB を超えていて、このツールでは読み書きできないため保存できません"
            }
            Self::TooLargeForJpeg => {
                "この JPEG XL の XMP は 64KB を超えていて、保存すると振り分けで作る JPEG に XMP が入らなくなるため保存できません"
            }
            Self::JpegReconstruction => {
                "この JPEG XL は JPEG から可逆変換したもので、メタデータを書き込むと元の JPEG に戻せなくなるため保存できません"
            }
        }
    }
}

/// [`scan`] の結果
pub(super) struct Layout {
    /// ファイルの先頭から順のボックス（`boxes[0]` はシグネチャの `JXL `）。
    /// `refusal` が `Bare` なら空、`Broken` なら壊れた箇所より前まで
    pub boxes: Vec<BoxSpan>,
    pub refusal: Option<Refusal>,
}

impl Layout {
    /// 読んでよい `xml ` ボックス。ちょうど 1 つで、理由が無いか読むだけならできるときだけ
    pub(super) fn xmp(&self) -> Option<&BoxSpan> {
        if self.refusal.is_some_and(|r| !r.still_readable()) {
            return None;
        }
        // 2 つ以上は `MultipleXmp` なのでここには来ない
        self.boxes.iter().find(|b| b.kind == *b"xml ")
    }
}

/// ボックスを先頭から末尾まで切り分け、書けない形かを判定する。中身は読み飛ばす。
///
/// I/O の失敗だけが Err。形の問題はすべて `refusal` に入る
pub(super) fn scan(mut r: impl Read + Seek) -> io::Result<Layout> {
    let file_len = r.seek(SeekFrom::End(0))?;
    r.seek(SeekFrom::Start(0))?;
    let mut signature = Vec::with_capacity(CONTAINER_SIGNATURE.len());
    (&mut r)
        .take(CONTAINER_SIGNATURE.len() as u64)
        .read_to_end(&mut signature)?;
    if signature != CONTAINER_SIGNATURE {
        return Ok(Layout {
            boxes: Vec::new(),
            refusal: Some(Refusal::Bare),
        });
    }
    r.seek(SeekFrom::Start(0))?;

    let mut boxes = Vec::new();
    let complete = walk(&mut r, file_len, &mut boxes)?;
    let refusal = if complete {
        judge(&boxes)
    } else {
        Some(Refusal::Broken)
    };
    Ok(Layout { boxes, refusal })
}

/// 現在位置から末尾までのボックスを `boxes` に積む。切り分けられなければ `false`
fn walk(r: &mut (impl Read + Seek), file_len: u64, boxes: &mut Vec<BoxSpan>) -> io::Result<bool> {
    loop {
        let start = r.stream_position()?;
        let header = match isobmff::read_header(r) {
            Ok(Some(header)) => header,
            Ok(None) => return Ok(true),
            // 読み取りそのものの失敗（クラウドのマウントなど）は、壊れた形と区別する
            Err(error) => match error.downcast::<io::Error>() {
                Ok(error) if error.kind() != io::ErrorKind::UnexpectedEof => return Err(error),
                _ => return Ok(false),
            },
        };
        let body_start = r.stream_position()?;
        let end = match header.body_len {
            Some(len) => body_start.checked_add(len),
            None => Some(file_len),
        };
        let Some(end) = end.filter(|&end| end <= file_len) else {
            return Ok(false);
        };
        if boxes.len() == MAX_BOXES {
            return Ok(false);
        }
        let mut rest = end - body_start;
        let mut brob_inner = None;
        if header.kind == *b"brob" && rest >= 4 {
            let mut inner = [0; 4];
            match r.read_exact(&mut inner) {
                Ok(()) => {}
                // 長さを測った後にファイルが縮んだ。見出しの途中切れと同じ扱い
                Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => return Ok(false),
                Err(error) => return Err(error),
            }
            brob_inner = Some(inner);
            rest -= 4;
        }
        isobmff::skip(r, rest)?;
        boxes.push(BoxSpan {
            kind: header.kind,
            brob_inner,
            start,
            body_start,
            end,
        });
    }
}

/// 切り分けられた並びを書けない理由。重なるときは先に判定したものを返す
fn judge(boxes: &[BoxSpan]) -> Option<Refusal> {
    let has_codestream = boxes.iter().any(|b| matches!(&b.kind, b"jxlc" | b"jxlp"));
    if !has_codestream {
        return Some(Refusal::Broken);
    }
    let mut xmp = boxes.iter().filter(|b| b.kind == *b"xml ");
    let first = xmp.next();
    if xmp.next().is_some() {
        return Some(Refusal::MultipleXmp);
    }
    if boxes.iter().any(|b| b.brob_inner == Some(*b"xml ")) {
        return Some(Refusal::CompressedXmp);
    }
    let xmp_len = first.map_or(0, |b| b.end - b.body_start);
    if xmp_len > MAX_XMP_LEN {
        Some(Refusal::TooLargeXmp)
    } else if xmp_len > MAX_XMP_PACKET_LEN as u64 {
        Some(Refusal::TooLargeForJpeg)
    } else if boxes.iter().any(|b| b.holds(b"jbrd")) {
        Some(Refusal::JpegReconstruction)
    } else {
        None
    }
}

/// 全体読み・先頭読みの共通の実装。Err は I/O の失敗だけ
///
/// 見るのは XMP だけで、`Exif` ボックスは読まない。読むのはボックスの見出しと `xml ` の中身だけ
pub(super) fn read(mut r: impl Read + Seek) -> io::Result<MetadataRead> {
    let layout = scan(&mut r)?;
    let mut unwritable = layout.refusal.map(|r| r.message().to_string());
    let mut xmp_side = XmpSide::default();
    if let Some(span) = layout.xmp() {
        // `xmp()` が返すのは `MAX_XMP_LEN` 以下のものだけ
        let mut body = vec![0; (span.end - span.body_start) as usize];
        r.seek(SeekFrom::Start(span.body_start))?;
        match r.read_exact(&mut body) {
            Ok(()) => match parse_xmp(&body) {
                Ok(side) => xmp_side = side,
                Err(error) => {
                    unwritable.get_or_insert(xmp_unwritable(&error));
                }
            },
            // 走査の後にファイルが縮んだ。`scan` の途中切れと同じ扱い
            Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => {
                unwritable = Some(Refusal::Broken.message().to_string());
            }
            Err(error) => return Err(error),
        }
    }
    Ok(assemble(&ExifSide::default(), &xmp_side, unwritable))
}

fn parse_xmp(body: &[u8]) -> anyhow::Result<XmpSide> {
    let packet = std::str::from_utf8(body)
        .map_err(|error| anyhow::anyhow!("XMP が UTF-8 として読めません: {error}"))?;
    xmp::read_for_edit(Some(packet))
}

/// 差し替えたバイト列を作る。ファイルには触らない。書けない形は [`Refusal::message`] を理由にした Err。
///
/// 作り直すのは `xml ` ボックスだけで、ほかのボックスは元のバイト列のまま同じ順序で残る。
/// `xml ` が無ければ、最初のコードストリームのボックスの直前に入れる
pub(super) fn build(original: &[u8], values: &EditableMetadata) -> anyhow::Result<Vec<u8>> {
    let layout = scan(Cursor::new(original))?;
    if let Some(refusal) = layout.refusal {
        bail!("{}", refusal.message());
    }
    // `cut` は新しい `xml ` ボックスで置き換える範囲。挿入なら長さ 0
    let (cut, packet) = match layout.xmp() {
        Some(found) => {
            let body = &original[found.body_start as usize..found.end as usize];
            let packet = std::str::from_utf8(body)
                .map_err(anyhow::Error::from)
                .and_then(|existing| xmp::patch(existing, values))
                .context("既存の XMP を読めないため書き込みを中止しました")?;
            (found.start as usize..found.end as usize, packet)
        }
        None => {
            let codestream = layout
                .boxes
                .iter()
                .find(|b| matches!(&b.kind, b"jxlc" | b"jxlp"))
                // 理由が無ければコードストリームは必ずある
                .context(Refusal::Broken.message())?;
            let at = codestream.start as usize;
            (at..at, xmp::new_packet(values))
        }
    };

    // 振り分けは、7 プロパティを落としたパケットを配布用の JPEG に写す。落とすと残りの
    // 属性をエスケープし直して伸びることがあるので、落とす前と後の両方を見る
    let distributed = xmp::without_properties(&packet, &xmp::DIVERGENT)?;
    if packet.len().max(distributed.len()) > MAX_XMP_PACKET_LEN {
        bail!(
            "書き込み後の XMP が 64KB を超え、振り分けで作る JPEG に入らなくなるため保存できません"
        );
    }

    let size = u32::try_from(packet.len() + 8)?;
    Ok([
        &original[..cut.start],
        &size.to_be_bytes(),
        b"xml ",
        packet.as_bytes(),
        &original[cut.end..],
    ]
    .concat())
}

/// `xml ` を除いたボックスの並びが、同じ順序・同じバイト列で一致するか。違えば Err
pub(super) fn same_boxes_except_xmp(original: &[u8], written: &[u8]) -> anyhow::Result<()> {
    if boxes_except_xmp(original)? != boxes_except_xmp(written)? {
        bail!("xml 以外のボックスが変化したため書き込みを中止しました");
    }
    Ok(())
}

/// `xml ` 以外のボックスの、見出しを含むバイト列。書けない形は Err
fn boxes_except_xmp(data: &[u8]) -> anyhow::Result<Vec<&[u8]>> {
    let layout = scan(Cursor::new(data))?;
    if let Some(refusal) = layout.refusal {
        bail!("{}", refusal.message());
    }
    Ok(layout
        .boxes
        .iter()
        .filter(|b| b.kind != *b"xml ")
        .map(|b| &data[b.start as usize..b.end as usize])
        .collect())
}

#[cfg(test)]
pub(super) mod testing {
    use crate::decode::isobmff;
    use crate::decode::jxl::CONTAINER_SIGNATURE;
    use std::io::Cursor;
    use std::path::PathBuf;

    pub fn fixture(name: &str) -> Vec<u8> {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures")
            .join(name);
        std::fs::read(path).unwrap()
    }

    /// 8 バイト見出しのボックス
    pub fn boxed(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
        let size = u32::try_from(body.len() + 8).unwrap();
        [&size.to_be_bytes()[..], kind, body].concat()
    }

    /// シグネチャ + `ftyp` + `boxes`
    pub fn container(boxes: &[Vec<u8>]) -> Vec<u8> {
        let ftyp = boxed(b"ftyp", b"jxl \0\0\0\0jxl ");
        [CONTAINER_SIGNATURE, &ftyp, &boxes.concat()].concat()
    }

    /// `split.jxl` の `ftyp` より後のボックス（`Exif`・`jxlp` #0・`jxlp` #1）
    pub fn split_fixture_boxes() -> Vec<Vec<u8>> {
        let data = fixture("split.jxl");
        let mut r = Cursor::new(data.as_slice());
        let mut boxes = Vec::new();
        loop {
            let start = r.position() as usize;
            let Some(header) = isobmff::read_header(&mut r).unwrap() else {
                break;
            };
            let end = r.position() + header.body_len.unwrap();
            r.set_position(end);
            if ![*b"JXL ", *b"ftyp"].contains(&header.kind) {
                boxes.push(data[start..end as usize].to_vec());
            }
        }
        boxes
    }

    /// LrC の書き出しの並び（`JXL ` `ftyp` `jxlp` `Exif` `xml ` `jxlp`）。
    /// `xmp` が `None` なら `xml ` を入れない
    pub fn lrc_like(xmp: Option<&str>) -> Vec<u8> {
        let [exif, first, last]: [Vec<u8>; 3] = split_fixture_boxes().try_into().unwrap();
        let mut boxes = vec![first, exif];
        boxes.extend(xmp.map(|xmp| boxed(b"xml ", xmp.as_bytes())));
        boxes.push(last);
        container(&boxes)
    }

    /// Lightroom が書いた XMP。★・タイトル・説明は持たない
    pub fn lightroom_packet() -> String {
        let jpeg = img_parts::jpeg::Jpeg::from_bytes(fixture("lightroom-xmp.jpg").into()).unwrap();
        crate::metadata::xmp::extract(&jpeg).unwrap().unwrap()
    }

    /// `ImageDescription` だけを持つ最小の TIFF（リトルエンディアン）
    pub fn tiff_with_image_description(text: &str) -> Vec<u8> {
        let value = [text.as_bytes(), b"\0"].concat();
        let count = u32::try_from(value.len()).unwrap();
        // ヘッダ 8 + エントリ数 2 + エントリ 12 + 次の IFD 4
        let value_offset = 26_u32;
        let mut tiff = b"II*\0\x08\0\0\0\x01\0".to_vec();
        tiff.extend(0x010E_u16.to_le_bytes()); // ImageDescription
        tiff.extend(2_u16.to_le_bytes()); // ASCII
        tiff.extend(count.to_le_bytes());
        if value.len() <= 4 {
            let mut inline = value;
            inline.resize(4, 0);
            tiff.extend(inline);
            tiff.extend([0; 4]);
        } else {
            tiff.extend(value_offset.to_le_bytes());
            tiff.extend([0; 4]);
            tiff.extend(value);
        }
        tiff
    }

    /// `Exif` ボックス（中身は 4 バイトのオフセット 0 + `tiff`）
    pub fn exif_box(tiff: &[u8]) -> Vec<u8> {
        boxed(b"Exif", &[&[0; 4][..], tiff].concat())
    }

    /// `rdf:Description` の属性が `attributes`、子要素が `elements` の XMP パケット
    pub fn packet(attributes: &str, elements: &str) -> String {
        format!(
            "<x:xmpmeta xmlns:x=\"adobe:ns:meta/\">\
<rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">\
<rdf:Description rdf:about=\"\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\" \
xmlns:xmp=\"http://ns.adobe.com/xap/1.0/\" \
xmlns:MicrosoftPhoto=\"http://ns.microsoft.com/photo/1.0/\" \
xmlns:other=\"urn:other\" {attributes}>{elements}</rdf:Description>\
</rdf:RDF></x:xmpmeta>"
        )
    }

    /// `len` バイトを超えるまで他の名前空間の値で水増しした、★5 の正しいパケット
    pub fn padded_packet(len: usize) -> String {
        packet(
            &format!("xmp:Rating=\"5\" other:pad=\"{}\"", "a".repeat(len)),
            "",
        )
    }

    /// 書けない形を 1 つずつ。どれも `xml ` の中身は★5
    pub fn refused_shapes() -> Vec<(super::Refusal, Vec<u8>)> {
        use super::Refusal::*;
        let rated = packet("xmp:Rating=\"5\"", "");
        let xml = boxed(b"xml ", rated.as_bytes());
        let with = |extra: &[Vec<u8>]| {
            let codestream = boxed(b"jxlc", &[0xFF, 0x0A]);
            container(&[extra, &[codestream]].concat())
        };
        let mut cut = lrc_like(Some(&rated));
        cut.pop();
        let over_1mib = padded_packet(crate::decode::jxl::MAX_XMP_LEN as usize);
        let over_jpeg = padded_packet(crate::metadata::xmp::MAX_XMP_PACKET_LEN);
        vec![
            (Bare, [&[0xFF, 0x0A][..], rated.as_bytes()].concat()),
            (Broken, cut),
            (MultipleXmp, with(&[xml.clone(), xml.clone()])),
            (
                CompressedXmp,
                with(&[xml.clone(), boxed(b"brob", b"xml \x01\x02")]),
            ),
            (TooLargeXmp, lrc_like(Some(&over_1mib))),
            (TooLargeForJpeg, lrc_like(Some(&over_jpeg))),
            (
                JpegReconstruction,
                [lrc_like(Some(&rated)), boxed(b"jbrd", b"data")].concat(),
            ),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::testing::*;
    use super::*;
    use crate::metadata::EditableMetadata;
    use std::io::Cursor;

    const XMP: &str = "<x:xmpmeta xmlns:x=\"adobe:ns:meta/\"/>";
    const JBRD_MESSAGE: &str = "この JPEG XL は JPEG から可逆変換したもので、メタデータを書き込むと元の JPEG に戻せなくなるため保存できません";

    fn layout(data: &[u8]) -> Layout {
        scan(Cursor::new(data)).unwrap()
    }

    fn codestream() -> Vec<u8> {
        boxed(b"jxlc", &[0xFF, 0x0A])
    }

    fn xml(len: usize) -> Vec<u8> {
        boxed(b"xml ", &vec![b' '; len])
    }

    fn with(extra: &[Vec<u8>]) -> Vec<u8> {
        container(&[extra, &[codestream()]].concat())
    }

    #[test]
    fn lrc_layout_is_writable_and_finds_the_single_xmp() {
        let found = layout(&lrc_like(Some(XMP)));
        assert_eq!(found.refusal, None);
        assert_eq!(found.xmp().unwrap().kind, *b"xml ");
        let kinds: Vec<_> = found.boxes.iter().map(|b| b.kind).collect();
        assert_eq!(
            kinds,
            [*b"JXL ", *b"ftyp", *b"jxlp", *b"Exif", *b"xml ", *b"jxlp"]
        );
        // XMP の無いコンテナも書ける
        let none = layout(&lrc_like(None));
        assert_eq!(none.refusal, None);
        assert!(none.xmp().is_none());
    }

    #[test]
    fn spans_cover_the_file_without_gaps() {
        let data = lrc_like(Some(XMP));
        let boxes = layout(&data).boxes;
        assert_eq!(boxes.len(), 6);
        assert_eq!(boxes[0].start, 0);
        for pair in boxes.windows(2) {
            assert_eq!(pair[0].end, pair[1].start);
        }
        assert_eq!(boxes[5].end, data.len() as u64);
    }

    #[test]
    fn a_64_bit_and_a_to_the_end_box_are_split() {
        let large = [
            &1_u32.to_be_bytes()[..],
            b"xml ",
            &(16 + XMP.len() as u64).to_be_bytes(),
            XMP.as_bytes(),
        ]
        .concat();
        let open_ended = [&[0; 4][..], b"jxlp", &[0x80, 0, 0, 0, 1, 2]].concat();
        let data = container(&[large, open_ended]);

        let found = layout(&data);
        assert_eq!(found.refusal, None);
        let xmp = found.xmp().unwrap();
        assert_eq!(xmp.body_start - xmp.start, 16);
        assert_eq!(
            &data[xmp.body_start as usize..xmp.end as usize],
            XMP.as_bytes()
        );
        let last = found.boxes.last().unwrap();
        assert_eq!(last.kind, *b"jxlp");
        assert_eq!(last.end, data.len() as u64);
    }

    #[test]
    fn a_bare_codestream_is_refused_as_bare() {
        for name in ["lossy_24mp.jxl", "exif-only.jpg"] {
            let found = layout(&fixture(name));
            assert_eq!(found.refusal, Some(Refusal::Bare), "{name}");
            assert!(found.xmp().is_none());
        }
    }

    #[test]
    fn truncation_is_refused_as_broken() {
        let data = lrc_like(Some(XMP));
        let last = layout(&data).boxes.pop().unwrap();
        let in_header = &data[..last.start as usize + 5];
        let in_body = &data[..data.len() - 1];
        // 64 ビット長の途中で切れた見出し（read_exact が UnexpectedEof を返す経路）
        let in_large_size = [container(&[codestream()]), b"\0\0\0\x01free\0\0".to_vec()].concat();
        // 見出しより小さい長さ
        let too_small = [container(&[codestream()]), b"\0\0\0\x07free".to_vec()].concat();
        for cut in [in_header, in_body, &in_large_size, &too_small] {
            let found = layout(cut);
            assert_eq!(found.refusal, Some(Refusal::Broken), "{}", cut.len());
            assert!(found.xmp().is_none());
        }
    }

    /// `fail_at` 以降を読もうとすると I/O の失敗になる
    struct FailingReader {
        inner: Cursor<Vec<u8>>,
        fail_at: u64,
    }

    impl Read for FailingReader {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            if self.inner.position() >= self.fail_at {
                return Err(io::Error::new(io::ErrorKind::TimedOut, "mount"));
            }
            self.inner.read(buf)
        }
    }

    impl Seek for FailingReader {
        fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
            self.inner.seek(pos)
        }
    }

    #[test]
    fn a_read_failure_is_an_error_not_a_broken_file() {
        let data = lrc_like(Some(XMP));
        let third = layout(&data).boxes[2].start;
        let result = scan(FailingReader {
            inner: Cursor::new(data),
            fail_at: third,
        });
        assert_eq!(
            result.err().map(|e| e.kind()),
            Some(io::ErrorKind::TimedOut)
        );
    }

    #[test]
    fn a_container_without_codestream_is_broken() {
        let found = layout(&container(&[boxed(b"xml ", XMP.as_bytes())]));
        assert_eq!(found.refusal, Some(Refusal::Broken));
        assert!(found.xmp().is_none());
    }

    #[test]
    fn too_many_boxes_are_broken() {
        // シグネチャ・ftyp・jxlc の 3 つと合わせて `total` 個
        let with_total = |total: usize| with(&vec![boxed(b"free", b""); total - 3]);
        assert_eq!(layout(&with_total(MAX_BOXES)).refusal, None);
        assert_eq!(
            layout(&with_total(MAX_BOXES + 1)).refusal,
            Some(Refusal::Broken)
        );
    }

    #[test]
    fn two_xmp_boxes_are_refused() {
        let found = layout(&with(&[xml(1), xml(2)]));
        assert_eq!(found.refusal, Some(Refusal::MultipleXmp));
        assert!(found.xmp().is_none());
    }

    #[test]
    fn a_compressed_xmp_is_refused() {
        let found = layout(&with(&[boxed(b"brob", b"xml \x01\x02")]));
        assert_eq!(found.refusal, Some(Refusal::CompressedXmp));
        assert!(found.xmp().is_none());

        // brob でも中身が XMP でなければ書ける
        let exif = layout(&fixture("rotated.jxl"));
        assert!(exif.boxes.iter().any(|b| b.brob_inner == Some(*b"Exif")));
        assert_eq!(exif.refusal, None);
        // 種類の 4 バイトに足りない brob は、次のボックスを種類と読み違えない
        let short = layout(&with(&[boxed(b"brob", b"xm")]));
        assert_eq!(short.boxes[2].brob_inner, None);
        assert_eq!(short.refusal, None);
    }

    #[test]
    fn an_xmp_over_1mib_is_refused() {
        let found = layout(&with(&[xml(MAX_XMP_LEN as usize + 1)]));
        assert_eq!(found.refusal, Some(Refusal::TooLargeXmp));
        assert!(found.xmp().is_none());
    }

    #[test]
    fn an_xmp_over_the_jpeg_limit_is_read_only() {
        for len in [MAX_XMP_PACKET_LEN + 1, MAX_XMP_LEN as usize] {
            let found = layout(&with(&[xml(len)]));
            assert_eq!(found.refusal, Some(Refusal::TooLargeForJpeg), "{len}");
            assert!(found.xmp().is_some());
        }
        assert_eq!(layout(&with(&[xml(MAX_XMP_PACKET_LEN)])).refusal, None);
    }

    #[test]
    fn jbrd_is_refused_last() {
        let jbrd = boxed(b"jbrd", b"data");
        for extra in [jbrd.clone(), boxed(b"brob", b"jbrddata")] {
            let data = [lrc_like(Some(XMP)), extra].concat();
            let found = layout(&data);
            assert_eq!(found.refusal, Some(Refusal::JpegReconstruction));
            assert!(found.xmp().is_some());
        }
        let found = layout(&with(&[jbrd, xml(1), xml(1)]));
        assert_eq!(found.refusal, Some(Refusal::MultipleXmp));
    }

    #[test]
    fn the_earlier_reason_wins() {
        let jbrd = boxed(b"jbrd", b"data");
        let compressed = boxed(b"brob", b"xml ..");
        let reason = |extra: &[Vec<u8>]| layout(&with(extra)).refusal;

        let cut = [with(&[xml(1), xml(1)]), b"\0\0".to_vec()].concat();
        assert_eq!(layout(&cut).refusal, Some(Refusal::Broken));
        assert_eq!(
            reason(&[compressed.clone(), xml(1), xml(1)]),
            Some(Refusal::MultipleXmp)
        );
        assert_eq!(
            reason(&[xml(MAX_XMP_LEN as usize + 1), compressed]),
            Some(Refusal::CompressedXmp)
        );
        assert_eq!(
            reason(&[jbrd.clone(), xml(MAX_XMP_LEN as usize + 1)]),
            Some(Refusal::TooLargeXmp)
        );
        assert_eq!(
            reason(&[jbrd, xml(MAX_XMP_PACKET_LEN + 1)]),
            Some(Refusal::TooLargeForJpeg)
        );
    }

    #[test]
    fn a_refused_file_reports_only_the_reason_not_the_mismatch() {
        // ★3 と 99%（★5）の食い違い
        let xmp = packet("xmp:Rating=\"3\" MicrosoftPhoto:Rating=\"99\"", "");
        let writable = lrc_like(Some(&xmp));
        // 前提条件: 書けるファイルなら、同じ XMP で食い違い警告が出る
        let read_writable = read(Cursor::new(&writable)).unwrap();
        assert_eq!(read_writable.warnings.len(), 1);
        assert!(read_writable.warnings[0].contains("レーティング"));

        let refused = [writable, boxed(b"jbrd", b"data")].concat();
        let found = read(Cursor::new(&refused)).unwrap();
        assert_eq!(found.metadata.rating, Some(3));
        assert_eq!(found.unwritable.as_deref(), Some(JBRD_MESSAGE));
        assert!(found.warnings.is_empty(), "{:?}", found.warnings);
    }

    #[test]
    fn messages_say_why() {
        use Refusal::*;
        let all = [
            (
                Bare,
                "この JPEG XL はメタデータを入れる器（コンテナ）を持たないため保存できません",
                false,
            ),
            (
                Broken,
                "この JPEG XL は途中で切れているか、ボックスの並びが壊れているため保存できません",
                false,
            ),
            (
                MultipleXmp,
                "この JPEG XL は XMP を 2 つ以上持っていて、どれに書くか決められないため保存できません",
                false,
            ),
            (
                CompressedXmp,
                "この JPEG XL の XMP は圧縮されていて、このツールでは読み書きできないため保存できません",
                false,
            ),
            (
                TooLargeXmp,
                "この JPEG XL の XMP は 1MiB を超えていて、このツールでは読み書きできないため保存できません",
                false,
            ),
            (
                TooLargeForJpeg,
                "この JPEG XL の XMP は 64KB を超えていて、保存すると振り分けで作る JPEG に XMP が入らなくなるため保存できません",
                true,
            ),
            (JpegReconstruction, JBRD_MESSAGE, true),
        ];
        for (refusal, message, readable) in all {
            assert_eq!(refusal.message(), message, "{refusal:?}");
            assert_eq!(refusal.still_readable(), readable, "{refusal:?}");
        }
    }

    fn read_bytes(data: &[u8]) -> MetadataRead {
        read(Cursor::new(data)).unwrap()
    }

    fn values(title: Option<&str>, comment: Option<&str>, rating: Option<u8>) -> EditableMetadata {
        EditableMetadata {
            title: title.map(str::to_string),
            comment: comment.map(str::to_string),
            rating,
        }
    }

    #[test]
    fn reads_title_comment_and_rating_from_the_xmp_box() {
        let alt = |name: &str, text: &str| {
            format!(
                "<{name}><rdf:Alt><rdf:li xml:lang=\"x-default\">{text}</rdf:li></rdf:Alt></{name}>"
            )
        };
        let xmp = packet(
            "xmp:Rating=\"4\"",
            &[alt("dc:title", "港"), alt("dc:description", "夕方")].concat(),
        );
        let found = read_bytes(&lrc_like(Some(&xmp)));
        assert_eq!(found.metadata, values(Some("港"), Some("夕方"), Some(4)));
        assert!(found.warnings.is_empty(), "{:?}", found.warnings);
    }

    #[test]
    fn the_lightroom_packet_reads_its_rating() {
        let original = lightroom_packet();
        // 前提条件: 元のパケットに★は無い（★を入れたことが値の出どころである）
        assert_eq!(read_bytes(&lrc_like(Some(&original))).metadata.rating, None);

        let rated = crate::metadata::xmp::patch(&original, &values(None, None, Some(4))).unwrap();
        let found = read_bytes(&lrc_like(Some(&rated)));
        assert_eq!(found.metadata, values(None, None, Some(4)));
        assert!(found.warnings.is_empty(), "{:?}", found.warnings);
    }

    #[test]
    fn microsoft_rating_is_the_fallback_and_a_disagreement_warns() {
        let only = packet("MicrosoftPhoto:Rating=\"75\"", "");
        let found = read_bytes(&lrc_like(Some(&only)));
        assert_eq!(found.metadata.rating, Some(4));
        assert!(found.warnings.is_empty(), "{:?}", found.warnings);

        let both = packet("xmp:Rating=\"3\" MicrosoftPhoto:Rating=\"99\"", "");
        let found = read_bytes(&lrc_like(Some(&both)));
        assert_eq!(found.metadata.rating, Some(3));
        assert_eq!(found.warnings.len(), 1, "{:?}", found.warnings);
        assert!(
            found.warnings[0].starts_with("レーティングに、他のアプリが書いた別の値があります"),
            "{:?}",
            found.warnings
        );
    }

    #[test]
    fn the_exif_box_is_never_read() {
        let tiff = tiff_with_image_description("exif title");
        // 前提条件: この TIFF は題として読める値を持っている
        let parsed = ::exif::Reader::new().read_raw(tiff.clone()).unwrap();
        let description = parsed
            .get_field(::exif::Tag::ImageDescription, ::exif::In::PRIMARY)
            .unwrap();
        assert!(
            matches!(&description.value, ::exif::Value::Ascii(text) if text[0] == b"exif title")
        );

        let [_, first, last]: [Vec<u8>; 3] = split_fixture_boxes().try_into().unwrap();
        let rated = packet("xmp:Rating=\"2\"", "");
        let data = container(&[
            first,
            exif_box(&tiff),
            boxed(b"xml ", rated.as_bytes()),
            last,
        ]);
        let found = read_bytes(&data);
        assert_eq!(found.metadata, values(None, None, Some(2)));
        assert!(found.warnings.is_empty(), "{:?}", found.warnings);
    }

    #[test]
    fn no_xmp_box_reads_as_none_without_warning() {
        for data in [lrc_like(None), fixture("exif_o6.jxl")] {
            let found = read_bytes(&data);
            assert_eq!(found.metadata, EditableMetadata::default());
            assert!(found.warnings.is_empty(), "{:?}", found.warnings);
        }
    }

    #[test]
    fn refused_shapes_read_as_none_with_the_reason() {
        let unreadable: Vec<_> = refused_shapes()
            .into_iter()
            .filter(|(refusal, _)| !refusal.still_readable())
            .collect();
        assert_eq!(unreadable.len(), 5);
        for (refusal, data) in unreadable {
            // 前提条件: 狙った理由の形になっている
            assert_eq!(layout(&data).refusal, Some(refusal));
            let found = read_bytes(&data);
            assert_eq!(found.metadata, EditableMetadata::default(), "{refusal:?}");
            assert_eq!(
                found.unwritable.as_deref(),
                Some(refusal.message()),
                "{refusal:?}"
            );
        }
    }

    #[test]
    fn read_only_shapes_read_values_and_say_why() {
        let readable: Vec<_> = refused_shapes()
            .into_iter()
            .filter(|(refusal, _)| refusal.still_readable())
            .collect();
        assert_eq!(readable.len(), 2);
        for (refusal, data) in readable {
            assert_eq!(layout(&data).refusal, Some(refusal));
            let found = read_bytes(&data);
            assert_eq!(found.metadata.rating, Some(5), "{refusal:?}");
            assert_eq!(
                found.unwritable.as_deref(),
                Some(refusal.message()),
                "{refusal:?}"
            );
        }
    }

    #[test]
    fn an_unparsable_xmp_says_why_it_cannot_be_saved() {
        let broken = packet("xmp:Rating=\"5\"", "<a></b>").into_bytes();
        let mut not_utf8 = packet("xmp:Rating=\"5\"", "<!-- caf? -->").into_bytes();
        let at = not_utf8.iter().position(|&b| b == b'?').unwrap();
        not_utf8[at] = 0xE9;
        for body in [not_utf8, broken] {
            let data = container(&[boxed(b"xml ", &body), codestream()]);
            let found = read_bytes(&data);
            assert_eq!(found.metadata, EditableMetadata::default());
            assert!(
                found
                    .unwritable
                    .as_deref()
                    .is_some_and(|r| r.starts_with("XMP を解析できないため保存できません")),
                "{:?}",
                found.unwritable
            );
        }
    }

    /// 読んだバイト数を数える
    struct CountingReader {
        inner: Cursor<Vec<u8>>,
        count: usize,
    }

    impl Read for CountingReader {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            let n = self.inner.read(buf)?;
            self.count += n;
            Ok(n)
        }
    }

    impl Seek for CountingReader {
        fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
            self.inner.seek(pos)
        }
    }

    #[test]
    fn reading_does_not_touch_the_image_data() {
        let rated = packet("xmp:Rating=\"5\"", "");
        let image = boxed(b"jxlp", &vec![0; 4 << 20]);
        let mut reader = CountingReader {
            inner: Cursor::new(container(&[boxed(b"xml ", rated.as_bytes()), image])),
            count: 0,
        };
        let found = read(&mut reader).unwrap();
        // 前提条件: ★が読めている
        assert_eq!(found.metadata.rating, Some(5));
        assert!(reader.count < 64 << 10, "{}", reader.count);
    }

    /// `scan` の後、`xml ` の中身を読むところで失敗する（`kind` が無ければ中身が尽きる）
    struct BodyFailingReader {
        inner: Cursor<Vec<u8>>,
        body_start: u64,
        kind: Option<io::ErrorKind>,
    }

    impl Read for BodyFailingReader {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            if self.inner.position() == self.body_start {
                return match self.kind {
                    Some(kind) => Err(kind.into()),
                    None => Ok(0),
                };
            }
            self.inner.read(buf)
        }
    }

    impl Seek for BodyFailingReader {
        fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
            self.inner.seek(pos)
        }
    }

    #[test]
    fn a_failure_while_reading_the_xmp_follows_the_scan_policy() {
        let data = lrc_like(Some(&packet("xmp:Rating=\"5\"", "")));
        let body_start = layout(&data).xmp().unwrap().body_start;
        let read_with = |kind| {
            read(BodyFailingReader {
                inner: Cursor::new(data.clone()),
                body_start,
                kind,
            })
        };
        // I/O の失敗は Err
        assert_eq!(
            read_with(Some(io::ErrorKind::TimedOut))
                .err()
                .map(|e| e.kind()),
            Some(io::ErrorKind::TimedOut)
        );
        // 途中で尽きた（走査の後に縮んだ）ものは「壊れている」
        let found = read_with(None).unwrap();
        assert_eq!(found.metadata, EditableMetadata::default());
        assert_eq!(found.unwritable.as_deref(), Some(Refusal::Broken.message()));
    }

    /// `brob` の中身の種類を読む途中でファイルが尽きても、見出しの途中切れと同じ扱いにする
    #[test]
    fn a_failure_while_reading_the_brob_kind_follows_the_scan_policy() {
        let data = with(&[boxed(b"brob", b"Exif....")]);
        let body_start = layout(&data).boxes[2].body_start;
        let scan_with = |kind| {
            scan(BodyFailingReader {
                inner: Cursor::new(data.clone()),
                body_start,
                kind,
            })
        };
        assert_eq!(
            scan_with(Some(io::ErrorKind::TimedOut))
                .err()
                .map(|e| e.kind()),
            Some(io::ErrorKind::TimedOut)
        );
        assert_eq!(scan_with(None).unwrap().refusal, Some(Refusal::Broken));
    }

    #[test]
    fn build_refuses_each_shape_with_its_reason() {
        let shapes = refused_shapes();
        assert_eq!(shapes.len(), 7);
        for (refusal, data) in shapes {
            let error = build(&data, &values(None, None, Some(1))).unwrap_err();
            assert_eq!(error.to_string(), refusal.message(), "{refusal:?}");
        }
    }
}
