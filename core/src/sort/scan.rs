//! 受け箱の列挙と、写真ごとの行き先・状態の判定（画素は読まない）

use super::date::{self, CaptureTime};
use super::{JpegSource, KeepReason, SortAction, SortConfig, SortItem};
use crate::decode::{self, Format};
use anyhow::{Context, Result, anyhow};
use exif::{In, Tag, Value};
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{ErrorKind, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

/// JPEG のサブフォルダー名と、配布用 JPEG の拡張子（行き先の名前は常にこれ）
pub(super) const JPEG_DIR: &str = "jpeg";
pub(super) const JPEG_EXT: &str = "jpg";

struct Entry {
    name: String,
    path: PathBuf,
}

/// 名前の昇順（写真の一覧と同じ規則）
fn by_name(a: &Entry, b: &Entry) -> Ordering {
    crate::compare_names(&a.name, &b.name)
}

/// 行き先のフォルダーにある名前（小文字）。フォルダーが無ければ空
type NameSet = HashSet<String>;

fn list_names(dir: &Path) -> Result<NameSet> {
    let read = match fs::read_dir(dir) {
        Ok(read) => read,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(NameSet::new()),
        Err(e) => return Err(e).with_context(|| format!("Failed to read {}", dir.display())),
    };
    read.map(|e| Ok(e?.file_name().to_string_lossy().to_lowercase()))
        .collect()
}

/// 小文字の stem から、その名前の JPEG（名前順）
type JpegsByStem = HashMap<String, Vec<Entry>>;

/// 受け箱の直下のファイル（シンボリックリンクは辿らない）を、JPEG XL と JPEG に分ける
fn list_inbox(inbox: &Path) -> Result<(Vec<Entry>, JpegsByStem)> {
    let mut jxls = Vec::new();
    let mut jpegs: HashMap<String, Vec<Entry>> = HashMap::new();
    for entry in
        fs::read_dir(inbox).with_context(|| format!("Failed to read {}", inbox.display()))?
    {
        let entry = entry?;
        if !entry.file_type()?.is_file() {
            continue;
        }
        let path = entry.path();
        if crate::is_hidden_name(&path) {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        let ext = path
            .extension()
            .map(|e| e.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        let stem = path
            .file_stem()
            .map(|s| s.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        match ext.as_str() {
            "jxl" => jxls.push(Entry { name, path }),
            "jpg" | "jpeg" => jpegs.entry(stem).or_default().push(Entry { name, path }),
            _ => {}
        }
    }
    jxls.sort_by(by_name);
    for list in jpegs.values_mut() {
        list.sort_by(by_name);
    }
    Ok((jxls, jpegs))
}

/// 末尾が EOI（`FF D9`）か。途中で切れた JPEG を配らないための確かめ
fn jpeg_ends_with_eoi(path: &Path) -> Result<bool> {
    let mut file = File::open(path)?;
    if file.metadata()?.len() < 2 {
        return Ok(false);
    }
    file.seek(SeekFrom::End(-2))?;
    let mut tail = [0u8; 2];
    file.read_exact(&mut tail)?;
    Ok(tail == [0xFF, 0xD9])
}

/// `DateTimeOriginal`（`In::PRIMARY` の ASCII）。無い・読めない値は `None`
fn capture_time(path: &Path) -> Result<Option<CaptureTime>> {
    let Some(tiff) = decode::jxl_exif(path)? else {
        return Ok(None);
    };
    let exif = exif::Reader::new()
        .read_raw(tiff)
        .map_err(|e| anyhow!("Failed to read Exif: {e}"))?;
    let Some(field) = exif.get_field(Tag::DateTimeOriginal, In::PRIMARY) else {
        return Ok(None);
    };
    let Value::Ascii(values) = &field.value else {
        return Ok(None);
    };
    Ok(values
        .first()
        .and_then(|v| date::parse_exif_datetime(&String::from_utf8_lossy(v))))
}

/// 1 枚の判定の途中結果。衝突は全体を見てから決める
enum Verdict {
    Keep(KeepReason),
    /// 行き先のフォルダー名と、JPEG の用意の仕方
    Move(String, JpegSource),
}

/// `shared` は、同じ小文字の stem の JXL が受け箱にほかにもあるか（その JPEG がどちらの対か決められない）
fn judge(
    entry: &Entry,
    pair: &[Entry],
    shared: bool,
    cutoff_hour: u8,
    taken_at: &mut Option<String>,
) -> Result<Verdict> {
    if decode::sniff(&entry.path)? != Format::Jxl {
        return Err(anyhow!("Not a JPEG XL file"));
    }
    if !decode::jxl_container_is_complete(&entry.path)? {
        return Err(anyhow!("JPEG XL file is truncated"));
    }
    if pair.len() > 1 || (shared && !pair.is_empty()) {
        let candidates = pair.iter().map(|p| p.name.clone()).collect();
        return Ok(Verdict::Keep(KeepReason::AmbiguousPair { candidates }));
    }
    if let [jpeg] = pair
        && !jpeg_ends_with_eoi(&jpeg.path)?
    {
        return Err(anyhow!("Paired JPEG is truncated: {}", jpeg.name));
    }
    let Some(time) = capture_time(&entry.path)? else {
        return Ok(Verdict::Keep(KeepReason::NoCaptureDate));
    };
    *taken_at = Some(time.display());
    if pair.is_empty() && decode::jxl_is_hdr(&entry.path)? {
        return Ok(Verdict::Keep(KeepReason::HdrWithoutPair));
    }
    let source = if pair.is_empty() {
        JpegSource::Generate
    } else {
        JpegSource::Paired
    };
    Ok(Verdict::Move(date::folder_name(&time, cutoff_hour), source))
}

pub(super) fn build_items(inbox: &Path, root: &Path, config: &SortConfig) -> Result<Vec<SortItem>> {
    let (jxls, jpegs) = list_inbox(inbox)?;
    let stem_of = |e: &Entry| {
        e.path
            .file_stem()
            .map(|s| s.to_string_lossy().to_lowercase())
            .unwrap_or_default()
    };

    // 行き先ごとの既存の名前。同じフォルダーは 1 回だけ読む
    let mut listings: HashMap<PathBuf, Result<NameSet, String>> = HashMap::new();
    let mut has_name = |dir: PathBuf, name: &str| -> Result<bool, String> {
        listings
            .entry(dir)
            .or_insert_with_key(|dir| list_names(dir).map_err(|e| format!("{e:#}")))
            .as_ref()
            .map(|names| names.contains(name))
            .map_err(Clone::clone)
    };

    struct Row {
        item: SortItem,
        /// 行き先が決まった写真だけ
        destination: Option<String>,
    }
    // 大文字小文字だけ違う JXL（区別するファイルシステム）は、同じ JPEG を対として奪い合う
    let mut jxls_per_stem: HashMap<String, usize> = HashMap::new();
    for entry in &jxls {
        *jxls_per_stem.entry(stem_of(entry)).or_default() += 1;
    }

    let mut rows = Vec::with_capacity(jxls.len());
    for entry in &jxls {
        let stem = stem_of(entry);
        let pair = jpegs.get(&stem).map(Vec::as_slice).unwrap_or(&[]);
        let shared = jxls_per_stem[&stem] > 1;
        let paired = (pair.len() == 1 && !shared).then(|| &pair[0]);
        let mut taken_at = None;
        let verdict = judge(entry, pair, shared, config.cutoff_hour, &mut taken_at);
        let action = match verdict {
            Err(e) => SortAction::Keep {
                reason: KeepReason::Unreadable {
                    message: format!("{e:#}"),
                },
            },
            Ok(Verdict::Keep(reason)) => SortAction::Keep { reason },
            Ok(Verdict::Move(folder, jpeg)) => {
                let day = root.join(&folder);
                let jpeg_name = format!(
                    "{}.{JPEG_EXT}",
                    entry
                        .path
                        .file_stem()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .to_lowercase()
                );
                let in_jpeg = has_name(day.join(JPEG_DIR), &jpeg_name);
                match (has_name(day, &entry.name.to_lowercase()), in_jpeg) {
                    (Ok(in_day), Ok(in_jpeg)) => SortAction::Move {
                        folder,
                        jpeg,
                        overwrite: in_day || in_jpeg,
                    },
                    (Err(message), _) | (_, Err(message)) => SortAction::Keep {
                        reason: KeepReason::Unreadable { message },
                    },
                }
            }
        };
        let destination = match &action {
            SortAction::Move { folder, .. } => Some(folder.clone()),
            SortAction::Keep { .. } => None,
        };
        rows.push(Row {
            item: SortItem {
                jxl_name: entry.name.clone(),
                paired_jpeg_name: paired.map(|p| p.name.clone()),
                taken_at,
                action,
                jxl_path: entry.path.clone(),
                paired_jpeg_path: paired.map(|p| p.path.clone()),
            },
            destination,
        });
    }

    // 受け箱の中の衝突（同じ行き先の同じ小文字名）は、他の判定が済んだ後に決める
    let mut groups: HashMap<(String, String), Vec<usize>> = HashMap::new();
    for (i, row) in rows.iter().enumerate() {
        if let Some(folder) = &row.destination {
            groups
                .entry((folder.clone(), row.item.jxl_name.to_lowercase()))
                .or_default()
                .push(i);
        }
    }
    for members in groups.values().filter(|m| m.len() > 1) {
        for &i in members {
            let others = members
                .iter()
                .filter(|&&j| j != i)
                .map(|&j| rows[j].item.jxl_name.clone())
                .collect();
            rows[i].item.action = SortAction::Keep {
                reason: KeepReason::NameCollision { others },
            };
        }
    }
    // 受け箱の列挙順（`by_name`）のまま返す
    Ok(rows.into_iter().map(|r| r.item).collect())
}

#[cfg(test)]
mod tests {
    use super::super::test_jxl::*;
    use super::super::*;
    use std::fs;
    use std::path::Path;

    const DATE: &str = "2026:11:23 23:41:00";

    struct Dirs {
        _tmp: tempfile::TempDir,
        inbox: PathBuf,
        root: PathBuf,
    }

    fn dirs() -> Dirs {
        let tmp = tempfile::tempdir().unwrap();
        let inbox = tmp.path().join("inbox");
        let root = tmp.path().join("root");
        fs::create_dir_all(&inbox).unwrap();
        fs::create_dir_all(&root).unwrap();
        Dirs {
            _tmp: tmp,
            inbox,
            root,
        }
    }

    fn dated_jxl(date: &str) -> Vec<u8> {
        with_metadata(Some(exif_with_date(Some(date))), None)
    }

    fn plan(d: &Dirs) -> SortPlan {
        plan_sort(&d.inbox, &d.root, &SortConfig::default()).unwrap()
    }

    /// 受け箱にある `name` が計画に現れたことを前提として確かめて、その項目を返す
    fn item<'a>(d: &Dirs, plan: &'a SortPlan, name: &str) -> &'a SortItem {
        assert!(
            d.inbox.join(name).exists(),
            "precondition: {name} is in the inbox"
        );
        plan.items
            .iter()
            .find(|i| i.jxl_name == name)
            .unwrap_or_else(|| panic!("precondition: {name} is in the plan"))
    }

    fn keep(reason: KeepReason) -> SortAction {
        SortAction::Keep { reason }
    }

    fn mv(folder: &str, jpeg: JpegSource, overwrite: bool) -> SortAction {
        SortAction::Move {
            folder: folder.into(),
            jpeg,
            overwrite,
        }
    }

    fn write(dir: &Path, name: &str, bytes: &[u8]) {
        fs::write(dir.join(name), bytes).unwrap();
    }

    #[test]
    fn a_jxl_moves_to_its_capture_day_folder() {
        let d = dirs();
        write(&d.inbox, "a.jxl", &dated_jxl(DATE));
        let p = plan(&d);
        let it = item(&d, &p, "a.jxl");
        assert_eq!(it.action, mv("261123", JpegSource::Generate, false));
        assert_eq!(it.taken_at.as_deref(), Some("2026-11-23 23:41:00"));
        assert_eq!(it.paired_jpeg_name, None);
    }

    #[test]
    fn the_cutoff_hour_decides_the_folder() {
        let d = dirs();
        write(&d.inbox, "a.jxl", &dated_jxl("2026:11:24 03:00:00"));
        let p = plan_sort(
            &d.inbox,
            &d.root,
            &SortConfig {
                cutoff_hour: 3,
                quality: 90,
            },
        )
        .unwrap();
        assert_eq!(
            item(&d, &p, "a.jxl").action,
            mv("261124", JpegSource::Generate, false)
        );
        let p = plan(&d);
        assert_eq!(
            item(&d, &p, "a.jxl").action,
            mv("261123", JpegSource::Generate, false)
        );
    }

    #[test]
    fn a_same_named_jpeg_is_paired_regardless_of_extension_case() {
        let d = dirs();
        write(&d.inbox, "a.jxl", &dated_jxl(DATE));
        write(&d.inbox, "a.JPEG", &small_jpeg());
        let p = plan(&d);
        let it = item(&d, &p, "a.jxl");
        assert_eq!(it.action, mv("261123", JpegSource::Paired, false));
        assert_eq!(it.paired_jpeg_name.as_deref(), Some("a.JPEG"));
    }

    #[test]
    fn two_pair_candidates_keep_the_photo() {
        let d = dirs();
        write(&d.inbox, "a.jxl", &dated_jxl(DATE));
        write(&d.inbox, "a.jpg", &small_jpeg());
        write(&d.inbox, "a.jpeg", &small_jpeg());
        let p = plan(&d);
        assert_eq!(
            item(&d, &p, "a.jxl").action,
            keep(KeepReason::AmbiguousPair {
                candidates: vec!["a.jpeg".into(), "a.jpg".into()]
            })
        );
    }

    #[cfg_attr(
        any(windows, target_os = "macos"),
        ignore = "大文字小文字を区別しないファイルシステムでは、大文字小文字だけ違う名前を同じフォルダーに置けない"
    )]
    #[test]
    fn case_only_different_jxls_sharing_one_jpeg_are_kept_as_ambiguous() {
        let d = dirs();
        // 撮影日が違うので行き先も違い、名前の衝突にはならない
        write(&d.inbox, "A.jxl", &dated_jxl(DATE));
        write(&d.inbox, "a.jxl", &dated_jxl("2026:11:25 12:00:00"));
        write(&d.inbox, "a.jpg", &small_jpeg());
        write(&d.inbox, "z.jxl", &dated_jxl(DATE));
        write(&d.inbox, "z.jpg", &small_jpeg());
        let p = plan(&d);
        for name in ["A.jxl", "a.jxl"] {
            let it = item(&d, &p, name);
            assert_eq!(
                it.action,
                keep(KeepReason::AmbiguousPair {
                    candidates: vec!["a.jpg".into()]
                }),
                "{name}"
            );
            assert_eq!(it.paired_jpeg_name, None, "{name}");
        }
        // 前提: 1 対 1 の対は巻き込まれず移る
        let z = item(&d, &p, "z.jxl");
        assert_eq!(z.action, mv("261123", JpegSource::Paired, false));
        assert_eq!(z.paired_jpeg_name.as_deref(), Some("z.jpg"));
    }

    /// Mac が外付けに作る付属ファイルは、写真としても対の JPEG としても数えない
    #[test]
    fn names_starting_with_a_dot_are_not_listed() {
        let d = dirs();
        write(&d.inbox, "a2.jxl", &dated_jxl(DATE));
        write(&d.inbox, "a10.jxl", &dated_jxl(DATE));
        write(&d.inbox, "._a2.jxl", b"Mac OS X");
        write(&d.inbox, "._a2.jpg", b"Mac OS X");
        let names: Vec<_> = plan(&d).items.into_iter().map(|i| i.jxl_name).collect();
        assert_eq!(names, ["a2.jxl", "a10.jxl"]);
    }

    #[test]
    fn an_hdr_jxl_without_a_paired_jpeg_stays_in_the_inbox() {
        let d = dirs();
        write(
            &d.inbox,
            "h.jxl",
            &wrap_codestream(hdr_pq_codestream(), Some(exif_with_date(Some(DATE))), None),
        );
        let p = plan(&d);
        assert_eq!(
            item(&d, &p, "h.jxl").action,
            keep(KeepReason::HdrWithoutPair)
        );
    }

    #[test]
    fn an_hdr_jxl_with_a_paired_jpeg_moves() {
        let d = dirs();
        write(
            &d.inbox,
            "h.jxl",
            &wrap_codestream(hdr_pq_codestream(), Some(exif_with_date(Some(DATE))), None),
        );
        write(&d.inbox, "h.jpg", &small_jpeg());
        let p = plan(&d);
        assert_eq!(
            item(&d, &p, "h.jxl").action,
            mv("261123", JpegSource::Paired, false)
        );
    }

    #[test]
    fn a_jxl_without_capture_date_stays_in_the_inbox() {
        let d = dirs();
        write(&d.inbox, "none.jxl", &with_metadata(None, None));
        write(
            &d.inbox,
            "nodate.jxl",
            &with_metadata(Some(exif_with_date(None)), None),
        );
        write(
            &d.inbox,
            "blank.jxl",
            &with_metadata(Some(exif_with_date(Some("    :  :     :  :  "))), None),
        );
        let p = plan(&d);
        for name in ["none.jxl", "nodate.jxl", "blank.jxl"] {
            let it = item(&d, &p, name);
            assert_eq!(it.action, keep(KeepReason::NoCaptureDate), "{name}");
            assert_eq!(it.taken_at, None, "{name}");
        }
    }

    #[test]
    fn a_jxl_with_only_datetime_stays_in_the_inbox() {
        let d = dirs();
        write(
            &d.inbox,
            "a.jxl",
            &with_metadata(Some(exif_with_datetime_only(DATE)), None),
        );
        let p = plan(&d);
        assert_eq!(
            item(&d, &p, "a.jxl").action,
            keep(KeepReason::NoCaptureDate)
        );
    }

    #[test]
    fn a_file_named_jxl_that_is_not_jxl_is_unreadable() {
        let d = dirs();
        let png = {
            let mut out = std::io::Cursor::new(Vec::new());
            image::DynamicImage::ImageRgb8(image::RgbImage::new(2, 2))
                .write_to(&mut out, image::ImageFormat::Png)
                .unwrap();
            out.into_inner()
        };
        write(&d.inbox, "a.jxl", &png);
        write(&d.inbox, "ok.jxl", &dated_jxl(DATE));
        let p = plan(&d);
        assert!(matches!(
            item(&d, &p, "a.jxl").action,
            SortAction::Keep {
                reason: KeepReason::Unreadable { .. }
            }
        ));
        // 1 枚が読めなくても他の写真は計画に載る
        assert_eq!(
            item(&d, &p, "ok.jxl").action,
            mv("261123", JpegSource::Generate, false)
        );
    }

    #[test]
    fn a_truncated_jxl_with_a_paired_jpeg_stays_in_the_inbox() {
        let d = dirs();
        let whole = dated_jxl(DATE);
        write(&d.inbox, "a.jxl", &whole[..whole.len() - 10]);
        write(&d.inbox, "a.jpg", &small_jpeg());
        let p = plan(&d);
        assert!(matches!(
            item(&d, &p, "a.jxl").action,
            SortAction::Keep {
                reason: KeepReason::Unreadable { .. }
            }
        ));
    }

    #[test]
    fn eoi_missing_paired_jpeg_stays_in_the_inbox() {
        let d = dirs();
        let jpeg = small_jpeg();
        assert_eq!(
            &jpeg[jpeg.len() - 2..],
            [0xFF, 0xD9],
            "precondition: the sample ends with EOI"
        );
        write(&d.inbox, "a.jxl", &dated_jxl(DATE));
        write(&d.inbox, "a.jpg", &jpeg[..jpeg.len() - 2]);
        let p = plan(&d);
        assert!(matches!(
            item(&d, &p, "a.jxl").action,
            SortAction::Keep {
                reason: KeepReason::Unreadable { .. }
            }
        ));
    }

    #[test]
    fn orphan_jpegs_and_subfolders_are_not_listed() {
        let d = dirs();
        write(&d.inbox, "a.jxl", &dated_jxl(DATE));
        write(&d.inbox, "b.jpg", &small_jpeg());
        write(&d.inbox, "notes.txt", b"x");
        fs::create_dir(d.inbox.join("sub")).unwrap();
        write(&d.inbox.join("sub"), "c.jxl", &dated_jxl(DATE));
        let p = plan(&d);
        item(&d, &p, "a.jxl");
        assert_eq!(
            p.items.len(),
            1,
            "{:?}",
            p.items.iter().map(|i| &i.jxl_name).collect::<Vec<_>>()
        );
    }

    #[test]
    fn extension_case_does_not_matter_for_jxl() {
        let d = dirs();
        write(&d.inbox, "a.JXL", &dated_jxl(DATE));
        let p = plan(&d);
        assert_eq!(
            item(&d, &p, "a.JXL").action,
            mv("261123", JpegSource::Generate, false)
        );
    }

    #[cfg_attr(
        any(windows, target_os = "macos"),
        ignore = "大文字小文字を区別しないファイルシステムでは、大文字小文字だけ違う名前を同じフォルダーに置けない"
    )]
    #[test]
    fn case_only_different_names_with_the_same_destination_are_all_kept() {
        let d = dirs();
        write(&d.inbox, "A.jxl", &dated_jxl(DATE));
        write(&d.inbox, "a.jxl", &dated_jxl(DATE));
        write(&d.inbox, "z.jxl", &dated_jxl(DATE));
        let p = plan(&d);
        assert_eq!(
            item(&d, &p, "A.jxl").action,
            keep(KeepReason::NameCollision {
                others: vec!["a.jxl".into()]
            })
        );
        assert_eq!(
            item(&d, &p, "a.jxl").action,
            keep(KeepReason::NameCollision {
                others: vec!["A.jxl".into()]
            })
        );
        // 無関係な写真は巻き込まれない
        assert_eq!(
            item(&d, &p, "z.jxl").action,
            mv("261123", JpegSource::Generate, false)
        );
    }

    #[cfg_attr(
        any(windows, target_os = "macos"),
        ignore = "大文字小文字を区別しないファイルシステムでは、大文字小文字だけ違う名前を同じフォルダーに置けない"
    )]
    #[test]
    fn case_only_different_names_on_different_days_both_move() {
        let d = dirs();
        write(&d.inbox, "A.jxl", &dated_jxl(DATE));
        write(&d.inbox, "a.jxl", &dated_jxl("2026:11:25 12:00:00"));
        let p = plan(&d);
        assert_eq!(
            item(&d, &p, "A.jxl").action,
            mv("261123", JpegSource::Generate, false)
        );
        assert_eq!(
            item(&d, &p, "a.jxl").action,
            mv("261125", JpegSource::Generate, false)
        );
    }

    #[test]
    fn an_existing_jxl_or_jpeg_in_the_destination_is_an_overwrite() {
        let d = dirs();
        write(&d.inbox, "a.jxl", &dated_jxl(DATE));
        // 前提: 何も無ければ上書きではない
        let p = plan(&d);
        assert_eq!(
            item(&d, &p, "a.jxl").action,
            mv("261123", JpegSource::Generate, false)
        );

        fs::create_dir_all(d.root.join("261123")).unwrap();
        write(&d.root.join("261123"), "A.JXL", b"old");
        let p = plan(&d);
        assert_eq!(
            item(&d, &p, "a.jxl").action,
            mv("261123", JpegSource::Generate, true)
        );
        fs::remove_file(d.root.join("261123/A.JXL")).unwrap();

        fs::create_dir_all(d.root.join("261123/jpeg")).unwrap();
        write(&d.root.join("261123/jpeg"), "a.jpg", b"old");
        let p = plan(&d);
        assert_eq!(
            item(&d, &p, "a.jxl").action,
            mv("261123", JpegSource::Generate, true)
        );
    }

    #[test]
    fn a_file_in_another_day_folder_is_not_an_overwrite() {
        let d = dirs();
        write(&d.inbox, "a.jxl", &dated_jxl(DATE));
        fs::create_dir_all(d.root.join("261122/jpeg")).unwrap();
        write(&d.root.join("261122"), "a.jxl", b"old");
        write(&d.root.join("261122/jpeg"), "a.jpg", b"old");
        let p = plan(&d);
        assert_eq!(
            item(&d, &p, "a.jxl").action,
            mv("261123", JpegSource::Generate, false)
        );
    }

    #[cfg_attr(
        any(windows, target_os = "macos"),
        ignore = "大文字小文字を区別しないファイルシステムでは、大文字小文字だけ違う名前を同じフォルダーに置けない"
    )]
    #[test]
    fn items_are_sorted_by_lowercase_name_then_by_name() {
        let d = dirs();
        for name in ["b.jxl", "B.jxl", "a.jxl", "C.jxl"] {
            write(&d.inbox, name, &with_metadata(None, None));
        }
        let p = plan(&d);
        let names: Vec<_> = p.items.iter().map(|i| i.jxl_name.as_str()).collect();
        assert_eq!(names, ["a.jxl", "B.jxl", "b.jxl", "C.jxl"]);
    }

    #[cfg(unix)]
    #[test]
    fn symlinks_are_not_followed() {
        let d = dirs();
        write(&d.root, "real.jxl", &dated_jxl(DATE));
        std::os::unix::fs::symlink(d.root.join("real.jxl"), d.inbox.join("link.jxl")).unwrap();
        write(&d.inbox, "a.jxl", &dated_jxl(DATE));
        let p = plan(&d);
        item(&d, &p, "a.jxl");
        assert_eq!(p.items.len(), 1);
    }
}
