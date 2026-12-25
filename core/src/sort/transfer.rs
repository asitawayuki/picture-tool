//! 1 枚の移動（spec §6.5 の順序と §6.4 のゴミ箱）
//!
//! 写真が消える事態を作らない順に進める: 行き先と同じフォルダーへ一時ファイルを作ってバイト比較で確かめ、
//! 上書きになる古い版をゴミ箱へ送り、一時ファイルを正式な名前に置き換え、最後に受け箱から消す。
//! 移動に `rename` は使わない（同じドライブでも常にコピー＋検証）。`rename` するのは一時ファイルを
//! 同じフォルダーの中で正式な名前にするときだけ。失敗したら一時ファイルを消し、JXL と対の JPEG は受け箱に残す。

use super::scan::{JPEG_DIR, JPEG_EXT};
use super::{JpegSource, KeepReason, SortAction, SortItem};
use crate::durable::{sync_dir, sync_file};
use crate::{FileStamp, decode};
use anyhow::{Context, Result, anyhow, bail};
use std::ffi::{OsStr, OsString};
use std::fs::{self, File};
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};

pub(super) const TMP_SUFFIX: &str = ".picture-tool-tmp";

pub(crate) trait Discard: Sync {
    /// 上書きの前に、そのフォルダーで古い版をゴミ箱へ送れるか確かめる（Task 7 の OS 実装は Windows でだけ試す）
    fn check_folder(&self, dir: &Path) -> Result<()>;
    fn discard(&self, path: &Path) -> Result<()>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Stage {
    WriteJpeg,
    CopyJxl,
    /// 写した直後、中身を元と比べる前（JPEG・JXL のそれぞれで通る）
    VerifyCopy,
    /// 古い版が無いときも、置き換えの前に必ず通る
    Discard,
    PlaceJpeg,
    PlaceJxl,
    /// 置いたフォルダーを書き出す（Unix だけ実際に同期する）。失敗したら受け箱から消さない
    SyncDestination,
    RemoveInbox,
}

pub(crate) struct Hooks<'a> {
    pub discard: &'a dyn Discard,
    /// テストが段ごとに失敗を注入する。本番は常に Ok
    pub before: &'a (dyn Fn(Stage) -> std::io::Result<()> + Sync),
}

#[derive(Debug)]
pub(crate) enum Outcome {
    Moved {
        overwrote: bool,
        warnings: Vec<String>,
    },
    Kept {
        reason: KeepReason,
        warnings: Vec<String>,
    },
}

fn failed(e: anyhow::Error) -> KeepReason {
    KeepReason::Failed {
        message: format!("{e:#}"),
    }
}

/// `name` を `.{name}.picture-tool-tmp` にする
fn temp_name(name: &OsStr) -> OsString {
    let mut out = OsString::from(".");
    out.push(name);
    out.push(TMP_SUFFIX);
    out
}

struct Paths<'a> {
    root: &'a Path,
    day: PathBuf,
    jpeg_dir: PathBuf,
    jxl_name: &'a OsStr,
    /// JXL の元の stem ＋ `.jpg`（大文字小文字はそのまま）
    jpeg_name: OsString,
    tmp_jxl: PathBuf,
    tmp_jpeg: PathBuf,
}

/// `item.action` が `Move` の写真だけを受け取る。`header` は画素を読む写真（JPEG を作る・
/// 切れていないかをデコードで確かめる）のときだけ Some
pub(crate) fn transfer(
    item: &SortItem,
    root: &Path,
    quality: u8,
    overwrite_approved: bool,
    header: Option<&decode::Header>,
    hooks: &Hooks,
) -> Outcome {
    let mut warnings = Vec::new();
    let SortAction::Move {
        folder,
        jpeg,
        overwrite,
    } = &item.action
    else {
        return Outcome::Kept {
            reason: failed(anyhow!("{} is not planned to move", item.jxl_name)),
            warnings,
        };
    };
    let (Some(jxl_name), Some(stem)) = (item.jxl_path.file_name(), item.jxl_path.file_stem())
    else {
        return Outcome::Kept {
            reason: failed(anyhow!("No file name: {}", item.jxl_path.display())),
            warnings,
        };
    };
    let mut jpeg_name = stem.to_os_string();
    jpeg_name.push(".");
    jpeg_name.push(JPEG_EXT);
    let day = root.join(folder);
    let jpeg_dir = day.join(JPEG_DIR);
    let paths = Paths {
        tmp_jxl: day.join(temp_name(jxl_name)),
        tmp_jpeg: jpeg_dir.join(temp_name(&jpeg_name)),
        root,
        day,
        jpeg_dir,
        jxl_name,
        jpeg_name,
    };

    let may_overwrite = *overwrite && overwrite_approved;
    match run(
        item,
        &paths,
        *jpeg,
        may_overwrite,
        quality,
        header,
        hooks,
        &mut warnings,
    ) {
        Ok(overwrote) => Outcome::Moved {
            overwrote,
            warnings,
        },
        Err(reason) => {
            // 置き換え済みの一時ファイルはもう無いので、消せないのは正常
            remove_temps(&paths);
            Outcome::Kept { reason, warnings }
        }
    }
}

fn remove_temps(p: &Paths) {
    for tmp in [&p.tmp_jpeg, &p.tmp_jxl] {
        let _ = fs::remove_file(tmp);
    }
}

/// 段を順に進める。Ok は古い版をゴミ箱へ送ったかどうか
#[allow(clippy::too_many_arguments)]
fn run(
    item: &SortItem,
    p: &Paths,
    source: JpegSource,
    may_overwrite: bool,
    quality: u8,
    header: Option<&decode::Header>,
    hooks: &Hooks,
    warnings: &mut Vec<String>,
) -> Result<bool, KeepReason> {
    let before =
        |stage: Stage| (hooks.before)(stage).with_context(|| format!("Failed before {stage:?}"));

    ensure_unchanged(item)?;
    fs::create_dir_all(&p.jpeg_dir)
        .with_context(|| format!("Failed to create {}", p.jpeg_dir.display()))
        .map_err(failed)?;
    // 前回の途中終了の残骸。読み取り専用だと上書きで開けないので、先に消す
    remove_temps(p);

    before(Stage::WriteJpeg).map_err(failed)?;
    match (source, &item.paired_jpeg_path, header) {
        (JpegSource::Paired, Some(_), None) if item.needs_decode_check => {
            Err(anyhow!("No header for {}", item.jxl_name))
        }
        (JpegSource::Paired, Some(paired), header) => header
            .map_or(Ok(()), |header| {
                decode::open_with_warnings(&item.jxl_path, header).map(drop)
            })
            .and_then(|()| copy_verified(paired, &p.tmp_jpeg, || before(Stage::VerifyCopy)))
            .map(|()| keep_modified(paired, &p.tmp_jpeg, warnings)),
        (JpegSource::Generate, _, Some(header)) => {
            super::jpeg::write_distribution_jpeg(&item.jxl_path, header, quality, &p.tmp_jpeg)
                .map(|w| warnings.extend(w))
        }
        (JpegSource::Paired, None, _) => Err(anyhow!("No paired JPEG for {}", item.jxl_name)),
        (JpegSource::Generate, _, None) => Err(anyhow!("No header for {}", item.jxl_name)),
    }
    .and_then(|()| sync_file(&p.tmp_jpeg))
    .map_err(failed)?;

    before(Stage::CopyJxl).map_err(failed)?;
    copy_verified(&item.jxl_path, &p.tmp_jxl, || before(Stage::VerifyCopy))
        .map(|()| keep_modified(&item.jxl_path, &p.tmp_jxl, warnings))
        .and_then(|()| sync_file(&p.tmp_jxl))
        .map_err(failed)?;

    // 計画の後に行き先へ現れたものも拾うため、ここで探し直す。古い JPEG・古い JXL の順。
    // 大文字小文字だけ違う名前が並ぶ（区別するファイルシステム）なら全部が古い版: 1 つでも残すと、
    // 正式な名前と完全に同じものが rename で黙って置き換えられて消える
    let mut old = Vec::new();
    for (dir, name) in [(&p.jpeg_dir, p.jpeg_name.as_os_str()), (&p.day, p.jxl_name)] {
        old.extend(same_name_in(dir, name).map_err(failed)?);
    }
    if !old.is_empty() && !may_overwrite {
        let names: Vec<_> = old.iter().map(|o| o.display().to_string()).collect();
        return Err(failed(anyhow!(
            "{} appeared in the destination without an approved overwrite",
            names.join(", ")
        )));
    }
    before(Stage::Discard).map_err(trash_unavailable)?;
    // 写している間に書き直されていれば、一時ファイルは古い版か、新旧の混ざったもの
    ensure_unchanged(item)?;
    discard_old(&old, hooks.discard, warnings)?;

    // 残る競合: 探し直してから rename までの間に別のプロセスが同じ名前を作ると、それを置き換える
    // （rename は既存を黙って置き換える）。hard_link による上書きしない置き方は FAT/exFAT で使えないので採らない
    let trash_note = if old.is_empty() {
        ""
    } else {
        " (the old versions are in the trash)"
    };
    let place_jpeg = before(Stage::PlaceJpeg).and_then(|()| {
        fs::rename(&p.tmp_jpeg, p.jpeg_dir.join(&p.jpeg_name))
            .with_context(|| format!("Failed to place the JPEG in {}", p.jpeg_dir.display()))
    });
    if let Err(e) = place_jpeg {
        if !old.is_empty() {
            warnings.push(format!(
                "{}: nothing was placed in {}; the photo stays in the inbox{trash_note}",
                item.jxl_name,
                p.day.display()
            ));
        }
        return Err(failed(e));
    }

    let place_jxl = before(Stage::PlaceJxl).and_then(|()| {
        fs::rename(&p.tmp_jxl, p.day.join(p.jxl_name))
            .with_context(|| format!("Failed to place the JXL in {}", p.day.display()))
    });
    if let Err(e) = place_jxl {
        warnings.push(format!(
            "{}: only the new JPEG was placed in {}; the JXL stays in the inbox{trash_note}",
            item.jxl_name,
            p.jpeg_dir.display()
        ));
        return Err(failed(e));
    }

    // 置き換え（rename）がディスクに届く前に受け箱の元を消すと、電源断などで両方を失いうる
    let synced = before(Stage::SyncDestination).and_then(|()| {
        [p.root, &p.day, &p.jpeg_dir]
            .into_iter()
            .try_for_each(sync_dir)
    });
    if let Err(e) = synced {
        warnings.push(format!(
            "{} was kept in the inbox because the destination could not be flushed: {e:#}",
            item.jxl_name
        ));
        return Ok(!old.is_empty());
    }

    let unchanged = before(Stage::RemoveInbox).and_then(|()| is_unchanged(item));
    if let Ok(false) = unchanged {
        warnings.push(format!(
            "{} was rewritten by another app during the sort: the new version stays in the inbox, \
             and {} has the version before it",
            item.jxl_name,
            p.day.display()
        ));
        return Ok(!old.is_empty());
    }
    let removed = unchanged.and_then(|_| {
        let mut inbox_files = std::iter::once(&item.jxl_path).chain(&item.paired_jpeg_path);
        inbox_files.try_for_each(|f| {
            fs::remove_file(f).with_context(|| format!("Failed to remove {}", f.display()))
        })
    });
    if let Err(e) = removed {
        warnings.push(format!(
            "{} is now in both {} and the inbox: {e:#}",
            item.jxl_name,
            p.day.display()
        ));
    }
    Ok(!old.is_empty())
}

/// 受け箱の写真と対の JPEG が、計画で見たときのままか。印の無いもの（計画で読めなかった）は違うとみなす
fn is_unchanged(item: &SortItem) -> Result<bool> {
    let same = |path: &Path, planned: &Option<FileStamp>| {
        let now = FileStamp::read(path)
            .with_context(|| format!("Failed to read {} again", path.display()))?;
        anyhow::Ok(planned.as_ref() == Some(&now))
    };
    Ok(same(&item.jxl_path, &item.jxl_stamp)?
        && match &item.paired_jpeg_path {
            Some(jpeg) => same(jpeg, &item.paired_jpeg_stamp)?,
            None => true,
        })
}

fn ensure_unchanged(item: &SortItem) -> Result<(), KeepReason> {
    match is_unchanged(item) {
        Ok(true) => Ok(()),
        Ok(false) => Err(KeepReason::ChangedAfterPlan),
        Err(e) => Err(failed(e)),
    }
}

fn trash_unavailable(e: anyhow::Error) -> KeepReason {
    KeepReason::TrashUnavailable {
        message: format!("{e:#}"),
    }
}

/// 古い版をゴミ箱へ送る。送る前に、そのフォルダーで送れるかを全部確かめる
fn discard_old(
    old: &[PathBuf],
    discard: &dyn Discard,
    warnings: &mut Vec<String>,
) -> Result<(), KeepReason> {
    for path in old {
        let dir = path.parent().unwrap_or(Path::new("."));
        discard.check_folder(dir).map_err(trash_unavailable)?;
    }
    for (i, path) in old.iter().enumerate() {
        if let Err(e) = discard.discard(path) {
            if i > 0 {
                let list = |paths: &[PathBuf]| {
                    let names: Vec<_> = paths.iter().map(|s| s.display().to_string()).collect();
                    names.join(", ")
                };
                warnings.push(format!(
                    "{} was sent to the trash; these old versions remain in the destination: {}",
                    list(&old[..i]),
                    list(&old[i..])
                ));
            }
            return Err(trash_unavailable(e));
        }
    }
    Ok(())
}

/// `dir` の中で `name` と大文字小文字を区別せずに同じ名前のファイル全部（名前順）
fn same_name_in(dir: &Path, name: &OsStr) -> Result<Vec<PathBuf>> {
    let want = name.to_string_lossy().to_lowercase();
    let mut found = Vec::new();
    for entry in fs::read_dir(dir).with_context(|| format!("Failed to read {}", dir.display()))? {
        let entry = entry.with_context(|| format!("Failed to read {}", dir.display()))?;
        if entry.file_name().to_string_lossy().to_lowercase() == want {
            found.push(entry.path());
        }
    }
    found.sort();
    Ok(found)
}

/// `src` を `dest` へコピーし、中身が元と同じことをバイト比較で確かめる。`copied` は比べる前に呼ぶ
fn copy_verified(src: &Path, dest: &Path, copied: impl FnOnce() -> Result<()>) -> Result<()> {
    fs::copy(src, dest)
        .with_context(|| format!("Failed to copy {} to {}", src.display(), dest.display()))?;
    copied()?;
    if !same_bytes(src, dest)
        .with_context(|| format!("Failed to verify the copy {}", dest.display()))?
    {
        bail!("The copy {} differs from {}", dest.display(), src.display());
    }
    Ok(())
}

/// `src` の更新日時を `dest` に写す。写真そのものには関わらないので、失敗しても警告にして続ける
fn keep_modified(src: &Path, dest: &Path, warnings: &mut Vec<String>) {
    // Unix では、所有者なら読み取りのハンドルで日時を変えられる（コピーは読み取り専用のことがある）。
    // Windows の `fs::copy` は日時も写すので、することが無い
    #[cfg(unix)]
    if let Err(e) = fs::metadata(src)
        .and_then(|m| m.modified())
        .and_then(|time| File::open(dest)?.set_modified(time))
    {
        warnings.push(format!(
            "Could not keep the modification time of {}: {e}",
            src.display()
        ));
    }
    #[cfg(not(unix))]
    let _ = (src, dest, warnings);
}

fn same_bytes(a: &Path, b: &Path) -> std::io::Result<bool> {
    if fs::metadata(a)?.len() != fs::metadata(b)?.len() {
        return Ok(false);
    }
    let (mut a, mut b) = (
        BufReader::new(File::open(a)?),
        BufReader::new(File::open(b)?),
    );
    let (mut buf_a, mut buf_b) = (vec![0u8; 1 << 16], vec![0u8; 1 << 16]);
    loop {
        let n = a.read(&mut buf_a)?;
        if n == 0 {
            // 長さが同じなので b も終わっているはず。確かめる
            return Ok(b.read(&mut buf_b[..1])? == 0);
        }
        if b.read_exact(&mut buf_b[..n]).is_err() || buf_a[..n] != buf_b[..n] {
            return Ok(false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::test_jxl::*;
    use super::super::*;
    use super::*;
    use std::fs;
    use std::sync::Mutex;

    const DATE: &str = "2026:11:23 23:41:00";
    const DAY: &str = "261123";
    const QUALITY: u8 = 90;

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

    fn dated_jxl() -> Vec<u8> {
        with_metadata(Some(exif_with_date(Some(DATE))), None)
    }

    fn write(dir: &Path, name: &str, bytes: &[u8]) {
        fs::create_dir_all(dir).unwrap();
        fs::write(dir.join(name), bytes).unwrap();
    }

    fn read(path: &Path) -> Vec<u8> {
        fs::read(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
    }

    /// 受け箱に `jxl`（と対の `jpeg`）を置いて計画し、その写真の項目を返す
    fn planned(d: &Dirs, jxl: &str, jpeg: Option<&str>) -> SortItem {
        write(&d.inbox, jxl, &dated_jxl());
        if let Some(jpeg) = jpeg {
            write(&d.inbox, jpeg, &small_jpeg());
        }
        let plan = plan_sort(&d.inbox, &d.root, &SortConfig::default()).unwrap();
        plan.items
            .into_iter()
            .find(|i| i.jxl_name == jxl)
            .unwrap_or_else(|| panic!("precondition: {jxl} is in the plan"))
    }

    fn header_of(item: &SortItem) -> Option<decode::Header> {
        match item.action {
            SortAction::Move {
                jpeg: JpegSource::Generate,
                ..
            } => Some(decode::probe(&item.jxl_path).unwrap()),
            _ => None,
        }
    }

    fn ok(_: Stage) -> std::io::Result<()> {
        Ok(())
    }

    fn fail_at(stage: Stage) -> impl Fn(Stage) -> std::io::Result<()> + Sync {
        move |s| {
            if s == stage {
                Err(std::io::Error::other(format!("injected failure at {s:?}")))
            } else {
                Ok(())
            }
        }
    }

    /// 送られたファイルを `trash/` へ移して記録する。`fail_on` 回目（1 始まり）の `discard` だけ失敗する
    struct TestTrash {
        dir: PathBuf,
        fail_on: Option<usize>,
        calls: Mutex<usize>,
    }

    impl TestTrash {
        fn new(d: &Dirs) -> Self {
            Self {
                dir: d.trash.clone(),
                fail_on: None,
                calls: Mutex::new(0),
            }
        }
        fn failing_on(d: &Dirs, n: usize) -> Self {
            Self {
                fail_on: Some(n),
                ..Self::new(d)
            }
        }
    }

    impl Discard for TestTrash {
        fn check_folder(&self, _dir: &Path) -> Result<()> {
            Ok(())
        }
        fn discard(&self, path: &Path) -> Result<()> {
            let mut calls = self.calls.lock().unwrap();
            *calls += 1;
            if Some(*calls) == self.fail_on {
                anyhow::bail!("test trash refused {}", path.display());
            }
            fs::rename(path, self.dir.join(path.file_name().unwrap()))?;
            Ok(())
        }
    }

    /// 常に失敗する
    struct NoTrash;

    impl Discard for NoTrash {
        fn check_folder(&self, dir: &Path) -> Result<()> {
            anyhow::bail!("no trash for {}", dir.display())
        }
        fn discard(&self, path: &Path) -> Result<()> {
            anyhow::bail!("no trash for {}", path.display())
        }
    }

    fn run(
        d: &Dirs,
        item: &SortItem,
        approved: bool,
        discard: &dyn Discard,
        before: &(dyn Fn(Stage) -> std::io::Result<()> + Sync),
    ) -> Outcome {
        let header = header_of(item);
        transfer(
            item,
            &d.root,
            QUALITY,
            approved,
            header.as_ref(),
            &Hooks { discard, before },
        )
    }

    /// JXL のバイト列が受け箱か行き先のどちらかに必ずある
    fn assert_photo_survives(d: &Dirs, name: &str, original: &[u8]) {
        let places = [d.inbox.join(name), d.root.join(DAY).join(name)];
        assert!(
            places
                .iter()
                .any(|p| fs::read(p).is_ok_and(|b| b == original)),
            "{name} is lost: neither {places:?} holds the original bytes"
        );
    }

    /// ルートの下に残った一時ファイル。前提として、行き先の `jpeg/` まで作られていることを確かめる
    fn temps_left(d: &Dirs) -> Vec<PathBuf> {
        let jpeg_dir = d.root.join(DAY).join("jpeg");
        assert!(
            jpeg_dir.is_dir(),
            "precondition: {} exists",
            jpeg_dir.display()
        );
        let mut found = Vec::new();
        for dir in [d.root.join(DAY), jpeg_dir] {
            for e in fs::read_dir(&dir).unwrap() {
                let name = e.unwrap().file_name();
                if name.to_string_lossy().ends_with(".picture-tool-tmp") {
                    found.push(dir.join(name));
                }
            }
        }
        found
    }

    fn names_in(dir: &Path) -> Vec<String> {
        let mut names: Vec<_> = fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    fn kept_reason(outcome: Outcome) -> (KeepReason, Vec<String>) {
        match outcome {
            Outcome::Kept { reason, warnings } => (reason, warnings),
            Outcome::Moved { warnings, .. } => panic!("expected Kept, got Moved ({warnings:?})"),
        }
    }

    fn moved(outcome: Outcome) -> (bool, Vec<String>) {
        match outcome {
            Outcome::Moved {
                overwrote,
                warnings,
            } => (overwrote, warnings),
            Outcome::Kept { reason, .. } => panic!("expected Moved, got Kept ({reason:?})"),
        }
    }

    #[test]
    fn a_paired_photo_is_moved_byte_for_byte() {
        let d = dirs();
        let item = planned(&d, "a.jxl", Some("a.jpg"));
        let (jxl, jpeg) = (read(&d.inbox.join("a.jxl")), read(&d.inbox.join("a.jpg")));
        let (overwrote, warnings) = moved(run(&d, &item, false, &NoTrash, &ok));
        assert!(!overwrote);
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(read(&d.root.join(DAY).join("a.jxl")), jxl);
        assert_eq!(read(&d.root.join(DAY).join("jpeg/a.jpg")), jpeg);
        assert!(!d.inbox.join("a.jxl").exists());
        assert!(!d.inbox.join("a.jpg").exists());
        assert_eq!(temps_left(&d), Vec::<PathBuf>::new());
        assert_photo_survives(&d, "a.jxl", &jxl);
    }

    #[test]
    fn a_paired_jpeg_is_renamed_to_dot_jpg() {
        let d = dirs();
        let item = planned(&d, "a.jxl", Some("a.JPEG"));
        let (jxl, jpeg) = (read(&d.inbox.join("a.jxl")), read(&d.inbox.join("a.JPEG")));
        moved(run(&d, &item, false, &NoTrash, &ok));
        assert_eq!(names_in(&d.root.join(DAY).join("jpeg")), ["a.jpg"]);
        assert_eq!(read(&d.root.join(DAY).join("jpeg/a.jpg")), jpeg);
        assert!(!d.inbox.join("a.JPEG").exists());
        assert_photo_survives(&d, "a.jxl", &jxl);
    }

    #[test]
    fn a_generated_jpeg_is_placed_next_to_the_jxl() {
        let d = dirs();
        let item = planned(&d, "a.jxl", None);
        assert!(
            matches!(
                item.action,
                SortAction::Move {
                    jpeg: JpegSource::Generate,
                    ..
                }
            ),
            "precondition: the plan generates the JPEG"
        );
        let jxl = read(&d.inbox.join("a.jxl"));
        moved(run(&d, &item, false, &NoTrash, &ok));
        let jpeg = read(&d.root.join(DAY).join("jpeg/a.jpg"));
        image::load_from_memory_with_format(&jpeg, image::ImageFormat::Jpeg).unwrap();
        assert_eq!(names_in(&d.root.join(DAY).join("jpeg")), ["a.jpg"]);
        assert_eq!(read(&d.root.join(DAY).join("a.jxl")), jxl);
        assert_photo_survives(&d, "a.jxl", &jxl);
    }

    #[test]
    fn failure_at_each_stage_keeps_the_photo() {
        // 前提: 注入しなければ同じ入力が移る
        {
            let d = dirs();
            let item = planned(&d, "a.jxl", Some("a.jpg"));
            moved(run(&d, &item, false, &TestTrash::new(&d), &ok));
        }
        for stage in [
            Stage::WriteJpeg,
            Stage::CopyJxl,
            Stage::VerifyCopy,
            Stage::Discard,
            Stage::PlaceJpeg,
        ] {
            let d = dirs();
            let item = planned(&d, "a.jxl", Some("a.jpg"));
            let (jxl, jpeg) = (read(&d.inbox.join("a.jxl")), read(&d.inbox.join("a.jpg")));
            let (reason, _) =
                kept_reason(run(&d, &item, false, &TestTrash::new(&d), &fail_at(stage)));
            assert!(
                matches!(
                    reason,
                    KeepReason::Failed { .. } | KeepReason::TrashUnavailable { .. }
                ),
                "{stage:?}: {reason:?}"
            );
            assert_eq!(read(&d.inbox.join("a.jxl")), jxl, "{stage:?}");
            assert_eq!(read(&d.inbox.join("a.jpg")), jpeg, "{stage:?}");
            assert_eq!(temps_left(&d), Vec::<PathBuf>::new(), "{stage:?}");
            assert!(!d.root.join(DAY).join("a.jxl").exists(), "{stage:?}");
            assert!(!d.root.join(DAY).join("jpeg/a.jpg").exists(), "{stage:?}");
            assert_photo_survives(&d, "a.jxl", &jxl);
        }
    }

    #[test]
    fn failure_while_placing_the_jxl_reports_a_mixed_state() {
        let d = dirs();
        let item = planned(&d, "a.jxl", Some("a.jpg"));
        let (jxl, jpeg) = (read(&d.inbox.join("a.jxl")), read(&d.inbox.join("a.jpg")));
        let (reason, warnings) =
            kept_reason(run(&d, &item, false, &NoTrash, &fail_at(Stage::PlaceJxl)));
        assert!(matches!(reason, KeepReason::Failed { .. }), "{reason:?}");
        assert!(
            warnings.iter().any(|w| w.contains("only the new JPEG")),
            "{warnings:?}"
        );
        assert_eq!(read(&d.root.join(DAY).join("jpeg/a.jpg")), jpeg);
        assert!(!d.root.join(DAY).join("a.jxl").exists());
        assert_eq!(read(&d.inbox.join("a.jxl")), jxl);
        assert_eq!(read(&d.inbox.join("a.jpg")), jpeg);
        assert_eq!(temps_left(&d), Vec::<PathBuf>::new());
        assert_photo_survives(&d, "a.jxl", &jxl);
    }

    /// 行き先に古い `A.JXL` と `jpeg/a.jpg` を置き、上書きとして計画された受け箱の `a.jxl`（対の JPEG つき）
    fn overwrite_case(d: &Dirs) -> SortItem {
        write(&d.root.join(DAY), "A.JXL", b"old jxl");
        write(&d.root.join(DAY).join("jpeg"), "a.jpg", b"old jpeg");
        let item = planned(d, "a.jxl", Some("a.jpg"));
        assert!(
            matches!(
                item.action,
                SortAction::Move {
                    overwrite: true,
                    ..
                }
            ),
            "precondition: the plan is an overwrite"
        );
        item
    }

    #[test]
    fn failure_after_trashing_only_the_old_jpeg_is_reported() {
        let d = dirs();
        let item = overwrite_case(&d);
        let (jxl, jpeg) = (read(&d.inbox.join("a.jxl")), read(&d.inbox.join("a.jpg")));
        let (reason, warnings) =
            kept_reason(run(&d, &item, true, &TestTrash::failing_on(&d, 2), &ok));
        assert!(
            matches!(reason, KeepReason::TrashUnavailable { .. }),
            "{reason:?}"
        );
        assert_eq!(read(&d.trash.join("a.jpg")), b"old jpeg");
        assert_eq!(read(&d.root.join(DAY).join("A.JXL")), b"old jxl");
        assert!(
            warnings
                .iter()
                .any(|w| w.contains("remain in the destination") && w.contains("A.JXL")),
            "{warnings:?}"
        );
        assert_eq!(read(&d.inbox.join("a.jxl")), jxl);
        assert_eq!(read(&d.inbox.join("a.jpg")), jpeg);
        assert_eq!(temps_left(&d), Vec::<PathBuf>::new());
        assert_photo_survives(&d, "a.jxl", &jxl);
    }

    #[test]
    fn failure_while_removing_from_the_inbox_is_a_warning() {
        let d = dirs();
        let item = planned(&d, "a.jxl", Some("a.jpg"));
        let (jxl, jpeg) = (read(&d.inbox.join("a.jxl")), read(&d.inbox.join("a.jpg")));
        let (_, warnings) = moved(run(
            &d,
            &item,
            false,
            &NoTrash,
            &fail_at(Stage::RemoveInbox),
        ));
        assert!(!warnings.is_empty());
        assert_eq!(read(&d.root.join(DAY).join("a.jxl")), jxl);
        assert_eq!(read(&d.root.join(DAY).join("jpeg/a.jpg")), jpeg);
        assert_eq!(read(&d.inbox.join("a.jxl")), jxl);
        assert_eq!(read(&d.inbox.join("a.jpg")), jpeg);
        assert_photo_survives(&d, "a.jxl", &jxl);
    }

    #[test]
    fn failure_while_flushing_the_destination_keeps_the_inbox_originals() {
        let d = dirs();
        let item = planned(&d, "a.jxl", Some("a.jpg"));
        let (jxl, jpeg) = (read(&d.inbox.join("a.jxl")), read(&d.inbox.join("a.jpg")));
        let (_, warnings) = moved(run(
            &d,
            &item,
            false,
            &NoTrash,
            &fail_at(Stage::SyncDestination),
        ));
        assert!(
            warnings
                .iter()
                .any(|w| w
                    .contains("kept in the inbox because the destination could not be flushed")),
            "{warnings:?}"
        );
        assert_eq!(read(&d.root.join(DAY).join("a.jxl")), jxl);
        assert_eq!(read(&d.root.join(DAY).join("jpeg/a.jpg")), jpeg);
        assert_eq!(read(&d.inbox.join("a.jxl")), jxl);
        assert_eq!(read(&d.inbox.join("a.jpg")), jpeg);
        assert_eq!(temps_left(&d), Vec::<PathBuf>::new());
        assert_photo_survives(&d, "a.jxl", &jxl);
    }

    #[test]
    fn an_approved_overwrite_sends_both_old_versions_to_the_trash() {
        let d = dirs();
        let item = overwrite_case(&d);
        let (jxl, jpeg) = (read(&d.inbox.join("a.jxl")), read(&d.inbox.join("a.jpg")));
        let (overwrote, _) = moved(run(&d, &item, true, &TestTrash::new(&d), &ok));
        assert!(overwrote);
        assert_eq!(read(&d.trash.join("A.JXL")), b"old jxl");
        assert_eq!(read(&d.trash.join("a.jpg")), b"old jpeg");
        assert_eq!(names_in(&d.root.join(DAY)), ["a.jxl", "jpeg"]);
        assert_eq!(read(&d.root.join(DAY).join("a.jxl")), jxl);
        assert_eq!(read(&d.root.join(DAY).join("jpeg/a.jpg")), jpeg);
        assert_photo_survives(&d, "a.jxl", &jxl);
    }

    /// 行き先に大文字小文字だけ違う古い版を JXL・JPEG とも 2 つずつ置き、上書きとして計画された受け箱の `a.jxl`。
    /// 大文字小文字を区別するファイルシステムでだけ意味を持つので、その前提を確かめる
    fn case_variants_case(d: &Dirs) -> SortItem {
        let day = d.root.join(DAY);
        write(&day, "a.jxl", b"old jxl lower");
        write(&day, "A.JXL", b"old jxl upper");
        write(&day.join("jpeg"), "a.jpg", b"old jpeg lower");
        write(&day.join("jpeg"), "A.JPG", b"old jpeg upper");
        assert_eq!(
            names_in(&day),
            ["A.JXL", "a.jxl", "jpeg"],
            "precondition: the file system tells case variants apart"
        );
        assert_eq!(names_in(&day.join("jpeg")), ["A.JPG", "a.jpg"]);
        let item = planned(d, "a.jxl", Some("a.jpg"));
        assert!(
            matches!(
                item.action,
                SortAction::Move {
                    overwrite: true,
                    ..
                }
            ),
            "precondition: the plan is an overwrite"
        );
        item
    }

    #[cfg_attr(
        any(windows, target_os = "macos"),
        ignore = "大文字小文字を区別しないファイルシステムでは、大文字小文字だけ違う名前を同じフォルダーに置けない"
    )]
    #[test]
    fn an_approved_overwrite_sends_every_case_variant_to_the_trash() {
        let d = dirs();
        let item = case_variants_case(&d);
        let (jxl, jpeg) = (read(&d.inbox.join("a.jxl")), read(&d.inbox.join("a.jpg")));
        let (overwrote, _) = moved(run(&d, &item, true, &TestTrash::new(&d), &ok));
        assert!(overwrote);
        assert_eq!(read(&d.trash.join("a.jxl")), b"old jxl lower");
        assert_eq!(read(&d.trash.join("A.JXL")), b"old jxl upper");
        assert_eq!(read(&d.trash.join("a.jpg")), b"old jpeg lower");
        assert_eq!(read(&d.trash.join("A.JPG")), b"old jpeg upper");
        assert_eq!(names_in(&d.root.join(DAY)), ["a.jxl", "jpeg"]);
        assert_eq!(names_in(&d.root.join(DAY).join("jpeg")), ["a.jpg"]);
        assert_eq!(read(&d.root.join(DAY).join("a.jxl")), jxl);
        assert_eq!(read(&d.root.join(DAY).join("jpeg/a.jpg")), jpeg);
        assert_photo_survives(&d, "a.jxl", &jxl);
    }

    #[cfg_attr(
        any(windows, target_os = "macos"),
        ignore = "大文字小文字を区別しないファイルシステムでは、大文字小文字だけ違う名前を同じフォルダーに置けない"
    )]
    #[test]
    fn a_failure_partway_through_the_case_variants_names_what_remains() {
        let d = dirs();
        let item = case_variants_case(&d);
        let (jxl, jpeg) = (read(&d.inbox.join("a.jxl")), read(&d.inbox.join("a.jpg")));
        // 古い JPEG 2 つを送った後、3 つ目（最初の古い JXL）で失敗する
        let (reason, warnings) =
            kept_reason(run(&d, &item, true, &TestTrash::failing_on(&d, 3), &ok));
        assert!(
            matches!(reason, KeepReason::TrashUnavailable { .. }),
            "{reason:?}"
        );
        assert_eq!(names_in(&d.trash), ["A.JPG", "a.jpg"]);
        assert_eq!(read(&d.root.join(DAY).join("A.JXL")), b"old jxl upper");
        assert_eq!(read(&d.root.join(DAY).join("a.jxl")), b"old jxl lower");
        let warning = warnings
            .iter()
            .find(|w| w.contains("remain in the destination"))
            .unwrap_or_else(|| panic!("{warnings:?}"));
        let (sent, remain) = warning.split_once("remain in the destination").unwrap();
        for name in ["A.JPG", "a.jpg"] {
            assert!(sent.contains(&format!("jpeg/{name}")), "{warning}");
        }
        for name in ["A.JXL", "a.jxl"] {
            assert!(remain.contains(&format!("{DAY}/{name}")), "{warning}");
        }
        assert_eq!(read(&d.inbox.join("a.jxl")), jxl);
        assert_eq!(read(&d.inbox.join("a.jpg")), jpeg);
        assert_eq!(temps_left(&d), Vec::<PathBuf>::new());
        assert_photo_survives(&d, "a.jxl", &jxl);
    }

    #[test]
    fn failure_while_placing_the_jpeg_after_an_overwrite_says_the_old_versions_are_in_the_trash() {
        let d = dirs();
        let item = overwrite_case(&d);
        let (jxl, jpeg) = (read(&d.inbox.join("a.jxl")), read(&d.inbox.join("a.jpg")));
        let (reason, warnings) = kept_reason(run(
            &d,
            &item,
            true,
            &TestTrash::new(&d),
            &fail_at(Stage::PlaceJpeg),
        ));
        assert!(matches!(reason, KeepReason::Failed { .. }), "{reason:?}");
        assert_eq!(read(&d.trash.join("A.JXL")), b"old jxl");
        assert_eq!(read(&d.trash.join("a.jpg")), b"old jpeg");
        assert!(
            warnings
                .iter()
                .any(|w| w.contains("a.jxl") && w.contains("the old versions are in the trash")),
            "{warnings:?}"
        );
        assert!(!d.root.join(DAY).join("a.jxl").exists());
        assert!(!d.root.join(DAY).join("jpeg/a.jpg").exists());
        assert_eq!(read(&d.inbox.join("a.jxl")), jxl);
        assert_eq!(read(&d.inbox.join("a.jpg")), jpeg);
        assert_eq!(temps_left(&d), Vec::<PathBuf>::new());
        assert_photo_survives(&d, "a.jxl", &jxl);
    }

    #[test]
    fn an_overwrite_that_cannot_reach_the_trash_keeps_the_photo() {
        let d = dirs();
        let item = overwrite_case(&d);
        let (jxl, jpeg) = (read(&d.inbox.join("a.jxl")), read(&d.inbox.join("a.jpg")));
        let (reason, _) = kept_reason(run(&d, &item, true, &NoTrash, &ok));
        assert!(
            matches!(reason, KeepReason::TrashUnavailable { .. }),
            "{reason:?}"
        );
        assert_eq!(names_in(&d.root.join(DAY)), ["A.JXL", "jpeg"]);
        assert_eq!(read(&d.root.join(DAY).join("A.JXL")), b"old jxl");
        assert_eq!(read(&d.root.join(DAY).join("jpeg/a.jpg")), b"old jpeg");
        assert_eq!(read(&d.inbox.join("a.jxl")), jxl);
        assert_eq!(read(&d.inbox.join("a.jpg")), jpeg);
        assert_eq!(temps_left(&d), Vec::<PathBuf>::new());
        assert_photo_survives(&d, "a.jxl", &jxl);
    }

    #[test]
    fn a_name_that_appears_in_the_destination_after_planning_is_not_overwritten() {
        let d = dirs();
        let item = planned(&d, "a.jxl", Some("a.jpg"));
        assert!(
            matches!(
                item.action,
                SortAction::Move {
                    overwrite: false,
                    ..
                }
            ),
            "precondition: the plan is not an overwrite"
        );
        let jxl = read(&d.inbox.join("a.jxl"));
        write(&d.root.join(DAY), "A.JXL", b"someone else");
        // 承認があっても、計画で上書きでなかったものは上書きしない
        let trash = TestTrash::new(&d);
        let (reason, _) = kept_reason(run(&d, &item, true, &trash, &ok));
        match reason {
            KeepReason::Failed { message } => {
                assert!(message.contains("appeared in the destination"), "{message}")
            }
            other => panic!("{other:?}"),
        }
        assert_eq!(names_in(&d.root.join(DAY)), ["A.JXL", "jpeg"]);
        assert_eq!(read(&d.root.join(DAY).join("A.JXL")), b"someone else");
        assert_eq!(names_in(&d.trash), Vec::<String>::new());
        assert_eq!(temps_left(&d), Vec::<PathBuf>::new());
        assert_eq!(read(&d.inbox.join("a.jxl")), jxl);
        assert_photo_survives(&d, "a.jxl", &jxl);
    }

    #[test]
    fn the_copy_check_tells_apart_files_of_the_same_length() {
        let d = dirs();
        let big: Vec<u8> = (0..200_000u32).map(|i| i as u8).collect();
        let mut late = big.clone();
        *late.last_mut().unwrap() ^= 1;
        let [a, b, c, short] = ["a", "b", "c", "short"].map(|n| d.inbox.join(n));
        fs::write(&a, &big).unwrap();
        fs::write(&b, &big).unwrap();
        fs::write(&c, &late).unwrap();
        fs::write(&short, &big[..big.len() - 1]).unwrap();
        // 前提: 同じ中身なら同じと判定する
        assert!(same_bytes(&a, &b).unwrap());
        // 読み込みの区切りを越えた最後の 1 バイトだけ違う
        assert!(!same_bytes(&a, &c).unwrap());
        assert!(!same_bytes(&a, &short).unwrap());
    }

    #[test]
    fn names_with_japanese_and_spaces_are_moved_intact() {
        let d = dirs();
        let item = planned(&d, "夜景 01.jxl", Some("夜景 01.JPG"));
        let (jxl, jpeg) = (
            read(&d.inbox.join("夜景 01.jxl")),
            read(&d.inbox.join("夜景 01.JPG")),
        );
        moved(run(&d, &item, false, &NoTrash, &ok));
        assert_eq!(read(&d.root.join(DAY).join("夜景 01.jxl")), jxl);
        assert_eq!(read(&d.root.join(DAY).join("jpeg/夜景 01.jpg")), jpeg);
        assert_eq!(names_in(&d.inbox), Vec::<String>::new());
        assert_eq!(temps_left(&d), Vec::<PathBuf>::new());
        assert_photo_survives(&d, "夜景 01.jxl", &jxl);
    }

    /// 権限も写すコピーだと、一時ファイルまで読み取り専用になる
    #[cfg(unix)]
    #[test]
    fn a_read_only_photo_is_moved() {
        use std::os::unix::fs::PermissionsExt;
        let d = dirs();
        let item = planned(&d, "a.jxl", Some("a.jpg"));
        let inbox = ["a.jxl", "a.jpg"].map(|n| d.inbox.join(n));
        let [jxl, jpeg] = inbox.each_ref().map(|p| read(p));
        for p in &inbox {
            fs::set_permissions(p, fs::Permissions::from_mode(0o444)).unwrap();
            // 前提: 書き込みでは開けない（root で走らせると開けてしまい、検査にならない）
            assert!(fs::OpenOptions::new().write(true).open(p).is_err());
        }
        // 前回の途中終了で、読み取り専用の一時ファイルが残っている
        let stale = d.root.join(DAY).join(".a.jxl.picture-tool-tmp");
        write(&d.root.join(DAY), ".a.jxl.picture-tool-tmp", b"stale");
        fs::set_permissions(&stale, fs::Permissions::from_mode(0o444)).unwrap();

        moved(run(&d, &item, false, &NoTrash, &ok));
        assert_eq!(read(&d.root.join(DAY).join("a.jxl")), jxl);
        assert_eq!(read(&d.root.join(DAY).join("jpeg/a.jpg")), jpeg);
        assert_eq!(names_in(&d.inbox), Vec::<String>::new());
        assert_eq!(temps_left(&d), Vec::<PathBuf>::new());
    }

    /// Linux の `fs::copy` は更新日時を写さない。移した写真の日時が全部「今」になる
    #[test]
    fn moved_files_keep_their_modification_time() {
        let d = dirs();
        let item = planned(&d, "a.jxl", Some("a.jpg"));
        let taken = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
        for name in ["a.jxl", "a.jpg"] {
            let file = File::options()
                .write(true)
                .open(d.inbox.join(name))
                .unwrap();
            file.set_modified(taken).unwrap();
        }
        // 日時を変えた後の受け箱で計画し直す（計画の後に変わった写真は移らない）
        let plan = plan_sort(&d.inbox, &d.root, &SortConfig::default()).unwrap();
        let item = plan.items.into_iter().find(|i| i.jxl_name == item.jxl_name);
        let item = item.unwrap();
        moved(run(&d, &item, false, &NoTrash, &ok));
        for name in ["a.jxl", "jpeg/a.jpg"] {
            let path = d.root.join(DAY).join(name);
            assert_eq!(
                fs::metadata(path).unwrap().modified().unwrap(),
                taken,
                "{name}"
            );
        }
    }

    /// 受け箱の `name` を、段 `at` に来た最初の 1 回だけ `bytes` に書き直す（LrC の書き出し直しの代わり）
    fn rewrite_at<'a>(
        d: &'a Dirs,
        at: Stage,
        name: &'a str,
        bytes: &'a [u8],
    ) -> impl Fn(Stage) -> std::io::Result<()> + Sync + 'a {
        let done = Mutex::new(false);
        move |stage| {
            let mut done = done.lock().unwrap();
            if stage == at && !*done {
                *done = true;
                fs::write(d.inbox.join(name), bytes)?;
            }
            Ok(())
        }
    }

    #[test]
    fn a_photo_rewritten_before_it_is_placed_stays_and_nothing_is_trashed() {
        for name in ["a.jxl", "a.jpg"] {
            for stage in [Stage::WriteJpeg, Stage::CopyJxl, Stage::Discard] {
                let d = dirs();
                let item = overwrite_case(&d);
                let newer = [&read(&d.inbox.join(name))[..], b"newer"].concat();
                let (reason, _) = kept_reason(run(
                    &d,
                    &item,
                    true,
                    &TestTrash::new(&d),
                    &rewrite_at(&d, stage, name, &newer),
                ));
                assert_eq!(reason, KeepReason::ChangedAfterPlan, "{name} {stage:?}");
                assert_eq!(read(&d.inbox.join(name)), newer, "{name} {stage:?}");
                assert_eq!(names_in(&d.trash), Vec::<String>::new());
                assert_eq!(read(&d.root.join(DAY).join("A.JXL")), b"old jxl");
                assert_eq!(read(&d.root.join(DAY).join("jpeg/a.jpg")), b"old jpeg");
                assert_eq!(temps_left(&d), Vec::<PathBuf>::new());
            }
        }
    }

    /// 計画の後、実行の前（上書きの確認を開いている間など）に書き直された写真には触れない
    #[test]
    fn a_photo_rewritten_after_planning_stays() {
        let d = dirs();
        let item = planned(&d, "a.jxl", Some("a.jpg"));
        let newer = [&dated_jxl()[..], b"newer"].concat();
        write(&d.inbox, "a.jxl", &newer);
        let (reason, _) = kept_reason(run(&d, &item, false, &NoTrash, &ok));
        assert_eq!(reason, KeepReason::ChangedAfterPlan);
        assert_eq!(read(&d.inbox.join("a.jxl")), newer);
        assert!(!d.root.join(DAY).exists());
    }

    /// 同じ大きさに書き直されても、更新日時で分かる
    #[test]
    fn a_photo_rewritten_just_before_the_inbox_is_emptied_is_not_deleted() {
        for name in ["a.jxl", "a.jpg"] {
            let d = dirs();
            let item = planned(&d, "a.jxl", Some("a.jpg"));
            let original = read(&d.inbox.join(name));
            let mut newer = original.clone();
            *newer.last_mut().unwrap() ^= 1;
            let past = std::time::SystemTime::now() - std::time::Duration::from_secs(60);
            let file = File::options()
                .write(true)
                .open(d.inbox.join(name))
                .unwrap();
            file.set_modified(past).unwrap();
            drop(file);
            let item = SortItem {
                jxl_stamp: FileStamp::read(&d.inbox.join("a.jxl")).ok(),
                paired_jpeg_stamp: FileStamp::read(&d.inbox.join("a.jpg")).ok(),
                ..item
            };
            let (_, warnings) = moved(run(
                &d,
                &item,
                false,
                &NoTrash,
                &rewrite_at(&d, Stage::RemoveInbox, name, &newer),
            ));
            assert_eq!(read(&d.inbox.join(name)), newer, "{name}");
            let placed = if name == "a.jpg" { "jpeg/a.jpg" } else { name };
            assert_eq!(read(&d.root.join(DAY).join(placed)), original, "{name}");
            // 片方だけを消すと、残ったほうが対を失う
            assert!(d.inbox.join("a.jxl").exists() && d.inbox.join("a.jpg").exists());
            assert!(
                warnings.iter().any(|w| w.contains("rewritten")),
                "{warnings:?}"
            );
        }
    }

    /// 送れるかの確かめだけが失敗する。Windows では、確かめずに送ると完全に消えることがある
    struct UncheckedTrash<'a>(&'a TestTrash);

    impl Discard for UncheckedTrash<'_> {
        fn check_folder(&self, dir: &Path) -> Result<()> {
            anyhow::bail!("no recycle bin for {}", dir.display())
        }
        fn discard(&self, path: &Path) -> Result<()> {
            self.0.discard(path)
        }
    }

    #[test]
    fn nothing_is_discarded_when_the_folder_check_fails() {
        let d = dirs();
        let item = overwrite_case(&d);
        let trash = TestTrash::new(&d);
        let (reason, _) = kept_reason(run(&d, &item, true, &UncheckedTrash(&trash), &ok));
        assert!(
            matches!(&reason, KeepReason::TrashUnavailable { message } if message.contains("no recycle bin")),
            "{reason:?}"
        );
        assert_eq!(*trash.calls.lock().unwrap(), 0);
        assert_eq!(read(&d.root.join(DAY).join("A.JXL")), b"old jxl");
        assert_eq!(read(&d.root.join(DAY).join("jpeg/a.jpg")), b"old jpeg");
    }

    /// 写した直後の一時ファイルを、長さを変えずに 1 バイトだけ壊す
    #[test]
    fn a_damaged_copy_is_not_placed() {
        for tmp in [".a.jxl.picture-tool-tmp", "jpeg/.a.jpg.picture-tool-tmp"] {
            let d = dirs();
            let item = planned(&d, "a.jxl", Some("a.jpg"));
            let (jxl, jpeg) = (read(&d.inbox.join("a.jxl")), read(&d.inbox.join("a.jpg")));
            let path = d.root.join(DAY).join(tmp);
            let damage = |stage| {
                if stage == Stage::VerifyCopy && path.exists() {
                    let mut bytes = fs::read(&path)?;
                    *bytes.last_mut().unwrap() ^= 1;
                    fs::write(&path, bytes)?;
                }
                Ok(())
            };
            let (reason, _) = kept_reason(run(&d, &item, false, &NoTrash, &damage));
            assert!(
                matches!(&reason, KeepReason::Failed { message } if message.contains("differs")),
                "{tmp}: {reason:?}"
            );
            assert_eq!(read(&d.inbox.join("a.jxl")), jxl);
            assert_eq!(read(&d.inbox.join("a.jpg")), jpeg);
            assert!(!d.root.join(DAY).join("a.jxl").exists());
            assert!(!d.root.join(DAY).join("jpeg/a.jpg").exists());
        }
    }
}
