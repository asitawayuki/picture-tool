//! 表を最適化する経路を、帯ごとにシンボル列を作る 1 パスに替えたもの（上流には無い）。
//!
//! 上流の `encode_image_sequential` は、画像全体の行バッファ（1B/画素 × 成分）と全ブロックの
//! 量子化済み係数（`[i16; 64]`、2B/画素 × 成分）を同時に持つ。ここでは帯（最大の垂直サンプリング × 8 行）
//! ずつ同じ計算で係数を作り、すぐ Huffman で符号化する直前のシンボル列にして成分ごとに積む。
//! 頻度は積むのと同時に数え、全部を作り終えてから表を作って書き出す。
//!
//! シンボル列には上限（`Encoder::set_symbol_limit`、確保した容量で数える）がある。超えた時点で
//! シンボル列を捨て、頻度だけをそのまま画像の終わりまで数え続ける（ここまでの頻度は数え済みなので、
//! 最初からやり直すのと同じ表になる）。表を作った後は、成分ごとに帯を作り直して係数を作り、すぐ書く（2 パス）。
//!
//! 出力は上流とバイト単位で同じ（`jpeg/tests/matches_upstream.rs`）。そのために:
//! - 行の端の複製・下端での最終行の繰り返し・ブロック数（`encode_blocks` の `cols`・`rows`）を上流と揃える
//! - 係数は上流の `get_block` / `get_block_averaged` → `OP::fdct` → `OP::quantize_block` で作る
//! - 頻度の数え方は `optimize_huffman_table` の非プログレッシブ部分、付加ビットは `write_dc` /
//!   `write_ac_block` と同じ `get_code` の値
//!
//! この経路に入る条件（表を最適化・非プログレッシブ・YCbCr・リスタートなし）は `encode_image_internal` が持つ。
//! 設計: docs/superpowers/specs/2026-10-28-jpeg-encode-memory-design.md の「1. エンコーダ / 処理の形」「メモリの上限」。

use alloc::vec::Vec;
use core::mem::size_of;

use super::{
    AlignedBlock, ChromaSubsamplingMethod, Component, Encoder, Operations, get_block,
    get_block_averaged,
};
use crate::EncodingError;
use crate::huffman::HuffmanTable;
use crate::image_buffer::ImageBuffer;
use crate::quantization::QuantizationTable;
use crate::writer::{JfifWrite, get_code};

/// エンコードの経過の報告
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EncodeReport {
    /// 2 パス（統計を取るパスと書き出すパス）に切り替えたか
    pub two_pass: bool,
    /// シンボル列に確保した容量の合計の最大（バイト。塊の一覧の容量も含む）。
    /// 帯ごとにシンボル列を作る経路を通らないときは 0
    pub symbol_bytes: usize,
}

/// シンボル 1 つ: `[シンボル, 付加ビットの下位バイト, 上位バイト]`
type Symbol = [u8; 3];

/// 1 つの塊に入るシンボルの数（4,095B）。`Vec` を伸ばすと容量が最大 2 倍に緩むので、
/// 固定の大きさの塊をつないで持ち、確保した容量を正確に数えられるようにする。
/// 小さいほど成分ごとの最後の塊の空きが小さく、確保した容量が実際の量に近い。
/// 4KiB でも j33 の pad（約 31MB）で 8 千個ほどで、確保の回数は所要時間に響かない
const CHUNK_SYMBOLS: usize = 1_365;

/// シンボル列に確保してよい容量と、確保した容量（どちらもバイト）。常に `allocated <= limit`
struct Budget {
    allocated: usize,
    limit: usize,
}

/// 1 成分ぶんのシンボル列
#[derive(Default)]
struct SymbolStream {
    chunks: Vec<Vec<Symbol>>,
}

impl SymbolStream {
    /// 積む。新しい塊が上限に収まらなければ、積まずに `false` を返す
    #[inline]
    fn push(&mut self, symbol: u8, value: u16, budget: &mut Budget) -> bool {
        let [lo, hi] = value.to_le_bytes();
        match self.chunks.last_mut() {
            Some(chunk) if chunk.len() < chunk.capacity() => chunk.push([symbol, lo, hi]),
            _ => {
                let Some(mut chunk) = self.new_chunk(budget) else {
                    return false;
                };
                chunk.push([symbol, lo, hi]);
                self.chunks.push(chunk);
            }
        }
        true
    }

    /// 上限の残りに収まる新しい塊を確保し、その容量を `budget` に数える。
    /// 塊の一覧（外側の `Vec`）を伸ばすなら、その増分も数える（伸ばす量はここで決めて `reserve_exact` する）。
    /// 残りに 1 シンボルも入らなければ `None`
    fn new_chunk(&mut self, budget: &mut Budget) -> Option<Vec<Symbol>> {
        let remaining = budget.limit.saturating_sub(budget.allocated);

        let outer = self.chunks.capacity();
        let outer_growth = if self.chunks.len() == outer {
            outer.max(4)
        } else {
            0
        };
        let rest = remaining.checked_sub(outer_growth * size_of::<Vec<Symbol>>())?;
        let symbols = CHUNK_SYMBOLS.min(rest / size_of::<Symbol>());
        if symbols == 0 {
            return None;
        }

        self.chunks.reserve_exact(outer_growth);
        budget.allocated += (self.chunks.capacity() - outer) * size_of::<Vec<Symbol>>();

        let chunk = Vec::with_capacity(symbols);
        budget.allocated += chunk.capacity() * size_of::<Symbol>();
        debug_assert!(budget.allocated <= budget.limit, "上限を超えて確保した");
        Some(chunk)
    }

    fn into_symbols(self) -> impl Iterator<Item = Symbol> {
        self.chunks.into_iter().flatten()
    }
}

/// シンボル列と、それと同時に数える頻度（表は輝度・色差の 2 組）
struct Symbols {
    /// 成分ごとのシンボル列。上限を超えて捨てたら（2 パスに切り替えたら）`None`
    streams: Option<Vec<SymbolStream>>,
    budget: Budget,
    dc_freq: [[u32; 257]; 2],
    ac_freq: [[u32; 257]; 2],
}

impl Symbols {
    fn new(num_components: usize, limit: usize) -> Symbols {
        // `optimize_huffman_table` と同じく、どの符号も全 1 にならないよう予約の 256 を 1 にする
        let mut freq = [0u32; 257];
        freq[256] = 1;
        Symbols {
            streams: Some(
                (0..num_components)
                    .map(|_| SymbolStream::default())
                    .collect(),
            ),
            budget: Budget {
                allocated: 0,
                limit,
            },
            dc_freq: [freq; 2],
            ac_freq: [freq; 2],
        }
    }

    /// 量子化済みのブロックを、`write_dc` + `write_ac_block(1, 64)` が書くのと同じシンボルにして数え、積む。
    /// 積めなくなったらシンボル列を捨て、以降は数えるだけにする
    ///
    /// 1 ブロックに 1 回呼ばれる。インライン化が外れると遅くなる（`JfifWriter::write_bits` と同じ理由）
    #[inline(always)]
    fn push_block(
        &mut self,
        component: usize,
        dc_table: usize,
        ac_table: usize,
        block: &AlignedBlock,
        prev_dc: i16,
    ) {
        let mut stream = self.streams.as_mut().map(|streams| &mut streams[component]);
        let budget = &mut self.budget;
        let mut full = false;
        let mut store = |symbol: u8, value: u16| {
            if let Some(s) = &mut stream
                && !s.push(symbol, value, budget)
            {
                stream = None;
                full = true;
            }
        };

        let (size, value) = get_code(block.data[0] - prev_dc);
        self.dc_freq[dc_table][usize::from(size)] += 1;
        store(size, value);

        let ac_freq = &mut self.ac_freq[ac_table];
        let mut zero_run = 0u8;
        for &coefficient in &block.data[1..] {
            if coefficient == 0 {
                zero_run += 1;
            } else {
                while zero_run > 15 {
                    ac_freq[0xF0] += 1;
                    store(0xF0, 0);
                    zero_run -= 16;
                }
                let (size, value) = get_code(coefficient);
                let symbol = (zero_run << 4) | size;
                ac_freq[usize::from(symbol)] += 1;
                store(symbol, value);
                zero_run = 0;
            }
        }
        if zero_run > 0 {
            ac_freq[0x00] += 1;
            store(0x00, 0);
        }

        if full {
            self.streams = None;
        }
    }
}

impl<W: JfifWrite> Encoder<W> {
    /// 成分ごとに 1 スキャンで、表を最適化して書く。`encode_image_sequential` と同じ出力になる
    pub(super) fn encode_image_optimized<I: ImageBuffer, OP: Operations>(
        &mut self,
        image: &I,
        q_tables: &[QuantizationTable; 2],
    ) -> Result<EncodeReport, EncodingError> {
        let symbols = self.collect_symbols::<_, OP>(image, q_tables)?;
        let report = EncodeReport {
            two_pass: symbols.streams.is_none(),
            symbol_bytes: symbols.budget.allocated,
        };

        for table in 0..2 {
            self.huffman_tables[table] = (
                HuffmanTable::new_optimized(symbols.dc_freq[table]),
                HuffmanTable::new_optimized(symbols.ac_freq[table]),
            );
        }

        self.write_frame_header(image, q_tables)?;

        match symbols.streams {
            Some(streams) => self.write_symbols(streams)?,
            None => self.write_blocks_again::<_, OP>(image, q_tables)?,
        }

        Ok(report)
    }

    /// 1 パス: 積んだシンボル列を、成分ごとに 1 スキャンずつ書く
    fn write_symbols(&mut self, streams: Vec<SymbolStream>) -> Result<(), EncodingError> {
        for (component, stream) in self.components.iter().zip(streams) {
            self.writer.write_scan_header(&[component], None)?;

            let dc_table = &self.huffman_tables[usize::from(component.dc_huffman_table)].0;
            let ac_table = &self.huffman_tables[usize::from(component.ac_huffman_table)].1;

            let mut stream = stream.into_symbols();
            while let Some([dc, lo, hi]) = stream.next() {
                self.writer
                    .huffman_encode_value(dc, dc, u16::from_le_bytes([lo, hi]), dc_table)?;

                // AC は 63 個。EOB（0x00）で終わるか、63 個を使い切ったらブロックの終わり
                let mut position = 0;
                while position < 63 {
                    let [symbol, lo, hi] = stream
                        .next()
                        .expect("シンボル列がブロックの途中で終わっている");
                    let size = symbol & 0x0F;
                    if size == 0 {
                        // EOB（0x00）か ZRL（0xF0）
                        self.writer.huffman_encode(symbol, ac_table)?;
                        if symbol == 0x00 {
                            break;
                        }
                    } else {
                        self.writer.huffman_encode_value(
                            size,
                            symbol,
                            u16::from_le_bytes([lo, hi]),
                            ac_table,
                        )?;
                    }
                    position += usize::from(symbol >> 4) + 1;
                }
            }

            self.writer.finalize_bit_buffer()?;
        }

        Ok(())
    }

    /// 2 パスの書き出すパス: 成分ごとに帯を作り直し、その成分の行だけを埋めて、作ったブロックをすぐ書く
    fn write_blocks_again<I: ImageBuffer, OP: Operations>(
        &mut self,
        image: &I,
        q_tables: &[QuantizationTable; 2],
    ) -> Result<(), EncodingError> {
        let max_sampling = self.get_max_sampling_size();

        for (i, component) in self.components.iter().enumerate() {
            self.writer.write_scan_header(&[component], None)?;

            let dc_table = &self.huffman_tables[usize::from(component.dc_huffman_table)].0;
            let ac_table = &self.huffman_tables[usize::from(component.ac_huffman_table)].1;

            // DC の差分は成分の頭で 0 から（`encode_image_sequential` と同じ）
            let mut prev_dc = 0;
            let writer = &mut self.writer;
            for_each_block::<_, OP>(
                image,
                &self.components,
                max_sampling,
                self.chroma_subsampling_method,
                q_tables,
                Some(i),
                |_, _, block| {
                    writer.write_block(block, prev_dc, dc_table, ac_table)?;
                    prev_dc = block.data[0];
                    Ok(())
                },
            )?;

            self.writer.finalize_bit_buffer()?;
        }

        Ok(())
    }

    /// 全成分の係数ブロックを作り、シンボル列にして積む（上限を超えたら頻度だけを数える）
    fn collect_symbols<I: ImageBuffer, OP: Operations>(
        &mut self,
        image: &I,
        q_tables: &[QuantizationTable; 2],
    ) -> Result<Symbols, EncodingError> {
        let mut symbols = Symbols::new(self.components.len(), self.symbol_limit);
        let mut prev_dc = [0i16; 4];

        for_each_block::<_, OP>(
            image,
            &self.components,
            self.get_max_sampling_size(),
            self.chroma_subsampling_method,
            q_tables,
            None,
            |i, component, block| {
                symbols.push_block(
                    i,
                    usize::from(component.dc_huffman_table),
                    usize::from(component.ac_huffman_table),
                    block,
                    prev_dc[i],
                );
                prev_dc[i] = block.data[0];
                Ok(())
            },
        )?;

        Ok(symbols)
    }
}

/// 帯ごとに `encode_blocks` と同じ係数ブロックを作り、作った順に `f(成分の番号, 成分, ブロック)` へ渡す。
/// `only` が `Some(i)` なら、成分 `i` の行だけを `fill_buffer` で埋め、その成分のブロックだけを作る。
/// 行バッファは帯 1 本ぶん（`only` なら 1 成分ぶん）だけ持つ
fn for_each_block<I: ImageBuffer, OP: Operations>(
    image: &I,
    components: &[Component],
    (max_h_sampling, max_v_sampling): (usize, usize),
    chroma_subsampling_method: ChromaSubsamplingMethod,
    q_tables: &[QuantizationTable; 2],
    only: Option<usize>,
    mut f: impl FnMut(usize, &Component, &AlignedBlock) -> Result<(), EncodingError>,
) -> Result<(), EncodingError> {
    let width = usize::from(image.width());
    let height = usize::from(image.height());

    // 行バッファの幅は MCU の倍数に広げる（`encode_blocks` の `buffer_width` と同じ）
    let buffer_width = width.div_ceil(8 * max_h_sampling) * max_h_sampling * 8;
    let band_height = 8 * max_v_sampling;

    let mut row: [Vec<u8>; 4] = Default::default();
    for (i, r) in row.iter_mut().enumerate().take(components.len()) {
        if only.is_none_or(|o| o == i) {
            *r = Vec::with_capacity(buffer_width * band_height);
        }
    }

    // ブロック数の基準は MCU の倍数にしない輝度のブロック数（`encode_blocks` の 2 つ目の `num_cols`・`num_rows`）
    let num_cols = width.div_ceil(8);
    let num_rows = height.div_ceil(8);

    for band in 0..height.div_ceil(band_height) {
        for r in &mut row {
            r.clear();
        }

        for y in 0..band_height {
            let y = (band * band_height + y).min(height - 1) as u16;

            match only {
                Some(i) => image.fill_buffer(y, i, &mut row[i]),
                None => image.fill_buffers(y, &mut row),
            }

            for _ in width..buffer_width {
                for channel in &mut row {
                    if !channel.is_empty() {
                        channel.push(channel[channel.len() - 1]);
                    }
                }
            }
        }

        for (i, component) in components.iter().enumerate() {
            if only.is_some_and(|o| o != i) {
                continue;
            }

            let h_scale = max_h_sampling / usize::from(component.horizontal_sampling_factor);
            let v_scale = max_v_sampling / usize::from(component.vertical_sampling_factor);
            debug_assert_eq!(
                max_v_sampling % v_scale,
                0,
                "帯にブロック行が整数個入らない"
            );

            let cols = num_cols.div_ceil(h_scale);
            let rows = num_rows.div_ceil(v_scale);

            let average = chroma_subsampling_method == ChromaSubsamplingMethod::Average
                && (h_scale > 1 || v_scale > 1);

            // この帯に入るブロック行。最後の帯では `rows` を超える行を作らない
            let rows_per_band = max_v_sampling / v_scale;
            let first = band * rows_per_band;

            for block_y in first..(first + rows_per_band).min(rows) {
                let by = (block_y - first) * 8 * v_scale;

                for block_x in 0..cols {
                    let bx = block_x * 8 * h_scale;
                    let mut block = if average {
                        get_block_averaged(&row[i], bx, by, h_scale, v_scale, buffer_width)
                    } else {
                        get_block(&row[i], bx, by, h_scale, v_scale, buffer_width)
                    };

                    OP::fdct(&mut block);

                    let mut q_block = AlignedBlock::default();

                    OP::quantize_block(
                        &block,
                        &mut q_block,
                        &q_tables[usize::from(component.quantization_table)],
                    );

                    f(i, component, &q_block)?;
                }
            }
        }
    }

    Ok(())
}
