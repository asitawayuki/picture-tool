use crate::security::WritableRoots;
use picture_tool_core::ExifFramePreviewSource;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

/// 写真の同一性。更新日時が取れない環境ではサイズだけで見分ける
pub type PreviewSourceKey = (PathBuf, Option<SystemTime>, u64);

/// 直近にプレビューした 1 枚の下地（`render_exif_frame_preview`）。
/// フレームの設定を触るたびに写真をデコードし直さないためのもの。
/// `spawn_blocking` へ持ち出すので `Arc` で包む
pub type PreviewSourceCache = Arc<Mutex<Option<(PreviewSourceKey, Arc<ExifFramePreviewSource>)>>>;

pub struct ProcessingState {
    pub cancel_flag: Arc<AtomicBool>,
    pub preview_source: PreviewSourceCache,
    /// **変換の出力先**として、ネイティブダイアログで選ばれたフォルダー
    /// （`pick_output_folder`）。起動時は空で、前にダイアログで選ばれて Rust 側が保存した
    /// 1 つだけを `load_convert_settings` が戻す
    pub writable_roots: WritableRoots,
    /// **メタデータ編集**として、ネイティブダイアログで承認されたフォルダー
    /// （`grant_metadata_editing`）。
    ///
    /// `writable_roots` と**分けてある**。出力先の選択ダイアログは
    /// 「出力先フォルダーを選択」としか言っておらず、既存写真の書き換えについては
    /// 一言も触れていない。集合を共有すると、出力先に自分の写真フォルダーを選んだ
    /// だけで、そのフォルダー配下の全 JPEG・JPEG XL のメタデータが追加の同意なしに
    /// 書き換え可能になってしまう（それぞれのダイアログが承認したことだけを承認する）。
    pub metadata_roots: WritableRoots,
    /// メタデータの下書き、またはフレームの下書きに未保存の変更があるか。
    /// フロントが `set_unsaved_state` で更新し、終了時の確認だけがこれを読む
    pub unsaved: AtomicBool,
    /// 終了確認のダイアログを表示中か。
    /// **表示中にもう一度 `CloseRequested` が来うる**ので抑止に使う（刷新 spec §3-4）
    pub close_prompt_open: AtomicBool,
    /// 変換（`process_images`）か振り分け（`run_sort`）が実行中か。**両者で 1 本を共有する**
    /// （同時に走らせない。spec §8）。取るのは [`BusyGuard::acquire`] だけ
    pub busy: AtomicBool,
    /// 振り分けの取り消し。変換の `cancel_flag` とは**分けてある** ── `process_images` は
    /// 開始時に `cancel_flag` を戻すので、共有すると互いの取り消しが消えたり伝わったりする
    pub sort_cancel: Arc<AtomicBool>,
    /// 直前の変換の出力先。`open_output_folder` はここだけを開く
    pub last_output: Mutex<Option<PathBuf>>,
}

impl ProcessingState {
    pub fn new() -> Self {
        Self {
            cancel_flag: Arc::new(AtomicBool::new(false)),
            preview_source: PreviewSourceCache::default(),
            writable_roots: WritableRoots::default(),
            metadata_roots: WritableRoots::default(),
            unsaved: AtomicBool::new(false),
            close_prompt_open: AtomicBool::new(false),
            busy: AtomicBool::new(false),
            sort_cancel: Arc::new(AtomicBool::new(false)),
            last_output: Mutex::new(None),
        }
    }
}

/// ウィンドウを閉じる前の確認（OS のダイアログの題・本文・閉じるボタン）。要らなければ `None`
pub fn close_prompt(busy: bool, unsaved: bool) -> Option<(&'static str, String, &'static str)> {
    let mut lost = Vec::new();
    if busy {
        lost.push(
            "変換または振り分けの途中です。\n終了すると、処理中の写真が終わったところで止め、残りは処理しません。",
        );
    }
    if unsaved {
        lost.push("保存していない変更があります。\n閉じると失われます。");
    }
    let (title, close_label) = match (busy, unsaved) {
        (false, false) => return None,
        (false, true) => ("保存せずに終了しますか？", "保存せずに終了"),
        (true, _) => ("途中で終了しますか？", "止めて終了"),
    };
    Some((title, lost.join("\n\n"), close_label))
}

/// `busy` を必ず降ろす RAII ガード（`main.rs` の `PromptGuard` と同じ形）。
/// 実行の途中で `?` で抜けても panic で巻き戻っても `Drop` で戻る。
/// **戻していないと、以後は変換も振り分けも再起動するまで始められなくなる**
pub struct BusyGuard<'a>(&'a AtomicBool);

impl<'a> BusyGuard<'a> {
    /// 空いていれば取る。誰かが持っていれば `Err`（待たない）
    pub fn acquire(busy: &'a AtomicBool) -> Result<Self, String> {
        busy.compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .map(|_| Self(busy))
            .map_err(|_| "変換または振り分けを実行中です".to_string())
    }
}

impl Drop for BusyGuard<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

impl Default for ProcessingState {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closing_asks_only_when_something_would_be_lost() {
        assert_eq!(close_prompt(false, false), None);
        let body = |busy, unsaved| close_prompt(busy, unsaved).unwrap().1;
        assert!(body(false, true).contains("保存していない変更"));
        assert!(!body(false, true).contains("途中"));
        assert!(body(true, false).contains("途中"));
        assert!(!body(true, false).contains("保存していない変更"));
        assert!(
            body(true, true).contains("途中") && body(true, true).contains("保存していない変更")
        );
    }

    /// 変換と振り分けは同時に走らせない（spec §8）。片方が持っている間はもう片方が取れず、
    /// 終われば（ガードを落とせば）また取れる。**panic で巻き戻っても戻る** ──
    /// 戻らないと、以後は変換も振り分けもアプリを再起動するまで始められなくなる
    #[test]
    fn busy_rejects_a_second_job_and_is_released_on_drop() {
        let state = ProcessingState::new();

        let first = BusyGuard::acquire(&state.busy).expect("空いていれば取れる");
        let second = BusyGuard::acquire(&state.busy);
        assert_eq!(
            second.err().as_deref(),
            Some("変換または振り分けを実行中です"),
            "持っている間は 2 回目を拒否する"
        );

        drop(first);
        let again = BusyGuard::acquire(&state.busy);
        assert!(again.is_ok(), "落とした後は取れる");
        drop(again);

        let unwound = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _guard = BusyGuard::acquire(&state.busy).unwrap();
            panic!("実行中に panic した");
        }));
        // 前提条件: 本当に panic で抜けている（正常に抜けたのではない）
        assert!(unwound.is_err());
        assert!(
            BusyGuard::acquire(&state.busy).is_ok(),
            "panic で巻き戻った後も取れる"
        );
    }
}
