//! 振り分けを、同じ利用者の中で 1 つずつにする
//!
//! GUI と CLI（または GUI 2 つ）が同じ受け箱を同時に上書きで振り分けると、片方が置いたばかりの新しい版を
//! もう片方が「古い版」としてゴミ箱へ送り、写真がゴミ箱だけに残りうる。GUI の `busy` はプロセスの中しか見ない。
//!
//! ロックファイルは設定フォルダーに置き、写真のフォルダーには何も残さない。**終わっても消さない** ──
//! 消すと、消える前に開いていた側と作り直した側が、別々のファイルを同時にロックできてしまう。
//! ロックは OS が持つので、途中で落ちても次の実行を妨げない。
//! 別の PC から同じ共有フォルダーを振り分けるときは守れない。

use anyhow::{Context, Result, anyhow};
use std::fs::{self, File, TryLockError};
use std::path::Path;

/// 持っている間、ほかの振り分けは始められない。落とすと外れる
#[derive(Debug)]
pub(super) struct SortLock {
    _file: File,
}

impl SortLock {
    pub(super) fn acquire() -> Result<Self> {
        let dir = crate::exif_frame::user_config_dir().context("No config folder to lock in")?;
        Self::acquire_in(&dir)
    }

    fn acquire_in(dir: &Path) -> Result<Self> {
        let path = dir.join("sort.lock");
        fs::create_dir_all(dir).with_context(|| format!("Failed to create {}", dir.display()))?;
        let file = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(&path)
            .with_context(|| format!("Failed to open {}", path.display()))?;
        match file.try_lock() {
            Ok(()) => Ok(Self { _file: file }),
            Err(TryLockError::WouldBlock) => Err(anyhow!(
                "別の振り分けが実行中です（Another sort is running）"
            )),
            Err(TryLockError::Error(e)) => {
                Err(e).with_context(|| format!("Failed to lock {}", path.display()))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_second_sort_is_refused_until_the_first_ends() {
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join("not-created-yet");
        let first = SortLock::acquire_in(&config).unwrap();
        let error = SortLock::acquire_in(&config).unwrap_err();
        assert!(
            error.to_string().contains("別の振り分けが実行中"),
            "{error:#}"
        );
        drop(first);
        SortLock::acquire_in(&config).unwrap();
    }
}
