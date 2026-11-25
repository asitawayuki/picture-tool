//! JPEG XL が HDR（PQ / HLG）かどうかを、ヘッダだけ読んで判定する
//!
//! 画素は読まない。コンテナはこちらで剥がし、jxl-oxide には素のコードストリームだけを渡す
//! （理由は `super::jxl` と `super::jxl_decoder`）。

use super::{JXL_CODESTREAM, guarded, jxl};
use anyhow::{Result, anyhow, ensure};
use jxl_oxide::JxlImage;
use std::fs::File;
use std::io::{BufReader, Cursor, Read};
use std::path::Path;

/// 色の記述（enum）の伝達関数が PQ / HLG なら `true`。壊れている・JPEG XL でないときは `Err`
// Task 4（sort::scan）から呼ぶまで本番コードに使い手がない
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn jxl_is_hdr(path: &Path) -> Result<bool> {
    guarded(|| {
        let mut codestream = jxl::Codestream::new(BufReader::new(File::open(path)?))?;
        let mut signature = [0u8; 2];
        codestream.read_exact(&mut signature)?;
        ensure!(
            signature == JXL_CODESTREAM,
            "JPEG XL container does not hold a bare codestream"
        );
        let image = JxlImage::builder()
            .pool(jxl_oxide::JxlThreadPool::none())
            .read(Cursor::new(signature).chain(codestream))
            .map_err(|e| anyhow!("{e}"))?;
        Ok(image.hdr_type().is_some())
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
