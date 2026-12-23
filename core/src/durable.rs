//! 書いたファイルとフォルダーをディスクへ書き出す
//!
//! 元の写真を消す前に使う。`flush` だけではページキャッシュに載っただけなので、直後の電源断で
//! 新しいほうが空や途中までになり、元と両方を失いうる。

use anyhow::{Context, Result};
use std::fs;
use std::path::Path;

/// 書いた中身をディスクへ書き出す。
///
/// `fs::copy` は権限も写すので、元が読み取り専用ならコピーも読み取り専用になっている。Unix の fsync は
/// 読み取りのハンドルで足りる。Windows の FlushFileBuffers は書き込み権限のハンドルを要るので、
/// 読み取り専用属性を一時的に外す
pub(crate) fn sync_file(path: &Path) -> Result<()> {
    #[cfg(unix)]
    let synced = fs::File::open(path).and_then(|f| f.sync_all());
    #[cfg(not(unix))]
    let synced = (|| {
        let original = fs::metadata(path)?.permissions();
        if original.readonly() {
            let mut writable = original.clone();
            // Unix では誰でも書ける権限になるという警告。ここは Unix では使わない
            #[allow(clippy::permissions_set_readonly_false)]
            writable.set_readonly(false);
            fs::set_permissions(path, writable)?;
        }
        fs::OpenOptions::new()
            .write(true)
            .open(path)
            .and_then(|f| f.sync_all())?;
        if original.readonly() {
            fs::set_permissions(path, original)?;
        }
        Ok::<(), std::io::Error>(())
    })();
    synced.with_context(|| format!("Failed to flush {}", path.display()))
}

/// フォルダーの中の名前の変更（作成・rename）をディスクへ書き出す。
/// Windows ではフォルダーをこの方法で開けないので何もしない
pub(crate) fn sync_dir(dir: &Path) -> Result<()> {
    #[cfg(unix)]
    fs::File::open(dir)
        .and_then(|f| f.sync_all())
        .with_context(|| format!("Failed to flush the folder {}", dir.display()))?;
    #[cfg(not(unix))]
    let _ = dir;
    Ok(())
}
