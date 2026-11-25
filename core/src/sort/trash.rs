//! 上書きになる古い版を OS のゴミ箱へ送る（spec §6.4）
//!
//! - Linux（freedesktop）: `trash` はゴミ箱のフォルダーへ rename し、送れなければ `Err` を返す。完全には削除しない
//! - Windows: ごみ箱の無いドライブで `trash::delete` が失敗するのか完全に削除するのか分からないので、
//!   そのフォルダーで初めて上書きする前に、捨ててよい探り用のファイルを送ってごみ箱に入ったかを確かめる
//! - macOS は確かめていない
//!
//! `trash` は Linux で `getmntent` を複数のスレッドから同時に呼ぶと未定義動作になりうると注意しているので、
//! ゴミ箱の操作はプロセス全体で 1 つずつにする（[`TRASH_LOCK`]）。

use super::transfer::Discard;
use anyhow::{Context, Result};
use std::path::Path;
use std::sync::{Mutex, MutexGuard};

/// `trash` の呼び出しをすべて直列にする
static TRASH_LOCK: Mutex<()> = Mutex::new(());

fn trash_lock() -> MutexGuard<'static, ()> {
    // 守っているのは呼び出しの順序だけで、壊れうる中身は無い
    TRASH_LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

/// [`Discard`] の OS 実装
#[derive(Default)]
pub(crate) struct OsTrash {
    /// フォルダーごとの確認の結果（この実行の間だけ覚える）
    #[cfg(windows)]
    checked: Mutex<std::collections::HashMap<std::path::PathBuf, Result<(), String>>>,
}

impl Discard for OsTrash {
    #[cfg(windows)]
    fn check_folder(&self, dir: &Path) -> Result<()> {
        let mut checked = self.checked.lock().unwrap_or_else(|e| e.into_inner());
        checked
            .entry(dir.to_path_buf())
            .or_insert_with(|| probe(dir).map_err(|e| format!("{e:#}")))
            .clone()
            .map_err(anyhow::Error::msg)
    }

    #[cfg(not(windows))]
    fn check_folder(&self, _dir: &Path) -> Result<()> {
        Ok(())
    }

    fn discard(&self, path: &Path) -> Result<()> {
        let _guard = trash_lock();
        trash::delete(path)
            .with_context(|| format!("Failed to send {} to the trash", path.display()))
    }
}

#[cfg(windows)]
const PROBE_NAME: &str = ".picture-tool-trash-probe";

/// `dir` に探り用のファイルを作ってごみ箱へ送り、ごみ箱に入ったなら消して `Ok`
#[cfg(windows)]
fn probe(dir: &Path) -> Result<()> {
    let unavailable = || anyhow::anyhow!("the Recycle Bin is not available in {}", dir.display());
    let probe = dir.join(PROBE_NAME);
    std::fs::write(&probe, b"").with_context(|| format!("Failed to create {}", probe.display()))?;
    let _guard = trash_lock();
    if trash::delete(&probe).is_err() {
        // ごみ箱へ送れなかった探り用のファイルは、残っていれば消す
        let _ = std::fs::remove_file(&probe);
        return Err(unavailable());
    }
    let want = comparable(dir);
    let found: Vec<_> = trash::os_limited::list()
        .map_err(|_| unavailable())?
        .into_iter()
        .filter(|item| item.name == PROBE_NAME && comparable(&item.original_parent) == want)
        .collect();
    if found.is_empty() {
        return Err(unavailable());
    }
    // 探り用のファイルは空で、消せなくても利用者の写真には関わらない
    let _ = trash::os_limited::purge_all(&found);
    Ok(())
}

/// ごみ箱が返す元の場所と比べるため、`\\?\` を外して小文字にする
#[cfg(windows)]
fn comparable(path: &Path) -> String {
    let text = path.to_string_lossy();
    let text = text.strip_prefix(r"\\?\").unwrap_or(&text);
    text.trim_end_matches('\\').to_lowercase()
}
