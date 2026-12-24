//! 計画の実行（spec §6）。専用のプールで写真ごとに [`transfer`] を回し、結果を [`SortReport`] にまとめる
//!
//! 1 枚ごとに ① 取り消しを確認 → ② JPEG を作る写真（`Generate`）だけ寸法を読んで `Work::Sort` を借りる →
//! ③ もう一度取り消しを確認 → ④ 移す、の順（[`crate::process_batch`] と同じ形）。①・③で抜けた写真は
//! `not_started` に入り、受け箱に元のまま残る。進捗のコールバックは ④ を終えた写真ごとに、借りたまま呼ぶ。

use super::transfer::{Discard, Hooks, Outcome, TMP_SUFFIX, transfer};
use super::{JpegSource, KeepReason, SortAction, SortConfig, SortItem, SortPlan};
use crate::budget::{self, estimate::Work, estimate::estimate};
use crate::{ProgressCallback, decode};
use rayon::prelude::*;
use serde::Serialize;
use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

#[derive(Debug, Clone, Serialize, Default)]
pub struct SortReport {
    pub moved: Vec<MovedPhoto>,
    pub kept: Vec<KeptPhoto>,
    /// 取り消しで着手しなかった写真（受け箱に元のまま残る）
    pub not_started: Vec<String>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct MovedPhoto {
    pub jxl_name: String,
    pub folder: String,
    pub jpeg: JpegSource,
    pub overwrote: bool,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct KeptPhoto {
    pub jxl_name: String,
    pub reason: KeepReason,
    pub warnings: Vec<String>,
}

/// 計画を実行する。`overwrite` が偽なら、上書きになる写真を `OverwriteNotApproved` で残して他を進める
/// （CLI の `--overwrite` なし）。古い版は OS のゴミ箱へ送る。
///
/// ほかの振り分けが実行中なら、何もせずに `Err`（[`super::lock`]）。
///
/// **予算待ちで呼び出し元のスレッドが止まることがある**（JPEG を作る写真だけが借りる）。
/// `on_progress` の `total` は移しに着手しうる写真の数（`Move` のうち、上書きを承認されなかったものを除く）
pub fn execute_sort(
    plan: &SortPlan,
    config: &SortConfig,
    overwrite: bool,
    on_progress: Option<ProgressCallback>,
) -> anyhow::Result<SortReport> {
    let _lock = super::lock::SortLock::acquire()?;
    Ok(execute_with(
        plan,
        config,
        overwrite,
        on_progress,
        &super::trash::OsTrash::default(),
        None,
    ))
}

/// 1 枚の結果。`None` は取り消しで着手しなかった
type Done = Option<Outcome>;

/// [`execute_sort`] の本体。ゴミ箱と、プールのスレッド数（`None` で既定。テストだけが指定する）を受け取る
pub(crate) fn execute_with(
    plan: &SortPlan,
    config: &SortConfig,
    overwrite: bool,
    on_progress: Option<ProgressCallback>,
    discard: &dyn Discard,
    threads: Option<usize>,
) -> SortReport {
    // 移しに出す写真の添字。上書きを承認されなかった写真は transfer に渡さない
    // （transfer は計画済みの上書きも「行き先に現れた」失敗として扱うため）
    let to_move: Vec<usize> = plan
        .items
        .iter()
        .enumerate()
        .filter(|(_, item)| match item.action {
            SortAction::Move { overwrite: o, .. } => overwrite || !o,
            SortAction::Keep { .. } => false,
        })
        .map(|(i, _)| i)
        .collect();

    let done: Vec<Done> = match pool(threads) {
        Ok(pool) => {
            let hooks = Hooks {
                discard,
                before: &|_| Ok(()),
            };
            pool.install(|| run_all(plan, config, overwrite, &to_move, &hooks, on_progress))
        }
        // 1 枚も着手していないので、移すはずだった写真はどれも受け箱に元のまま残る
        Err(e) => to_move
            .iter()
            .map(|_| {
                Some(Outcome::Kept {
                    reason: KeepReason::Failed {
                        message: format!("Failed to start the worker pool: {e}"),
                    },
                    warnings: Vec::new(),
                })
            })
            .collect(),
    };
    // 計画で `Move` なのに `None` のままの写真は、上書きを承認されなかったもの
    let mut outcomes: Vec<Option<Done>> = (0..plan.items.len()).map(|_| None).collect();
    for (&i, d) in to_move.iter().zip(done) {
        outcomes[i] = Some(d);
    }

    let mut report = SortReport::default();
    for (item, outcome) in plan.items.iter().zip(outcomes) {
        let kept = |reason, warnings| KeptPhoto {
            jxl_name: item.jxl_name.clone(),
            reason,
            warnings,
        };
        match (&item.action, outcome) {
            (SortAction::Keep { reason }, _) => report.kept.push(kept(reason.clone(), Vec::new())),
            (SortAction::Move { .. }, None) => report
                .kept
                .push(kept(KeepReason::OverwriteNotApproved, Vec::new())),
            (SortAction::Move { .. }, Some(None)) => report.not_started.push(item.jxl_name.clone()),
            (SortAction::Move { folder, jpeg, .. }, Some(Some(outcome))) => match outcome {
                Outcome::Moved {
                    overwrote,
                    warnings,
                } => report.moved.push(MovedPhoto {
                    jxl_name: item.jxl_name.clone(),
                    folder: folder.clone(),
                    jpeg: *jpeg,
                    overwrote,
                    warnings,
                }),
                Outcome::Kept { reason, warnings } => report.kept.push(kept(reason, warnings)),
            },
        }
    }
    report.warnings = leftover_temps(plan);
    report
}

fn pool(threads: Option<usize>) -> Result<rayon::ThreadPool, rayon::ThreadPoolBuildError> {
    let mut builder = rayon::ThreadPoolBuilder::new();
    if let Some(n) = threads {
        builder = builder.num_threads(n);
    }
    builder.build()
}

/// プールの中で `to_move` の写真を移す。戻り値は `to_move` と同じ順
fn run_all(
    plan: &SortPlan,
    config: &SortConfig,
    overwrite: bool,
    to_move: &[usize],
    hooks: &Hooks,
    on_progress: Option<ProgressCallback>,
) -> Vec<Done> {
    let total = to_move.len();
    let cancelled = AtomicBool::new(false);
    let finished = AtomicUsize::new(0);
    to_move
        .par_iter()
        .map(|&i| {
            let item = &plan.items[i];
            if cancelled.load(Ordering::Relaxed) {
                return None;
            }
            let (_lease, outcome) = match borrow(item) {
                Ok((lease, header)) => {
                    if cancelled.load(Ordering::Relaxed) {
                        return None;
                    }
                    let outcome = transfer(
                        item,
                        &plan.root,
                        config.quality,
                        overwrite,
                        header.as_ref(),
                        hooks,
                    );
                    (lease, outcome)
                }
                Err(e) => (
                    None,
                    Outcome::Kept {
                        reason: KeepReason::Failed {
                            message: format!("{e:#}"),
                        },
                        warnings: Vec::new(),
                    },
                ),
            };
            // 借りたまま呼ぶ（予算で直列になっているとき、決めた取り消しが次の写真の③より先に見えるように）
            let current = finished.fetch_add(1, Ordering::SeqCst) + 1;
            if let Some(cb) = &on_progress
                && !cb(current, total, &item.jxl_path)
            {
                cancelled.store(true, Ordering::Relaxed);
            }
            Some(outcome)
        })
        .collect()
}

/// JPEG を作る写真だけ、寸法を読んで予算を借りる。対の JPEG を写すだけの写真は画素を読まないので借りない
fn borrow(
    item: &SortItem,
) -> anyhow::Result<(Option<budget::Lease<'static>>, Option<decode::Header>)> {
    match item.action {
        SortAction::Move {
            jpeg: JpegSource::Generate,
            ..
        } => {
            let header = decode::probe(&item.jxl_path)?;
            let lease = budget::global().acquire(estimate(&header, &Work::Sort))?;
            Ok((Some(lease), Some(header)))
        }
        _ => Ok((None, None)),
    }
}

/// 今回 `Move` だった写真の行き先（`root/<folder>/` と `jpeg/`）に残っている一時ファイル。消さない
fn leftover_temps(plan: &SortPlan) -> Vec<String> {
    let folders: BTreeSet<&str> = plan
        .items
        .iter()
        .filter_map(|item| match &item.action {
            SortAction::Move { folder, .. } => Some(folder.as_str()),
            SortAction::Keep { .. } => None,
        })
        .collect();
    let mut found: Vec<PathBuf> = Vec::new();
    for folder in folders {
        let day = plan.root.join(folder);
        for dir in [day.join(super::scan::JPEG_DIR), day] {
            // 行き先が作られる前に止まった・読めないフォルダーは探すものが無い
            let Ok(entries) = fs::read_dir(&dir) else {
                continue;
            };
            found.extend(
                entries
                    .flatten()
                    .filter(|e| e.file_name().to_string_lossy().ends_with(TMP_SUFFIX))
                    .map(|e| e.path()),
            );
        }
    }
    found.sort();
    found
        .iter()
        .map(|p| format!("Leftover temporary file: {}", p.display()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::super::test_jxl::*;
    use super::super::*;
    use super::*;
    use std::collections::BTreeSet;
    use std::fs;
    use std::sync::atomic::{AtomicUsize, Ordering};

    const DATE: &str = "2026:11:23 23:41:00";
    const DAY: &str = "261123";
    const LEFTOVER: &str = ".picture-tool-tmp";

    struct Dirs {
        _tmp: tempfile::TempDir,
        inbox: PathBuf,
        root: PathBuf,
        trash: PathBuf,
    }

    fn dirs() -> Dirs {
        let tmp = tempfile::tempdir().unwrap();
        let [inbox, root, trash] = ["inbox", "root", "trash"].map(|n| tmp.path().join(n));
        for d in [&inbox, &root, &trash] {
            fs::create_dir_all(d).unwrap();
        }
        Dirs {
            _tmp: tmp,
            inbox,
            root,
            trash,
        }
    }

    fn write(dir: &Path, name: &str, bytes: &[u8]) {
        fs::create_dir_all(dir).unwrap();
        fs::write(dir.join(name), bytes).unwrap();
    }

    fn read(path: &Path) -> Vec<u8> {
        fs::read(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
    }

    fn dated_jxl() -> Vec<u8> {
        with_metadata(Some(exif_with_date(Some(DATE))), None)
    }

    /// 日付つきの JXL と対の JPEG を受け箱に置く（JPEG を作らないので速い）
    fn put_pair(d: &Dirs, stem: &str) {
        write(&d.inbox, &format!("{stem}.jxl"), &dated_jxl());
        write(&d.inbox, &format!("{stem}.jpg"), &small_jpeg());
    }

    /// 送られたファイルを `trash/` へ移す
    struct TestTrash(PathBuf);

    impl Discard for TestTrash {
        fn check_folder(&self, _dir: &Path) -> Result<()> {
            Ok(())
        }
        fn discard(&self, path: &Path) -> Result<()> {
            fs::rename(path, self.0.join(path.file_name().unwrap()))?;
            Ok(())
        }
    }

    fn plan(d: &Dirs) -> SortPlan {
        plan_sort(&d.inbox, &d.root, &SortConfig::default()).unwrap()
    }

    fn execute(d: &Dirs, plan: &SortPlan, overwrite: bool) -> SortReport {
        execute_with(
            plan,
            &SortConfig::default(),
            overwrite,
            None,
            &TestTrash(d.trash.clone()),
            None,
        )
    }

    fn moved_names(r: &SortReport) -> BTreeSet<&str> {
        r.moved.iter().map(|m| m.jxl_name.as_str()).collect()
    }

    fn kept<'a>(r: &'a SortReport, name: &str) -> &'a KeptPhoto {
        r.kept
            .iter()
            .find(|k| k.jxl_name == name)
            .unwrap_or_else(|| panic!("{name} is not kept: {r:?}"))
    }

    fn total(r: &SortReport) -> usize {
        r.moved.len() + r.kept.len() + r.not_started.len()
    }

    /// JPEG を作って移る `a`・日付の無い `n`・上書きになる `c`、それに対の無い `b.jpg` と `notes.txt` の受け箱
    fn mixed_inbox(d: &Dirs) -> Vec<u8> {
        write(&d.inbox, "a.jxl", &dated_jxl());
        write(
            &d.inbox,
            "n.jxl",
            &with_metadata(Some(exif_with_date(None)), None),
        );
        put_pair(d, "c");
        let old_c = b"old c in the destination".to_vec();
        write(&d.root.join(DAY), "c.jxl", &old_c);
        write(&d.inbox, "b.jpg", &small_jpeg());
        write(&d.inbox, "notes.txt", b"notes");
        old_c
    }

    #[test]
    fn every_planned_photo_is_accounted_for() {
        let d = dirs();
        mixed_inbox(&d);
        let (b, notes) = (
            read(&d.inbox.join("b.jpg")),
            read(&d.inbox.join("notes.txt")),
        );
        let plan = plan(&d);
        assert_eq!(plan.items.len(), 3, "precondition: a, c and n are planned");

        let report = execute(&d, &plan, true);
        assert_eq!(total(&report), plan.items.len(), "{report:?}");
        assert_eq!(moved_names(&report), BTreeSet::from(["a.jxl", "c.jxl"]));
        assert_eq!(kept(&report, "n.jxl").reason, KeepReason::NoCaptureDate);
        assert!(report.not_started.is_empty());
        let c = report.moved.iter().find(|m| m.jxl_name == "c.jxl").unwrap();
        assert!(c.overwrote);
        let a = report.moved.iter().find(|m| m.jxl_name == "a.jxl").unwrap();
        assert_eq!(a.jpeg, JpegSource::Generate);
        let a_jpeg = read(&d.root.join(DAY).join("jpeg").join("a.jpg"));
        image::load_from_memory_with_format(&a_jpeg, image::ImageFormat::Jpeg).unwrap();

        // 前提: 同じ受け箱の a は移った
        assert!(d.root.join(DAY).join("a.jxl").is_file());
        assert!(!d.inbox.join("a.jxl").exists());
        assert_eq!(read(&d.inbox.join("b.jpg")), b);
        assert_eq!(read(&d.inbox.join("notes.txt")), notes);
    }

    #[test]
    fn without_overwrite_the_overwrite_photos_stay_and_others_move() {
        let d = dirs();
        let old_c = mixed_inbox(&d);
        let c_in_inbox = read(&d.inbox.join("c.jxl"));
        let plan = plan(&d);

        let report = execute(&d, &plan, false);
        assert_eq!(total(&report), plan.items.len(), "{report:?}");
        assert_eq!(
            kept(&report, "c.jxl").reason,
            KeepReason::OverwriteNotApproved
        );
        assert_eq!(moved_names(&report), BTreeSet::from(["a.jxl"]));
        assert_eq!(read(&d.inbox.join("c.jxl")), c_in_inbox);
        assert!(d.inbox.join("c.jpg").is_file());
        assert_eq!(read(&d.root.join(DAY).join("c.jxl")), old_c);
        assert!(
            fs::read_dir(&d.trash).unwrap().next().is_none(),
            "nothing goes to the trash"
        );
    }

    #[test]
    fn cancelling_after_the_first_photo_leaves_the_rest_in_the_inbox() {
        let stems = ["a", "b", "c"];
        // 前提: 取り消さなければ全部移る
        {
            let d = dirs();
            stems.iter().for_each(|s| put_pair(&d, s));
            let report = execute(&d, &plan(&d), true);
            assert_eq!(report.moved.len(), 3, "{report:?}");
        }

        let d = dirs();
        stems.iter().for_each(|s| put_pair(&d, s));
        let plan = plan(&d);
        let calls = AtomicUsize::new(0);
        let calls = std::sync::Arc::new(calls);
        let seen = calls.clone();
        let cb: ProgressCallback = Box::new(move |_, _, _| {
            seen.fetch_add(1, Ordering::SeqCst);
            false
        });
        let report = execute_with(
            &plan,
            &SortConfig::default(),
            true,
            Some(cb),
            &TestTrash(d.trash.clone()),
            Some(1),
        );
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(report.moved.len(), 1, "{report:?}");
        assert!(report.kept.is_empty(), "{report:?}");
        assert_eq!(report.not_started.len(), 2, "{report:?}");
        for name in &report.not_started {
            assert!(d.inbox.join(name).is_file(), "{name} stays in the inbox");
            assert!(!d.root.join(DAY).join(name).exists());
        }
    }

    #[test]
    fn a_leftover_temp_file_is_overwritten_and_reported() {
        let d = dirs();
        put_pair(&d, "a");
        let a_jpeg = read(&d.inbox.join("a.jpg"));
        let jpeg_dir = d.root.join(DAY).join("jpeg");
        write(
            &jpeg_dir,
            &format!(".a.jpg{LEFTOVER}"),
            b"garbage from last time",
        );
        let other_jpeg = format!(".b.jpg{LEFTOVER}");
        let other_jxl = format!(".b.jxl{LEFTOVER}");
        write(&jpeg_dir, &other_jpeg, b"garbage b jpeg");
        write(&d.root.join(DAY), &other_jxl, b"garbage b jxl");
        let plan = plan(&d);

        let report = execute(&d, &plan, false);
        assert_eq!(
            moved_names(&report),
            BTreeSet::from(["a.jxl"]),
            "{report:?}"
        );
        assert_eq!(read(&jpeg_dir.join("a.jpg")), a_jpeg);
        assert!(!jpeg_dir.join(format!(".a.jpg{LEFTOVER}")).exists());

        let day = plan.root.join(DAY);
        let expected: BTreeSet<String> = [day.join(&other_jxl), day.join("jpeg").join(&other_jpeg)]
            .iter()
            .map(|p| format!("Leftover temporary file: {}", p.display()))
            .collect();
        let got: BTreeSet<String> = report.warnings.iter().cloned().collect();
        assert_eq!(got, expected);
        assert_eq!(read(&jpeg_dir.join(&other_jpeg)), b"garbage b jpeg");
        assert_eq!(read(&d.root.join(DAY).join(&other_jxl)), b"garbage b jxl");
    }

    #[test]
    fn a_photo_removed_from_the_inbox_after_planning_fails_alone() {
        let d = dirs();
        put_pair(&d, "a");
        put_pair(&d, "b");
        let plan = plan(&d);
        assert_eq!(plan.items.len(), 2, "precondition: both are planned");
        fs::remove_file(d.inbox.join("b.jxl")).unwrap();

        let report = execute(&d, &plan, false);
        assert_eq!(total(&report), 2, "{report:?}");
        assert_eq!(moved_names(&report), BTreeSet::from(["a.jxl"]));
        assert!(
            matches!(kept(&report, "b.jxl").reason, KeepReason::Failed { .. }),
            "{report:?}"
        );
        assert!(d.inbox.join("b.jpg").is_file(), "the pair stays");
        assert!(!d.root.join(DAY).join("jpeg").join("b.jpg").exists());
    }
}
