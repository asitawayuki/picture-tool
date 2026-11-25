//! 実物の JPEG XL の箱・メタデータ・色の記述を調べる（撮影日での振り分けの前提の確認用）。
//!
//! 使い方: `cargo run --release -p picture-tool-core --example jxl_inspect -- <file.jxl>...`
//!
//! 箱の列挙は `core/src/decode/isobmff.rs` と同じ規則（size 0 は末尾まで、size 1 は 64 ビット長）。
//! example は crate の非公開 API を呼べないので、同じ規則をここに書いている。

use exif::{Context, In, Reader, Tag};
use jxl_oxide::image::BitDepth;
use jxl_oxide::{AuxBoxData, JxlImage, color::ColourEncoding};
use std::io::Read;

/// `output_exif::MAX_EXIF_TIFF_LEN`（非公開なので値を写す）
const MAX_EXIF_TIFF_LEN: usize = 65_527;
/// APP1 の上限 65,533 − XMP 識別子 29
const MAX_XMP_LEN: usize = 65_504;

fn main() {
    for path in std::env::args().skip(1) {
        println!("=== {path}");
        if let Err(e) = inspect(&path) {
            println!("  ERROR: {e:#}");
        }
    }
}

fn inspect(path: &str) -> anyhow::Result<()> {
    let data = std::fs::read(path)?;
    println!("  file_len: {}", data.len());
    list_boxes(&data);

    let image = JxlImage::builder()
        .read(&data[..])
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    exif_info(&image);
    xmp_info(&image);
    colour_info(&image);
    Ok(())
}

fn list_boxes(data: &[u8]) {
    let mut pos = 0usize;
    let mut sum = 0u64;
    let mut zero_len = false;
    let mut n = 0;
    while pos + 8 <= data.len() {
        let size = u32::from_be_bytes(data[pos..pos + 4].try_into().unwrap());
        let kind = &data[pos + 4..pos + 8];
        let (total, header) = match size {
            0 => {
                zero_len = true;
                ((data.len() - pos) as u64, 8usize)
            }
            1 => {
                let Some(large) = data.get(pos + 8..pos + 16) else {
                    println!("  box[{n}] {} truncated large header", show(kind));
                    return;
                };
                (u64::from_be_bytes(large.try_into().unwrap()), 16)
            }
            s => (u64::from(s), 8),
        };
        let body_len = total.saturating_sub(header as u64);
        let body_start = pos + header;
        let body_end = (body_start as u64 + body_len).min(data.len() as u64) as usize;
        let body = &data[body_start.min(data.len())..body_end];
        let mut note = String::new();
        if kind == b"brob" && body.len() >= 4 {
            let mut out = Vec::new();
            let r = brotli_decompressor::Decompressor::new(&body[4..], 4096)
                .take(64 << 20)
                .read_to_end(&mut out);
            note = format!(
                " inner={} decompressed_len={}{}",
                show(&body[..4]),
                out.len(),
                if r.is_err() {
                    " (decompress error)"
                } else {
                    ""
                }
            );
        }
        println!(
            "  box[{n}] {} header={header} body_len={body_len} size_field={size}{}{note}",
            show(kind),
            if size == 0 { " (to EOF)" } else { "" }
        );
        sum += total;
        n += 1;
        pos = pos.saturating_add(total as usize);
        if total == 0 || size == 0 {
            break;
        }
    }
    if pos < data.len() && pos + 8 > data.len() {
        println!(
            "  trailing {} bytes (smaller than a header)",
            data.len() - pos
        );
    }
    println!(
        "  boxes_total: {sum} file_len: {} match={} zero_len_box={zero_len}",
        data.len(),
        sum == data.len() as u64
    );
}

fn show(kind: &[u8]) -> String {
    String::from_utf8_lossy(kind).into_owned()
}

fn exif_info(image: &JxlImage) {
    match image.aux_boxes().first_exif() {
        Ok(AuxBoxData::Data(raw)) => {
            let payload = raw.payload();
            let off = raw.tiff_header_offset() as usize;
            let tiff = payload.get(off..).unwrap_or_default();
            println!(
                "  exif: present tiff_header_offset={off} tiff_len={} (<= {MAX_EXIF_TIFF_LEN}: {})",
                tiff.len(),
                tiff.len() <= MAX_EXIF_TIFF_LEN
            );
            match Reader::new().read_raw(tiff.to_vec()) {
                Ok(exif) => {
                    let get = |tag| {
                        exif.get_field(tag, In::PRIMARY)
                            .map(|f| f.display_value().to_string())
                    };
                    println!("  DateTimeOriginal: {:?}", get(Tag::DateTimeOriginal));
                    println!("  DateTime: {:?}", get(Tag::DateTime));
                    println!("  OffsetTimeOriginal: {:?}", get(Tag::OffsetTimeOriginal));
                    let maker = exif.get_field(Tag::MakerNote, In::PRIMARY);
                    println!(
                        "  MakerNote: {}",
                        match maker {
                            Some(f) => format!(
                                "present len={}",
                                match &f.value {
                                    exif::Value::Undefined(v, _) => v.len(),
                                    _ => 0,
                                }
                            ),
                            None => "absent".into(),
                        }
                    );
                    let gps = exif.fields().filter(|f| f.tag.0 == Context::Gps).count();
                    println!(
                        "  GPS: {}",
                        if gps > 0 {
                            format!("present ({gps} fields)")
                        } else {
                            "absent".into()
                        }
                    );
                }
                Err(e) => println!("  exif parse error: {e}"),
            }
        }
        Ok(AuxBoxData::NotFound) => println!("  exif: absent"),
        Ok(AuxBoxData::Decoding) => println!("  exif: still decoding"),
        Err(e) => println!("  exif: error {e}"),
    }
}

fn xmp_info(image: &JxlImage) {
    match image.aux_boxes().first_xml() {
        AuxBoxData::Data(xml) => println!(
            "  xmp: present len={} (<= {MAX_XMP_LEN}: {}) contains_crs={}",
            xml.len(),
            xml.len() <= MAX_XMP_LEN,
            xml.windows(4).any(|w| w == b"crs:")
        ),
        AuxBoxData::NotFound => println!("  xmp: absent"),
        AuxBoxData::Decoding => println!("  xmp: still decoding"),
    }
}

fn colour_info(image: &JxlImage) {
    let h = image.image_header();
    let m = &h.metadata;
    match &m.colour_encoding {
        ColourEncoding::Enum(e) => println!(
            "  colour_encoding: enum space={:?} primaries={:?} white_point={:?} tf={:?} intent={:?}",
            e.colour_space, e.primaries, e.white_point, e.tf, e.rendering_intent
        ),
        ColourEncoding::IccProfile(space) => println!(
            "  colour_encoding: ICC space={:?} icc_len={}",
            space,
            image.original_icc().map_or(0, <[u8]>::len)
        ),
    }
    println!("  hdr_type: {:?}", image.hdr_type());
    println!("  intensity_target: {}", m.tone_mapping.intensity_target);
    println!("  min_nits: {}", m.tone_mapping.min_nits);
    match m.bit_depth {
        BitDepth::IntegerSample { bits_per_sample } => {
            println!("  bit_depth: integer {bits_per_sample}")
        }
        BitDepth::FloatSample {
            bits_per_sample,
            exp_bits,
        } => {
            println!("  bit_depth: float {bits_per_sample} (exp_bits {exp_bits})")
        }
    }
    println!("  xyb_encoded: {}", m.xyb_encoded);
    println!(
        "  size: {}x{} (with orientation {}x{}) orientation={}",
        h.size.width,
        h.size.height,
        image.width(),
        image.height(),
        m.orientation
    );
}
