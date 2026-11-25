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

#[cfg(any(windows, test))]
const PROBE_NAME: &str = ".picture-tool-trash-probe";

/// `dir` に探り用のファイルを作ってごみ箱へ送り、ごみ箱に入ったなら消して `Ok`
#[cfg(windows)]
fn probe(dir: &Path) -> Result<()> {
    let unavailable = || anyhow::anyhow!("the Recycle Bin is not available in {}", dir.display());
    let probe = dir.join(PROBE_NAME);
    std::fs::write(&probe, b"").with_context(|| format!("Failed to create {}", probe.display()))?;
    let _guard = trash_lock();
    // 前回の探り用のファイルが消し損ねて残っていると、今回の delete が完全に削除しても見つかってしまう。
    // 送る前の一覧と比べて、今回ごみ箱に入ったものだけを数える
    let before = match trash::os_limited::list() {
        Ok(before) => before,
        Err(_) => {
            let _ = std::fs::remove_file(&probe);
            return Err(unavailable());
        }
    };
    if trash::delete(&probe).is_err() {
        // ごみ箱へ送れなかった探り用のファイルは、残っていれば消す
        let _ = std::fs::remove_file(&probe);
        return Err(unavailable());
    }
    let after = trash::os_limited::list().map_err(|_| unavailable())?;
    let found = fresh_probes(&before, after, dir);
    if found.is_empty() {
        return Err(unavailable());
    }
    // 探り用のファイルは空で、消せなくても利用者の写真には関わらない
    let _ = trash::os_limited::purge_all(&found);
    Ok(())
}

/// `after` のうち、`dir` から送られた探り用のファイルで、`before` に無かった（今回ごみ箱に入った）もの
#[cfg(any(windows, test))]
fn fresh_probes(
    before: &[trash::TrashItem],
    after: Vec<trash::TrashItem>,
    dir: &Path,
) -> Vec<trash::TrashItem> {
    let want = comparable(dir);
    after
        .into_iter()
        .filter(|item| item.name == PROBE_NAME && comparable(&item.original_parent) == want)
        .filter(|item| !before.iter().any(|old| old.id == item.id))
        .collect()
}

/// ごみ箱が返す元の場所と比べるため、`\\?\` を外して小文字にする
#[cfg(any(windows, test))]
fn comparable(path: &Path) -> String {
    let text = path.to_string_lossy();
    let text = text.strip_prefix(r"\\?\").unwrap_or(&text);
    text.trim_end_matches('\\').to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use trash::TrashItem;

    fn item(id: &str, name: &str, parent: &str) -> TrashItem {
        TrashItem {
            id: id.into(),
            name: name.into(),
            original_parent: PathBuf::from(parent),
            time_deleted: 0,
        }
    }

    fn ids(items: &[TrashItem]) -> Vec<String> {
        items
            .iter()
            .map(|i| i.id.to_string_lossy().into_owned())
            .collect()
    }

    const DIR: &str = r"C:\Photos\261123";

    #[test]
    fn only_a_probe_that_entered_the_trash_now_counts() {
        let stale = item("old", PROBE_NAME, DIR);
        // 前提: 前回の残りも名前と元の親では一致する（id で除かなければ数えてしまう）
        assert_eq!(
            ids(&fresh_probes(&[], vec![stale.clone()], Path::new(DIR))),
            ["old"]
        );

        // 今回の delete が完全に削除した（ごみ箱に増えていない）なら、前回の残りがあっても見つからない
        let after = vec![stale.clone()];
        assert!(fresh_probes(std::slice::from_ref(&stale), after, Path::new(DIR)).is_empty());

        // 今回ごみ箱に入ったものだけを数える。別の名前・別のフォルダーは数えない
        let after = vec![
            stale.clone(),
            item("new", PROBE_NAME, &format!(r"\\?\{}\", DIR.to_lowercase())),
            item("other-name", "a.jxl", DIR),
            item("other-dir", PROBE_NAME, r"C:\Photos\261124"),
        ];
        assert_eq!(ids(&fresh_probes(&[stale], after, Path::new(DIR))), ["new"]);
    }
}
