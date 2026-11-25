//! エンコーダの出力を持つ入れ物。
//!
//! `Vec<u8>` に書くと容量が倍々に増え、書き終えた時点で長さの最大 2 倍近くを確保している。
//! 1MiB ずつの塊で持てば、容量は常に「長さ + 1MiB」以下に収まる。

use std::io::Write;

/// 塊の大きさ（バイト）
pub(crate) const OUTPUT_CHUNK: usize = 1 << 20;

/// 1MiB の塊の列に書き溜めた JPEG のバイト列
///
/// 不変条件: `capacity() <= len() + OUTPUT_CHUNK`
#[derive(Default)]
pub(crate) struct JpegBytes {
    chunks: Vec<Vec<u8>>,
}

impl JpegBytes {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    pub(crate) fn len(&self) -> usize {
        self.chunks.iter().map(Vec::len).sum()
    }

    /// 塊の容量の合計（不変条件の検査用。本番のコードは使わない）
    #[cfg(test)]
    pub(crate) fn capacity(&self) -> usize {
        self.chunks.iter().map(Vec::capacity).sum()
    }

    pub(crate) fn chunks(&self) -> impl Iterator<Item = &[u8]> {
        self.chunks.iter().map(Vec::as_slice)
    }

    /// 1 本の `Vec` にまとめる（まとめ終えるまで、全体を一時的に二重に持つ）
    pub(crate) fn into_vec(self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.len());
        for chunk in &self.chunks {
            out.extend_from_slice(chunk);
        }
        out
    }
}

impl JpegBytes {
    /// 塊をまたぐ（または最初の塊を作る）書き込み
    #[cold]
    #[inline(never)]
    fn write_across_chunks(&mut self, mut buf: &[u8]) {
        while !buf.is_empty() {
            let need_new = self.chunks.last().is_none_or(|c| c.len() == OUTPUT_CHUNK);
            if need_new {
                self.chunks.push(Vec::with_capacity(OUTPUT_CHUNK));
            }
            let last = self.chunks.last_mut().expect("塊は直前に足してある");
            let take = (OUTPUT_CHUNK - last.len()).min(buf.len());
            last.extend_from_slice(&buf[..take]);
            buf = &buf[take..];
        }
    }
}

impl Write for JpegBytes {
    /// エンコーダは数バイトずつ何千万回も書くので、最後の塊に収まる場合だけをここに置き、
    /// 塊を足す処理は別の関数に出す（命令数が約 1.6% 減った。実施メモ Task 9 Step 6）
    #[inline]
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        match self.chunks.last_mut() {
            Some(last) if buf.len() <= OUTPUT_CHUNK - last.len() => last.extend_from_slice(buf),
            _ => self.write_across_chunks(buf),
        }
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 決定的で周期が塊の大きさと噛み合わない列（塊の継ぎ目の取り違えを検出する）
    fn pattern(len: usize) -> Vec<u8> {
        (0..len).map(|i| (i % 251) as u8).collect()
    }

    #[test]
    fn capacity_stays_within_one_chunk_of_length() {
        let sizes = [
            1,
            1000,
            OUTPUT_CHUNK - 1,
            OUTPUT_CHUNK,
            OUTPUT_CHUNK + 1,
            3 * OUTPUT_CHUNK + 7,
        ];
        for size in sizes {
            let data = pattern(size);
            // 前提: 継ぎ目を持つ大きさでは塊が複数になる
            for byte_by_byte in [false, true] {
                let mut bytes = JpegBytes::new();
                if byte_by_byte {
                    for b in &data {
                        bytes.write_all(std::slice::from_ref(b)).unwrap();
                        assert!(bytes.capacity() <= bytes.len() + OUTPUT_CHUNK);
                    }
                } else {
                    bytes.write_all(&data).unwrap();
                    assert!(
                        bytes.capacity() <= bytes.len() + OUTPUT_CHUNK,
                        "size {size}"
                    );
                }
                assert_eq!(bytes.len(), size);
                if size > OUTPUT_CHUNK {
                    assert!(bytes.chunks().count() >= 2, "size {size}");
                }
                let joined: Vec<u8> = bytes.chunks().flatten().copied().collect();
                assert!(joined == data, "chunks: size {size}");
                assert!(bytes.into_vec() == data, "into_vec: size {size}");
            }
        }
    }
}
