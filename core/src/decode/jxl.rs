//! JPEG XL のコンテナ（ISOBMFF）の扱い
//!
//! **jxl-oxide にはコードストリームだけを渡す。** jxl-oxide はコンテナを受け取ると、
//! Brotli 圧縮された補助ボックス（`brob`）を上限なしで展開する。数 KB の爆弾で
//! メモリを使い切ると abort し、`catch_unwind` では止まらない。画素と寸法と向きは
//! すべてコードストリームにあるので、コンテナはこちらで剥がし、Exif だけを
//! 上限つきで自前で取り出す。剥がした中身がまたコンテナなら jxl-oxide は内側を
//! コンテナとして扱うので、呼び出し側（`super::jxl_decoder`）で素のコードストリームの
//! 署名を確かめる。

use super::isobmff;
use anyhow::{Result, bail};
use std::io::{self, Read, Seek, SeekFrom};

pub(crate) const CONTAINER_SIGNATURE: &[u8] = b"\0\0\0\x0CJXL \r\n\x87\n";

/// Exif（TIFF）の長さの上限
///
/// JPEG の APP1 に入る Exif は 64KB までで、JPEG から作った JPEG XL もこれに収まる。
/// 1MiB を超えるものは壊れているか細工されたものとみなし、読まない（`brob` の展開爆弾対策）。
const MAX_EXIF_LEN: u64 = 1 << 20;

/// XMP パケットを読む長さの上限。振り分けの読み取り（[`find_box`]）とメタデータの読み書きが
/// 同じ値を使う
pub(crate) const MAX_XMP_LEN: u64 = MAX_EXIF_LEN;

/// コンテナを剥がしてコードストリーム（`jxlc` / `jxlp` の中身）だけを返す `Read`。
/// 素のコードストリームはそのまま返す
pub(super) struct Codestream<R> {
    inner: R,
    state: State,
}

enum State {
    /// 素のコードストリーム、またはファイル末尾まで続く箱の中
    ToEnd,
    /// 箱の中。残りのバイト数
    InBox(u64),
    BetweenBoxes,
}

impl<R: Read + Seek> Codestream<R> {
    pub(super) fn new(mut inner: R) -> io::Result<Self> {
        let state = if starts_with_container_signature(&mut inner)? {
            State::BetweenBoxes
        } else {
            inner.seek(SeekFrom::Start(0))?;
            State::ToEnd
        };
        Ok(Self { inner, state })
    }
}

impl<R: Read + Seek> Read for Codestream<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        loop {
            match self.state {
                State::ToEnd => return self.inner.read(buf),
                State::InBox(0) => self.state = State::BetweenBoxes,
                State::InBox(left) => {
                    let n = self.inner.by_ref().take(left).read(buf)?;
                    if n == 0 && !buf.is_empty() {
                        return Err(io::ErrorKind::UnexpectedEof.into());
                    }
                    self.state = State::InBox(left - n as u64);
                    return Ok(n);
                }
                State::BetweenBoxes => {
                    let Some(header) =
                        isobmff::read_header(&mut self.inner).map_err(io::Error::other)?
                    else {
                        return Ok(0);
                    };
                    match (&header.kind, header.body_len) {
                        (b"jxlc", None) => self.state = State::ToEnd,
                        (b"jxlc", Some(len)) => self.state = State::InBox(len),
                        // 分割されたコードストリーム。先頭 4 バイトは通し番号
                        (b"jxlp", len) => {
                            let mut index = [0u8; 4];
                            self.inner.read_exact(&mut index)?;
                            self.state = match len {
                                None => State::ToEnd,
                                Some(len) => State::InBox(
                                    len.checked_sub(4)
                                        .ok_or_else(|| io::Error::other("jxlp box is too short"))?,
                                ),
                            };
                        }
                        (_, None) => return Ok(0),
                        (_, Some(len)) => isobmff::skip(&mut self.inner, len)?,
                    }
                }
            }
        }
    }
}

fn starts_with_container_signature(r: &mut impl Read) -> io::Result<bool> {
    let mut head = Vec::with_capacity(CONTAINER_SIGNATURE.len());
    r.take(CONTAINER_SIGNATURE.len() as u64)
        .read_to_end(&mut head)?;
    Ok(head == CONTAINER_SIGNATURE)
}

/// 画素を読まずに分かる、途中で切れていないかの判定（[`completeness`]）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Completeness {
    Complete,
    Truncated,
    /// 箱の長さからは分からない。素のコードストリームと、絵の箱の長さが 0（ファイル末尾まで）の形。
    /// どちらも正当な形なので、確かめるにはデコードする
    Unknown,
}

/// 途中で切れていないかを、箱の見出しだけで判定する。揃っているのは、どの箱も長さがファイルに収まり、
/// 絵の箱（`jxlc` / `jxlp`）があり、最後の `jxlp` に最終の印があるとき。
/// 箱の境目で切れたファイルは、長さだけを見ると揃って見える
pub(super) fn completeness(mut r: impl Read + Seek) -> Result<Completeness> {
    if !starts_with_container_signature(&mut r)? {
        return Ok(Completeness::Unknown);
    }
    // 絵の最後の部分まで見たか
    let mut ended = false;
    let done = |ended| {
        if ended {
            Completeness::Complete
        } else {
            Completeness::Truncated
        }
    };
    let file_len = r.seek(SeekFrom::End(0))?;
    r.seek(SeekFrom::Start(CONTAINER_SIGNATURE.len() as u64))?;
    loop {
        // ヘッダの途中で切れていれば不完全
        let Ok(header) = isobmff::read_header(&mut r) else {
            return Ok(Completeness::Truncated);
        };
        let Some(header) = header else {
            return Ok(done(ended));
        };
        let start = r.stream_position()?;
        let end = header
            .body_len
            .map_or(file_len, |len| start.saturating_add(len));
        if end > file_len {
            return Ok(Completeness::Truncated);
        }
        let is_codestream = match &header.kind {
            b"jxlc" => {
                ended = true;
                true
            }
            b"jxlp" => {
                // 先頭 4 バイトは通し番号。最上位ビットが、これが最後だという印
                let mut index = [0u8; 4];
                if end - start < 4 {
                    return Ok(Completeness::Truncated);
                }
                r.read_exact(&mut index)?;
                ended = index[0] & 0x80 != 0;
                true
            }
            _ => false,
        };
        if header.body_len.is_none() {
            return Ok(if is_codestream && ended {
                Completeness::Unknown
            } else {
                done(ended)
            });
        }
        r.seek(SeekFrom::Start(end))?;
    }
}

/// Exif ボックス（`Exif`、または中身が Exif の `brob`）を `exif` クレートで読める
/// 生の TIFF として取り出す。無ければ `None`
pub(super) fn raw_exif(r: impl Read + Seek) -> Result<Option<Vec<u8>>> {
    let Some(payload) = find_box(r, b"Exif")? else {
        return Ok(None);
    };
    // 先頭 4 バイトは tiff_header_offset。その後のオフセットぶんは TIFF の前置き
    let Some((offset, rest)) = payload.split_first_chunk::<4>() else {
        bail!("Exif box is too short");
    };
    let offset = usize::try_from(u32::from_be_bytes(*offset))?;
    Ok(rest.get(offset..).map(<[u8]>::to_vec))
}

/// XMP ボックス（`xml `、または中身が `xml ` の `brob`）のパケットをそのまま取り出す。無ければ `None`
pub(super) fn raw_xmp(r: impl Read + Seek) -> Result<Option<Vec<u8>>> {
    find_box(r, b"xml ")
}

/// Exif の箱があるか。大きすぎる・位置の指定が壊れているなど、[`raw_exif`] が取り出さないものも数える
pub(super) fn has_exif(mut r: impl Read + Seek) -> Result<bool> {
    Ok(seek_box(&mut r, b"Exif")?.is_some())
}

/// 種類が `kind` の箱（または中身が `kind` の `brob`）の中身を、[`MAX_EXIF_LEN`] の上限つきで返す。
/// 最初に見つかった 1 つだけを見る。無ければ、上限を超えれば `None`。
/// XMP に対する上限は [`MAX_XMP_LEN`]（同じ値）
fn find_box(mut r: impl Read + Seek, kind: &[u8; 4]) -> Result<Option<Vec<u8>>> {
    let Some(found) = seek_box(&mut r, kind)? else {
        return Ok(None);
    };
    let body = r.take(found.len);
    Ok(if found.compressed {
        read_capped(brotli_decompressor::Decompressor::new(body, 4096))?
    } else {
        read_capped(body)?
    })
}

/// 見つけた箱の、中身の長さ（最後の箱で長さが無ければ `u64::MAX`）と、`brob` か
struct FoundBox {
    len: u64,
    compressed: bool,
}

/// 種類が `kind` の箱（または中身が `kind` の `brob`）を探し、中身の先頭まで進む
fn seek_box(r: &mut (impl Read + Seek), kind: &[u8; 4]) -> Result<Option<FoundBox>> {
    if !starts_with_container_signature(r)? {
        return Ok(None);
    }
    while let Some(header) = isobmff::read_header(r)? {
        let len = header.body_len.unwrap_or(u64::MAX);
        if &header.kind == kind {
            return Ok(Some(FoundBox {
                len,
                compressed: false,
            }));
        }
        if &header.kind == b"brob" {
            // 本体が種類（4 バイト）より短い brob は壊れている。種類を読むと次の箱の
            // ヘッダを食うので、読まずに丸ごと飛ばす（種類が違う brob と同じ扱い）
            let Some(len) = len.checked_sub(4) else {
                isobmff::skip(r, len)?;
                continue;
            };
            let mut inner_kind = [0u8; 4];
            r.read_exact(&mut inner_kind)?;
            if &inner_kind != kind {
                isobmff::skip(r, len)?;
                continue;
            }
            return Ok(Some(FoundBox {
                len,
                compressed: true,
            }));
        }
        match header.body_len {
            Some(len) => isobmff::skip(r, len)?,
            None => break,
        }
    }
    Ok(None)
}

/// [`MAX_EXIF_LEN`]（XMP の上限 [`MAX_XMP_LEN`] と同じ値）まで読む。超えたら `None`
fn read_capped(r: impl Read) -> io::Result<Option<Vec<u8>>> {
    let mut payload = Vec::new();
    r.take(MAX_EXIF_LEN + 1).read_to_end(&mut payload)?;
    Ok((payload.len() as u64 <= MAX_EXIF_LEN).then_some(payload))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn boxed(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
        [&(8 + body.len() as u32).to_be_bytes()[..], kind, body].concat()
    }

    fn read_all(data: Vec<u8>) -> io::Result<Vec<u8>> {
        let mut out = Vec::new();
        Codestream::new(Cursor::new(data))?.read_to_end(&mut out)?;
        Ok(out)
    }

    #[test]
    fn bare_codestream_passes_through() {
        assert_eq!(
            read_all(vec![0xFF, 0x0A, 1, 2]).unwrap(),
            [0xFF, 0x0A, 1, 2]
        );
    }

    #[test]
    fn container_yields_only_codestream_parts_in_order() {
        let data = [
            CONTAINER_SIGNATURE,
            &boxed(b"ftyp", b"jxl \0\0\0\0jxl "),
            &boxed(b"jxlp", &[0, 0, 0, 0, 0xFF, 0x0A]),
            &boxed(b"Exif", b"ignored"),
            &boxed(b"jxlp", &[0x80, 0, 0, 1, 7, 8]),
        ]
        .concat();
        assert_eq!(read_all(data).unwrap(), [0xFF, 0x0A, 7, 8]);
    }

    #[test]
    fn codestream_box_running_to_end_of_file() {
        let data = [CONTAINER_SIGNATURE, b"\0\0\0\0jxlc", &[0xFF, 0x0A, 9]].concat();
        assert_eq!(read_all(data).unwrap(), [0xFF, 0x0A, 9]);
    }

    #[test]
    fn malformed_codestream_boxes_are_errors() {
        // jxlp は 4 バイトの通し番号を持つ
        let short = [CONTAINER_SIGNATURE, &boxed(b"jxlp", &[0, 0])].concat();
        assert!(read_all(short).is_err());
        // 宣言より短い jxlc
        let mut truncated = [CONTAINER_SIGNATURE, &boxed(b"jxlc", &[0xFF, 0x0A, 1, 2])].concat();
        truncated.pop();
        assert!(read_all(truncated).is_err());
    }

    #[test]
    fn exif_is_read_after_its_tiff_header_offset() {
        let data = [
            CONTAINER_SIGNATURE,
            &boxed(b"Exif", b"\0\0\0\x02xxII*\0"),
            &boxed(b"jxlc", &[0xFF, 0x0A]),
        ]
        .concat();
        assert_eq!(
            raw_exif(Cursor::new(data)).unwrap().unwrap(),
            b"II*\0".to_vec()
        );
        // 素のコードストリームには Exif を入れる場所がない
        assert_eq!(raw_exif(Cursor::new(vec![0xFF, 0x0A])).unwrap(), None);
    }

    #[test]
    fn exif_is_read_after_a_brob_shorter_than_its_kind_field() {
        // brob の本体は先頭 4 バイトが元の箱の種類。それより短い brob は壊れているが、
        // 箱の長さは信用できるので、飛ばして後ろの箱を読めなければならない
        let exif = boxed(b"Exif", b"\0\0\0\x02xxII*\0");
        let without_brob = [CONTAINER_SIGNATURE, &exif].concat();
        let with_short_brob = [CONTAINER_SIGNATURE, &boxed(b"brob", b"ab"), &exif].concat();
        // 前提: 短い brob が無ければ読める（テストの Exif 箱自体は正しい）
        assert_eq!(
            raw_exif(Cursor::new(without_brob)).unwrap().unwrap(),
            b"II*\0".to_vec()
        );
        assert_eq!(
            raw_exif(Cursor::new(with_short_brob)).unwrap().unwrap(),
            b"II*\0".to_vec()
        );
    }

    /// 無圧縮メタブロックだけの Brotli ストリーム（圧縮器を依存に足さず、展開側の上限を確かめるため）
    fn brotli_stored(data: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        for (i, chunk) in data.chunks(1 << 16).enumerate() {
            // 先頭だけ WBITS の 1 ビット（0 = 16）が前置きされる。ISLAST=0・MNIBBLES=0（4 桁）・
            // MLEN-1（16 ビット）・ISUNCOMPRESSED=1 を LSB から詰め、バイト境界まで 0 で埋める
            let mlen_m1 = (chunk.len() - 1) as u32;
            let header = if i == 0 {
                (mlen_m1 << 4) | (1 << 20)
            } else {
                (mlen_m1 << 3) | (1 << 19)
            };
            out.extend_from_slice(&header.to_le_bytes()[..3]);
            out.extend_from_slice(chunk);
        }
        // ISLAST=1, ISLASTEMPTY=1
        out.push(0b11);
        out
    }

    fn brob(inner_kind: &[u8; 4], payload: &[u8]) -> Vec<u8> {
        boxed(
            b"brob",
            &[&inner_kind[..], &brotli_stored(payload)].concat(),
        )
    }

    const XMP_PACKET: &[u8] = b"<x:xmpmeta xmlns:x=\"adobe:ns:meta/\"/>";

    #[test]
    fn xmp_is_read_from_a_plain_box() {
        let data = [
            CONTAINER_SIGNATURE,
            &boxed(b"xml ", XMP_PACKET),
            &boxed(b"jxlc", &[0xFF, 0x0A]),
        ]
        .concat();
        assert_eq!(raw_xmp(Cursor::new(data)).unwrap().unwrap(), XMP_PACKET);
        // 素のコードストリームには XMP を入れる場所がない
        assert_eq!(raw_xmp(Cursor::new(vec![0xFF, 0x0A])).unwrap(), None);
        // XMP の箱が無いコンテナ
        let none = [CONTAINER_SIGNATURE, &boxed(b"jxlc", &[0xFF, 0x0A])].concat();
        assert_eq!(raw_xmp(Cursor::new(none)).unwrap(), None);
    }

    #[test]
    fn xmp_is_read_from_a_brob_box() {
        let data = [CONTAINER_SIGNATURE, &brob(b"xml ", XMP_PACKET)].concat();
        assert_eq!(raw_xmp(Cursor::new(data)).unwrap().unwrap(), XMP_PACKET);
        // 内側の種類が違う brob は XMP ではない
        let other = [CONTAINER_SIGNATURE, &brob(b"Exif", XMP_PACKET)].concat();
        assert_eq!(raw_xmp(Cursor::new(other)).unwrap(), None);
    }

    #[test]
    fn an_oversized_xmp_is_not_read() {
        let at_limit = vec![b' '; MAX_EXIF_LEN as usize];
        let over = vec![b' '; MAX_EXIF_LEN as usize + 1];
        // 前提: ちょうど上限なら読める（上限の判定が 1 ずれていない）
        let plain = |p: &[u8]| [CONTAINER_SIGNATURE, &boxed(b"xml ", p)].concat();
        let packed = |p: &[u8]| [CONTAINER_SIGNATURE, &brob(b"xml ", p)].concat();
        assert_eq!(
            raw_xmp(Cursor::new(plain(&at_limit)))
                .unwrap()
                .unwrap()
                .len(),
            at_limit.len()
        );
        assert_eq!(
            raw_xmp(Cursor::new(packed(&at_limit)))
                .unwrap()
                .unwrap()
                .len(),
            at_limit.len()
        );
        assert_eq!(raw_xmp(Cursor::new(plain(&over))).unwrap(), None);
        assert_eq!(raw_xmp(Cursor::new(packed(&over))).unwrap(), None);
    }

    #[test]
    fn exif_is_still_read_when_an_xmp_box_comes_first() {
        let data = [
            CONTAINER_SIGNATURE,
            &boxed(b"xml ", XMP_PACKET),
            &brob(b"xml ", XMP_PACKET),
            &boxed(b"Exif", b"\0\0\0\x02xxII*\0"),
            &boxed(b"jxlc", &[0xFF, 0x0A]),
        ]
        .concat();
        assert_eq!(
            raw_exif(Cursor::new(data.clone())).unwrap().unwrap(),
            b"II*\0".to_vec()
        );
        // 逆向きも: Exif が先でも XMP を読める
        let reversed = [
            CONTAINER_SIGNATURE,
            &boxed(b"Exif", b"\0\0\0\x02xxII*\0"),
            &boxed(b"xml ", XMP_PACKET),
        ]
        .concat();
        assert_eq!(raw_xmp(Cursor::new(reversed)).unwrap().unwrap(), XMP_PACKET);
        assert_eq!(raw_xmp(Cursor::new(data)).unwrap().unwrap(), XMP_PACKET);
    }

    fn container(boxes: &[Vec<u8>]) -> Vec<u8> {
        [CONTAINER_SIGNATURE, &boxes.concat()].concat()
    }

    fn check(data: &[u8]) -> Completeness {
        completeness(Cursor::new(data)).unwrap()
    }

    #[test]
    fn a_container_is_complete_only_when_its_boxes_end_at_the_end_of_the_file() {
        let data = container(&[
            boxed(b"ftyp", b"jxl \0\0\0\0jxl "),
            boxed(b"jxlc", &[0xFF, 0x0A, 1, 2]),
        ]);
        assert_eq!(check(&data), Completeness::Complete);
        // jxlc の途中で切る / 箱のヘッダの途中で切る
        for cut in [1, 3, 4, 5] {
            let truncated = &data[..data.len() - cut];
            assert_eq!(check(truncated), Completeness::Truncated, "cut {cut}");
        }
        let header_cut = [&data[..], &[0, 0, 0]].concat();
        assert_eq!(check(&header_cut), Completeness::Truncated);
    }

    /// 箱の境目で切れると、残った箱の長さはどれもファイルに収まる
    #[test]
    fn a_container_cut_between_boxes_is_truncated() {
        let ftyp = boxed(b"ftyp", b"jxl ");
        let first = boxed(b"jxlp", &[0, 0, 0, 0, 0xFF, 0x0A]);
        let last = boxed(b"jxlp", &[0x80, 0, 0, 1, 7, 8]);
        let exif = boxed(b"Exif", b"\0\0\0\0II*\0");
        // 前提: 最後の部分まであれば揃っている（後ろに別の箱が続いてもよい）
        let whole = [ftyp.clone(), first.clone(), last, exif.clone()];
        assert_eq!(check(&container(&whole)), Completeness::Complete);

        assert_eq!(
            check(&container(&[ftyp.clone(), first])),
            Completeness::Truncated
        );
        assert_eq!(
            check(&container(&[ftyp.clone(), exif])),
            Completeness::Truncated
        );
        // 通し番号の入らない jxlp
        assert_eq!(
            check(&container(&[ftyp, boxed(b"jxlp", &[0x80, 0])])),
            Completeness::Truncated
        );
    }

    #[test]
    fn a_bare_codestream_and_a_to_the_end_box_need_decoding_to_tell() {
        assert_eq!(check(&[0xFF, 0x0A, 1, 2]), Completeness::Unknown);
        let to_end = |kind: &[u8; 4], body: &[u8]| {
            container(&[boxed(b"ftyp", b"jxl "), [&[0; 4][..], kind, body].concat()])
        };
        assert_eq!(
            check(&to_end(b"jxlc", &[0xFF, 0x0A])),
            Completeness::Unknown
        );
        assert_eq!(
            check(&to_end(b"jxlp", &[0x80, 0, 0, 0, 0xFF, 0x0A])),
            Completeness::Unknown
        );
        // 最終の印の無い jxlp は、長さ 0 でも続きが欠けている
        assert_eq!(
            check(&to_end(b"jxlp", &[0, 0, 0, 0, 0xFF, 0x0A])),
            Completeness::Truncated
        );
    }
}
