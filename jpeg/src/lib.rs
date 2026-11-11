//! # picture-tool-jpeg
//!
//! 取り込み元: vstroebel/jpeg-encoder 0.7.1（crates.io）。
//! 設計と理由: docs/superpowers/specs/2026-10-28-jpeg-encode-memory-design.md の「1. エンコーダ / 置き場所」。
//!
//! 上流から変えた点:
//! - `avx2` モジュールと `simd`・`benchmark` feature を削った（`simd` は有効にしない）
//! - `RgbImage` を常に公開した（上流では `benchmark` feature の下）
//! - `lib.rs` の `jpeg_decoder` を使う単体テストを削った（出力の比較は `jpeg/tests/matches_upstream.rs`）
//! - 表を最適化する非プログレッシブ・YCbCr・リスタートなしの経路を、帯ごとにシンボル列を作る
//!   `optimized.rs` に替えた（`encode_image_internal` の分岐。出力は同じで、全画像の行バッファと
//!   係数ブロックを持たない）
//! - 経過を返す `Encoder::encode_image_with_report`・`Encoder::encode_with_report` と `EncodeReport` を足した
//!   （`encode_image`・`encode` はこれらを呼ぶ）
//! - シンボル列の上限 `Encoder::set_symbol_limit`（既定は上限なし）を足した。超えると 2 パスに切り替える（出力は同じ）
//! - 上流の `writer.rs` の `write_bits` に `#[inline(always)]` を足した（2 パスの写真の速さのため。出力は同じ）
//! - `impl ImageBuffer for &T` と、1 成分ぶんの行を作る `ImageBuffer::fill_buffer`（既定の実装つき。
//!   `RgbImage`・`RgbaImage`・`BgrImage`・`BgraImage` は書く成分だけを足すよう上書き）を足した
//!
//! 以下は上流のドキュメント。
//!
//! # JPEG encoder
//!
//! ## Using the encoder
//! ```no_run
//! # use picture_tool_jpeg::EncodingError;
//! # pub fn main() -> Result<(), EncodingError> {
//! use picture_tool_jpeg::{Encoder, ColorType};
//!
//! // An array with 4 pixels in RGB format.
//! let data = [
//!     255,0,0,
//!     0,255,0,
//!     0,0,255,
//!     255,255,255,
//! ];
//!
//! // Create new encoder that writes to a file with maximum quality (100)
//! let mut encoder = Encoder::new_file("some.jpeg", 100)?;
//!
//! // Encode the data with dimension 2x2
//! encoder.encode(&data, 2, 2, ColorType::Rgb)?;
//! # Ok(())
//! # }

#![no_std]
#![forbid(unsafe_code)]

#[cfg(feature = "std")]
extern crate std;

extern crate alloc;
extern crate core;

mod encoder;
mod error;
mod fdct;
mod huffman;
mod image_buffer;
mod marker;
mod quantization;
mod writer;

pub use encoder::{
    ChromaSubsamplingMethod, ColorType, EncodeReport, Encoder, JpegColorType, SamplingFactor,
};
pub use error::EncodingError;
pub use image_buffer::{ImageBuffer, RgbImage, cmyk_to_ycck, rgb_to_ycbcr};
pub use quantization::QuantizationTableType;
pub use writer::{JfifWrite, PixelDensity, PixelDensityUnit};
