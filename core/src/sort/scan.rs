//! 受け箱の列挙と、写真ごとの行き先・状態の判定（画素は読まない）。
//! 上書きになる写真だけは、古い版と新しい版の★・タイトル・コメントも読む

use super::date::{self, CaptureTime};
use super::{JpegSource, KeepReason, SortAction, SortConfig, SortItem};
use crate::decode::{self, Format, jxl::Completeness};
use crate::{FileStamp, metadata, output_exif};
use anyhow::{Context, Result, anyhow};
use exif::{In, Tag, Value};
use std::cmp::Ordering;
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{ErrorKind, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

/// 対の JPEG の書き出しがこれを超えて古ければ（秒）、前の書き出しの残りを疑って知らせる。同じ回の書き出しでも、
/// JPEG と JPEG XL を続けて別々に書き出すと数十分は離れる
const STALE_PAIR: i64 = 60 * 60;

/// JPEG のサブフォルダー名と、配布用 JPEG の拡張子（行き先の名前は常にこれ）
pub(crate) const JPEG_DIR: &str = "jpeg";
pub(super) const JPEG_EXT: &str = "jpg";

struct Entry {
    name: String,
    path: PathBuf,
}

/// 名前の昇順（写真の一覧と同じ規則）
fn by_name(a: &Entry, b: &Entry) -> Ordering {
    crate::compare_names(&a.name, &b.name)
}

/// 行き先のフォルダーにあるもの（小文字の名前から、その名前のパス全部）。フォルダーが無ければ空
type Listing = HashMap<String, Vec<PathBuf>>;

fn list_names(dir: &Path) -> Result<Listing> {
    let read = match fs::read_dir(dir) {
        Ok(read) => read,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Listing::new()),
        Err(e) => return Err(e).with_context(|| format!("Failed to read {}", dir.display())),
    };
    let mut listing = Listing::new();
    for entry in read {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().to_lowercase();
        listing.entry(name).or_default().push(entry.path());
    }
    Ok(listing)
}

/// `old` のどれかにだけ付いている★・タイトル・コメントがあるか。値が違うだけなら数えない
/// （書き出し直した側の値が新しい）。読めないファイルは判定できないので数えない
fn drops_metadata(old: &[PathBuf], new: &Path) -> bool {
    let read = |path: &Path| {
        metadata::read_metadata_fast(path)
            .ok()
            .map(|read| read.metadata.normalized())
    };
    if old.is_empty() {
        return false;
    }
    let Some(new) = read(new) else {
        return false;
    };
    old.iter().filter_map(|path| read(path)).any(|old| {
        // JPEG の Exif `ImageDescription` はタイトルとして読むが、LrC などはキャプションの写しを入れる。
        // コメントと同じ値のタイトルは、コメントのほうだけで見る
        let title = old.title.is_some() && old.title != old.comment;
        (title && new.title.is_none())
            || (old.comment.is_some() && new.comment.is_none())
            || (old.rating.is_some() && new.rating.is_none())
    })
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

/// 書き出した日時（Exif の `DateTime`）と、その機体の時差（`OffsetTime`）
type ExportTime = (CaptureTime, Option<i64>);

/// 写真の中の、書き出した日時。無い・読めないときは `None`
///
/// 更新日時は使わない。★を保存すると JPEG XL の更新日時だけが新しくなり、正しい対まで古く見える
fn export_time(path: &Path) -> Option<ExportTime> {
    let format = decode::sniff(path).ok()?;
    let exif = output_exif::load(path, format).ok()??;
    let text = |tag| match &exif.get_field(tag, In::PRIMARY)?.value {
        Value::Ascii(values) => Some(String::from_utf8_lossy(values.first()?).into_owned()),
        _ => None,
    };
    let time = date::parse_exif_datetime(&text(Tag::DateTime)?)?;
    let offset = text(Tag::OffsetTime).and_then(|t| date::parse_exif_offset(&t));
    Some((time, offset))
}

/// 対の JPEG の書き出しが、JPEG XL より [`STALE_PAIR`] を超えて前か。比べられないときは `false`
fn is_stale_pair(jxl: &Path, jpeg: &Path) -> bool {
    let (Some((jxl, jxl_offset)), Some((jpeg, jpeg_offset))) =
        (export_time(jxl), export_time(jpeg))
    else {
        return false;
    };
    let offsets = match (jxl_offset, jpeg_offset) {
        (Some(jxl), Some(jpeg)) => jxl - jpeg,
        (None, None) => 0,
        // 片方だけでは、同じ時計で比べられない
        _ => return false,
    };
    // 現地時刻から時差を引くと UTC になる
    jxl.seconds() - jpeg.seconds() - offsets > STALE_PAIR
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
    needs_decode_check: &mut bool,
) -> Result<Verdict> {
    if decode::sniff(&entry.path)? != Format::Jxl {
        return Err(anyhow!("Not a JPEG XL file"));
    }
    match decode::jxl_completeness(&entry.path)? {
        Completeness::Complete => {}
        Completeness::Truncated => return Err(anyhow!("JPEG XL file is truncated")),
        Completeness::Unknown => *needs_decode_check = true,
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

/// 写真ごとの項目と、対になる JPEG XL の無い JPEG の名前
pub(super) fn build_items(
    inbox: &Path,
    root: &Path,
    config: &SortConfig,
) -> Result<(Vec<SortItem>, Vec<String>)> {
    let (jxls, jpegs) = list_inbox(inbox)?;
    let stem_of = |e: &Entry| {
        e.path
            .file_stem()
            .map(|s| s.to_string_lossy().to_lowercase())
            .unwrap_or_default()
    };

    // 行き先ごとの既存のファイル。同じフォルダーは 1 回だけ読む
    let mut listings: HashMap<PathBuf, Result<Listing, String>> = HashMap::new();
    let mut existing = |dir: PathBuf, name: &str| -> Result<Vec<PathBuf>, String> {
        listings
            .entry(dir)
            .or_insert_with_key(|dir| list_names(dir).map_err(|e| format!("{e:#}")))
            .as_ref()
            .map(|listing| listing.get(name).cloned().unwrap_or_default())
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
        // 中身を読む前に取る。読んだ後だと、間に書き直されたものを「計画どおり」と見てしまう
        let jxl_stamp = FileStamp::read(&entry.path).ok();
        let paired_jpeg_stamp = paired.and_then(|p| FileStamp::read(&p.path).ok());
        let stale_pair = paired.is_some_and(|p| is_stale_pair(&entry.path, &p.path));
        let mut taken_at = None;
        let mut needs_decode_check = false;
        let mut drops = false;
        let verdict = judge(
            entry,
            pair,
            shared,
            config.cutoff_hour,
            &mut taken_at,
            &mut needs_decode_check,
        );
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
                let old_jpegs = existing(day.join(JPEG_DIR), &jpeg_name);
                match (existing(day, &entry.name.to_lowercase()), old_jpegs) {
                    (Ok(old_jxls), Ok(old_jpegs)) => {
                        // JPEG を作る写真では、新しい JPEG の情報は JPEG XL から来る
                        let new_jpeg = paired.map_or(&entry.path, |p| &p.path);
                        drops = drops_metadata(&old_jxls, &entry.path)
                            || drops_metadata(&old_jpegs, new_jpeg);
                        SortAction::Move {
                            folder,
                            jpeg,
                            overwrite: !old_jxls.is_empty() || !old_jpegs.is_empty(),
                        }
                    }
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
                stale_pair: stale_pair && destination.is_some(),
                drops_metadata: drops,
                action,
                jxl_path: entry.path.clone(),
                paired_jpeg_path: paired.map(|p| p.path.clone()),
                jxl_stamp,
                paired_jpeg_stamp,
                needs_decode_check,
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
            let item = &mut rows[i].item;
            item.action = SortAction::Keep {
                reason: KeepReason::NameCollision { others },
            };
            item.stale_pair = false;
            item.drops_metadata = false;
        }
    }
    let mut orphans: Vec<&Entry> = jpegs
        .iter()
        .filter(|(stem, _)| !jxls_per_stem.contains_key(*stem))
        .flat_map(|(_, list)| list)
        .collect();
    orphans.sort_by(|a, b| by_name(a, b));
    let orphans = orphans.into_iter().map(|e| e.name.clone()).collect();
    // 受け箱の列挙順（`by_name`）のまま返す
    Ok((rows.into_iter().map(|r| r.item).collect(), orphans))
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

    /// 長さだけを見ると揃って見える形。対の JPEG があると、移す前に JPEG XL をデコードしない
    #[test]
    fn a_jxl_cut_between_boxes_stays_even_with_a_paired_jpeg() {
        let exif = || exif_with_date(Some(DATE));
        let (head, tail) = BASE_CODESTREAM.split_at(BASE_CODESTREAM.len() / 2);
        let part = |index: [u8; 4], body: &[u8]| boxed(b"jxlp", &[&index[..], body].concat());
        let first = part([0, 0, 0, 0], head);
        let last = part([0x80, 0, 0, 1], tail);

        let d = dirs();
        for (name, boxes) in [
            ("whole", vec![first.clone(), last]),
            ("cut", vec![first]),
            ("empty", vec![]),
        ] {
            let bytes = with_codestream_boxes(exif(), &boxes);
            write(&d.inbox, &format!("{name}.jxl"), &bytes);
            write(&d.inbox, &format!("{name}.jpg"), &small_jpeg());
        }
        let p = plan(&d);
        // 前提: 2 つに分けただけのものは移る
        assert_eq!(
            item(&d, &p, "whole.jxl").action,
            mv("261123", JpegSource::Paired, false)
        );
        for name in ["cut.jxl", "empty.jxl"] {
            assert_eq!(
                item(&d, &p, name).action,
                keep(KeepReason::Unreadable {
                    message: "JPEG XL file is truncated".into()
                }),
                "{name}"
            );
        }
    }

    #[test]
    fn jpegs_without_a_jxl_are_named_in_the_plan() {
        let d = dirs();
        write(&d.inbox, "a.jxl", &dated_jxl(DATE));
        write(&d.inbox, "A.JPG", &small_jpeg());
        for name in ["x10.jpg", "x2.JPEG", "b.jpg"] {
            write(&d.inbox, name, &small_jpeg());
        }
        assert_eq!(plan(&d).orphan_jpegs, ["b.jpg", "x2.JPEG", "x10.jpg"]);
    }

    /// 境界は 1 時間ちょうど（印なし）と、それを 1 秒越えたところ
    #[test]
    fn a_jpeg_exported_much_earlier_than_the_jxl_is_marked() {
        let at = |time: &'static str, offset| Some((time, offset));
        let jst = Some("+09:00");
        let jxl = at("2026:12:01 00:30:00", jst);
        let d = dirs();
        let cases = [
            ("hour", jxl, at("2026:11:30 23:30:00", jst), false),
            ("old", jxl, at("2026:11:30 23:29:59", jst), true),
            ("newer", jxl, at("2026:12:01 09:00:00", jst), false),
            // 時差の違う機体。下の 2 つは、同じ時刻と、2 時間前
            (
                "abroad",
                jxl,
                at("2026:11:30 07:30:00", Some("-08:00")),
                false,
            ),
            (
                "abroad-old",
                jxl,
                at("2026:11:30 05:30:00", Some("-08:00")),
                true,
            ),
            (
                "no-offset",
                at("2026:12:01 00:30:00", None),
                at("2026:11:30 22:00:00", None),
                true,
            ),
            // 比べられないものは知らせない
            ("one-offset", jxl, at("2026:11:30 22:00:00", None), false),
            ("no-time", jxl, None, false),
            ("blank", jxl, at("    :  :     :  :  ", jst), false),
        ];
        for (stem, jxl, jpeg, _) in cases {
            let exif =
                |(time, offset): (&str, Option<&str>)| exif_with_export_time(DATE, time, offset);
            write(
                &d.inbox,
                &format!("{stem}.jxl"),
                &with_metadata(jxl.map(exif), None),
            );
            let jpeg = jpeg.map_or_else(small_jpeg, |time| small_jpeg_with_exif(&exif(time)));
            write(&d.inbox, &format!("{stem}.jpg"), &jpeg);
        }
        let p = plan(&d);
        for (stem, _, _, stale) in cases {
            let it = item(&d, &p, &format!("{stem}.jxl"));
            assert_eq!(it.action, mv("261123", JpegSource::Paired, false), "{stem}");
            assert_eq!(it.stale_pair, stale, "{stem}");
        }
    }

    /// ★・タイトル・コメントの保存は、更新日時を新しくするが、書き出しの日時は変えない
    #[test]
    fn saving_metadata_does_not_make_the_pair_look_stale() {
        let exported = "2026:12:01 00:30:00";
        let exif = exif_with_export_time(DATE, exported, Some("+09:00"));
        let d = dirs();
        write(&d.inbox, "a.jxl", &with_metadata(Some(exif.clone()), None));
        write(&d.inbox, "a.jpg", &small_jpeg_with_exif(&exif));
        for name in ["a.jxl", "a.jpg"] {
            let path = d.inbox.join(name);
            let long_ago = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
            fs::File::options()
                .write(true)
                .open(&path)
                .unwrap()
                .set_modified(long_ago)
                .unwrap();
            let before = super::export_time(&path);
            assert!(before.is_some(), "前提: {name} に書き出しの日時がある");
            crate::metadata::write_metadata(
                &path,
                &crate::metadata::EditableMetadata {
                    title: Some("t".into()),
                    comment: Some("c".into()),
                    rating: Some(4),
                },
            )
            .unwrap();
            assert_ne!(
                fs::metadata(&path).unwrap().modified().unwrap(),
                long_ago,
                "前提: {name} の更新日時が変わる"
            );
            assert_eq!(super::export_time(&path), before, "{name}");
            if name == "a.jxl" {
                // JPEG XL だけに★を付けた、いつもの使い方
                assert!(!item(&d, &plan(&d), "a.jxl").stale_pair);
            }
        }
    }

    fn xmp(rating: Option<u8>, title: Option<&str>) -> Vec<u8> {
        let rating = rating.map_or(String::new(), |r| format!("<xmp:Rating>{r}</xmp:Rating>"));
        let title = title.map_or(String::new(), |t| {
            format!(
                "<dc:title><rdf:Alt><rdf:li xml:lang=\"x-default\">{t}</rdf:li></rdf:Alt></dc:title>"
            )
        });
        format!(
            "<x:xmpmeta xmlns:x=\"adobe:ns:meta/\">\
             <rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">\
             <rdf:Description xmlns:dc=\"http://purl.org/dc/elements/1.1/\" \
             xmlns:xmp=\"http://ns.adobe.com/xap/1.0/\">{rating}{title}\
             </rdf:Description></rdf:RDF></x:xmpmeta>"
        )
        .into_bytes()
    }

    #[test]
    fn an_overwrite_that_drops_the_rating_or_title_is_marked() {
        let old_and_new = [
            ("rating", (Some(5), None), (None, None), true),
            ("title", (None, Some("t")), (Some(3), None), true),
            // 両方にあって値が違うだけなら、書き出し直した側が新しい
            ("changed", (Some(5), None), (Some(3), None), false),
            ("plain", (None, None), (Some(3), None), false),
        ];
        let d = dirs();
        let day = d.root.join("261123");
        fs::create_dir_all(&day).unwrap();
        let jxl = |(rating, title)| {
            with_metadata(Some(exif_with_date(Some(DATE))), Some(&xmp(rating, title)))
        };
        for (stem, old, new, _) in old_and_new {
            write(&day, &format!("{stem}.JXL"), &jxl(old));
            write(&d.inbox, &format!("{stem}.jxl"), &jxl(new));
        }
        let p = plan(&d);
        for (stem, _, _, expected) in old_and_new {
            let it = item(&d, &p, &format!("{stem}.jxl"));
            assert_eq!(it.action, mv("261123", JpegSource::Generate, true));
            assert_eq!(it.drops_metadata, expected, "{stem}");
        }
    }

    /// 配布用の JPEG にだけ★を付けていた場合。対の JPEG と比べる
    #[test]
    fn a_rating_only_on_the_old_jpeg_is_marked() {
        let d = dirs();
        let old = d.root.join("261123/jpeg");
        fs::create_dir_all(&old).unwrap();
        for stem in ["rated", "plain"] {
            write(&d.inbox, &format!("{stem}.jxl"), &dated_jxl(DATE));
            write(&d.inbox, &format!("{stem}.jpg"), &small_jpeg());
            write(&old, &format!("{stem}.jpg"), &small_jpeg());
        }
        crate::metadata::write_metadata(
            &old.join("rated.jpg"),
            &crate::metadata::EditableMetadata {
                rating: Some(4),
                ..Default::default()
            },
        )
        .unwrap();
        let p = plan(&d);
        assert!(item(&d, &p, "rated.jxl").drops_metadata);
        assert!(!item(&d, &p, "plain.jxl").drops_metadata);
    }
}
