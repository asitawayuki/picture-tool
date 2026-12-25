//! 撮影日での振り分け（受け箱の JPEG XL を `root/yymmdd/` へ移し、配布用の JPEG を `yymmdd/jpeg/` に置く）
//!
//! この段階は**計画**で、受け箱とルートを読むだけ。画素は読まず、何も書かない。
//! 1 枚が読めなくても全体は止めず、その 1 枚を [`SortAction::Keep`] にして次へ進む
//! （`Err` は受け箱・ルートの指定が不正なときだけ）。
//!
//! 規則の値: 区切り時刻の既定 4（0〜23。0 は暦どおり）、品質の既定 90（1〜100）、フォルダー名 `yymmdd`、
//! JPEG のサブフォルダー名 `jpeg`、JPEG の拡張子 `.jpg`、対象は受け箱の直下の `.jxl`、
//! 対の JPEG は同じ名前の `.jpg` / `.jpeg`（どちらも大文字小文字を区別しない）。
//! 名前の衝突も大文字小文字を区別せずに判定する。

mod date;
mod jpeg;
mod lock;
mod run;
mod scan;
mod transfer;
mod trash;
/// 計測用の入り口（`lib.rs` の `write_distribution_jpeg_for_measure`）
pub(crate) use jpeg::write_distribution_jpeg;
pub use run::{KeptPhoto, MovedPhoto, SortReport, execute_sort};
pub(crate) use scan::JPEG_DIR;
#[cfg(test)]
pub(crate) mod test_jxl;

use crate::FileStamp;
use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub struct SortConfig {
    /// この時刻より前の撮影は前日のフォルダーへ入れる（0〜23）
    pub cutoff_hour: u8,
    /// 配布用 JPEG の品質（1〜100）
    pub quality: u8,
}

impl Default for SortConfig {
    fn default() -> Self {
        Self {
            cutoff_hour: 4,
            quality: 90,
        }
    }
}

pub fn validate_sort_config(config: &SortConfig) -> Result<()> {
    if config.cutoff_hour > 23 {
        bail!("Cutoff hour must be between 0 and 23");
    }
    if config.quality == 0 || config.quality > 100 {
        bail!("Quality must be between 1 and 100");
    }
    Ok(())
}

/// 実在するディレクトリに canonicalize し、同じ・入れ子なら Err。戻り値は (inbox, root) の実体
pub fn validate_sort_folders(inbox: &Path, root: &Path) -> Result<(PathBuf, PathBuf)> {
    let canon = |p: &Path| {
        let real = p
            .canonicalize()
            .with_context(|| format!("Folder does not exist: {}", p.display()))?;
        if !real.is_dir() {
            bail!("Not a folder: {}", p.display());
        }
        Ok(real)
    };
    let (inbox, root) = (canon(inbox)?, canon(root)?);
    if inbox.starts_with(&root) || root.starts_with(&inbox) {
        bail!("Inbox and root must not be the same folder or inside each other");
    }
    Ok((inbox, root))
}

#[derive(Debug, Clone, Serialize)]
pub struct SortPlan {
    pub inbox: PathBuf,
    pub root: PathBuf,
    pub items: Vec<SortItem>,
    /// 同じ名前の JPEG XL が受け箱に無い JPEG（名前順）。動かさずに残す
    pub orphan_jpegs: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SortItem {
    /// 表示用（`to_string_lossy`）
    pub jxl_name: String,
    pub paired_jpeg_name: Option<String>,
    /// `2026-11-23 23:41:00`
    pub taken_at: Option<String>,
    pub action: SortAction,
    /// 対の JPEG の書き出しが JPEG XL より 1 時間を超えて前（前の書き出しの残りで、現像が古いかもしれない）。
    /// 写真の中の日時で比べ、比べられなければ偽
    pub stale_pair: bool,
    /// 上書きすると、行き先の古い版にだけ付いている★・タイトル・コメントが外れる
    pub drops_metadata: bool,
    #[serde(skip)]
    pub(crate) jxl_path: PathBuf,
    #[serde(skip)]
    pub(crate) paired_jpeg_path: Option<PathBuf>,
    /// 計画で読む前の印。実行がこれと違うファイルを移したり消したりしない
    #[serde(skip)]
    pub(crate) jxl_stamp: Option<FileStamp>,
    #[serde(skip)]
    pub(crate) paired_jpeg_stamp: Option<FileStamp>,
    /// 切れていないかを箱の長さから判定できない。対の JPEG があっても、移す前にデコードして確かめる
    #[serde(skip)]
    pub(crate) needs_decode_check: bool,
}

/// 表示用の値だけを持つ項目。**境界の契約テスト（GUI）が代表値を作るためだけのもの**で、
/// 配布物には入らない（feature `fixtures`。GUI の dev-dependency だけが有効にする）。
/// パスは空なので、これを詰めた計画を [`execute_sort`] に渡しても受け箱の写真には触れない
#[cfg(feature = "fixtures")]
impl SortItem {
    pub fn fixture(
        jxl_name: &str,
        paired_jpeg_name: Option<&str>,
        taken_at: Option<&str>,
        action: SortAction,
    ) -> Self {
        Self {
            jxl_name: jxl_name.to_string(),
            paired_jpeg_name: paired_jpeg_name.map(str::to_string),
            taken_at: taken_at.map(str::to_string),
            action,
            stale_pair: false,
            drops_metadata: false,
            jxl_path: PathBuf::new(),
            paired_jpeg_path: None,
            jxl_stamp: None,
            paired_jpeg_stamp: None,
            needs_decode_check: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SortAction {
    Move {
        folder: String,
        jpeg: JpegSource,
        overwrite: bool,
    },
    Keep {
        reason: KeepReason,
    },
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum JpegSource {
    Paired,
    Generate,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum KeepReason {
    NoCaptureDate,
    Unreadable {
        message: String,
    },
    AmbiguousPair {
        candidates: Vec<String>,
    },
    HdrWithoutPair,
    NameCollision {
        others: Vec<String>,
    },
    OverwriteNotApproved,
    TrashUnavailable {
        message: String,
    },
    /// 計画の後に、受け箱の写真か対の JPEG が書き直された
    ChangedAfterPlan,
    Failed {
        message: String,
    },
}

/// 受け箱を読んで、写真ごとの行き先・JPEG の用意の仕方・状態を決める
pub fn plan_sort(inbox: &Path, root: &Path, config: &SortConfig) -> Result<SortPlan> {
    validate_sort_config(config)?;
    let (inbox, root) = validate_sort_folders(inbox, root)?;
    let (items, orphan_jpegs) = scan::build_items(&inbox, &root, config)?;
    Ok(SortPlan {
        inbox,
        root,
        items,
        orphan_jpegs,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_out_of_range_is_rejected() {
        let ok = SortConfig::default();
        assert_eq!(
            ok,
            SortConfig {
                cutoff_hour: 4,
                quality: 90
            }
        );
        assert!(validate_sort_config(&ok).is_ok());
        for (config, text) in [
            (
                SortConfig {
                    cutoff_hour: 24,
                    ..ok
                },
                "Cutoff hour must be between 0 and 23",
            ),
            (
                SortConfig { quality: 0, ..ok },
                "Quality must be between 1 and 100",
            ),
            (
                SortConfig { quality: 101, ..ok },
                "Quality must be between 1 and 100",
            ),
        ] {
            let err = validate_sort_config(&config).unwrap_err();
            assert_eq!(err.to_string(), text);
        }
        // 境界は有効
        assert!(
            validate_sort_config(&SortConfig {
                cutoff_hour: 0,
                quality: 1
            })
            .is_ok()
        );
        assert!(
            validate_sort_config(&SortConfig {
                cutoff_hour: 23,
                quality: 100
            })
            .is_ok()
        );
    }

    #[test]
    fn the_inbox_and_root_must_not_nest() {
        let dir = tempfile::tempdir().unwrap();
        let outer = dir.path().join("outer");
        let inner = outer.join("inner");
        let other = dir.path().join("other");
        for p in [&inner, &other] {
            std::fs::create_dir_all(p).unwrap();
        }
        // 前提: 互いに無関係な 2 つなら通る
        assert!(validate_sort_folders(&outer, &other).is_ok());
        let text = "Inbox and root must not be the same folder or inside each other";
        for (a, b) in [(&outer, &outer), (&outer, &inner), (&inner, &outer)] {
            assert_eq!(validate_sort_folders(a, b).unwrap_err().to_string(), text);
        }
        // 同じフォルダーを別の綴りで指しても同じ扱い
        let dotted = outer.join("inner").join("..");
        assert_eq!(
            validate_sort_folders(&dotted, &outer)
                .unwrap_err()
                .to_string(),
            text
        );
    }

    #[test]
    fn missing_folders_are_errors() {
        let dir = tempfile::tempdir().unwrap();
        assert!(validate_sort_folders(&dir.path().join("none"), dir.path()).is_err());
    }
}
