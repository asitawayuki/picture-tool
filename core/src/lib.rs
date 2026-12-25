//! 画像変換の共有ロジック。CLI（`picture-tool`）と GUI（`picture-tool-gui`）の
//! 両方がこのクレートだけを通して画像を扱う。
//!
//! **Tauri に依存しない。** 進捗とキャンセルは [`ProgressCallback`] で受け渡し、
//! 呼び出し元の UI とは疎に保つ。
//!
//! # 公開 API の地図
//!
//! | 分類 | API |
//! |------|-----|
//! | 検証・収集 | [`validate_config`], [`is_supported_image`], [`collect_image_files`], [`is_output_name`], [`compare_names`] |
//! | 変換 | [`process_image`], [`process_batch`]（[`ProgressCallback`] で進捗とキャンセル） |
//! | EXIF | [`read_exif_info`], [`apply_orientation`], [`oriented_dimensions`], [`open_image_oriented`], [`image_dimensions_oriented`] |
//! | base64 出力（GUI 用） | [`generate_thumbnail_base64`], [`generate_full_image_base64`], [`generate_image_region_base64`], [`generate_exif_frame_preview_base64`]（下地は [`ExifFramePreviewSource`]） |
//! | Exif フレーム | [`exif_frame::render_exif_frame`], [`exif_frame::AssetDirs`], [`exif_frame::ExifAssets`], [`exif_frame::preset`] |
//! | メタデータ編集 | [`metadata::read_metadata`], [`metadata::write_metadata`], [`metadata::EditableMetadata`] |
//! | 撮影日での振り分け | [`sort::plan_sort`]（計画。何も書かない）→ [`sort::execute_sort`]（実行。古い版は OS のゴミ箱へ。[`ProgressCallback`] で進捗とキャンセル）, [`sort::SortConfig`], [`sort::SortReport`] |
//! | 定数・型 | [`Cancelled`]（着手前にキャンセルされた印のエラー型）, [`THUMBNAIL_MAX_DIMENSION`] |
//!
//! # 呼び出し側が守ること
//!
//! - **画像を開く公開関数はメモリ予算を借りる**（spec 2026-10-28。[`process_image`]・[`process_batch`]・
//!   [`open_image_oriented`]・[`generate_thumbnail_base64`]・[`generate_full_image_base64`]・
//!   [`ExifFramePreviewSource::load`]・[`sort::execute_sort`]）。**予算待ちで呼び出し元のスレッドが止まることがある。**
//!   予算は物理メモリの半分で、プロセス全体で 1 つ。上限（物理メモリの 3/4）を超える 1 枚は
//!   `OverMemoryLimit` の `Err` になる
//!
//! - **[`exif_frame::ExifAssets`] はバッチの前に 1 回だけ構築して使い回す。**
//!   画像ごとに作るとモデルマップを毎回読み直す。
//! - **このクレートは `eprintln!` しない。** 利用者に伝えるべき事象は
//!   [`ProcessResult::warnings`] や `ExifFrameOutput::warnings` /
//!   `ExifFramePreview::warnings`、[`metadata::write_metadata`] の戻り値に積んで
//!   呼び出し元へ返す。出すか捨てるかは境界（CLI は stderr、GUI は
//!   `gui/src/commands.rs`）が決める。**例外**: 外部ライブラリが壊れた入力で stderr に
//!   書くことは止められない（libdav1d のログ、`decode` の `guarded` が捕まえた panic の
//!   既定 hook のメッセージ）。これは core の `eprintln!` ではなく、既知の制限として許容する。
//! - **変換は元の画像ファイルを上書きしない。** 削除は `delete_originals` を
//!   立てたときだけで、頼まれたとおりに作れなかった写真（Exif フレームを付けられない・HDR・
//!   サイズ上限を超えた）と、変換の間に書き直された写真の元は残して警告する。例外の 1 つが [`metadata::write_metadata`] で、これは
//!   元ファイルのメタデータセグメントのみを差し替える（画素は再エンコード
//!   せずバイト単位で不変。読み戻し検証つきの原子的置換）。
//!   もう 1 つの例外が振り分け（[`sort::execute_sort`]）で、検証済みの移動（コピーを確かめ、書き込みを済ませてから受け箱の元を消す）と、
//!   上書き（古い版は OS のゴミ箱へ送り、送れないときは上書きせず受け箱に残す）をする。
//! - 画像の読み込みに失敗したらスキップして次へ進む。1 枚の失敗でバッチを
//!   止めない。

// 上の「`eprintln!` しない」を機械で守る。examples と spike のテストは計測のために
// 出力するので、Cargo.toml の [lints]（全ターゲットにかかる）ではなくライブラリにだけ掛ける
#![deny(clippy::print_stderr, clippy::print_stdout)]
#![forbid(unsafe_code)]

mod budget;
mod color;
mod decode;
mod durable;
mod encode;
pub mod exif_frame;
pub mod metadata;
pub mod model_map;
mod name_order;
mod output_exif;
pub mod sort;

/// メモリ予算の型。**計測とテスト用**（`core/examples/budget_batch.rs`）。CLI・GUI からは使わず、
/// 利用者向けの設定手段でもない（spec 2026-10-28 §6）。[`OverMemoryLimit`] は、上限を超えて弾かれた
/// 1 枚の `Err` を `downcast_ref` で見分けるのにも使える
#[doc(hidden)]
pub use budget::{Event, EventKind, MemoryBudget, OverMemoryLimit};

pub use name_order::compare_names;

use anyhow::{Context, Result};
use budget::estimate::{Work, estimate};
use image::metadata::Orientation;
use image::{DynamicImage, GenericImageView};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use walkdir::WalkDir;

// --- 型定義 ---

/// 変換モード
///
/// `clap` feature を有効にすると `ValueEnum` が derive され、CLI が
/// この enum を直接引数型に使える。以前は cli 側に同じ enum が複製されており、
/// core にモードを増やしてもコンパイルエラーにならなかった（S6-CLI-3）。
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "clap", derive(clap::ValueEnum))]
#[serde(rename_all = "lowercase")]
pub enum ConversionMode {
    Crop,
    Pad,
    Quality,
}

/// 背景色。pad の余白と、透過部分の塗りに使う
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "clap", derive(clap::ValueEnum))]
#[serde(rename_all = "lowercase")]
pub enum BackgroundColor {
    White,
    Black,
}

impl BackgroundColor {
    pub fn to_rgba(&self) -> image::Rgba<u8> {
        match self {
            BackgroundColor::White => image::Rgba([255, 255, 255, 255]),
            BackgroundColor::Black => image::Rgba([0, 0, 0, 255]),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProcessingConfig {
    pub mode: ConversionMode,
    pub bg_color: BackgroundColor,
    pub quality: u8,
    pub max_size_mb: usize,
    pub delete_originals: bool,
    /// 出力 4:5 キャンバスの幅の上限 (px)。None なら無制限（元の画素数を保つ）。
    /// 実効値は 4 の倍数に切り捨てられる。quality モードでは無視される。
    ///
    /// `#[serde(default)]` は GUI から来る JSON にこのフィールドが無くても
    /// デシリアライズが壊れないようにするため。
    #[serde(default)]
    pub max_width: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProcessResult {
    pub input_path: String,
    pub output_path: String,
    pub final_size_mb: f64,
    pub final_quality: Option<u8>,
    /// 品質を下限まで下げても `max_size_mb` を満たせなかった。
    /// 主機能であるサイズ制限が破られたことをサイレントにしないためのフラグ。
    #[serde(default)]
    pub size_limit_exceeded: bool,
    /// 元ファイルを消した。`delete_originals` でも、残した写真では偽（理由は `warnings`）
    #[serde(default)]
    pub original_deleted: bool,
    /// `X_processed.jpg` が既にあるか、同じ回のほかの写真が使うので、連番の名前にした。
    /// 見慣れた名前のほうが古い版でありうるので、利用者に知らせる
    #[serde(default)]
    pub renamed: bool,
    /// 色がずれた JPEG XL と同じ写真の JPEG（写真のフォルダーから見た相対パス。`X.jpg` か `jpeg/X.jpg`）。
    /// 色がずれていない・JPEG が無いなら `None`
    #[serde(default)]
    pub paired_jpeg: Option<String>,
    /// 処理は成功したが利用者に伝えるべき事象（EXIF 読み取り失敗、Exif フレームの
    /// フォールバック、元ファイル削除の失敗など）。core は自ら出力せず呼び出し元に委ねる。
    #[serde(default)]
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct ExifInfo {
    pub camera_make: Option<String>,
    pub camera_model: Option<String>,
    pub lens_model: Option<String>,
    pub focal_length: Option<String>,
    pub f_number: Option<String>,
    pub shutter_speed: Option<String>,
    pub iso: Option<u32>,
    pub date_taken: Option<String>,
    /// EXIF Orientation (1-8)。`None` は「タグ無し」＝変換不要。
    /// `image` クレートは読み込み時にこれを適用しないため、core 側で明示的に適用する。
    /// JPEG XL / AVIF では Exif に値があっても常に `None`（向きは画素側が正。`decode` 参照）。
    pub orientation: Option<u16>,
}

/// 進捗コールバック: (current, total, いま終わったファイル) -> bool（falseでキャンセル）
///
/// `process_batch` は rayon で並列処理するため、このコールバックは**複数のワーカースレッドから
/// 同時に呼ばれる**。`current` は完了順の通し番号であり、`files` の添字とも昇順とも対応しない
/// （例: 3, 1, 2 の順で呼ばれうる）。終わったファイルは `current` から引かず、3 つ目の引数を使う。
/// 実装側で共有状態を触る場合は自前で同期すること。
pub type ProgressCallback = Box<dyn Fn(usize, usize, &Path) -> bool + Send + Sync>;

/// `collect_image_files` の結果
#[derive(Debug, Default)]
pub struct CollectedImages {
    /// 収集できた画像ファイル
    pub files: Vec<PathBuf>,
    /// 権限エラー等で走査できずスキップしたエントリの説明。
    /// 空でない場合、`files` は入力フォルダーの全画像を網羅していない。
    pub skipped: Vec<String>,
}

// --- 公開API ---

/// 画像ファイルからEXIF情報を読み取る
/// ファイルが存在しない、またはEXIFデータがない場合はデフォルト値（Noneフィールド）を返す
pub fn read_exif_info(path: &Path) -> Result<ExifInfo> {
    let file = match std::fs::File::open(path) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(ExifInfo::default()),
        Err(e) => {
            return Err(e).with_context(|| format!("Failed to open for EXIF: {}", path.display()));
        }
    };
    let format = decode::sniff(path)?;
    // kamadak-exif のコンテナ判定は JPEG XL を知らないので、Exif ボックスを自前で取り出す。
    // 箱が壊れていても撮影情報の表示用なので、黙って無いものとする
    let parsed = if format == decode::Format::Jxl {
        drop(file);
        match decode::jxl_exif(path).ok().flatten() {
            Some(tiff) => exif::Reader::new().read_raw(tiff),
            None => return Ok(ExifInfo::default()),
        }
    } else {
        exif::Reader::new().read_from_container(&mut std::io::BufReader::new(file))
    };
    let exif_data = match parsed {
        Ok(e) => e,
        Err(_) => return Ok(ExifInfo::default()),
    };

    // 固定長の欄を NUL で詰めるカメラでは、値が複数（2 つ目以降は空）になる。空白だけなら無いものとする
    let get_text = |tag: exif::Tag| -> Option<String> {
        let field = exif_data.get_field(tag, exif::In::PRIMARY)?;
        let exif::Value::Ascii(parts) = &field.value else {
            return None;
        };
        parts
            .iter()
            .map(|part| String::from_utf8_lossy(part).trim().to_string())
            .find(|text| !text.is_empty())
    };

    let iso = exif_data
        .get_field(exif::Tag::PhotographicSensitivity, exif::In::PRIMARY)
        .and_then(|f| match f.value {
            exif::Value::Short(ref v) => v.first().map(|&x| x as u32),
            exif::Value::Long(ref v) => v.first().copied(),
            _ => f.display_value().to_string().parse::<u32>().ok(),
        });

    let get_rational = |tag: exif::Tag| -> Option<exif::Rational> {
        match &exif_data.get_field(tag, exif::In::PRIMARY)?.value {
            exif::Value::Rational(v) => v.first().copied(),
            _ => None,
        }
    };

    let shutter_speed = get_rational(exif::Tag::ExposureTime).and_then(shutter_text);

    let focal_length = get_rational(exif::Tag::FocalLength)
        .and_then(|value| rounded(value, 1))
        .map(|mm| format!("{mm}mm"));

    let f_number = get_rational(exif::Tag::FNumber)
        .and_then(|value| rounded(value, 2))
        .map(|f| format!("f/{f}"));

    let orientation = exif_data
        .get_field(exif::Tag::Orientation, exif::In::PRIMARY)
        .and_then(|f| f.value.get_uint(0))
        .and_then(|v| u16::try_from(v).ok())
        .filter(|v| (1..=8).contains(v))
        .filter(|_| format.exif_orientation_applies());

    Ok(ExifInfo {
        camera_make: get_text(exif::Tag::Make),
        camera_model: get_text(exif::Tag::Model),
        lens_model: get_text(exif::Tag::LensModel),
        focal_length,
        f_number,
        shutter_speed,
        iso,
        date_taken: exif_data
            .get_field(exif::Tag::DateTimeOriginal, exif::In::PRIMARY)
            .map(|f| {
                f.display_value()
                    .to_string()
                    .trim_matches('"')
                    .trim()
                    .to_string()
            })
            .filter(|text| !text.is_empty()),
        orientation,
    })
}

/// 露出時間（秒）を、カメラの表示に倣った文字にする。0 秒と分母 0 は値が無いものとする
///
/// 1/4 秒より短ければ `1/N`（端数は丸める）、それより長ければ小数 1 桁の秒。ちょうど `1/N` で
/// 表せるもの（1/2・1/3 秒）は分数のままにする
fn shutter_text(exif::Rational { num, denom }: exif::Rational) -> Option<String> {
    if num == 0 || denom == 0 {
        return None;
    }
    let seconds = f64::from(num) / f64::from(denom);
    if num < denom && (seconds < 0.25 || denom % num == 0) {
        return Some(format!("1/{}s", (1.0 / seconds).round()));
    }
    Some(format!("{}s", (seconds * 10.0).round() / 10.0))
}

/// 分数を小数 `digits` 桁までに丸める（末尾の 0 は付けない）。スマートフォンは F1.78 を
/// `1.7799999713880652` になる分数で書く。0 と分母 0 は値が無いものとする
fn rounded(exif::Rational { num, denom }: exif::Rational, digits: i32) -> Option<f64> {
    if denom == 0 {
        return None;
    }
    let scale = 10f64.powi(digits);
    let value = (f64::from(num) / f64::from(denom) * scale).round() / scale;
    (value > 0.0).then_some(value)
}

/// EXIF Orientation を画像に適用して「見たままの向き」に正規化する
///
/// `image` は読み込み時に Orientation を適用しない。適用しないと以下がすべて壊れる:
/// 縦横判定（`auto_placement` が Exif バーを誤った辺に付ける）、4:5 変換の基準、
/// そして出力（再エンコードで元 EXIF が失われるため 90 度傾いたまま残る）。
/// パイプラインの入口で一度だけ適用し、以降は正立した画像だけを扱う。
pub fn apply_orientation(mut img: DynamicImage, orientation: Option<u16>) -> DynamicImage {
    // タグ無し・範囲外はそのまま
    if let Some(orientation) = orientation
        .and_then(|value| u8::try_from(value).ok())
        .and_then(Orientation::from_exif)
    {
        img.apply_orientation(orientation);
    }
    img
}

/// EXIF Orientation 適用後の (幅, 高さ)
///
/// Orientation 5-8 は 90 度回転を含むため、生ピクセルの縦横が入れ替わる。
pub fn oriented_dimensions((width, height): (u32, u32), orientation: Option<u16>) -> (u32, u32) {
    match orientation {
        Some(5..=8) => (height, width),
        _ => (width, height),
    }
}

/// 画像を開き、EXIF Orientation を適用した状態で返す
///
/// 生の `image::open` を直接使うと向きが正規化されず、プレビューと出力がずれる。
/// 表示・処理を問わず、画像を開く入口はこの関数に揃えること。
///
/// メモリ予算を借りてから開く（予算待ちで呼び出し元のスレッドが止まることがある）。
pub fn open_image_oriented(path: &Path) -> Result<DynamicImage> {
    open_budgeted(budget::global(), path, &Work::View, |header| {
        open_oriented_unbudgeted(path, header)
    })
}

/// 1 枚を開く処理を、その 1 枚のピーク見積もりを予算から借りてから行う（spec 2026-10-28 §3）
///
/// `probe` → 借りる → `f`。返すのは `f` が戻ったとき（成功・失敗・panic のどれでも）。
/// `probe` で寸法が読めないものは借りずに `Err` にする。**`f` の中で借りる版の公開関数を呼ばない**
/// （入れ子で借りると到着順の下でデッドロックしうるので、`acquire` が `Err` にする）
fn open_budgeted<T>(
    budget: &MemoryBudget,
    path: &Path,
    work: &Work,
    f: impl FnOnce(&decode::Header) -> Result<T>,
) -> Result<T> {
    let header = decode::probe(path)?;
    let _lease = budget.acquire(estimate(&header, work))?;
    f(&header)
}

/// [`open_image_oriented`] の借りない版
fn open_oriented_unbudgeted(path: &Path, header: &decode::Header) -> Result<DynamicImage> {
    let img = decode::open(path, header)?;
    let orientation = read_exif_info(path).ok().and_then(|info| info.orientation);
    Ok(apply_orientation(img, orientation))
}

/// 設定を検証する
pub fn validate_config(config: &ProcessingConfig) -> Result<()> {
    if config.quality == 0 || config.quality > 100 {
        anyhow::bail!("Quality must be between 1 and 100");
    }
    if config.max_size_mb == 0 {
        anyhow::bail!("max_size_mb must be at least 1");
    }
    // 上限そのものが壊れていると `k * 5` が u32 で溢れる。
    // 20000 は 20000x25000 の RGBA キャンバス（約 2GB）というメモリ側の線。
    if let Some(max_width) = config.max_width
        && !(4..=20000).contains(&max_width)
    {
        anyhow::bail!("max_width must be between 4 and 20000");
    }
    Ok(())
}

/// `.` で始まる名前か。
///
/// Mac は exFAT などの外付けや SD カードに、写真ごとの付属ファイル `._DSC0001.jpg` を作る。
/// 名前は写真でも中身は画像ではない
pub(crate) fn is_hidden_name(path: &Path) -> bool {
    path.file_name()
        .is_some_and(|name| name.as_encoded_bytes().starts_with(b"."))
}

/// サポートされている画像形式かチェック（拡張子で見る。`.` で始まる名前は写真として扱わない）
pub fn is_supported_image(path: &Path) -> bool {
    if is_hidden_name(path) {
        return false;
    }
    if let Some(ext) = path.extension() {
        let ext = ext.to_string_lossy().to_lowercase();
        matches!(
            ext.as_str(),
            "jpg" | "jpeg" | "png" | "webp" | "jxl" | "avif"
        )
    } else {
        false
    }
}

/// 指定フォルダー内の画像ファイルを収集
///
/// `recursive` が偽なら直下だけを見る。サブフォルダーまで広げるのは、利用者が求めたときだけにする
/// （変換は `delete_originals` で元を消すので、知らないうちに広がると取り返しがつかない）。
/// 走査できなかったエントリは戻り値の `skipped` に載せる。
/// シンボリックリンクは辿らない（`follow_links(false)`）。
pub fn collect_image_files(dir: &Path, recursive: bool) -> CollectedImages {
    let mut result = CollectedImages::default();
    let max_depth = if recursive { usize::MAX } else { 1 };

    // 名前順に固定する。同じ名前の写真の連番は、入力の順で決まる
    for entry in WalkDir::new(dir)
        .max_depth(max_depth)
        .follow_links(false)
        .sort_by_file_name()
    {
        match entry {
            Ok(entry) => {
                // `Path::is_file` は fs::metadata 経由でリンクを常に解決してしまうため、
                // follow_links(false) の設定に従う file_type() で判定する。
                if entry.file_type().is_file() && is_supported_image(entry.path()) {
                    result.files.push(entry.into_path());
                }
            }
            Err(e) => result.skipped.push(e.to_string()),
        }
    }

    result
}

/// 変換の出力の名前（`X_processed.jpg`・`X_processed_N.jpg`）か
///
/// 出力先が入力と同じフォルダーのとき、前回の出力をもう一度変換しないために使う。名前の付け方は
/// `write_new_output_file` と対。GUI の `outputName.ts` も同じ規則で、見本
/// （`tests/fixtures/output_names.json`）を共有する
pub fn is_output_name(path: &Path) -> bool {
    let Some(stem) = path
        .file_name()
        .and_then(|name| name.to_str())
        .and_then(|name| name.strip_suffix(".jpg"))
    else {
        return false;
    };
    let unnumbered = match stem.rsplit_once('_') {
        Some((head, n)) if !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) => head,
        _ => stem,
    };
    unnumbered.ends_with("_processed")
}

/// アルファを持つ画像を、ストレートアルファの over（`c·a + bg·(1−a)`）で背景色へ合成する。
/// アルファが無ければそのまま返す。合成したときは `ImageRgb8`。
fn flatten_alpha(img: DynamicImage, bg: BackgroundColor) -> DynamicImage {
    if !img.color().has_alpha() {
        return img;
    }
    let bg = bg.to_rgba().0;
    let mut rgba = img.into_rgba8();
    for px in rgba.pixels_mut() {
        let a = u32::from(px[3]);
        for c in 0..3 {
            // 四捨五入つきの c·a/255 + bg·(255−a)/255
            px[c] = ((u32::from(px[c]) * a + u32::from(bg[c]) * (255 - a) + 127) / 255) as u8;
        }
    }
    DynamicImage::ImageRgb8(DynamicImage::ImageRgba8(rgba).into_rgb8())
}

/// 画像を処理
///
/// メモリ予算を借りてから処理する（予算待ちで呼び出し元のスレッドが止まることがある）。
pub fn process_image(
    input_path: &Path,
    output_folder: &Path,
    config: &ProcessingConfig,
    exif_frame_config: Option<&exif_frame::ExifFrameConfig>,
    assets: Option<&exif_frame::ExifAssets>,
) -> Result<ProcessResult> {
    let work = convert_work(config, exif_frame_config, assets);
    open_budgeted(budget::global(), input_path, &work, |header| {
        process_image_unbudgeted(
            input_path,
            header,
            output_folder,
            config,
            exif_frame_config,
            assets,
            0,
        )
    })
}

/// 変換の見積もりの作業。Exif フレームは実際に描く条件（設定と素材があり、pad）と同じにする
fn convert_work(
    config: &ProcessingConfig,
    exif_frame_config: Option<&exif_frame::ExifFrameConfig>,
    assets: Option<&exif_frame::ExifAssets>,
) -> Work {
    Work::Convert {
        mode: config.mode,
        max_width: config.max_width,
        exif_frame: exif_frame_config.is_some()
            && assets.is_some()
            && config.mode == ConversionMode::Pad,
        max_bytes: max_bytes(config),
    }
}

/// 採用候補の大きさの上限（`max_size_mb` をバイトに）。見積もりの採用候補の項を押さえる
fn max_bytes(config: &ProcessingConfig) -> u64 {
    (config.max_size_mb as u64).saturating_mul(1024 * 1024)
}

/// 元を残す理由のうち、Exif フレームを付けられなかったもの
const NO_FRAME: &str = "the Exif frame was not added";
/// 元を残す理由のうち、Exif を出力に載せられなかったもの（撮影日などは元にしか残らない）
const NO_EXIF: &str = "its EXIF could not be carried over";

/// [`process_image`] の借りない版。出力の名前は `first_number` 番（0 は番号なし）から空きを探す
#[allow(clippy::too_many_arguments)]
fn process_image_unbudgeted(
    input_path: &Path,
    header: &decode::Header,
    output_folder: &Path,
    config: &ProcessingConfig,
    exif_frame_config: Option<&exif_frame::ExifFrameConfig>,
    assets: Option<&exif_frame::ExifAssets>,
    first_number: u32,
) -> Result<ProcessResult> {
    // 変換の間にほかのアプリが書き直していないかを、消す直前に比べる
    let before = FileStamp::read(input_path)
        .with_context(|| format!("Failed to read: {}", input_path.display()))?;

    // デコーダは欠けた部分を灰色で埋めて成功させる。JPEG XL / AVIF と同じく失敗にする
    let complete = decode::jpeg_is_complete(input_path)
        .with_context(|| format!("Failed to read: {}", input_path.display()))?;
    anyhow::ensure!(
        complete,
        "The JPEG data is truncated: {}",
        input_path.display()
    );

    // core はライブラリであり stdout/stderr を持たない（GUI には届かない）。
    // 処理は続行するが利用者に伝えるべき事象はここに積み、ProcessResult で呼び出し元へ返す。
    // 写真の名前は文に入れない（呼び出し元が、同じ警告を 1 行にまとめて名前を並べる）。
    let mut warnings = Vec::new();
    // 頼まれたとおりの出力にならなかった理由。1 つでもあれば、`delete_originals` でも元を消さない
    let mut shortfalls: Vec<&str> = Vec::new();

    // EXIF は Orientation の適用と Exif フレーム描画の両方で使うため一度だけ読む。
    let exif = match read_exif_info(input_path) {
        Ok(info) => info,
        Err(e) => {
            // 「EXIF が無い」「EXIF を解析できない」は read_exif_info が default を返す。
            // ここに来るのはファイルを開けない・形式を判定できない場合だけなので、
            // 黙って握りつぶさない（壊れた EXIF は下の output_exif::load が警告する）。
            warnings.push(format!("Failed to read EXIF: {e:#}"));
            ExifInfo::default()
        }
    };

    // 出力に載せる Exif の元。読めなければ Exif なしで書く（spec「付随処理の失敗」）
    let source_exif = match output_exif::load(input_path, header.format) {
        Ok(exif) => exif,
        Err(e) => {
            warnings.push(format!("Writing without EXIF: failed to read it: {e:#}"));
            shortfalls.push(NO_EXIF);
            None
        }
    };

    // ICC は sRGB へ変換済み（アルファを持ったまま変換してから、下で背景色へ合成する）
    let (img, decode_warnings) = decode::open_with_warnings(input_path, header)?;
    // デコードの警告は、sRGB にできず色がずれるときだけ（HDR・広色域・変換できない ICC）
    let mut paired_jpeg = None;
    if !decode_warnings.is_empty() {
        shortfalls.push("its colors could not be converted to sRGB");
        paired_jpeg = find_paired_jpeg(input_path);
    }
    warnings.extend(decode_warnings);
    let img = apply_orientation(img, exif.orientation);
    // JPEG にアルファは無い。モードを問わず、ここで背景色へ合成して確定させる
    // （pad の余白・Exif フレームの下地と同じ色になる）。
    let img = flatten_alpha(img, config.bg_color);

    // 出力キャンバス幅の上限。quality モードはアスペクト比を変えないため対象外
    // （「幅」を指定しても縦写真の長辺を縛れない / spec §2）。
    let target = match config.mode {
        ConversionMode::Quality => None,
        _ => target_canvas(config.max_width),
    };

    // 前段: pad は巨大な RGBA キャンバスを確保してから文字とロゴを描くため、
    // その前に写真を目標ボックスへ縮小してメモリを抑える。crop に入れないのは、
    // 切り落として捨てる画素まで Lanczos3 で再サンプルすることになるため
    // （crop → 最終縮小の順の方が安く、丸めも一度で済む / spec §4）。
    // 縮小方向にしか働かない: ガードを満たさなければ何もしない。
    // 原寸バッファはここで解放する（resize は &self なので明示的に drop しないと
    // シャドーイングされた元の束縛がスコープ末尾まで死荷重として残る）。
    let img = match (target, config.mode) {
        (Some((target_w, target_h)), ConversionMode::Pad)
            if exif_frame::layout::fit_to_4_5(img.width(), img.height()).0 > target_w =>
        {
            let shrunk = img.resize(target_w, target_h, image::imageops::FilterType::Lanczos3);
            drop(img);
            shrunk
        }
        _ => img,
    };

    // `img` を各腕へ move して、変換が済んだ時点で手放す。フレーム描画は借りるだけなので、
    // move しないと原寸の画像がエンコード（最も長い区間）の間も残り、並列処理では
    // その分がコア数倍になる
    let converted = match (config.mode, img) {
        (ConversionMode::Crop, img) => Converted::Image(convert_aspect_ratio_crop(img)),
        (ConversionMode::Pad, img) => {
            if let (Some(ef_config), Some(assets)) = (exif_frame_config, assets) {
                match exif_frame::render_exif_frame(
                    &img,
                    &exif,
                    ef_config,
                    &config.bg_color,
                    assets,
                ) {
                    Ok(framed) => {
                        // core は自ら出力しない。フレームを諦めた等の事象は呼び出し元へ運ぶ。
                        warnings.extend(framed.warnings);
                        if !framed.frame_drawn {
                            shortfalls.push(NO_FRAME);
                        }
                        Converted::Image(framed.image)
                    }
                    Err(e) => {
                        warnings.push(format!(
                            "Exif frame failed, falling back to pad only: {:#}",
                            e
                        ));
                        shortfalls.push(NO_FRAME);
                        // フレームなしの pad と同じく、キャンバスを作らずに行を都度作る経路に渡す
                        convert_aspect_ratio_pad(img, config.bg_color)
                    }
                }
            } else {
                convert_aspect_ratio_pad(img, config.bg_color)
            }
        }
        (ConversionMode::Quality, img) => Converted::Image(img),
    };

    // 最終: crop には前段が無いのでここがすべてを担う。pad では no-op になるが、
    // それはレイアウト実装に依存した不変条件なので、契約としてモードを問わず適用する。
    // 比較だけなので効いていないときの実行コストは無い（spec §4）。
    // pad でこれが効くときは、今と同じキャンバスを画素として作ってから縮める
    // （写真だけを縮めてから置くと画素が変わる / spec 2026-10-28 §2）。
    let converted = match target {
        Some((target_w, target_h)) if converted.width() > target_w => {
            Converted::Image(converted.into_image().resize_exact(
                target_w,
                target_h,
                image::imageops::FilterType::Lanczos3,
            ))
        }
        _ => converted,
    };

    // 寸法が確定した後に組み立てる（PixelX/YDimension を出力の寸法にするため）
    let output_exif = source_exif.and_then(|src| {
        match output_exif::build(
            &src,
            converted.width(),
            converted.height(),
            output_exif::ExifPolicy::Share,
        ) {
            Ok(Some(tiff)) if tiff.len() > output_exif::MAX_EXIF_TIFF_LEN => {
                warnings.push(format!(
                    "Writing without EXIF: EXIF of {} bytes does not fit in a JPEG segment",
                    tiff.len()
                ));
                shortfalls.push(NO_EXIF);
                None
            }
            Ok(tiff) => tiff,
            Err(e) => {
                warnings.push(format!("Writing without EXIF: failed to rebuild it: {e:#}"));
                shortfalls.push(NO_EXIF);
                None
            }
        }
    });

    // 換算は見積もりと同じ `max_bytes` に任せる（別に掛け算すると片方だけ溢れる）
    let max_size_bytes = usize::try_from(max_bytes(config)).unwrap_or(usize::MAX);
    let encoded = converted.with_pixels(|pixels| {
        encode::encode_within_size_limit(
            pixels,
            config.quality,
            max_size_bytes,
            &encode::Embed {
                icc: Some(color::srgb_icc()),
                exif: output_exif.as_deref(),
                xmp: None,
            },
        )
    })?;
    let (output_path, number) =
        write_new_output_file(input_path, output_folder, first_number, |file| {
            write_all_and_flush(file, &encoded.bytes)
        })?;

    let final_size_mb = encoded.bytes.len() as f64 / (1024.0 * 1024.0);

    if !encoded.within_limit {
        warnings.push(format!(
            "Size limit not met: {:.1} MB > {} MB even at minimum quality {}",
            final_size_mb, config.max_size_mb, encoded.quality
        ));
        shortfalls.push("the output exceeds the size limit");
    }

    // 頼まれたとおりに作れたときだけ元ファイルを削除
    let mut original_deleted = false;
    if config.delete_originals {
        let kept = if shortfalls.is_empty() {
            delete_original(input_path, &before, &output_path)
                .err()
                .map(|e| format!("{e:#}"))
        } else {
            Some(shortfalls.join(", "))
        };
        original_deleted = kept.is_none();
        if let Some(reason) = kept {
            warnings.push(format!("The original file was kept: {reason}"));
        }
    }

    Ok(ProcessResult {
        input_path: input_path.to_string_lossy().to_string(),
        output_path: output_path.to_string_lossy().to_string(),
        final_size_mb,
        final_quality: if encoded.quality < config.quality {
            Some(encoded.quality)
        } else {
            None
        },
        size_limit_exceeded: !encoded.within_limit,
        original_deleted,
        renamed: number > 0,
        paired_jpeg,
        warnings,
    })
}

/// JPEG XL と同じ写真の JPEG。同じフォルダーか、振り分けが配布用 JPEG を置く `jpeg/` にあるもの
fn find_paired_jpeg(input: &Path) -> Option<String> {
    if !input.extension()?.eq_ignore_ascii_case("jxl") {
        return None;
    }
    let dir = input.parent()?;
    let stem = input.file_stem()?.to_string_lossy();
    [String::new(), format!("{}/", sort::JPEG_DIR)]
        .iter()
        .flat_map(|sub| ["jpg", "jpeg", "JPG", "JPEG"].map(|ext| format!("{sub}{stem}.{ext}")))
        .find(|name| dir.join(name).is_file())
}

/// ファイルが書き直されたかを見分ける印（大きさと更新日時）
#[derive(Debug, Clone, PartialEq)]
struct FileStamp {
    len: u64,
    modified: Option<std::time::SystemTime>,
}

impl FileStamp {
    fn read(path: &Path) -> std::io::Result<Self> {
        let metadata = fs::metadata(path)?;
        Ok(Self {
            len: metadata.len(),
            modified: metadata.modified().ok(),
        })
    }
}

/// 変換の元を消す。出力をディスクへ書き出せないとき・`before` の後に元が書き直されたときは、
/// 消さずに理由を返す（書き直された中身は、どこにも変換されていない）
fn delete_original(input: &Path, before: &FileStamp, output: &Path) -> Result<()> {
    durable::sync_file(output)?;
    if let Some(dir) = output.parent().filter(|dir| !dir.as_os_str().is_empty()) {
        durable::sync_dir(dir)?;
    }
    anyhow::ensure!(
        FileStamp::read(input).context("Failed to read it again")? == *before,
        "it was changed by another app during the conversion"
    );
    fs::remove_file(input).context("Failed to delete it")
}

/// [`measure_encode`] の結果
#[doc(hidden)]
pub struct EncodeMeasure {
    /// エンコードした画像の寸法
    pub width: u32,
    pub height: u32,
    /// 2 パスに入ったか
    pub two_pass: bool,
    /// シンボル列の大きさ（バイト）
    pub symbol_bytes: usize,
    pub output_bytes: usize,
}

/// 1 枚をエンコードしてシンボル列と出力の大きさを測る。
///
/// 計測用（`core/examples/encode_probe.rs`）。CLI・GUI からは使わない。予算を借りない。
/// 処理は `process_image_unbudgeted` と同じ順（probe → 開く → 向き → 背景を白として透過を合成 →
/// モードの変換）で、`Embed::NONE` で書く。`unlimited` ならシンボル列の上限を外す。
#[doc(hidden)]
pub fn measure_encode(
    path: &Path,
    mode: ConversionMode,
    quality: u8,
    unlimited: bool,
) -> Result<EncodeMeasure> {
    let header = decode::probe(path)?;
    let (img, _warnings) = decode::open_with_warnings(path, &header)?;
    let orientation = read_exif_info(path).ok().and_then(|e| e.orientation);
    let img = apply_orientation(img, orientation);
    let img = flatten_alpha(img, BackgroundColor::White);
    let converted = match mode {
        ConversionMode::Crop => Converted::Image(convert_aspect_ratio_crop(img)),
        ConversionMode::Pad => convert_aspect_ratio_pad(img, BackgroundColor::White),
        ConversionMode::Quality => Converted::Image(img),
    };
    let (width, height) = (converted.width(), converted.height());
    let (bytes, report) = converted.with_pixels(|pixels| {
        if unlimited {
            encode::encode_jpeg_with_report_unlimited(pixels, quality, &encode::Embed::NONE)
        } else {
            encode::encode_jpeg_with_report(pixels, quality, &encode::Embed::NONE)
        }
    })?;
    Ok(EncodeMeasure {
        width,
        height,
        two_pass: report.two_pass,
        symbol_bytes: report.symbol_bytes,
        output_bytes: bytes.len(),
    })
}

/// キャンセル要求のため着手されなかった、を表すエラー
///
/// `process_batch` は入力と同数・同順の結果を返すので、キャンセル後の分も
/// `Err` として並ぶ。呼び出し側が「変換に失敗した」と「そもそも着手していない」を
/// 区別できるよう、型として公開する（`e.downcast_ref::<Cancelled>()` で判定する。
/// GUI はこれを未処理として扱う）。文言の一致で見分けないこと。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cancelled;

impl std::fmt::Display for Cancelled {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Processing cancelled")
    }
}

impl std::error::Error for Cancelled {}

/// バッチ処理（並列）
///
/// **専用の rayon プールで回す**（呼び出しのたびに作る。スレッド数はグローバルプールと同じ）。各ワーカーは
/// 1 枚ごとにメモリ予算を借りてから変換し、予算を待つ間はそのスレッドが止まる。グローバルプールで回すと、
/// 待っているワーカーがグローバルプールを塞ぎ、一括変換の最中に GUI のフォルダー一覧
/// （`collect_image_entries` の `par_iter`）が出なくなる。
///
/// **1 枚の処理の中で rayon の並列 API（`par_iter`・`join`・`image` の `par_*`）を使わないこと。**
/// 借りたワーカーが `join` の待ちで別のファイルの処理を盗むと、同じスレッドで入れ子に借りることになる
/// （入れ子は到着順の下でデッドロックしうるので、借りる側が `Err` にする）。
pub fn process_batch(
    files: &[PathBuf],
    output_folder: &Path,
    config: &ProcessingConfig,
    exif_frame_config: Option<&exif_frame::ExifFrameConfig>,
    assets: Option<&exif_frame::ExifAssets>,
    on_progress: Option<ProgressCallback>,
) -> Vec<Result<ProcessResult>> {
    process_batch_in(
        budget::global(),
        None,
        files,
        output_folder,
        config,
        exif_frame_config,
        assets,
        on_progress,
    )
}

/// [`process_batch`] を、プロセス全体の予算の代わりに `budget` で回す。
/// **計測とテスト用**（`core/examples/budget_batch.rs`）。CLI・GUI からは使わず、利用者向けの設定手段でもない
/// （spec 2026-10-28 §6）
#[doc(hidden)]
pub fn process_batch_with_budget(
    budget: &MemoryBudget,
    files: &[PathBuf],
    output_folder: &Path,
    config: &ProcessingConfig,
    exif_frame_config: Option<&exif_frame::ExifFrameConfig>,
    assets: Option<&exif_frame::ExifAssets>,
    on_progress: Option<ProgressCallback>,
) -> Vec<Result<ProcessResult>> {
    process_batch_in(
        budget,
        None,
        files,
        output_folder,
        config,
        exif_frame_config,
        assets,
        on_progress,
    )
}

/// 1 枚の変換のピーク見積もり（バイト）。`exif_frame` は実際にフレームを描くか（pad のときだけ効く）。
/// **計測用**（`core/examples/budget_batch.rs`）。CLI・GUI からは使わない
#[doc(hidden)]
pub fn estimate_conversion(
    path: &Path,
    config: &ProcessingConfig,
    exif_frame: bool,
) -> Result<u64> {
    let work = Work::Convert {
        mode: config.mode,
        max_width: config.max_width,
        exif_frame: exif_frame && config.mode == ConversionMode::Pad,
        max_bytes: max_bytes(config),
    };
    Ok(estimate(&decode::probe(path)?, &work))
}

/// 配布用 JPEG（撮影日での振り分け）1 枚のピーク見積もり（バイト）。**計測用**（`core/examples/sort_peak.rs`）
#[doc(hidden)]
pub fn estimate_sort(path: &Path) -> Result<u64> {
    Ok(estimate(&decode::probe(path)?, &Work::Sort))
}

/// 配布用 JPEG を 1 枚書く。予算は借りない。警告を返す。**計測用**（`core/examples/sort_peak.rs`）
#[doc(hidden)]
pub fn write_distribution_jpeg_for_measure(
    path: &Path,
    quality: u8,
    dest: &Path,
) -> Result<Vec<String>> {
    sort::write_distribution_jpeg(path, &decode::probe(path)?, quality, dest)
}

/// [`process_batch`] の本体。予算と、プールのスレッド数（`None` で既定。テストだけが指定する）を受け取る
///
/// 各要素は ① 取り消しを確認 → 寸法を読む → ② 借りる → ③ もう一度取り消しを確認 → ④ 借りない版で変換、の順
/// （spec 2026-10-28 §3）。③があるので、予算を待つ間に取り消されたワーカーは変換せずに抜ける。
/// ①・③で抜けた要素は進捗のコールバックを呼ばない。寸法が読めない・上限を超えるなど②までの失敗は、
/// その 1 枚の失敗として数える（従来の `process_image` の失敗と同じ扱い）。
///
/// **進捗のコールバックは借りたまま呼ぶ。** 予算で直列になっているとき、コールバックが決めた取り消しが、
/// 次に借りるワーカーの③より先に見えるようにするため
#[allow(clippy::too_many_arguments)]
fn process_batch_in(
    budget: &MemoryBudget,
    threads: Option<usize>,
    files: &[PathBuf],
    output_folder: &Path,
    config: &ProcessingConfig,
    exif_frame_config: Option<&exif_frame::ExifFrameConfig>,
    assets: Option<&exif_frame::ExifAssets>,
    on_progress: Option<ProgressCallback>,
) -> Vec<Result<ProcessResult>> {
    let mut builder = rayon::ThreadPoolBuilder::new();
    if let Some(n) = threads {
        builder = builder.num_threads(n);
    }
    let pool = match builder.build() {
        Ok(pool) => pool,
        Err(e) => {
            let reason = e.to_string();
            return files
                .iter()
                .map(
                    |_| Err(anyhow::anyhow!("{reason}").context("Failed to start the worker pool")),
                )
                .collect();
        }
    };

    let total = files.len();
    let cancelled = AtomicBool::new(false);
    let processed_count = AtomicUsize::new(0);
    let work = convert_work(config, exif_frame_config, assets);
    let numbers = first_numbers(files, output_folder);

    pool.install(|| {
        files
            .par_iter()
            .zip(&numbers)
            .map(|(path, &first_number)| {
                if cancelled.load(Ordering::Relaxed) {
                    return Err(anyhow::Error::new(Cancelled));
                }

                let borrowed = decode::probe(path)
                    .and_then(|header| Ok((budget.acquire(estimate(&header, &work))?, header)));
                let (_lease, result) = match borrowed {
                    Ok((lease, header)) => {
                        if cancelled.load(Ordering::Relaxed) {
                            return Err(anyhow::Error::new(Cancelled));
                        }
                        let result = process_image_unbudgeted(
                            path,
                            &header,
                            output_folder,
                            config,
                            exif_frame_config,
                            assets,
                            first_number,
                        );
                        (Some(lease), result)
                    }
                    Err(e) => (None, Err(e)),
                };

                let current = processed_count.fetch_add(1, Ordering::SeqCst) + 1;
                if let Some(ref cb) = on_progress
                    && !cb(current, total, path)
                {
                    cancelled.store(true, Ordering::Relaxed);
                }

                result
            })
            .collect()
    })
}

/// サムネイルの一辺の上限。これを超える要求は丸められる。
///
/// 呼び出し側がサムネイルをキャッシュする場合、キーには丸めた後の値を使うこと。
/// 生の要求値をキーにすると、同一内容のエントリを要求値の数だけ作れてしまう。
pub const THUMBNAIL_MAX_DIMENSION: u32 = 1024;

/// サムネイルをbase64エンコードされたJPEG文字列として生成
pub fn generate_thumbnail_base64(path: &Path, max_dimension: u32) -> Result<String> {
    use base64::Engine as _;
    let max_dimension = max_dimension.min(THUMBNAIL_MAX_DIMENSION);

    // 予算は縮小・エンコードまで借りる（原寸の画像がその間も生きている）
    let jpeg_bytes = open_budgeted(budget::global(), path, &Work::View, |header| {
        // 出力と同じく Orientation を適用する。適用しないとサムネイルと変換結果の向きがずれる。
        let img = open_oriented_unbudgeted(path, header)
            .with_context(|| format!("Failed to open image for thumbnail: {}", path.display()))?;

        // `thumbnail` は小さい画像を拡大するので、縮小が要るときだけ通す
        let (w, h) = img.dimensions();
        let thumbnail = if w > max_dimension || h > max_dimension {
            img.thumbnail(max_dimension, max_dimension)
        } else {
            img
        };
        encode::encode_jpeg((&thumbnail.into_rgb8()).into(), 75, &encode::Embed::NONE)
    })?;

    Ok(base64::engine::general_purpose::STANDARD.encode(jpeg_bytes.into_vec()))
}

/// `generate_exif_frame_preview_base64` の結果
#[derive(Debug)]
pub struct ExifFramePreview {
    /// data URI の prefix を含まない生の base64 JPEG
    pub base64: String,
    /// フレーム描画由来の警告。
    ///
    /// **GUI はこれを利用者に出さない。** プレビューは実出力より小さい長辺で描くので、
    /// 実出力ではフレームが出る写真でも `skip_exif` に落ちて偽陽性になる。
    /// その判断は GUI 固有の事情なので境界（`gui/src/commands.rs`）が行う。
    /// core 側で握り潰すと、将来 CLI プレビューを作ったときに理由の分からない
    /// 握り潰しが残る（spec §8）。
    pub warnings: Vec<String>,
}

/// Exif フレームのプレビューの下地。向きを適用して縮小した写真と、その Exif。
///
/// **デコードと縮小がプレビュー生成の大半を占める**（63MP で全体 523 ms のうち約 430 ms）。
/// 変わるのはフレームの設定だけなので、呼び出し側が写真ごとに保持して
/// [`generate_exif_frame_preview_base64`] に何度でも渡せるよう分けてある
#[derive(Debug, Clone)]
pub struct ExifFramePreviewSource {
    image: DynamicImage,
    exif: ExifInfo,
}

impl ExifFramePreviewSource {
    /// 長辺を `max_dimension`（1〜1024 に丸める）へ縮小して読み込む
    pub fn load(path: &Path, max_dimension: u32) -> Result<Self> {
        let max_dimension = max_dimension.clamp(1, 1024);
        // Orientation を適用してから縮小する。生の image::open だと縦横が実際の
        // 処理結果と食い違い、auto_placement が別の辺を選んでしまう。
        // Exif は 1 回だけ読んで向きとフレームの両方に使う（`open_image_oriented` と同じ扱い）
        let exif = read_exif_info(path).unwrap_or_default();
        // 予算は縮小まで借りる（原寸の画像がその間も生きている）
        let image = open_budgeted(budget::global(), path, &Work::View, |header| {
            let img = apply_orientation(decode::open(path, header)?, exif.orientation);
            Ok(img.resize(
                max_dimension,
                max_dimension,
                image::imageops::FilterType::Triangle,
            ))
        })?;
        Ok(Self { image, exif })
    }
}

/// Exifフレームのプレビューをbase64エンコードされたJPEG文字列として生成
///
/// GUI 専用ではなく core に置く。以前は「縮小 → 描画 → JPEG → base64」の一連が
/// Tauri コマンドの中だけに書かれており、CLI からプレビューを作れず、
/// GUI が `image` / `base64` に直接依存する原因にもなっていた（S6-M16）。
pub fn generate_exif_frame_preview_base64(
    source: &ExifFramePreviewSource,
    config: &exif_frame::ExifFrameConfig,
    bg_color: &BackgroundColor,
    assets: &exif_frame::ExifAssets,
) -> Result<ExifFramePreview> {
    use base64::Engine as _;

    let framed =
        exif_frame::render_exif_frame(&source.image, &source.exif, config, bg_color, assets)?;
    let jpeg_bytes =
        encode::encode_jpeg((&framed.image.into_rgb8()).into(), 85, &encode::Embed::NONE)?;

    Ok(ExifFramePreview {
        base64: base64::engine::general_purpose::STANDARD.encode(jpeg_bytes.into_vec()),
        warnings: framed.warnings,
    })
}

/// 画像ファイルの表示上の (幅, 高さ) を返す（デコードせずヘッダのみ読む）
///
/// EXIF Orientation 5-8 では生ピクセルの縦横が入れ替わるため、
/// 一覧表示の値も `open_image_oriented` 後の見え方に揃える。
pub fn image_dimensions_oriented(path: &Path) -> Result<(u32, u32)> {
    let format = decode::sniff(path)?;
    let raw = decode::dimensions(path, format)?;
    // 一覧表示で全ファイルに対して呼ばれる。Exif の向きを使わない形式では読みに行かない
    let orientation = if format.exif_orientation_applies() {
        read_exif_info(path).ok().and_then(|info| info.orientation)
    } else {
        None
    };
    Ok(oriented_dimensions(raw, orientation))
}

/// 写真の中の範囲。**向きを適用した後**の見え方で、左上が (0, 0)、右下が (1, 1)
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ImageRegion {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl ImageRegion {
    const WHOLE: Self = Self {
        x: 0.0,
        y: 0.0,
        width: 1.0,
        height: 1.0,
    };

    /// 画素の範囲 (左, 上, 幅, 高さ)。写真からはみ出す分は切り、1 画素は残す。
    /// 端の画素は四捨五入で決める（隣り合う範囲が重ならず、隙間もできない）
    fn pixels(&self, (w, h): (u32, u32)) -> Result<(u32, u32, u32, u32)> {
        let values = [self.x, self.y, self.width, self.height];
        if values.iter().any(|v| !v.is_finite()) || self.width <= 0.0 || self.height <= 0.0 {
            anyhow::bail!("Invalid image region");
        }
        let span = |start: f64, length: f64, size: u32| {
            let edge = |at: f64| (at.clamp(0.0, 1.0) * f64::from(size)).round() as u32;
            let from = edge(start).min(size.saturating_sub(1));
            (from, edge(start + length).max(from + 1) - from)
        };
        let (x, width) = span(self.x, self.width, w);
        let (y, height) = span(self.y, self.height, h);
        Ok((x, y, width, height))
    }
}

/// フル解像度画像をbase64エンコードされたJPEG文字列として生成（プレビュー用）
pub fn generate_full_image_base64(path: &Path, max_width: u32, max_height: u32) -> Result<String> {
    generate_image_region_base64(path, &ImageRegion::WHOLE, max_width, max_height)
}

/// 写真の一部を**原寸から**切り出して、base64 エンコードされた JPEG 文字列にする（1 枚表示の拡大用）。
/// 上限より大きければ縮小し、小さければ原寸のまま返す（引き伸ばさない）
pub fn generate_image_region_base64(
    path: &Path,
    region: &ImageRegion,
    max_width: u32,
    max_height: u32,
) -> Result<String> {
    use base64::Engine as _;

    let max_width = max_width.min(2560);
    let max_height = max_height.min(1600);

    // 予算は縮小・エンコードまで借りる（原寸の画像がその間も生きている）
    let jpeg_bytes = open_budgeted(budget::global(), path, &Work::View, |header| {
        let mut img = open_oriented_unbudgeted(path, header)?;

        let (x, y, w, h) = region.pixels(img.dimensions())?;
        if (w, h) != img.dimensions() {
            // 原寸と切り出しが同時に生きるのはここだけ（見積もりの「向きの複製」の区間に収まる）
            img = img.crop_imm(x, y, w, h);
        }

        let resized = if w > max_width || h > max_height {
            img.resize(max_width, max_height, image::imageops::FilterType::Lanczos3)
        } else {
            img
        };

        encode::encode_jpeg((&resized.to_rgb8()).into(), 90, &encode::Embed::NONE)
    })?;

    Ok(base64::engine::general_purpose::STANDARD.encode(jpeg_bytes.into_vec()))
}

// --- プライベートヘルパー ---

/// 目標キャンバスサイズ。キャンバスは常に k*4 × k*5（S4 で確立した不変条件）。
///
/// 丸めは切り捨てのみ。切り上げて 1002 → 1004 になったら「指定値を超えない」という
/// 機能の目的を果たさない。
///
/// 範囲チェックの本線は `validate_config`（4..=20000）。`.max(1)` はそれを通さずに
/// core を直接使う利用者への安全網で、目標が 0x0 になって `resize_exact` が
/// 壊れるのを release ビルドでも防ぐ。`debug_assert!` では release で消える。
fn target_canvas(max_width: Option<u32>) -> Option<(u32, u32)> {
    let k = (max_width? / 4).max(1); // 切り捨て
    Some((k * 4, k * 5))
}

/// 4:5のアスペクト比に変換 (中央クロップ)
fn convert_aspect_ratio_crop(img: DynamicImage) -> DynamicImage {
    let (width, height) = img.dimensions();
    let target_ratio = 4.0 / 5.0;
    let current_ratio = width as f64 / height as f64;

    if (current_ratio - target_ratio).abs() < 0.001 {
        return img;
    }

    let (crop_width, crop_height) = if current_ratio > target_ratio {
        // 横長すぎる → 幅を削る
        let new_width = (height as f64 * target_ratio).round() as u32;
        (new_width, height)
    } else {
        // 縦長すぎる → 高さを削る
        let new_height = (width as f64 / target_ratio).round() as u32;
        (width, new_height)
    };

    let x = (width.saturating_sub(crop_width)) / 2;
    let y = (height.saturating_sub(crop_height)) / 2;

    img.crop_imm(x, y, crop_width, crop_height)
}

/// 4:5のアスペクト比に変換 (パディング)
///
/// キャンバスサイズは `fit_to_4_5` に一本化してある。以前はここだけ `width / 0.8` を
/// 自前計算し、比率差 0.001 未満は素通りしていたため、「pad が作るキャンバス幅」の
/// 答えが2つあった。`--max-width` の前段スケールはこの値に依存するので、
/// 食い違うと上限の保証が崩れる（spec 2026-08-12 §4）。
///
/// キャンバスは画素として作らない（[`encode::PaddedRgb`] が行をエンコーダへ都度渡す。
/// spec 2026-10-28 §2）。
fn convert_aspect_ratio_pad(img: DynamicImage, bg_color: BackgroundColor) -> Converted {
    let (width, height) = img.dimensions();
    let (new_width, new_height) = exif_frame::layout::fit_to_4_5(width, height);

    // 既に厳密な 4:5 なら余白は無い。元の画像のまま渡す
    if (new_width, new_height) == (width, height) {
        return Converted::Image(img);
    }

    // 入力は `flatten_alpha` 済みで不透明なので、RGB のまま置くだけでよい（合成は要らない）。
    // 16bit もここで RGB8 にする（エンコーダへは RGB8 で渡すので、変換は今と同じ `into_rgb8` 1 回）
    let [r, g, b, _] = bg_color.to_rgba().0;
    Converted::Padded(encode::PaddedRgb::new(
        img.into_rgb8(),
        new_width,
        new_height,
        [r, g, b],
    ))
}

/// モードの変換の結果
enum Converted {
    /// 画素として持っている画像（crop・quality・Exif フレーム・厳密な 4:5 の pad）
    Image(DynamicImage),
    /// 余白のある pad。キャンバスの画素は持たない
    Padded(encode::PaddedRgb),
}

impl Converted {
    fn width(&self) -> u32 {
        match self {
            Converted::Image(img) => img.width(),
            Converted::Padded(p) => p.width(),
        }
    }

    fn height(&self) -> u32 {
        match self {
            Converted::Image(img) => img.height(),
            Converted::Padded(p) => p.height(),
        }
    }

    /// 画素として持つ画像にする（pad はここで初めてキャンバスを作る）
    fn into_image(self) -> DynamicImage {
        match self {
            Converted::Image(img) => img,
            Converted::Padded(p) => DynamicImage::ImageRgb8(p.into_rgb_image()),
        }
    }

    /// エンコーダへ渡す形にして `f` を呼ぶ。画像は RGB8 にしてから渡す
    fn with_pixels<R>(self, f: impl FnOnce(encode::Pixels<'_>) -> R) -> R {
        match self {
            Converted::Image(img) => f(encode::Pixels::Rgb(&img.into_rgb8())),
            Converted::Padded(p) => f(encode::Pixels::Padded(&p)),
        }
    }
}

/// 出力の名前。`number` が 0 なら番号を付けない
fn output_name(stem: &OsStr, number: u32) -> OsString {
    let mut name = stem.to_os_string();
    if number == 0 {
        name.push("_processed.jpg");
    } else {
        name.push(format!("_processed_{number}.jpg"));
    }
    name
}

/// 出力の番号を探し始めるところを、入力の順に決める
///
/// 書く時に空きを探すだけだと、同じ名前の写真（`X.jxl` と `X.jpg` など）の番号が並列の処理の順で
/// 入れ替わり、どちらから作ったかが実行のたびに変わる
fn first_numbers(files: &[PathBuf], output_folder: &Path) -> Vec<u32> {
    let mut next: HashMap<&OsStr, u32> = HashMap::new();
    files
        .iter()
        .map(|file| {
            // 名前が無いものは、変換が失敗にする
            let Some(stem) = file.file_stem() else {
                return 0;
            };
            let next = next.entry(stem).or_default();
            while output_folder.join(output_name(stem, *next)).exists() {
                *next += 1;
            }
            let number = *next;
            *next += 1;
            number
        })
        .collect()
}

/// 出力ファイルを新規作成し、内容を書き込んで、確定したパスと番号を返す（重複時は連番）
///
/// `exists()` で調べてから作る方式は TOCTOU であり、`process_batch` は常に並列なので
/// `sub1/photo.jpg` と `sub2/photo.jpg` を処理する2スレッドが同じ `photo_processed.jpg` を
/// 掴んで片方を破壊しうる。`create_new(true)` は「作成」と「不在の確認」を OS 側で
/// 不可分に行うため、勝者が1スレッドに定まる。
///
/// `write` が失敗したら、書きかけのファイルは消す。
fn write_new_output_file(
    input_path: &Path,
    output_folder: &Path,
    first_number: u32,
    write: impl FnOnce(File) -> std::io::Result<()>,
) -> Result<(PathBuf, u32)> {
    // to_string_lossy は非UTF-8名を U+FFFD に丸め、異なる元ファイルを同じ stem に潰す。
    // OsString のまま組み立てて元の名前を保つ。
    let stem = input_path.file_stem().context("Failed to get file stem")?;

    let mut counter = first_number;
    loop {
        let candidate = output_folder.join(output_name(stem, counter));

        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidate)
        {
            Ok(file) => {
                // 予約はできたので、以降の失敗では中途半端なファイルを残さない。
                if let Err(e) = write(file) {
                    let _ = fs::remove_file(&candidate);
                    return Err(e)
                        .with_context(|| format!("Failed to write: {}", candidate.display()));
                }
                return Ok((candidate, counter));
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => counter += 1,
            Err(e) => {
                return Err(e)
                    .with_context(|| format!("Failed to create file: {}", candidate.display()));
            }
        }
    }
}

fn write_all_and_flush(file: File, bytes: &encode::JpegBytes) -> std::io::Result<()> {
    let mut writer = BufWriter::new(file);
    for chunk in bytes.chunks() {
        writer.write_all(chunk)?;
    }
    writer.flush()
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ImageBuffer, Rgb};
    use std::fs;
    use std::sync::Arc;
    use std::sync::atomic::AtomicUsize;
    use tempfile::TempDir;

    fn test_config() -> ProcessingConfig {
        ProcessingConfig {
            mode: ConversionMode::Crop,
            bg_color: BackgroundColor::White,
            quality: 90,
            max_size_mb: 8,
            delete_originals: false,
            max_width: None,
        }
    }

    /// テスト用のRGB画像を指定サイズで生成しJPEGとして保存
    fn create_test_image(path: &Path, width: u32, height: u32) {
        let img = ImageBuffer::from_fn(width, height, |x, y| {
            Rgb([(x % 256) as u8, (y % 256) as u8, ((x + y) % 256) as u8])
        });
        img.save(path).unwrap();
    }

    /// JPEGがほとんど圧縮できない高エントロピー画像を生成する
    /// （決定的な線形合同法。サイズ制限を満たせないケースを再現するため）
    fn create_incompressible_image(path: &Path, width: u32, height: u32) {
        let mut state: u32 = 0x1234_5678;
        let img = ImageBuffer::from_fn(width, height, |_, _| {
            let mut next = || {
                state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (state >> 24) as u8
            };
            Rgb([next(), next(), next()])
        });
        img.save(path).unwrap();
    }

    /// 指定した EXIF Orientation を持つ JPEG を生成する
    ///
    /// kamadak-exif は読み取り専用なので、SOI 直後に APP1 セグメントを差し込んで
    /// Orientation タグ1件だけの最小 TIFF 構造を手で組み立てる。
    fn create_test_image_with_orientation(path: &Path, width: u32, height: u32, orientation: u16) {
        let img = ImageBuffer::from_fn(width, height, |x, y| {
            Rgb([(x % 256) as u8, (y % 256) as u8, ((x + y) % 256) as u8])
        });
        let mut jpeg = Vec::new();
        img.write_with_encoder(image::codecs::jpeg::JpegEncoder::new_with_quality(
            &mut jpeg, 90,
        ))
        .unwrap();

        let mut app1 = Vec::new();
        app1.extend_from_slice(b"Exif\0\0");
        app1.extend_from_slice(b"II\x2a\x00"); // リトルエンディアンTIFFヘッダ
        app1.extend_from_slice(&8u32.to_le_bytes()); // IFD0 のオフセット
        app1.extend_from_slice(&1u16.to_le_bytes()); // エントリ数
        app1.extend_from_slice(&0x0112u16.to_le_bytes()); // Orientation タグ
        app1.extend_from_slice(&3u16.to_le_bytes()); // 型: SHORT
        app1.extend_from_slice(&1u32.to_le_bytes()); // 個数
        app1.extend_from_slice(&orientation.to_le_bytes());
        app1.extend_from_slice(&0u16.to_le_bytes()); // 値領域の余り
        app1.extend_from_slice(&0u32.to_le_bytes()); // 次IFDなし

        let mut out = Vec::new();
        out.extend_from_slice(&jpeg[..2]); // SOI
        out.extend_from_slice(&[0xFF, 0xE1]);
        out.extend_from_slice(&((app1.len() + 2) as u16).to_be_bytes());
        out.extend_from_slice(&app1);
        out.extend_from_slice(&jpeg[2..]);

        fs::write(path, out).unwrap();
    }

    // =========================================================
    // バリデーション
    // =========================================================

    #[test]
    fn validate_config_accepts_boundary_values() {
        let mut config = test_config();
        config.quality = 1;
        assert!(validate_config(&config).is_ok());
        config.quality = 100;
        assert!(validate_config(&config).is_ok());
    }

    #[test]
    fn validate_config_rejects_zero_and_over_100() {
        let mut config = test_config();
        config.quality = 0;
        assert!(validate_config(&config).is_err());
        config.quality = 101;
        assert!(validate_config(&config).is_err());
    }

    // =========================================================
    // 画像形式判定
    // =========================================================

    #[test]
    fn is_supported_image_recognizes_all_formats() {
        for ext in &["jpg", "jpeg", "JPG", "JPEG", "png", "PNG", "webp", "WEBP"] {
            assert!(
                is_supported_image(Path::new(&format!("photo.{}", ext))),
                "should accept .{}",
                ext
            );
        }
    }

    #[test]
    fn is_supported_image_rejects_non_image_formats() {
        for ext in &["pdf", "txt", "mp4", "gif", "bmp", "tiff", ""] {
            let path = if ext.is_empty() {
                "noext".to_string()
            } else {
                format!("file.{}", ext)
            };
            assert!(
                !is_supported_image(Path::new(&path)),
                "should reject .{}",
                ext
            );
        }
    }

    #[test]
    fn is_supported_image_rejects_names_starting_with_a_dot() {
        assert!(!is_supported_image(Path::new("/card/._DSC0001.jpg")));
        assert!(!is_supported_image(Path::new(".hidden.jxl")));
        // 見るのはファイルの名前だけ。親のフォルダーや途中の点では外さない
        assert!(is_supported_image(Path::new("/home/u/.photos/a.b.jpg")));
    }

    // =========================================================
    // ファイル収集
    // =========================================================

    #[test]
    fn collect_image_files_goes_into_subdirectories_only_when_asked() {
        let dir = tempfile::tempdir().unwrap();
        let sub = dir.path().join("subdir");
        fs::create_dir(&sub).unwrap();

        create_test_image(&dir.path().join("root.jpg"), 10, 10);
        create_test_image(&sub.join("nested.png"), 10, 10);
        fs::write(dir.path().join("readme.txt"), b"text").unwrap();
        fs::write(dir.path().join("._root.jpg"), b"Mac OS X").unwrap();

        assert_eq!(
            collect_image_files(dir.path(), false).files,
            [dir.path().join("root.jpg")]
        );
        let mut all = collect_image_files(dir.path(), true).files;
        all.sort();
        assert_eq!(all, [dir.path().join("root.jpg"), sub.join("nested.png")]);
    }

    #[test]
    fn collect_image_files_returns_empty_for_empty_dir() {
        let dir = tempfile::tempdir().unwrap();
        let files = collect_image_files(dir.path(), true).files;
        assert!(files.is_empty());
    }

    // =========================================================
    // Cropモード: 実際の画像でアスペクト比を検証
    // =========================================================

    #[test]
    fn crop_mode_produces_4_5_aspect_ratio_from_landscape() {
        let dir = tempfile::tempdir().unwrap();
        let out = tempfile::tempdir().unwrap();
        let input = dir.path().join("landscape.jpg");
        // 横長画像 (1000x600, ratio=1.67)
        create_test_image(&input, 1000, 600);

        let config = ProcessingConfig {
            mode: ConversionMode::Crop,
            ..test_config()
        };
        let result = process_image(&input, out.path(), &config, None, None).unwrap();

        let output_img = image::open(&result.output_path).unwrap();
        let (w, h) = output_img.dimensions();
        let ratio = w as f64 / h as f64;
        assert!(
            (ratio - 0.8).abs() < 0.02,
            "crop結果のアスペクト比が4:5でない: {}x{} (ratio={})",
            w,
            h,
            ratio
        );
    }

    #[test]
    fn crop_mode_produces_4_5_aspect_ratio_from_portrait() {
        let dir = tempfile::tempdir().unwrap();
        let out = tempfile::tempdir().unwrap();
        let input = dir.path().join("portrait.jpg");
        // 縦長画像 (600x1200, ratio=0.5)
        create_test_image(&input, 600, 1200);

        let config = ProcessingConfig {
            mode: ConversionMode::Crop,
            ..test_config()
        };
        let result = process_image(&input, out.path(), &config, None, None).unwrap();

        let output_img = image::open(&result.output_path).unwrap();
        let (w, h) = output_img.dimensions();
        let ratio = w as f64 / h as f64;
        assert!(
            (ratio - 0.8).abs() < 0.02,
            "crop結果のアスペクト比が4:5でない: {}x{} (ratio={})",
            w,
            h,
            ratio
        );
    }

    // =========================================================
    // Padモード: アスペクト比とサイズが元画像以上であることを検証
    // =========================================================

    #[test]
    fn pad_mode_produces_4_5_and_preserves_original_content() {
        let dir = tempfile::tempdir().unwrap();
        let out = tempfile::tempdir().unwrap();
        let input = dir.path().join("wide.jpg");
        // 横長画像
        create_test_image(&input, 800, 400);

        let config = ProcessingConfig {
            mode: ConversionMode::Pad,
            bg_color: BackgroundColor::White,
            ..test_config()
        };
        let result = process_image(&input, out.path(), &config, None, None).unwrap();

        let output_img = image::open(&result.output_path).unwrap();
        let (w, h) = output_img.dimensions();
        // 4:5 は「おおむね 0.8」ではなく厳密な整数比（k*4 x k*5）
        assert_eq!(
            (w, h),
            (800, 1000),
            "800x400 は 800x1000 にパディングされる"
        );
        assert_eq!(w * 5, h * 4, "canvas must be exactly 4:5");
        // パディングは元画像以上のサイズになる（写真が欠けない）
        assert!(w >= 800 && h >= 400, "元画像がキャンバスに収まっていない");
    }

    #[test]
    fn pad_mode_with_black_background() {
        let dir = tempfile::tempdir().unwrap();
        let out = tempfile::tempdir().unwrap();
        let input = dir.path().join("tall.jpg");
        create_test_image(&input, 400, 800);

        let config = ProcessingConfig {
            mode: ConversionMode::Pad,
            bg_color: BackgroundColor::Black,
            ..test_config()
        };
        let result = process_image(&input, out.path(), &config, None, None).unwrap();
        assert!(Path::new(&result.output_path).exists());

        let (w, h) = image::open(&result.output_path).unwrap().dimensions();
        assert_eq!(
            (w, h),
            (640, 800),
            "400x800 は左右にパディングされて 640x800"
        );
        assert_eq!(w * 5, h * 4, "canvas must be exactly 4:5");
    }

    /// 仕様: pad の出力キャンバスは `fit_to_4_5` と同じ厳密な k*4 x k*5（spec §4 / §9 #5）。
    ///
    /// 400x501 は比率差 0.0016 で旧実装の早期 return 帯の外にあるが、
    /// `round(501 * 0.8) = 401` により 401x501（401*5=2005, 501*4=2004）を出していた。
    #[test]
    fn pad_mode_produces_an_exact_4_5_canvas_for_a_rounded_size() {
        let dir = tempfile::tempdir().unwrap();
        let out = tempfile::tempdir().unwrap();
        let input = dir.path().join("near_4_5.jpg");
        create_test_image(&input, 400, 501);

        let config = ProcessingConfig {
            mode: ConversionMode::Pad,
            ..test_config()
        };
        let result = process_image(&input, out.path(), &config, None, None).unwrap();

        let (w, h) = image::open(&result.output_path).unwrap().dimensions();
        assert_eq!(
            (w, h),
            (404, 505),
            "400x501 が収まる最小の 4:5 キャンバスは k=101"
        );
        assert_eq!(w * 5, h * 4, "canvas must be exactly 4:5");
    }

    /// 仕様: 「ほぼ 4:5」の入力もパディングを省略されない（spec §4）。
    ///
    /// 800x1001 は比率差 0.0008 で旧実装の早期 return 帯に入り、
    /// 800x1001（800*5=4000, 1001*4=4004）のまま素通りしていた。
    #[test]
    fn pad_mode_does_not_pass_through_almost_4_5_input() {
        let dir = tempfile::tempdir().unwrap();
        let out = tempfile::tempdir().unwrap();
        let input = dir.path().join("almost_4_5.jpg");
        create_test_image(&input, 800, 1001);

        let config = ProcessingConfig {
            mode: ConversionMode::Pad,
            ..test_config()
        };
        let result = process_image(&input, out.path(), &config, None, None).unwrap();

        let (w, h) = image::open(&result.output_path).unwrap().dimensions();
        assert_eq!(
            (w, h),
            (804, 1005),
            "800x1001 が収まる最小の 4:5 キャンバスは k=201"
        );
        assert_eq!(w * 5, h * 4, "canvas must be exactly 4:5");
    }

    /// 仕様: 既に厳密な 4:5（余白なし）の写真は、行を都度作る経路に入れず元の画像のまま渡す
    /// （spec 2026-10-28 §2）
    #[test]
    fn padded_is_not_built_for_an_exact_4_5_photo() {
        let pad = |w, h| {
            convert_aspect_ratio_pad(
                DynamicImage::ImageRgb8(image::RgbImage::new(w, h)),
                BackgroundColor::White,
            )
        };
        // 前提: 余白があれば行を都度作る経路に入る
        assert!(matches!(pad(400, 499), Converted::Padded(_)));
        assert!(matches!(pad(400, 500), Converted::Image(_)));
    }

    // =========================================================
    // Qualityモード: アスペクト比は変わらない
    // =========================================================

    #[test]
    fn quality_mode_preserves_original_aspect_ratio() {
        let dir = tempfile::tempdir().unwrap();
        let out = tempfile::tempdir().unwrap();
        let input = dir.path().join("original.jpg");
        create_test_image(&input, 1600, 900);

        let config = ProcessingConfig {
            mode: ConversionMode::Quality,
            ..test_config()
        };
        let result = process_image(&input, out.path(), &config, None, None).unwrap();

        let output_img = image::open(&result.output_path).unwrap();
        let (w, h) = output_img.dimensions();
        let original_ratio = 1600.0 / 900.0;
        let output_ratio = w as f64 / h as f64;
        assert!(
            (output_ratio - original_ratio).abs() < 0.02,
            "quality modeでアスペクト比が変わった: original={}, output={}",
            original_ratio,
            output_ratio
        );
    }

    // =========================================================
    // 出力ファイル: 命名規則と重複回避
    // =========================================================

    #[test]
    fn output_file_naming_adds_processed_suffix() {
        let dir = tempfile::tempdir().unwrap();
        let out = tempfile::tempdir().unwrap();
        let input = dir.path().join("photo.jpg");
        create_test_image(&input, 400, 500);

        let result = process_image(&input, out.path(), &test_config(), None, None).unwrap();
        assert!(
            result.output_path.ends_with("photo_processed.jpg"),
            "出力ファイル名が不正: {}",
            result.output_path
        );
    }

    #[test]
    fn output_file_naming_handles_duplicate_names() {
        let dir = tempfile::tempdir().unwrap();
        let out = tempfile::tempdir().unwrap();
        let input = dir.path().join("dup.jpg");
        create_test_image(&input, 400, 500);

        // 1回目
        let r1 = process_image(&input, out.path(), &test_config(), None, None).unwrap();
        assert!(r1.output_path.ends_with("dup_processed.jpg"));

        // 2回目 — 同じ入力で重複
        let r2 = process_image(&input, out.path(), &test_config(), None, None).unwrap();
        assert!(
            r2.output_path.ends_with("dup_processed_1.jpg"),
            "重複時の連番が不正: {}",
            r2.output_path
        );
    }

    // =========================================================
    // delete_originals: 成功時に削除、失敗時は保持
    // =========================================================

    #[test]
    fn delete_originals_removes_source_on_success() {
        let dir = tempfile::tempdir().unwrap();
        let out = tempfile::tempdir().unwrap();
        let input = dir.path().join("to_delete.jpg");
        create_test_image(&input, 400, 500);

        let config = ProcessingConfig {
            delete_originals: true,
            ..test_config()
        };
        let result = process_image(&input, out.path(), &config, None, None).unwrap();
        assert!(result.original_deleted);
        assert!(
            !input.exists(),
            "delete_originals=trueなのに元ファイルが残っている"
        );
    }

    /// 途中で切れた JPEG は、デコーダが残りを灰色で埋めて成功させる。JPEG XL / AVIF と同じく失敗にする
    #[test]
    fn a_truncated_jpeg_fails_without_output_and_is_never_deleted() {
        let dir = tempfile::tempdir().unwrap();
        let out = tempfile::tempdir().unwrap();
        let input = dir.path().join("cut.jpg");
        create_test_image(&input, 400, 500);
        let whole = fs::read(&input).unwrap();
        fs::write(&input, &whole[..whole.len() * 7 / 10]).unwrap();
        assert!(
            image::open(&input).is_ok(),
            "前提: デコーダだけでは欠けに気づけない"
        );

        let config = ProcessingConfig {
            delete_originals: true,
            ..test_config()
        };
        let error = process_image(&input, out.path(), &config, None, None).unwrap_err();
        assert!(format!("{error:#}").contains("truncated"), "{error:#}");
        assert!(input.exists(), "欠けた写真の元ファイルを消した");
        assert_eq!(fs::read_dir(out.path()).unwrap().count(), 0);
    }

    /// 終端の後ろに別のデータ（MPF の 2 枚目など）が続く JPEG は、欠けていない
    #[test]
    fn a_jpeg_with_data_after_its_end_is_not_truncated() {
        let dir = tempfile::tempdir().unwrap();
        let out = tempfile::tempdir().unwrap();
        let input = dir.path().join("trailing.jpg");
        create_test_image(&input, 400, 500);
        let mut bytes = fs::read(&input).unwrap();
        bytes.extend_from_slice(&[0u8; 100]);
        fs::write(&input, &bytes).unwrap();

        let config = ProcessingConfig {
            delete_originals: true,
            ..test_config()
        };
        let result = process_image(&input, out.path(), &config, None, None).unwrap();
        assert_eq!(result.warnings, Vec::<String>::new());
        assert!(!input.exists());
    }

    /// 頼まれたとおりに作れなかった写真の元は、削除オンでも残して理由を知らせる
    fn assert_original_is_kept(input: &Path, result: &ProcessResult, reason: &str) {
        assert!(input.exists(), "{reason}: 元を消した");
        assert!(!result.original_deleted, "{reason}");
        assert!(Path::new(&result.output_path).exists(), "{reason}");
        let kept: Vec<_> = result
            .warnings
            .iter()
            .filter(|w| w.starts_with("The original file was kept"))
            .collect();
        assert_eq!(kept.len(), 1, "{:?}", result.warnings);
        assert!(kept[0].contains(reason), "{kept:?}");
    }

    #[test]
    fn delete_originals_keeps_a_photo_over_the_size_limit() {
        let dir = tempfile::tempdir().unwrap();
        let out = tempfile::tempdir().unwrap();
        let input = dir.path().join("noise.jpg");
        create_incompressible_image(&input, 2000, 2500);

        let config = ProcessingConfig {
            mode: ConversionMode::Quality,
            max_size_mb: 1,
            delete_originals: true,
            ..test_config()
        };
        let result = process_image(&input, out.path(), &config, None, None).unwrap();
        assert!(result.size_limit_exceeded, "前提が崩れている");
        assert_original_is_kept(&input, &result, "size limit");
    }

    #[test]
    fn delete_originals_keeps_a_photo_whose_frame_was_not_added() {
        let assets = exif_frame::ExifAssets::load(exif_frame::AssetDirs {
            user_logos_dir: None,
            user_fonts_dir: None,
            user_model_map: None,
            user_presets_dir: None,
        })
        .unwrap();
        let config = ProcessingConfig {
            mode: ConversionMode::Pad,
            delete_originals: true,
            ..test_config()
        };
        let convert = |width, height, font_path: Option<&str>| {
            let dir = tempfile::tempdir().unwrap();
            let input = dir.path().join("photo.jpg");
            create_test_image(&input, width, height);
            let mut frame = exif_frame::ExifFrameConfig::default();
            frame.font.font_path = font_path.map(str::to_string);
            let result =
                process_image(&input, dir.path(), &config, Some(&frame), Some(&assets)).unwrap();
            (dir, input, result)
        };

        // 短辺 200px 未満は帯を描けない。フォントが読めないときはフレームなしの pad になる
        let (_small, input, result) = convert(300, 199, None);
        assert_original_is_kept(&input, &result, "frame was not added");
        let (_font, input, result) = convert(300, 200, Some("/nonexistent/font.ttf"));
        assert_original_is_kept(&input, &result, "frame was not added");
        // フレームを付けられた写真の元は消える
        let (_ok, input, result) = convert(300, 200, None);
        assert_eq!(result.warnings, Vec::<String>::new());
        assert!(!input.exists());
    }

    /// Exif を載せられなかった写真は、撮影日などが元にしか残らない
    #[test]
    fn delete_originals_keeps_a_photo_whose_exif_was_not_carried_over() {
        let fixture = |name: &str| {
            let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
            fs::read(path.join(name)).unwrap()
        };
        let field = |tag, value| exif::Field {
            tag,
            ifd_num: exif::In::PRIMARY,
            value,
        };
        let make = || field(exif::Tag::Make, exif::Value::Ascii(vec![b"M".to_vec()]));
        let png = |fields: &[exif::Field]| {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("a.jpg");
            write_jpeg_with_exif(&path, fields);
            fs::read(path).unwrap()
        };
        let mut broken = png(&[make()]);
        let tiff = broken.windows(4).position(|w| w == b"Exif").unwrap() + 6;
        broken[tiff..tiff + 4].copy_from_slice(b"XX\0\0");
        for (name, bytes, kept) in [
            ("ok.jpg", png(&[make()]), false),
            ("broken.jpg", broken, true),
            ("ok.jxl", fixture("exif_brob.jxl"), false),
            ("broken.jxl", fixture("broken_brob.jxl"), true),
            // 大きすぎて取り出さない Exif
            ("huge.jxl", fixture("exif_bomb.jxl"), true),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let input = dir.path().join(name);
            fs::write(&input, bytes).unwrap();
            let config = ProcessingConfig {
                delete_originals: true,
                ..test_config()
            };
            let result = process_image(&input, dir.path(), &config, None, None).unwrap();
            if kept {
                assert_original_is_kept(&input, &result, "EXIF could not be carried over");
            } else {
                assert_eq!(result.warnings, Vec::<String>::new(), "{name}");
                assert!(!input.exists(), "{name}");
            }
        }
    }

    /// 同じ名前の写真の番号は、並列の処理の順ではなく入力の順で決まる
    #[test]
    fn output_numbers_follow_the_input_order() {
        let dir = tempfile::tempdir().unwrap();
        let out = tempfile::tempdir().unwrap();
        // 前の写真ほど大きく、終わるのが遅い
        let files: Vec<PathBuf> = [1600, 800, 400, 20]
            .iter()
            .enumerate()
            .map(|(i, &size)| {
                let sub = dir.path().join(i.to_string());
                fs::create_dir(&sub).unwrap();
                let path = sub.join("photo.png");
                create_test_image(&path, size, size);
                path
            })
            .collect();
        fs::write(out.path().join("photo_processed_1.jpg"), b"old").unwrap();
        let results = process_batch_in(
            &roomy_budget(),
            Some(4),
            &files,
            out.path(),
            &test_config(),
            None,
            None,
            None,
        );
        let names: Vec<_> = results
            .iter()
            .map(|r| {
                let r = r.as_ref().unwrap();
                let name = Path::new(&r.output_path).file_name().unwrap();
                (name.to_string_lossy().into_owned(), r.renamed)
            })
            .collect();
        let expected = [
            ("photo_processed.jpg", false),
            ("photo_processed_2.jpg", true),
            ("photo_processed_3.jpg", true),
            ("photo_processed_4.jpg", true),
        ];
        assert_eq!(names, expected.map(|(name, r)| (name.to_string(), r)));
        assert_eq!(
            fs::read(out.path().join("photo_processed_1.jpg")).unwrap(),
            b"old"
        );
    }

    /// 変換の間にほかのアプリが書き直した元は、消すと書き直した中身が失われる
    #[test]
    fn an_original_changed_during_the_conversion_is_not_deleted() {
        let dir = tempfile::tempdir().unwrap();
        let input = dir.path().join("photo.jpg");
        let output = dir.path().join("out.jpg");
        fs::write(&output, b"out").unwrap();
        let write = |content: &[u8], seconds: u64| {
            fs::write(&input, content).unwrap();
            let at = std::time::UNIX_EPOCH + std::time::Duration::from_secs(seconds);
            File::options()
                .write(true)
                .open(&input)
                .unwrap()
                .set_modified(at)
                .unwrap();
        };

        write(b"first", 1000);
        let before = FileStamp::read(&input).unwrap();
        // 大きさだけ・更新日時だけの違いでも気づく
        for (content, seconds) in [(&b"longer"[..], 1000), (&b"other"[..], 1001)] {
            write(content, seconds);
            let error = delete_original(&input, &before, &output).unwrap_err();
            assert!(format!("{error:#}").contains("changed"), "{error:#}");
            assert_eq!(fs::read(&input).unwrap(), content);
        }
        write(b"first", 1000);
        delete_original(&input, &before, &output).unwrap();
        assert!(!input.exists());
    }

    #[cfg(unix)]
    #[test]
    fn an_original_that_cannot_be_deleted_is_reported() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let out = tempfile::tempdir().unwrap();
        let input = dir.path().join("photo.jpg");
        create_test_image(&input, 40, 50);
        let set_mode = |mode| fs::set_permissions(dir.path(), fs::Permissions::from_mode(mode));
        set_mode(0o555).unwrap();
        let config = ProcessingConfig {
            delete_originals: true,
            ..test_config()
        };
        let result = process_image(&input, out.path(), &config, None, None);
        set_mode(0o755).unwrap();
        assert_original_is_kept(&input, &result.unwrap(), "Failed to delete it");
    }

    #[test]
    fn a_half_written_output_is_removed() {
        let out = tempfile::tempdir().unwrap();
        let error = write_new_output_file(Path::new("photo.jpg"), out.path(), 0, |mut file| {
            file.write_all(b"half")?;
            assert_eq!(fs::read_dir(out.path()).unwrap().count(), 1, "前提");
            Err(std::io::Error::other("disk full"))
        })
        .unwrap_err();
        assert!(format!("{error:#}").contains("disk full"), "{error:#}");
        assert_eq!(fs::read_dir(out.path()).unwrap().count(), 0);
    }

    #[test]
    fn output_names_are_recognised() {
        let sample: serde_json::Value =
            serde_json::from_str(include_str!("../tests/fixtures/output_names.json")).unwrap();
        for (key, expected) in [("output", true), ("not_output", false)] {
            for name in sample[key].as_array().unwrap() {
                let name = name.as_str().unwrap();
                assert_eq!(
                    is_output_name(&Path::new("in").join(name)),
                    expected,
                    "{name}"
                );
            }
        }
    }

    #[test]
    fn delete_originals_false_keeps_source() {
        let dir = tempfile::tempdir().unwrap();
        let out = tempfile::tempdir().unwrap();
        let input = dir.path().join("keep.jpg");
        create_test_image(&input, 400, 500);

        let config = ProcessingConfig {
            delete_originals: false,
            ..test_config()
        };
        let result = process_image(&input, out.path(), &config, None, None).unwrap();
        assert!(!result.original_deleted);
        assert!(
            input.exists(),
            "delete_originals=falseなのに元ファイルが削除された"
        );
    }

    // =========================================================
    // process_batch: 並列処理と進捗コールバック
    // =========================================================

    #[test]
    fn process_batch_processes_all_files() {
        let dir = tempfile::tempdir().unwrap();
        let out = tempfile::tempdir().unwrap();

        let files: Vec<PathBuf> = (0..5)
            .map(|i| {
                let p = dir.path().join(format!("img_{}.jpg", i));
                create_test_image(&p, 400, 500);
                p
            })
            .collect();

        let results = process_batch(&files, out.path(), &test_config(), None, None, None);
        let success_count = results.iter().filter(|r| r.is_ok()).count();
        assert_eq!(success_count, 5, "5枚すべて処理成功すべき");
    }

    #[test]
    fn process_batch_progress_callback_receives_correct_counts() {
        let dir = tempfile::tempdir().unwrap();
        let out = tempfile::tempdir().unwrap();

        let files: Vec<PathBuf> = (0..3)
            .map(|i| {
                let p = dir.path().join(format!("cb_{}.jpg", i));
                create_test_image(&p, 400, 500);
                p
            })
            .collect();

        let max_seen = Arc::new(AtomicUsize::new(0));
        let max_clone = Arc::clone(&max_seen);
        let total_seen = Arc::new(AtomicUsize::new(0));
        let total_clone = Arc::clone(&total_seen);

        let cb: ProgressCallback = Box::new(move |current, total, _path| {
            max_clone.fetch_max(current, Ordering::SeqCst);
            total_clone.store(total, Ordering::SeqCst);
            true
        });

        process_batch(&files, out.path(), &test_config(), None, None, Some(cb));

        assert_eq!(
            max_seen.load(Ordering::SeqCst),
            3,
            "最大currentは3であるべき"
        );
        assert_eq!(total_seen.load(Ordering::SeqCst), 3, "totalは3であるべき");
    }

    /// 進捗の「いま終わった 1 枚」は、`current` ではなく渡されたパスで示す。
    /// 並列処理なので `current` は入力の添字と対応しない（GUI がファイル名を取り違えていた）
    #[test]
    fn process_batch_progress_callback_names_each_finished_file_once() {
        let dir = tempfile::tempdir().unwrap();
        let out = tempfile::tempdir().unwrap();
        let files: Vec<PathBuf> = (0..8)
            .map(|i| {
                let p = dir.path().join(format!("named_{}.jpg", i));
                create_test_image(&p, 400, 500);
                p
            })
            .collect();

        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let seen_clone = Arc::clone(&seen);
        let cb: ProgressCallback = Box::new(move |_current, _total, path| {
            seen_clone.lock().unwrap().push(path.to_path_buf());
            true
        });

        process_batch(&files, out.path(), &test_config(), None, None, Some(cb));

        let mut seen = seen.lock().unwrap().clone();
        seen.sort();
        let mut expected = files.clone();
        expected.sort();
        assert_eq!(seen, expected);
    }

    #[test]
    fn process_batch_cancellation_stops_remaining_items() {
        let dir = tempfile::tempdir().unwrap();
        let out = tempfile::tempdir().unwrap();

        // 多めの画像を作成（rayon並列でもキャンセルが効くように）
        let count = 100;
        let files: Vec<PathBuf> = (0..count)
            .map(|i| {
                let p = dir.path().join(format!("cancel_{}.jpg", i));
                create_test_image(&p, 400, 500);
                p
            })
            .collect();

        // 1枚処理完了後にキャンセル
        let cb: ProgressCallback = Box::new(|current, _total, _path| current < 1);

        let results = process_batch(&files, out.path(), &test_config(), None, None, Some(cb));
        let cancelled_count = results
            .iter()
            .filter(|r| {
                r.as_ref()
                    .err()
                    .is_some_and(|e| e.to_string().contains("cancelled"))
            })
            .count();

        // キャンセルされた結果が少なくとも1つ存在する
        assert!(
            cancelled_count > 0,
            "キャンセルされた処理が1つもない（success={}, cancelled={}, total={}）",
            results.iter().filter(|r| r.is_ok()).count(),
            cancelled_count,
            count
        );
    }

    // =========================================================
    // サムネイル生成
    // =========================================================

    #[test]
    fn generate_thumbnail_returns_valid_base64_jpeg() {
        let dir = tempfile::tempdir().unwrap();
        let input = dir.path().join("thumb_src.jpg");
        create_test_image(&input, 2000, 2500);

        let base64_str = generate_thumbnail_base64(&input, 200).unwrap();

        // base64デコードしてJPEGとして読めることを確認
        use base64::Engine as _;
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(&base64_str)
            .expect("base64デコード失敗");

        let cursor = std::io::Cursor::new(bytes);
        let thumb =
            image::load(cursor, image::ImageFormat::Jpeg).expect("サムネイルがJPEGとして読めない");

        let (w, h) = thumb.dimensions();
        assert!(
            w <= 200 && h <= 200,
            "サムネイルが200px以内に収まっていない: {}x{}",
            w,
            h
        );
    }

    /// 上限より小さい画像は拡大しない（`generate_full_image_base64` と同じ）。
    /// 拡大しても情報は増えず、転送とキャッシュの量だけが増える
    #[test]
    fn generate_thumbnail_does_not_enlarge_a_smaller_image() {
        let dir = tempfile::tempdir().unwrap();
        let input = dir.path().join("small.jpg");
        create_test_image(&input, 200, 100);

        let base64_str = generate_thumbnail_base64(&input, 1024).unwrap();

        use base64::Engine as _;
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(&base64_str)
            .unwrap();
        let thumb = image::load_from_memory(&bytes).unwrap();
        assert_eq!(thumb.dimensions(), (200, 100));
    }

    #[test]
    fn generate_thumbnail_for_nonexistent_file_returns_error() {
        let result = generate_thumbnail_base64(Path::new("/nonexistent/image.jpg"), 200);
        assert!(result.is_err());
    }

    #[test]
    fn generate_full_image_returns_valid_base64_jpeg() {
        let dir = tempfile::tempdir().unwrap();
        let img_path = dir.path().join("test.jpg");
        let img = image::RgbImage::from_fn(100, 100, |_, _| image::Rgb([128, 128, 128]));
        img.save(&img_path).unwrap();

        let result = generate_full_image_base64(&img_path, 50, 50).unwrap();
        assert!(!result.is_empty());

        use base64::Engine as _;
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(&result)
            .unwrap();
        assert!(!bytes.is_empty());
    }

    #[test]
    fn generate_full_image_clamps_resolution_to_max() {
        let dir = tempfile::tempdir().unwrap();
        let img_path = dir.path().join("test.jpg");
        let img = image::RgbImage::from_fn(100, 100, |_, _| image::Rgb([128, 128, 128]));
        img.save(&img_path).unwrap();

        let result = generate_full_image_base64(&img_path, 10000, 10000).unwrap();
        assert!(!result.is_empty());
    }

    /// 範囲は原寸から切り出す。向きは適用した後の見え方で数える
    #[test]
    fn image_region_is_cut_from_the_original_pixels() {
        use base64::Engine as _;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("quarters.png");
        // 左上から時計回りに 赤・緑・青・白 の 384x192
        let quarters = image::RgbImage::from_fn(384, 192, |x, y| match (x < 192, y < 96) {
            (true, true) => image::Rgb([255, 0, 0]),
            (false, true) => image::Rgb([0, 255, 0]),
            (false, false) => image::Rgb([0, 0, 255]),
            (true, false) => image::Rgb([255, 255, 255]),
        });
        quarters.save(&path).unwrap();
        let cut = |x, y, width, height, max: u32| {
            let region = ImageRegion {
                x,
                y,
                width,
                height,
            };
            generate_image_region_base64(&path, &region, max, max).map(|text| {
                let bytes = base64::engine::general_purpose::STANDARD
                    .decode(text)
                    .unwrap();
                image::load_from_memory(&bytes).unwrap().into_rgb8()
            })
        };
        let near = |pixel: &image::Rgb<u8>, want: [u8; 3]| {
            pixel.0.iter().zip(want).all(|(a, b)| a.abs_diff(b) < 12)
        };

        // 右下の 1/4 は原寸の 192x96 のまま。全体を縮めた絵の引き伸ばしではない
        let blue = cut(0.5, 0.5, 0.5, 0.5, 1000).unwrap();
        assert_eq!(blue.dimensions(), (192, 96));
        let off = blue
            .enumerate_pixels()
            .find(|(_, _, p)| !near(p, [0, 0, 255]));
        assert_eq!(off, None);

        // 上限を超えれば縦横比を保って縮める
        assert_eq!(cut(0.5, 0.5, 0.5, 0.5, 50).unwrap().dimensions(), (50, 25));
        // はみ出した分は切る。幅の無い範囲も 1 画素は残る
        assert_eq!(
            cut(0.75, -0.5, 9.0, 1.0, 1000).unwrap().dimensions(),
            (96, 96)
        );
        assert_eq!(
            cut(1.0, 0.0, 0.1, 1.0, 1000).unwrap().dimensions(),
            (1, 192)
        );
        // 数でない値・空の範囲は断る
        assert!(cut(f64::NAN, 0.0, 1.0, 1.0, 1000).is_err());
        assert!(cut(0.0, 0.0, 0.0, 1.0, 1000).is_err());
    }

    // =========================================================
    // ファイルサイズ制限
    // =========================================================

    #[test]
    fn output_file_is_valid_jpeg() {
        let dir = tempfile::tempdir().unwrap();
        let out = tempfile::tempdir().unwrap();
        let input = dir.path().join("valid.jpg");
        create_test_image(&input, 800, 1000);

        let result = process_image(&input, out.path(), &test_config(), None, None).unwrap();
        let output_img = image::open(&result.output_path);
        assert!(output_img.is_ok(), "出力ファイルが有効な画像として開けない");
        assert!(result.final_size_mb > 0.0, "ファイルサイズが0");
    }

    // =========================================================
    // ExifInfo
    // =========================================================

    #[test]
    fn read_exif_info_returns_default_for_nonexistent_file() {
        let result = read_exif_info(Path::new("/nonexistent/image.jpg"));
        assert!(result.is_ok());
        let info = result.unwrap();
        assert!(info.camera_make.is_none());
        assert!(info.camera_model.is_none());
        assert!(info.iso.is_none());
    }

    // =========================================================
    // serde: JSON直列化がTauriと互換
    // =========================================================

    #[test]
    fn processing_config_serializes_to_expected_json() {
        let config = test_config();
        let json = serde_json::to_value(&config).unwrap();
        assert_eq!(json["mode"], "crop");
        assert_eq!(json["bg_color"], "white");
        assert_eq!(json["quality"], 90);
        assert_eq!(json["delete_originals"], false);
    }

    #[test]
    fn processing_config_deserializes_from_frontend_json() {
        // フロントエンドから送られてくるJSON形式
        let json = r#"{
            "mode": "pad",
            "bg_color": "black",
            "quality": 75,
            "max_size_mb": 4,
            "delete_originals": true
        }"#;
        let config: ProcessingConfig = serde_json::from_str(json).unwrap();
        assert_eq!(config.mode, ConversionMode::Pad);
        assert_eq!(config.bg_color, BackgroundColor::Black);
        assert_eq!(config.quality, 75);
        assert!(config.delete_originals);
    }

    // =========================================================
    // validate_config: max_size_mb バリデーション
    // =========================================================

    #[test]
    fn validate_config_rejects_zero_max_size() {
        let mut config = test_config();
        config.max_size_mb = 0;
        assert!(validate_config(&config).is_err());
    }

    #[test]
    fn validate_config_accepts_valid_max_size() {
        let mut config = test_config();
        config.max_size_mb = 1;
        assert!(validate_config(&config).is_ok());
        config.max_size_mb = 50;
        assert!(validate_config(&config).is_ok());
    }

    // =========================================================
    // ファイルサイズ制限の実効性
    // =========================================================

    #[test]
    fn save_with_size_limit_actually_reduces_quality() {
        let dir = tempfile::tempdir().unwrap();
        let out = tempfile::tempdir().unwrap();
        let input = dir.path().join("large.jpg");
        // 大きめの画像を生成
        create_test_image(&input, 4000, 5000);

        let config = ProcessingConfig {
            mode: ConversionMode::Quality,
            max_size_mb: 1,
            quality: 95,
            ..test_config()
        };
        let result = process_image(&input, out.path(), &config, None, None).unwrap();

        // 1MB以下または品質がMIN_QUALITYまで下がっていること
        assert!(
            result.final_size_mb <= 1.0 || result.final_quality == Some(encode::MIN_QUALITY),
            "サイズ制限が機能していない: size={:.2}MB, quality={:?}",
            result.final_size_mb,
            result.final_quality
        );
    }

    /// 仕様: 上限が大きいほど品質は下がらない。`validate_config` は上限の上側を
    /// 縛らないので、バイトへの換算で溢れる値でも「上限なし」と同じに振る舞う
    #[test]
    fn an_enormous_size_limit_never_lowers_the_quality() {
        let dir = tempfile::tempdir().unwrap();
        let out = tempfile::tempdir().unwrap();
        let input = dir.path().join("small.jpg");
        create_test_image(&input, 400, 500);

        let config = ProcessingConfig {
            max_size_mb: usize::MAX,
            ..test_config()
        };
        let result = process_image(&input, out.path(), &config, None, None).unwrap();

        // `final_quality` は品質を下げたときだけ `Some`
        assert_eq!(result.final_quality, None);
        assert!(!result.size_limit_exceeded);
    }

    // =========================================================
    // エッジケース: 極小画像
    // =========================================================

    #[test]
    fn crop_mode_handles_tiny_image() {
        let dir = tempfile::tempdir().unwrap();
        let out = tempfile::tempdir().unwrap();
        let input = dir.path().join("tiny.jpg");
        create_test_image(&input, 2, 3);

        let config = ProcessingConfig {
            mode: ConversionMode::Crop,
            ..test_config()
        };
        let result = process_image(&input, out.path(), &config, None, None);
        assert!(result.is_ok());
    }

    #[test]
    fn pad_mode_handles_tiny_image() {
        let dir = tempfile::tempdir().unwrap();
        let out = tempfile::tempdir().unwrap();
        let input = dir.path().join("tiny.jpg");
        create_test_image(&input, 2, 3);

        let config = ProcessingConfig {
            mode: ConversionMode::Pad,
            ..test_config()
        };
        let result = process_image(&input, out.path(), &config, None, None);
        assert!(result.is_ok());
    }

    // =========================================================
    // PNG入力の変換
    // =========================================================

    #[test]
    fn process_image_handles_png_input() {
        let dir = tempfile::tempdir().unwrap();
        let out = tempfile::tempdir().unwrap();
        let input = dir.path().join("photo.png");
        create_test_image(&input, 800, 1000);

        let result = process_image(&input, out.path(), &test_config(), None, None).unwrap();
        assert!(
            result.output_path.ends_with(".jpg"),
            "出力はJPEGであるべき: {}",
            result.output_path
        );
        let output_img = image::open(&result.output_path);
        assert!(output_img.is_ok());
    }

    // =========================================================
    // 並列バッチ処理: 同名入力でも出力を潰し合わない (C2)
    // =========================================================

    #[test]
    fn process_batch_gives_each_input_a_distinct_output() {
        // collect_image_files はサブディレクトリを再帰走査するので
        // sub_0/photo.jpg と sub_1/photo.jpg は日常的に同時処理される。
        // 幅を1枚ずつ変えることで「別の画像に上書きされた」ことも検出する。
        const COUNT: u32 = 20;
        let dir = tempfile::tempdir().unwrap();
        let out = tempfile::tempdir().unwrap();

        let files: Vec<PathBuf> = (0..COUNT)
            .map(|i| {
                let sub = dir.path().join(format!("sub_{}", i));
                fs::create_dir(&sub).unwrap();
                let p = sub.join("photo.jpg");
                create_test_image(&p, 100 + i * 10, 200);
                p
            })
            .collect();

        let config = ProcessingConfig {
            mode: ConversionMode::Quality, // 寸法を保つことで内容の同一性を追える
            ..test_config()
        };
        let results = process_batch(&files, out.path(), &config, None, None, None);

        let ok: Vec<&ProcessResult> = results.iter().filter_map(|r| r.as_ref().ok()).collect();
        assert_eq!(ok.len(), COUNT as usize, "全件成功すべき");

        let unique_paths: std::collections::HashSet<&str> =
            ok.iter().map(|r| r.output_path.as_str()).collect();
        assert_eq!(
            unique_paths.len(),
            COUNT as usize,
            "同名入力に同じ出力パスが割り当てられた"
        );

        let mut widths: Vec<u32> = ok
            .iter()
            .map(|r| {
                image::open(&r.output_path)
                    .expect("出力が有効な画像でない")
                    .width()
            })
            .collect();
        widths.sort_unstable();
        let expected: Vec<u32> = (0..COUNT).map(|i| 100 + i * 10).collect();
        assert_eq!(widths, expected, "並列処理で画像の内容が失われている");
    }

    // =========================================================
    // EXIF Orientation (C3)
    // =========================================================

    #[test]
    fn orientation_6_is_uprighted_before_conversion() {
        // Orientation=6 は「90度CW回転して表示せよ」の意。
        // ビューア上では 400x800 の生ピクセルが 800x400 の横位置写真として見える。
        let dir = tempfile::tempdir().unwrap();
        let out = tempfile::tempdir().unwrap();
        let input = dir.path().join("rotated.jpg");
        create_test_image_with_orientation(&input, 400, 800, 6);

        let config = ProcessingConfig {
            mode: ConversionMode::Quality, // アスペクト比を変えないモードで向きだけを見る
            ..test_config()
        };
        let result = process_image(&input, out.path(), &config, None, None).unwrap();

        let (w, h) = image::open(&result.output_path).unwrap().dimensions();
        assert_eq!(
            (w, h),
            (800, 400),
            "Orientation が適用されず傾いたまま出力されている"
        );
    }

    #[test]
    fn image_without_orientation_tag_is_unchanged() {
        let dir = tempfile::tempdir().unwrap();
        let out = tempfile::tempdir().unwrap();
        let input = dir.path().join("plain.jpg");
        create_test_image(&input, 400, 800);

        let config = ProcessingConfig {
            mode: ConversionMode::Quality,
            ..test_config()
        };
        let result = process_image(&input, out.path(), &config, None, None).unwrap();

        let (w, h) = image::open(&result.output_path).unwrap().dimensions();
        assert_eq!((w, h), (400, 800), "タグ無しの画像が回転させられた");
    }

    #[test]
    fn read_exif_info_extracts_orientation() {
        let dir = tempfile::tempdir().unwrap();
        let input = dir.path().join("tagged.jpg");
        create_test_image_with_orientation(&input, 100, 100, 8);

        let info = read_exif_info(&input).unwrap();
        assert_eq!(info.orientation, Some(8));
    }

    /// `fields` だけを Exif に持つ JPEG を書く
    fn write_jpeg_with_exif(path: &Path, fields: &[exif::Field]) {
        let mut writer = exif::experimental::Writer::new();
        fields.iter().for_each(|f| writer.push_field(f));
        let mut tiff = std::io::Cursor::new(Vec::new());
        writer.write(&mut tiff, false).unwrap();
        create_test_image(path, 40, 50);
        let jpeg = fs::read(path).unwrap();
        let mut app1 = b"Exif\0\0".to_vec();
        app1.extend_from_slice(tiff.get_ref());
        let mut bytes = vec![0xFF, 0xD8, 0xFF, 0xE1];
        bytes.extend_from_slice(&(app1.len() as u16 + 2).to_be_bytes());
        bytes.extend_from_slice(&app1);
        bytes.extend_from_slice(&jpeg[2..]);
        fs::write(path, bytes).unwrap();
    }

    /// 固定長の欄を NUL で詰めるカメラと、レンズ名を空で書くカメラがある
    #[test]
    fn nul_padded_and_blank_exif_text_is_cleaned() {
        use exif::{Field, In, Tag, Value};
        let ascii = |tag, parts: &[&[u8]]| Field {
            tag,
            ifd_num: In::PRIMARY,
            value: Value::Ascii(parts.iter().map(|p| p.to_vec()).collect()),
        };
        let dir = tempfile::tempdir().unwrap();
        let input = dir.path().join("padded.jpg");
        write_jpeg_with_exif(
            &input,
            &[
                ascii(Tag::Make, &[b"Canon", b"", b""]),
                ascii(Tag::Model, &[b"EOS R5 "]),
                ascii(Tag::LensModel, &[b"   "]),
            ],
        );
        let info = read_exif_info(&input).unwrap();
        assert_eq!(info.camera_make.as_deref(), Some("Canon"));
        assert_eq!(info.camera_model.as_deref(), Some("EOS R5"));
        assert_eq!(info.lens_model, None);
    }

    /// シャッター速度は出力画像に焼き込む。割り切れない値の桁を垂れ流さない
    /// F 値は小数 2 桁、焦点距離は 1 桁まで。0 と分母 0 は値が無いものとする
    #[test]
    fn aperture_and_focal_length_are_rounded() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.jpg");
        let read = |f_number: (u32, u32), focal_length: (u32, u32)| {
            let field = |tag, (num, denom)| exif::Field {
                tag,
                ifd_num: exif::In::PRIMARY,
                value: exif::Value::Rational(vec![exif::Rational { num, denom }]),
            };
            write_jpeg_with_exif(
                &path,
                &[
                    field(exif::Tag::FNumber, f_number),
                    field(exif::Tag::FocalLength, focal_length),
                ],
            );
            let info = read_exif_info(&path).unwrap();
            (info.f_number, info.focal_length)
        };
        let text = |f: &str, mm: &str| (Some(f.to_string()), Some(mm.to_string()));

        // iPhone の書き方（1.7799999713880652 と 6.764999865652793）
        assert_eq!(
            read((1_244_236, 699_009), (251_773, 37_217)),
            text("f/1.78", "6.8mm")
        );
        assert_eq!(read((28, 10), (35, 1)), text("f/2.8", "35mm"));
        assert_eq!(read((8, 1), (1050, 10)), text("f/8", "105mm"));
        assert_eq!(read((0, 0), (0, 1)), (None, None));
        assert_eq!(read((0, 1), (50, 0)), (None, None));
    }

    #[test]
    fn shutter_speed_is_written_the_way_cameras_show_it() {
        use exif::{Field, In, Rational, Tag, Value};
        let dir = tempfile::tempdir().unwrap();
        let input = dir.path().join("shutter.jpg");
        for (num, denom, expected) in [
            (1, 250, Some("1/250s")),
            (10, 2500, Some("1/250s")),
            (2499, 1_000_000, Some("1/400s")),
            (1, 4, Some("1/4s")),
            (1, 2, Some("1/2s")),
            (10, 35, Some("0.3s")),
            (3, 10, Some("0.3s")),
            (6, 10, Some("0.6s")),
            (1, 1, Some("1s")),
            (13, 10, Some("1.3s")),
            (4, 3, Some("1.3s")),
            (30, 1, Some("30s")),
            (0, 1, None),
            (1, 0, None),
        ] {
            write_jpeg_with_exif(
                &input,
                &[Field {
                    tag: Tag::ExposureTime,
                    ifd_num: In::PRIMARY,
                    value: Value::Rational(vec![Rational { num, denom }]),
                }],
            );
            let info = read_exif_info(&input).unwrap();
            assert_eq!(info.shutter_speed.as_deref(), expected, "{num}/{denom}");
        }
    }

    #[test]
    fn oriented_dimensions_swaps_only_for_rotated_orientations() {
        // EXIF Orientation 5-8 は 90 度回転を含むため縦横が入れ替わる。
        for o in [1, 2, 3, 4] {
            assert_eq!(
                oriented_dimensions((400, 800), Some(o)),
                (400, 800),
                "Orientation {} で縦横が入れ替わった",
                o
            );
        }
        for o in [5, 6, 7, 8] {
            assert_eq!(
                oriented_dimensions((400, 800), Some(o)),
                (800, 400),
                "Orientation {} で縦横が入れ替わっていない",
                o
            );
        }
        assert_eq!(oriented_dimensions((400, 800), None), (400, 800));
    }

    #[test]
    fn image_dimensions_oriented_reports_the_upright_size_of_a_file() {
        // 一覧表示の縦横は「利用者が見る向き」と一致していなければならない。
        // ファイル経由で EXIF を読むところまで含めて確認する。
        let dir = TempDir::new().unwrap();

        let upright = dir.path().join("upright.jpg");
        create_test_image(&upright, 400, 800);
        // 前提: Orientation タグが無ければ生ピクセルの縦横がそのまま出る
        assert_eq!(image_dimensions_oriented(&upright).unwrap(), (400, 800));

        let rotated = dir.path().join("rotated.jpg");
        create_test_image_with_orientation(&rotated, 400, 800, 6);
        assert_eq!(image_dimensions_oriented(&rotated).unwrap(), (800, 400));
    }

    #[test]
    fn image_dimensions_oriented_reports_an_error_for_a_non_image() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("not_an_image.jpg");
        fs::write(&path, b"this is not a JPEG").unwrap();

        assert!(image_dimensions_oriented(&path).is_err());
    }

    // =========================================================
    // サイズ制限を満たせなかったことの通知 (H1 / H2)
    // =========================================================

    #[test]
    fn size_limit_exceeded_is_reported_when_unreachable() {
        let dir = tempfile::tempdir().unwrap();
        let out = tempfile::tempdir().unwrap();
        let input = dir.path().join("noise.jpg");
        create_incompressible_image(&input, 2000, 2500);

        let config = ProcessingConfig {
            mode: ConversionMode::Quality,
            max_size_mb: 1,
            quality: 95,
            ..test_config()
        };
        let result = process_image(&input, out.path(), &config, None, None).unwrap();

        assert!(
            result.final_size_mb > 1.0,
            "前提が崩れている: この画像は1MBに収まってしまった ({:.2} MB)",
            result.final_size_mb
        );
        assert!(
            result.size_limit_exceeded,
            "制限を満たせなかったのに成功として黙殺されている"
        );
    }

    #[test]
    fn size_limit_exceeded_is_false_when_limit_is_met() {
        let dir = tempfile::tempdir().unwrap();
        let out = tempfile::tempdir().unwrap();
        let input = dir.path().join("small.jpg");
        create_test_image(&input, 400, 500);

        let result = process_image(&input, out.path(), &test_config(), None, None).unwrap();
        assert!(result.final_size_mb <= 8.0);
        assert!(!result.size_limit_exceeded);
        assert!(result.warnings.is_empty(), "正常系で警告が出ている");
    }

    #[test]
    fn size_limit_failure_is_accompanied_by_a_warning() {
        // core はライブラリで stderr を持たない（GUI には届かない）。
        // 伝えるべき事象は必ず戻り値に載っていること。
        let dir = tempfile::tempdir().unwrap();
        let out = tempfile::tempdir().unwrap();
        let input = dir.path().join("noise.jpg");
        create_incompressible_image(&input, 2000, 2500);

        let config = ProcessingConfig {
            mode: ConversionMode::Quality,
            max_size_mb: 1,
            quality: 95,
            ..test_config()
        };
        let result = process_image(&input, out.path(), &config, None, None).unwrap();

        assert!(result.size_limit_exceeded, "前提が崩れている");
        assert!(
            !result.warnings.is_empty(),
            "制限を満たせなかったのに呼び出し元へ伝える警告が無い"
        );
    }

    // =========================================================
    // ファイル収集: リンク非追従とスキップの可視化 (H3 / M2)
    // =========================================================

    #[cfg(unix)]
    #[test]
    fn collect_image_files_does_not_follow_symlinks() {
        let outside = tempfile::tempdir().unwrap();
        let root = tempfile::tempdir().unwrap();

        let target = outside.path().join("outside.jpg");
        create_test_image(&target, 10, 10);
        create_test_image(&root.path().join("real.jpg"), 10, 10);
        std::os::unix::fs::symlink(&target, root.path().join("link.jpg")).unwrap();

        let collected = collect_image_files(root.path(), true);
        let names: Vec<String> = collected
            .files
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().to_string())
            .collect();

        assert_eq!(
            names,
            vec!["real.jpg".to_string()],
            "リンクを辿らない設定なのにリンク先が収集されている"
        );
    }

    #[test]
    fn collect_image_files_reports_unreadable_paths_as_skipped() {
        // 走査できなかったエントリが黙って消えると「件数が減った」ことに気づけない。
        let collected = collect_image_files(Path::new("/nonexistent/folder"), false);
        assert!(collected.files.is_empty());
        assert!(
            !collected.skipped.is_empty(),
            "走査失敗が呼び出し元へ一切伝わっていない"
        );
    }

    // =========================================================
    // max_width: 範囲検証と serde 互換（spec §7 / §9 #8）
    // =========================================================

    /// 仕様: 上限の指定は 4..=20000 px。
    /// 下限 4 はキャンバス幅が 4 の倍数であることの最小値、
    /// 上限 20000 は 20000x25000 の RGBA キャンバスが約 2GB に達するという実メモリ上の線。
    #[test]
    fn validate_config_accepts_max_width_boundaries() {
        let mut config = test_config();
        config.max_width = Some(4);
        assert!(validate_config(&config).is_ok(), "下限 4 は有効な指定");
        config.max_width = Some(20000);
        assert!(validate_config(&config).is_ok(), "上限 20000 は有効な指定");
        config.max_width = None;
        assert!(
            validate_config(&config).is_ok(),
            "無指定は無制限であって不正ではない"
        );
    }

    #[test]
    fn validate_config_rejects_max_width_outside_the_supported_range() {
        let mut config = test_config();
        config.max_width = Some(3);
        assert!(validate_config(&config).is_err(), "3 は下限未満");
        config.max_width = Some(20001);
        assert!(validate_config(&config).is_err(), "20001 は上限超過");
    }

    /// 仕様: GUI から来る JSON に `max_width` が無くてもデシリアライズは壊れない。
    /// 無指定は「無制限」（従来どおり原寸）を意味する（spec §3）。
    #[test]
    fn processing_config_defaults_max_width_to_none_when_absent() {
        let json = r#"{
            "mode": "pad",
            "bg_color": "black",
            "quality": 75,
            "max_size_mb": 4,
            "delete_originals": true
        }"#;
        let config: ProcessingConfig = serde_json::from_str(json).unwrap();
        assert_eq!(config.max_width, None);
    }

    #[test]
    fn processing_config_reads_max_width_from_frontend_json() {
        let json = r#"{
            "mode": "pad",
            "bg_color": "white",
            "quality": 90,
            "max_size_mb": 8,
            "delete_originals": false,
            "max_width": 1080
        }"#;
        let config: ProcessingConfig = serde_json::from_str(json).unwrap();
        assert_eq!(config.max_width, Some(1080));
    }

    // =========================================================
    // max_width: 出力キャンバス幅の上限（spec §9 #1〜#4, #6）
    // =========================================================

    /// テスト用: max_width つきの pad / crop 設定
    fn config_with_max_width(mode: ConversionMode, max_width: u32) -> ProcessingConfig {
        ProcessingConfig {
            mode,
            max_width: Some(max_width),
            ..test_config()
        }
    }

    /// 指定サイズの画像を1枚処理し、出力の (幅, 高さ) を返す
    fn process_and_measure(w: u32, h: u32, config: &ProcessingConfig) -> (u32, u32) {
        let dir = tempfile::tempdir().unwrap();
        let out = tempfile::tempdir().unwrap();
        let input = dir.path().join(format!("in_{}x{}.jpg", w, h));
        create_test_image(&input, w, h);
        let result = process_image(&input, out.path(), config, None, None).unwrap();
        image::open(&result.output_path).unwrap().dimensions()
    }

    /// 仕様: 目標より大きい入力に対しては、pad の出力は目標幅ちょうどに着地する（#1）。
    /// 横位置・縦位置の両方を見る（spec §4 の導出は k を決める辺で場合分けしている）。
    #[test]
    fn pad_with_max_width_lands_exactly_on_the_target_canvas() {
        let config = config_with_max_width(ConversionMode::Pad, 1080);
        for (w, h) in [(3000, 2000), (2000, 3000)] {
            let (out_w, out_h) = process_and_measure(w, h, &config);
            assert_eq!(
                (out_w, out_h),
                (1080, 1350),
                "{}x{} + max_width=1080 は 1080x1350 になるべき",
                w,
                h
            );
            assert_eq!(out_w * 5, out_h * 4, "canvas must be exactly 4:5");
        }
    }

    /// 仕様: crop も同じ契約。crop には前段が無く、最終リサイズだけが上限を保証する（#2）。
    #[test]
    fn crop_with_max_width_lands_exactly_on_the_target_canvas() {
        let config = config_with_max_width(ConversionMode::Crop, 1080);
        for (w, h) in [(3000, 2000), (2000, 3000)] {
            let (out_w, out_h) = process_and_measure(w, h, &config);
            assert_eq!(
                (out_w, out_h),
                (1080, 1350),
                "{}x{} + max_width=1080 は 1080x1350 になるべき",
                w,
                h
            );
            assert_eq!(out_w * 5, out_h * 4, "canvas must be exactly 4:5");
        }
    }

    /// 仕様: 指定値は上限であって目標ではない。元が小さければ拡大しない（#3）。
    /// 契約は不等式なので、ここでは等値を要求しない。
    #[test]
    fn max_width_never_upscales_a_smaller_image() {
        // pad: 800x533 の 4:5 キャンバスは 800x1000 で、上限 1080 に既に収まっている
        let (w, h) =
            process_and_measure(800, 533, &config_with_max_width(ConversionMode::Pad, 1080));
        assert_eq!((w, h), (800, 1000), "上限より小さい入力は引き伸ばされない");

        // crop: 中央クロップの結果も元の高さを保ったまま
        let (w, h) =
            process_and_measure(800, 533, &config_with_max_width(ConversionMode::Crop, 1080));
        // crop は早期 return と round が残るため厳密 4:5 にならない
        // （426*5=2130 ≠ 533*4=2132）。spec §4 で今回の範囲外と判断済み。
        assert_eq!((w, h), (426, 533), "crop も拡大されない");
    }

    /// 仕様: 4 の倍数でない指定は切り捨てる。切り上げると指定値を超えてしまう（#4）。
    #[test]
    fn max_width_is_rounded_down_to_a_multiple_of_four() {
        let (w, h) = process_and_measure(
            3000,
            2000,
            &config_with_max_width(ConversionMode::Pad, 1002),
        );
        assert_eq!((w, h), (1000, 1250), "1002 は 1000 に切り捨てられる");
        assert!(w <= 1002, "実効値が指定値を超えてはならない");
    }

    /// 仕様: quality モードは 4:5 に変換しないため max_width の対象外（#6）。
    /// 「幅」を指定しても縦写真では長辺が幅*5/4 を大きく超え、上限の意味を持たない。
    #[test]
    fn quality_mode_ignores_max_width() {
        let (input_w, input_h) = (1600, 900);
        let max_width = 1080;
        let config = config_with_max_width(ConversionMode::Quality, max_width);
        // 前提: 入力幅が上限より大きいこと。そうでないと「quality が無視する」ではなく
        // 「そもそも縮小対象でない」ために寸法不変になり、このテストが vacuous に green になる。
        assert!(
            input_w > max_width,
            "入力幅は上限より大きくなければならない"
        );
        let (w, h) = process_and_measure(input_w, input_h, &config);
        assert_eq!(
            (w, h),
            (input_w, input_h),
            "quality モードでは寸法が変わらない"
        );
    }

    // ---- メモリ予算（spec 2026-10-28 §3）。自分で作った予算を渡す ----

    fn roomy_budget() -> MemoryBudget {
        MemoryBudget::with_log(u64::MAX / 4, u64::MAX / 2)
    }

    #[test]
    fn failed_open_returns_the_lease() {
        // ヘッダだけ残した JPEG XL（probe は通り、デコードで Err）
        let dir = TempDir::new().unwrap();
        let jxl =
            fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/lossy_24mp.jxl"))
                .unwrap();
        let truncated = dir.path().join("head.jxl");
        fs::write(&truncated, &jxl[..200]).unwrap();
        let b = roomy_budget();
        let r = open_budgeted(&b, &truncated, &Work::View, |h| {
            open_oriented_unbudgeted(&truncated, h)
        });
        assert!(r.is_err());
        assert!(
            b.events().iter().any(|e| e.kind == EventKind::Acquire),
            "前提: 借りてから失敗した"
        );
        assert_eq!(b.in_use(), 0);
    }

    #[test]
    fn unreadable_file_is_rejected_without_borrowing() {
        let dir = TempDir::new().unwrap();
        let garbage = dir.path().join("garbage.jpg");
        fs::write(&garbage, b"this is not an image at all").unwrap();
        let b = roomy_budget();
        assert!(
            open_budgeted(&b, &garbage, &Work::View, |h| open_oriented_unbudgeted(
                &garbage, h
            ))
            .is_err()
        );
        assert!(b.events().is_empty());
    }

    #[test]
    fn image_over_the_limit_fails_with_the_memory_message() {
        let dir = TempDir::new().unwrap();
        let jpeg_64 = dir.path().join("a.jpg");
        create_test_image(&jpeg_64, 64, 64);
        let est = estimate(&decode::probe(&jpeg_64).unwrap(), &Work::View);
        let b = MemoryBudget::new(est - 2, est - 1);
        let err = open_budgeted(&b, &jpeg_64, &Work::View, |h| {
            open_oriented_unbudgeted(&jpeg_64, h)
        })
        .unwrap_err();
        assert!(err.downcast_ref::<OverMemoryLimit>().is_some(), "{err:#}");
    }

    fn waits(b: &MemoryBudget) -> usize {
        b.events()
            .iter()
            .filter(|e| e.kind == EventKind::Wait)
            .count()
    }

    fn acquires(b: &MemoryBudget) -> usize {
        b.events()
            .iter()
            .filter(|e| e.kind == EventKind::Acquire)
            .count()
    }

    fn wait_until(cond: impl Fn() -> bool) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while !cond() {
            assert!(
                std::time::Instant::now() < deadline,
                "条件が 10 秒以内に成り立たなかった"
            );
            std::thread::yield_now();
        }
    }

    fn cancelled_count(results: &[Result<ProcessResult>]) -> usize {
        results
            .iter()
            .filter(|r| matches!(r, Err(e) if e.downcast_ref::<Cancelled>().is_some()))
            .count()
    }

    fn convert_estimate(path: &Path) -> u64 {
        estimate(
            &decode::probe(path).unwrap(),
            &convert_work(&test_config(), None, None),
        )
    }

    #[test]
    fn cancel_while_waiting_writes_nothing() {
        // 同じ大きさの JPEG 4 枚。予算は 1 枚ぶん（2 枚目は入らない）。プールは 2 スレッド
        let dir = TempDir::new().unwrap();
        let out = TempDir::new().unwrap();
        let files: Vec<PathBuf> = (0..4)
            .map(|i| {
                let path = dir.path().join(format!("{i}.jpg"));
                create_test_image(&path, 256, 256);
                path
            })
            .collect();
        let est = convert_estimate(&files[0]);
        let b = Arc::new(MemoryBudget::with_log(est, est));
        assert!(2 * est > b.budget(), "前提: 2 枚は同時に借りられない");
        // 1 枚目の完了で呼ばれるコールバックは、誰かが待ちに入るまで待ってから false を返す
        let cb: ProgressCallback = {
            let b = Arc::clone(&b);
            Box::new(move |_, _, _| {
                wait_until(|| waits(&b) >= 1);
                false
            })
        };
        let results = process_batch_in(
            &b,
            Some(2),
            &files,
            out.path(),
            &test_config(),
            None,
            None,
            Some(cb),
        );
        assert_eq!(results.iter().filter(|r| r.is_ok()).count(), 1);
        assert_eq!(cancelled_count(&results), 3);
        assert_eq!(
            fs::read_dir(out.path()).unwrap().count(),
            1,
            "待っていたワーカーは書いていない"
        );
        // 前提: 待ちに入ったワーカーが、③の確認を通って抜けた（待った後に借りてから抜けた）
        assert!(acquires(&b) >= 2);
        assert_eq!(b.in_use(), 0);
    }

    #[test]
    fn waiting_batch_does_not_block_the_global_pool() {
        let dir = TempDir::new().unwrap();
        let out = TempDir::new().unwrap();
        let n = rayon::current_num_threads();
        let files: Vec<PathBuf> = (0..=n)
            .map(|i| {
                let path = dir.path().join(format!("{i}.jpg"));
                create_test_image(&path, 64, 64);
                path
            })
            .collect();
        let est = convert_estimate(&files[0]);
        let b = MemoryBudget::with_log(est, est);
        // 予算をテストが全部借りておく
        let held = b.acquire(est).unwrap();
        std::thread::scope(|s| {
            let batch = s.spawn(|| {
                process_batch_in(
                    &b,
                    None,
                    &files,
                    out.path(),
                    &test_config(),
                    None,
                    None,
                    None,
                )
            });
            // 一括変換の全ワーカー（グローバルプールと同じ n 本）が待ちに入った
            wait_until(|| waits(&b) >= n);
            // その最中に、グローバルプールで並列の処理（GUI のフォルダー一覧と同じ形）が終わる
            let (tx, rx) = std::sync::mpsc::channel();
            s.spawn(move || {
                let sum: u64 = (0..10_000u64).into_par_iter().sum();
                tx.send(sum).unwrap();
            });
            let sum = rx.recv_timeout(std::time::Duration::from_secs(10));
            drop(held);
            assert_eq!(
                sum,
                Ok(49_995_000),
                "グローバルプールが一括変換の待ちで塞がれた"
            );
            let results = batch.join().unwrap();
            assert!(results.iter().all(|r| r.is_ok()));
        });
    }

    #[test]
    fn image_over_the_limit_fails_and_the_rest_of_the_batch_continues() {
        let dir = TempDir::new().unwrap();
        let out = TempDir::new().unwrap();
        let small = dir.path().join("small.jpg");
        let big = dir.path().join("big.jpg");
        create_test_image(&small, 64, 64);
        create_test_image(&big, 2000, 2000);
        let (small_est, big_est) = (convert_estimate(&small), convert_estimate(&big));
        assert!(small_est < big_est);
        // 予算・上限を 2 つの見積もりの間に置く
        let limit = small_est + (big_est - small_est) / 2;
        let b = MemoryBudget::new(limit, limit);
        let results = process_batch_in(
            &b,
            Some(2),
            &[small, big],
            out.path(),
            &test_config(),
            None,
            None,
            None,
        );
        assert!(results[0].is_ok());
        let err = results[1].as_ref().unwrap_err();
        assert!(err.downcast_ref::<OverMemoryLimit>().is_some(), "{err:#}");
        assert_eq!(fs::read_dir(out.path()).unwrap().count(), 1);
    }
}
