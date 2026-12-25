//! JPEG XL の色（HDR（PQ / HLG）か・デコードした画素が sRGB か）を、ヘッダだけ読んで判定する
//!
//! 画素は読まない。コンテナはこちらで剥がし、jxl-oxide には素のコードストリームだけを渡す
//! （理由は `super::jxl` と `super::bare_codestream`）。

use super::{SourceColor, bare_codestream, guarded};
use anyhow::{Result, anyhow};
use jxl_oxide::JxlImage;
use jxl_oxide::color::{ColourEncoding, ColourSpace, Primaries, TransferFunction, WhitePoint};
use std::path::Path;

/// 色の記述（enum）の伝達関数が PQ / HLG なら `true`。壊れている・JPEG XL でないときは `Err`
pub(crate) fn jxl_is_hdr(path: &Path) -> Result<bool> {
    guarded(|| Ok(open(path)?.hdr_type().is_some()))
}

fn open(path: &Path) -> Result<JxlImage> {
    JxlImage::builder()
        .pool(jxl_oxide::JxlThreadPool::none())
        .read(bare_codestream(path)?)
        .map_err(|e| anyhow!("{e}"))
}

/// デコードした画素の色。色の記述が ICC なら、画素を表す ICC（jxl-oxide が sRGB で描くものは sRGB）で見る
pub(super) fn jxl_color(path: &Path) -> Result<SourceColor> {
    guarded(|| {
        let image = open(path)?;
        if image.hdr_type().is_some() {
            return Ok(SourceColor::Hdr);
        }
        let srgb = match &image.image_header().metadata.colour_encoding {
            ColourEncoding::Enum(e) => {
                matches!(e.colour_space, ColourSpace::Rgb | ColourSpace::Grey)
                    && matches!(e.white_point, WhitePoint::D65)
                    && matches!(e.primaries, Primaries::Srgb)
                    && matches!(e.tf, TransferFunction::Srgb)
            }
            ColourEncoding::IccProfile(space) => {
                let gray = *space == ColourSpace::Grey;
                // ICC を作れない色の記述では panic しうる。確かめられないだけで、1 枚の失敗にはしない
                guarded(|| Ok(image.rendered_icc()))
                    .is_ok_and(|icc| crate::color::shows_as_srgb(&icc, gray))
            }
        };
        Ok(if srgb {
            SourceColor::Srgb
        } else {
            SourceColor::Other
        })
    })
}

#[cfg(test)]
mod tests {
    use super::super::jxl_is_hdr;
    use std::path::{Path, PathBuf};

    fn fixture(name: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures")
            .join(name)
    }

    // 色の記述（enum）の伝達関数が PQ / HLG のものは HDR
    #[test]
    fn pq_and_hlg_are_detected_as_hdr() {
        for name in ["hdr_pq.jxl", "hdr_hlg.jxl"] {
            assert!(jxl_is_hdr(&fixture(name)).unwrap(), "{name}");
        }
    }

    // sRGB の既存フィクスチャは、素のコードストリーム・コンテナ・分割・入れ子のどれでも HDR ではない。
    // 入れ子（nested）は読み手が拒否するので Err。HDR と誤判定しないことだけを確かめる
    #[test]
    fn sdr_jxl_is_not_hdr() {
        for name in [
            "rotated.jxl",
            "lossy_24mp.jxl",
            "exif_o6.jxl",
            "exif_brob.jxl",
            "split.jxl",
        ] {
            assert!(!jxl_is_hdr(&fixture(name)).unwrap(), "{name}");
        }
        assert!(jxl_is_hdr(&fixture("nested.jxl")).is_err());
    }

    #[test]
    fn a_non_jxl_is_an_error() {
        assert!(jxl_is_hdr(&fixture("over_limit.png")).is_err());
    }
}
