use crate::security;
use crate::state::{BusyGuard, PreviewSourceCache, PreviewSourceKey, ProcessingState};
use crate::types::*;
use picture_tool_core as core;
use picture_tool_core::exif_frame::{self, AssetDirs, ExifFrameConfig, FontInfo};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::{Emitter, Manager};
use tauri_plugin_dialog::{
    DialogExt, MessageDialogButtons, MessageDialogKind, MessageDialogResult,
};
use tauri_plugin_store::StoreExt;

/// 各コマンドはこの関数を通したパスだけを触る。理由は `security` モジュール参照。
///
/// フォルダーツリーの子を返す。**ファイルは返さない**（ツリーが使わない）。
// `async` を付けないコマンドはメインスレッドで走る。応答しないネットワーク
// ドライブを開くとウィンドウごと固まるので、ファイルを触るものはスレッドプールへ回す
#[tauri::command(async)]
pub fn list_directory(path: String) -> Result<Vec<FolderEntry>, String> {
    let dir = security::existing_dir(&path)?;

    let mut entries = Vec::new();
    let read_dir = fs::read_dir(&dir).map_err(|e| e.to_string())?;

    for entry in read_dir.flatten() {
        // 壊れたシンボリックリンク等で1エントリが読めなくても一覧全体を失敗させない。
        // 「失敗はスキップして継続」という CLAUDE.md の方針に揃える（S6-M14）。
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        let name = entry.file_name().to_string_lossy().to_string();

        // 隠しファイル/フォルダーをスキップ
        if name.starts_with('.') {
            continue;
        }

        // `file_type` はシンボリックリンクを辿らないので、リンクだけは辿って確かめる。
        // 辿らないとフォルダーへのリンク（`~/Pictures -> /mnt/photos`）がツリーから消える
        let entry_path = entry.path();
        let is_dir = file_type.is_dir()
            || (file_type.is_symlink() && fs::metadata(&entry_path).is_ok_and(|m| m.is_dir()));
        if !is_dir {
            continue;
        }

        entries.push(FolderEntry {
            name,
            path: entry_path.to_string_lossy().to_string(),
        });
    }

    entries.sort_by(|a, b| core::compare_names(&a.name, &b.name));

    Ok(entries)
}

#[tauri::command(async)]
pub fn list_drives() -> Result<Vec<String>, String> {
    #[cfg(target_os = "windows")]
    {
        let mut drives = Vec::new();
        for letter in b'A'..=b'Z' {
            let drive = format!("{}:\\", letter as char);
            if std::path::Path::new(&drive).exists() {
                drives.push(drive);
            }
        }
        Ok(drives)
    }

    #[cfg(not(target_os = "windows"))]
    {
        Ok(vec!["/".to_string()])
    }
}

/// `SystemTime` を UNIX epoch からのミリ秒へ。
///
/// epoch より前の日時（時計が狂った機材で撮った写真に実在する）は `duration_since`
/// が `Err` になるので `None` にする。並び順では `None` は末尾に送られるだけで、
/// 一覧から消えることはない。
fn epoch_ms(time: std::time::SystemTime) -> Option<i64> {
    time.duration_since(std::time::UNIX_EPOCH)
        .ok()
        .and_then(|d| i64::try_from(d.as_millis()).ok())
}

/// 一覧の順序。規則は [`core::compare_names`]（フロントの `sortImages` の名前順と同じ）。
///
/// 同じ小文字名を持つ `A.jpg` と `a.jpg` にも順序が付くので、`read_dir` の返す
/// ファイルシステム順には左右されない。
fn sort_entries(entries: &mut [ImageEntry]) {
    entries.sort_by(|a, b| core::compare_names(&a.name, &b.name));
}

/// フォルダー直下の画像を `ImageEntry` にする。**再帰しない。**
///
/// **`par_iter` であることが設計の一部。** 1 枚あたり `image_dimensions_oriented`
/// ＋ `fs::metadata` ＋ ★の読み取りで open が 3 回になる。逐次のままだと
/// 1,000 枚で 576 → 650ms の悪化になり、`list_images` が返るまでグリッドは空なので
/// フォルダーを開いた瞬間の停止時間がそのまま伸びる。並列なら 169ms で現行より速い
/// （実測は絞り込み spec の「実測」節）。
///
/// **順序は崩れない。** `&Vec<T>` の `par_iter()` は `IndexedParallelIterator` で、
/// `map` は indexed 性を保ち、`Vec` への `collect` は index どおりに詰める。
///
/// コマンド本体（`#[tauri::command]` かつ `async`）は単体テストから素直に呼べないので、
/// 中身をここへ出してテスト可能にしている（`metadata_target` と同じ形）。
fn collect_image_entries(dir: &Path) -> Result<Vec<ImageEntry>, String> {
    use rayon::prelude::*;

    let read_dir = fs::read_dir(dir).map_err(|e| e.to_string())?;
    let direct_files: Vec<PathBuf> = read_dir
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file() && core::is_supported_image(p))
        .collect();

    let mut entries: Vec<ImageEntry> = direct_files
        .par_iter()
        .map(|file_path| {
            let name = file_path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_string();
            let path_str = file_path.to_string_lossy().to_string();

            // 生ピクセルの縦横は Orientation 5-8 で入れ替わるため、表示値も揃える。
            let (width, height) = core::image_dimensions_oriented(file_path).unwrap_or_default();
            // 1 度の stat から大きさも日時も取る。並び順のために stat をもう 1 回
            // 回すと、3,000 枚のフォルダーで走査量が倍になる
            let meta = fs::metadata(file_path).ok();
            let size_bytes = meta.as_ref().map(|m| m.len()).unwrap_or(0);
            let modified_ms = meta
                .as_ref()
                .and_then(|m| m.modified().ok())
                .and_then(epoch_ms);
            let created_ms = meta
                .as_ref()
                .and_then(|m| m.created().ok())
                .and_then(epoch_ms);

            // **★は読めなくても一覧を落とさない。** グリッドの飾りであって、
            // 一覧そのものの前提ではない（PNG も壊れた JPEG も並ぶ）。
            // **`warnings` はここで捨てる** ── 3,000 枚ぶんの警告は利用者に
            // 見せる形が無い。同じ写真を情報モードで開けば `read_image_metadata`
            // が同じ警告を 1 枚分だけ返すので、情報は失われず出す場所が寄るだけ
            let rating = core::metadata::read_metadata_fast(file_path)
                .ok()
                .and_then(|read| read.metadata.rating);

            ImageEntry {
                name,
                path: path_str,
                width,
                height,
                size_bytes,
                modified_ms,
                created_ms,
                rating,
            }
        })
        .collect();

    sort_entries(&mut entries);
    Ok(entries)
}

#[tauri::command]
pub async fn list_images(path: String) -> Result<Vec<ImageEntry>, String> {
    let dir = security::existing_dir(&path)?;
    tokio::task::spawn_blocking(move || collect_image_entries(&dir))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn get_thumbnail(path: String, max_dimension: u32) -> Result<String, String> {
    let file = security::readable_image(&path)?;
    // キャッシュはフロント（`thumbnailQueue`）が持つ。取得済みの写真はここへ問い合わせて
    // こないので、Rust 側に同じキーの LRU を置いても当たらない。
    tokio::task::spawn_blocking(move || {
        core::generate_thumbnail_base64(&file, max_dimension).map_err(|e| format!("{e:#}"))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn get_full_image(
    path: String,
    max_width: u32,
    max_height: u32,
) -> Result<String, String> {
    let file = security::readable_image(&path)?;
    tokio::task::spawn_blocking(move || {
        core::generate_full_image_base64(&file, max_width, max_height).map_err(|e| format!("{e:#}"))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// 1 枚表示で拡大した範囲を、原寸から切り出して返す
#[tauri::command]
pub async fn get_image_region(
    path: String,
    region: core::ImageRegion,
    max_width: u32,
    max_height: u32,
) -> Result<String, String> {
    let file = security::readable_image(&path)?;
    tokio::task::spawn_blocking(move || {
        core::generate_image_region_base64(&file, &region, max_width, max_height)
            .map_err(|e| format!("{e:#}"))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// 出力先フォルダーをネイティブダイアログで選ばせ、書き込み許可を与える
///
/// **ダイアログを Rust 側で開くことが本質。** フロントエンドの
/// `@tauri-apps/plugin-dialog` を使うと、選択結果を webview 経由で受け取ることになり、
/// 乗っ取られた webview が「ユーザーが `/` を選んだ」と自称できてしまう。
/// ここで許可されるのはダイアログが返したパスそのものだけ（S6-H8）。
#[tauri::command]
pub async fn pick_output_folder(
    app_handle: tauri::AppHandle,
    state: tauri::State<'_, ProcessingState>,
    default_path: Option<String>,
) -> Result<Option<String>, String> {
    let mut builder = app_handle
        .dialog()
        .file()
        .set_title("出力先フォルダーを選択");

    // 既定位置はあくまで初期表示。ここが許可されるわけではない。
    if let Some(ref raw) = default_path
        && let Ok(dir) = security::existing_dir(raw)
    {
        builder = builder.set_directory(dir);
    }

    let Some(picked) = builder.blocking_pick_folder() else {
        return Ok(None); // ユーザーがキャンセルした
    };

    let picked = picked.into_path().map_err(|e| e.to_string())?;
    let resolved = fs::canonicalize(&picked)
        .map_err(|e| format!("Cannot access {}: {}", picked.display(), e))?;

    let shown = security::display_path(&resolved.to_string_lossy());
    state.writable_roots.grant(resolved);

    // 保存できなくても、選んだ出力先へは変換できる。次の起動で選び直しになるだけなので失敗にしない
    let result = read_convert_settings(&app_handle).and_then(|mut saved| {
        saved.output_folder = Some(shown.clone());
        write_convert_settings(&app_handle, &saved)
    });
    if let Err(e) = result {
        eprintln!("Failed to save the output folder: {e}");
    }
    Ok(Some(shown))
}

/// 変換の設定の保存先。**ファイル名は Rust 側に固定する**（`FAVORITES_STORE` と同じ理由）
const CONVERT_STORE: &str = "convert.json";
const CONVERT_KEY: &str = "settings";

/// 保存した設定を読む（加工しない）。未保存や読めない値は既定値（`read_sort_settings` と同じ）
fn read_convert_settings(app_handle: &tauri::AppHandle) -> Result<ConvertSettings, String> {
    let store = app_handle.store(CONVERT_STORE).map_err(|e| e.to_string())?;
    Ok(store
        .get(CONVERT_KEY)
        .and_then(|value| serde_json::from_value(value).ok())
        .unwrap_or_default())
}

fn write_convert_settings(
    app_handle: &tauri::AppHandle,
    settings: &ConvertSettings,
) -> Result<(), String> {
    let store = app_handle.store(CONVERT_STORE).map_err(|e| e.to_string())?;
    store.set(
        CONVERT_KEY,
        serde_json::to_value(settings).map_err(|e| e.to_string())?,
    );
    store.save().map_err(|e| e.to_string())
}

fn validate_convert_options(options: &ConvertOptions) -> Result<(), String> {
    core::validate_config(&core::ProcessingConfig {
        mode: options.mode,
        bg_color: options.bg_color,
        quality: options.quality,
        max_size_mb: options.max_size_mb,
        delete_originals: false,
        max_width: options.max_width,
    })
    .map_err(|e| format!("{e:#}"))
}

/// 保存した設定を、今使える形にして、出力先の実体と一緒に返す。**保存値は変えない**
/// （今は無い出力先は未選択に見え、外付けドライブを挿し直せば戻る。`sanitize_settings` と同じ）
fn usable_convert_settings(saved: ConvertSettings) -> (ConvertSettings, Option<PathBuf>) {
    let folder = saved.output_folder.as_deref().and_then(existing_folder);
    let options = if validate_convert_options(&saved.options).is_ok() {
        saved.options
    } else {
        ConvertOptions::default()
    };
    let output_folder = saved.output_folder.filter(|_| folder.is_some());
    (
        ConvertSettings {
            output_folder,
            options,
        },
        folder,
    )
}

/// 前回の変換の設定を返し、出力先への書き込みを許可する。
///
/// 許可するのは、前にダイアログで選ばれて `pick_output_folder` が保存したフォルダーだけ
#[tauri::command(async)]
pub fn load_convert_settings(
    app_handle: tauri::AppHandle,
    state: tauri::State<'_, ProcessingState>,
) -> Result<ConvertSettings, String> {
    let (settings, folder) = usable_convert_settings(read_convert_settings(&app_handle)?);
    if let Some(folder) = folder {
        state.writable_roots.grant(folder);
    }
    Ok(settings)
}

/// 変換の設定を保存する。出力先は受け取らず、保存してあるものを残す
#[tauri::command(async)]
pub fn save_convert_options(
    app_handle: tauri::AppHandle,
    options: ConvertOptions,
) -> Result<(), String> {
    validate_convert_options(&options)?;
    let mut saved = read_convert_settings(&app_handle)?;
    saved.options = options;
    write_convert_settings(&app_handle, &saved)
}

/// 直前の変換の出力先を、OS のファイルマネージャーで開く。
///
/// **パスを引数に取らない。** 受け取ると、乗っ取られた webview が任意のファイルを既定のアプリで
/// 開ける（実行できる）ようになる
#[tauri::command(async)]
pub fn open_output_folder(state: tauri::State<'_, ProcessingState>) -> Result<(), String> {
    let folder = state
        .last_output
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
        .filter(|folder| folder.is_dir())
        .ok_or("出力先のフォルダーがありません")?;
    open_folder(&folder)
}

#[cfg(target_os = "linux")]
fn open_folder(folder: &Path) -> Result<(), String> {
    use gio::prelude::FileExt;
    let uri = gio::File::for_path(folder).uri();
    gio::AppInfo::launch_default_for_uri(&uri, gio::AppLaunchContext::NONE)
        .map_err(|e| e.to_string())
}

#[cfg(not(target_os = "linux"))]
fn open_folder(folder: &Path) -> Result<(), String> {
    // macOS の `open` にフォルダーをそのまま渡すと、`.app` は開かずに起動する
    let (opener, args): (_, &[&str]) = if cfg!(windows) {
        ("explorer", &[])
    } else {
        ("open", &["-a", "Finder"])
    };
    // explorer は `\\?\` の形を開けない。終了コードは成功でも 1 なので見ない
    std::process::Command::new(opener)
        .args(args)
        .arg(security::display_path(&folder.to_string_lossy()))
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn process_images(
    app_handle: tauri::AppHandle,
    state: tauri::State<'_, ProcessingState>,
    files: Vec<String>,
    output_folder: String,
    config: core::ProcessingConfig,
    exif_frame_config: Option<ExifFrameConfig>,
) -> Result<ProcessBatchResponse, String> {
    // 振り分けと同時に走らせない（spec §8）。戻り値まで持ち、どの経路で抜けても戻る
    let _busy = BusyGuard::acquire(&state.busy)?;
    // 検証や削除の確認の後で戻すと、その間に押された中止を消してしまう
    state.cancel_flag.store(false, Ordering::Relaxed);
    core::validate_config(&config).map_err(|e| format!("{e:#}"))?;

    // 出力は利用者が明示的に許可したルート配下のみ。
    let output = security::writable_dir(&state.writable_roots, &output_folder)?;

    // 入力は画像ファイルのみ。選択後に1枚消えていた程度で全件を落とさず、
    // 落ちた分は理由付きで failures に載せる（CLAUDE.md「失敗はスキップして継続」）。
    let (requested, inputs, mut failures) = validate_inputs(&files);

    let mut exif_frame_config = exif_frame_config;
    if let Some(ref mut ef) = exif_frame_config {
        resolve_font_path(ef)?;
    }

    let mut config = config;
    let mut warnings = Vec::new();

    // 不可逆な一括削除は、webview が偽装できない OS のダイアログで確認する。
    // フロントエンドの確認ダイアログは webview 内にあるため、乗っ取られた
    // 状態では素通りしてしまう（S6-H8）。
    if config.delete_originals
        && !inputs.is_empty()
        && !confirm_delete_originals(&app_handle, &inputs)
    {
        config.delete_originals = false;
        warnings.push("元ファイルの削除はキャンセルされました。変換のみ実行しました。".to_string());
    }

    if !output.exists() {
        fs::create_dir_all(&output).map_err(|e| e.to_string())?;
    }
    *state.last_output.lock().unwrap_or_else(|e| e.into_inner()) = Some(output.clone());

    let cancel_flag = Arc::clone(&state.cancel_flag);
    let batch = run_batch(
        app_handle,
        cancel_flag,
        inputs,
        output,
        config,
        exif_frame_config,
    )
    .await?;

    warnings.extend(batch.warnings);

    let (results, batch_failures) = split_results(&requested, batch.results);
    failures.extend(batch_failures);

    Ok(ProcessBatchResponse {
        results,
        failures,
        warnings,
    })
}

/// webview が渡したパスを検証し、通ったものと落ちたものに分ける
///
/// 戻り値の1つ目は検証を通ったパスの**要求時の表記**で、`inputs` と同じ並び。
/// 結果の対応づけに使う。
fn validate_inputs(files: &[String]) -> (Vec<String>, Vec<PathBuf>, Vec<ProcessFailure>) {
    let mut requested = Vec::new();
    let mut inputs = Vec::new();
    let mut failures = Vec::new();

    for raw in files {
        match security::readable_image(raw) {
            Ok(path) => {
                requested.push(raw.clone());
                inputs.push(path);
            }
            Err(error) => failures.push(ProcessFailure {
                input_path: raw.clone(),
                error,
            }),
        }
    }

    (requested, inputs, failures)
}

/// バッチ結果を成功と失敗に振り分ける
///
/// 結果はフロントが渡してきたパス表記で返す。core が返す `input_path` は
/// canonicalize 済みの実体パスなので、シンボリックリンク経由の画像だと
/// 要求時の文字列と一致せず、UI 側で「どのファイルの結果か」を辿れなくなる。
fn split_results(
    requested: &[String],
    results: Vec<anyhow::Result<core::ProcessResult>>,
) -> (Vec<core::ProcessResult>, Vec<ProcessFailure>) {
    let mut succeeded = Vec::new();
    let mut failures = Vec::new();

    for (raw, result) in requested.iter().zip(results) {
        match result {
            Ok(mut r) => {
                r.input_path.clone_from(raw);
                succeeded.push(r);
            }
            // キャンセルで着手すらしなかった分は「失敗」ではない。どちらにも
            // 載せないことで、フロントが要求リストとの差分から「未処理」として
            // 表示する（`ResultDialog`）。
            Err(e) if e.downcast_ref::<core::Cancelled>().is_some() => {}
            Err(e) => failures.push(ProcessFailure {
                input_path: raw.clone(),
                error: format!("{:#}", e),
            }),
        }
    }

    (succeeded, failures)
}

/// webview が指定したフォントを検証し、実体のパスへ置き換える
///
/// `ExifFrameConfig` は webview が丸ごと組み立てる構造体なので、`font_path` は
/// 画像パスと同じく境界を通す必要がある（S6-H8）。
fn resolve_font_path(config: &mut ExifFrameConfig) -> Result<(), String> {
    if let Some(ref raw) = config.font.font_path {
        let font = security::readable_font(raw)?;
        config.font.font_path = Some(font.to_string_lossy().into_owned());
    }
    Ok(())
}

struct BatchOutcome {
    results: Vec<anyhow::Result<core::ProcessResult>>,
    warnings: Vec<String>,
}

/// rayon の並列処理を tokio のワーカーから追い出して実行する
async fn run_batch(
    app_handle: tauri::AppHandle,
    cancel_flag: Arc<AtomicBool>,
    inputs: Vec<PathBuf>,
    output: PathBuf,
    config: core::ProcessingConfig,
    exif_frame_config: Option<ExifFrameConfig>,
) -> Result<BatchOutcome, String> {
    // process_batch は rayon で並列処理するためブロッキング。
    // Tauri の async runtime をブロックしないよう spawn_blocking でオフロードする。
    tokio::task::spawn_blocking(move || {
        let on_progress = progress_callback(app_handle, "processing-progress", cancel_flag);

        // Exif アセットはバッチ全体で1回だけ構築する（画像ごとに model_map を
        // 読み直さないため）。Exif フレームを使わない場合は構築自体を行わない。
        let assets = match exif_frame_config.as_ref() {
            Some(_) => Some(
                exif_frame::ExifAssets::load(AssetDirs::default())
                    .map_err(|e| format!("{:#}", e))?,
            ),
            None => None,
        };
        // core は eprintln! しない方針なので、提示は呼び出し元の責務。
        // 戻り値に載せてフロントの ResultDialog に出す（S5-F8 / S6-M15）。
        let warnings = assets
            .as_ref()
            .map(|a| a.warnings.clone())
            .unwrap_or_default();

        let results = core::process_batch(
            &inputs,
            &output,
            &config,
            exif_frame_config.as_ref(),
            assets.as_ref(),
            Some(on_progress),
        );

        Ok(BatchOutcome { results, warnings })
    })
    .await
    .map_err(|e| e.to_string())?
}

/// 進捗を `event` でフロントへ流し、キャンセル要求を返すコールバック。
/// 変換は `processing-progress` と `cancel_flag`、振り分けは `sort-progress` と `sort_cancel` を渡す
fn progress_callback(
    app_handle: tauri::AppHandle,
    event: &'static str,
    cancel_flag: Arc<AtomicBool>,
) -> core::ProgressCallback {
    // emit が失敗すると進捗が止まったように見える。原因を追えるよう記録するが、
    // 1件ごとに出すと壊れた状態でログが埋まるため最初の1回だけにする（S6-M15）。
    let emit_failure_logged = AtomicBool::new(false);

    Box::new(move |current, total, path| -> bool {
        let file_name = path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();

        if let Err(e) = app_handle.emit(
            event,
            ProgressPayload {
                current,
                total,
                file_name,
            },
        ) && !emit_failure_logged.swap(true, Ordering::Relaxed)
        {
            eprintln!("Failed to emit {}: {}", event, e);
        }

        !cancel_flag.load(Ordering::Relaxed)
    })
}

/// 元ファイル削除の最終確認（OS ネイティブ）
///
/// **枚数だけでなく場所を出す。** 削除対象は入力そのものであり、入力はツリーから
/// 自由に選ぶ設計上「許可ルート配下」には縛れない。乗っ取られた webview が
/// ライブラリ全体を `files` に詰めても、枚数だけの文面では利用者が自分の操作との
/// 差異を検知できない。フォルダー一覧があれば「見覚えのない場所」で気づける（S6-H8）。
fn confirm_delete_originals(app_handle: &tauri::AppHandle, inputs: &[PathBuf]) -> bool {
    const SHOWN_DIRS: usize = 3;

    let mut dirs: Vec<String> = inputs
        .iter()
        .filter_map(|p| p.parent())
        .map(|d| d.display().to_string())
        .collect();
    dirs.sort();
    dirs.dedup();

    let mut locations: String = dirs
        .iter()
        .take(SHOWN_DIRS)
        .map(|d| format!("\n・{}", d))
        .collect();
    if dirs.len() > SHOWN_DIRS {
        locations.push_str(&format!("\n・他 {} フォルダー", dirs.len() - SHOWN_DIRS));
    }

    let mut builder = app_handle
        .dialog()
        .message(format!(
            "変換に成功した {} 枚の元ファイルを削除します。\nゴミ箱には入らず、元に戻せません。\n\n削除する場所:{}",
            inputs.len(),
            locations
        ))
        .title("元ファイルを削除しますか？")
        .kind(MessageDialogKind::Warning)
        .buttons(MessageDialogButtons::OkCancelCustom(
            "削除する".to_string(),
            "削除しない".to_string(),
        ));

    if let Some(window) = app_handle.get_webview_window("main") {
        builder = builder.parent(&window);
    }

    builder.blocking_show()
}

/// お気に入りフォルダーの保存先
///
/// **ファイル名は Rust 側に固定する。** store プラグインの JS API は webview から
/// パスを受け取り、それを AppData 配下として解決するが `..` も絶対パスも
/// 正規化しない。つまり `store:allow-load` 等を webview に与えると、
/// `load("../../../.ssh/config.json")` の形で `security` モジュールの境界を
/// まるごと迂回して任意の JSON を読み書きできる。capabilities から store の
/// 権限を落とし、代わりに用途を固定したこの2コマンドだけを開ける（S6-H8）。
const FAVORITES_STORE: &str = "favorites.json";
const FAVORITES_KEY: &str = "favorites";

#[tauri::command(async)]
pub fn load_favorites(app_handle: tauri::AppHandle) -> Result<Vec<String>, String> {
    let store = app_handle
        .store(FAVORITES_STORE)
        .map_err(|e| e.to_string())?;

    // 読み出しでは実在確認をしない。外付けドライブが外れている間だけ
    // お気に入りが消える、という挙動になるのを避けるため。
    // 不正な値が入り込む経路は save 側で塞いである。
    match store.get(FAVORITES_KEY) {
        Some(value) => serde_json::from_value(value)
            .map(shown_favorites)
            .map_err(|e| e.to_string()),
        None => Ok(Vec::new()),
    }
}

/// 保存値をツリーと同じ表記にする（以前の版は Windows で `\\?\C:\photos` の形で保存していた）
fn shown_favorites(saved: Vec<String>) -> Vec<String> {
    saved
        .iter()
        .map(|path| security::display_path(path))
        .collect()
}

/// 新しく加わるものは、実在するディレクトリの実体パスにする。
///
/// 既に保存してある値は検証せずに通す。外付けドライブを外している間も `load_favorites` は
/// その値を返すので、ここで弾くと別のフォルダーの追加や削除まで失敗する
fn validate_favorites(saved: &[String], requested: &[String]) -> Result<Vec<String>, String> {
    let mut validated: Vec<String> = Vec::with_capacity(requested.len());
    for raw in requested {
        let path = if saved.contains(raw) {
            raw.clone()
        } else {
            security::display_path(&security::existing_dir(raw)?.to_string_lossy())
        };
        if !validated.contains(&path) {
            validated.push(path);
        }
    }
    Ok(validated)
}

#[tauri::command(async)]
pub fn save_favorites(app_handle: tauri::AppHandle, favorites: Vec<String>) -> Result<(), String> {
    let store = app_handle
        .store(FAVORITES_STORE)
        .map_err(|e| e.to_string())?;
    // 読めない保存値は「何も保存していない」と同じ扱い（全件を検証する）
    let saved: Vec<String> = store
        .get(FAVORITES_KEY)
        .and_then(|value| serde_json::from_value(value).ok())
        .map(shown_favorites)
        .unwrap_or_default();
    let validated = validate_favorites(&saved, &favorites)?;
    store.set(FAVORITES_KEY, serde_json::json!(validated));
    store.save().map_err(|e| e.to_string())
}

// --- 撮影日での振り分け（spec §8・§9） ---
//
// **どのコマンドもパスを引数に取らない。** 受け箱とルートは Rust 側が開いたフォルダー選択
// ダイアログの戻り値だけを Rust 側が保存し、Rust 側が読む。webview にできるのは
// 「選ぶダイアログを開く」「一覧を出す」「実行する」の指示だけ（`security.rs` のモジュールコメント）。

/// 振り分けの登録の保存先。**ファイル名は Rust 側に固定する**（`FAVORITES_STORE` と同じ理由）
const SORT_STORE: &str = "sort.json";
const SORT_KEY: &str = "settings";

/// 上書きの確認で名前を出す件数
const SHOWN_OVERWRITES: usize = 5;

const NESTED_FOLDERS: &str = "受け箱とルートに、同じフォルダーや一方の中のフォルダーは選べません";

/// 保存した登録を読む（加工しない）。未保存や読めない値は既定値にする ──
/// 壊れた値で毎回 `Err` を返すと、振り分けの画面を二度と開けなくなる。次の保存で上書きされる
fn read_sort_settings(app_handle: &tauri::AppHandle) -> Result<SortSettings, String> {
    let store = app_handle.store(SORT_STORE).map_err(|e| e.to_string())?;
    Ok(store
        .get(SORT_KEY)
        .and_then(|value| serde_json::from_value(value).ok())
        .unwrap_or_default())
}

fn write_sort_settings(
    app_handle: &tauri::AppHandle,
    settings: &SortSettings,
) -> Result<(), String> {
    let store = app_handle.store(SORT_STORE).map_err(|e| e.to_string())?;
    store.set(
        SORT_KEY,
        serde_json::to_value(settings).map_err(|e| e.to_string())?,
    );
    store.save().map_err(|e| e.to_string())
}

/// 今も実在するディレクトリなら実体パス
fn existing_folder(raw: &str) -> Option<PathBuf> {
    fs::canonicalize(raw).ok().filter(|p| p.is_dir())
}

/// 実体パス同士が同じ、または一方が他方の中にある
fn nests(a: &Path, b: &Path) -> bool {
    a.starts_with(b) || b.starts_with(a)
}

/// 保存した登録を、画面へ返す形にする。**保存値は変えない**。
///
/// - 今は見つからないフォルダーは、場所を残したまま `*_missing` を立てる（登録が消えたように
///   見せると、利用者が別の場所を登録し直しかねない）
/// - 受け箱とルートが同じ・入れ子なら両方 `None`（どちらが誤りかは決められない）
/// - 範囲外の区切り時刻・品質は既定値（store は webview から書けないが、手で壊されうる）
fn sanitize_settings(saved: SortSettings) -> SortSettings {
    let inbox_dir = saved.inbox.as_deref().and_then(existing_folder);
    let root_dir = saved.root.as_deref().and_then(existing_folder);
    let nested = matches!((&inbox_dir, &root_dir), (Some(i), Some(r)) if nests(i, r));
    let shown = |saved: Option<String>| {
        saved
            .filter(|_| !nested)
            .map(|path| security::display_path(&path))
    };
    let inbox_missing = saved.inbox.is_some() && inbox_dir.is_none();
    let root_missing = saved.root.is_some() && root_dir.is_none();

    let config = core::sort::SortConfig {
        cutoff_hour: saved.cutoff_hour,
        quality: saved.quality,
    };
    let config = if core::sort::validate_sort_config(&config).is_ok() {
        config
    } else {
        core::sort::SortConfig::default()
    };

    SortSettings {
        inbox: shown(saved.inbox),
        root: shown(saved.root),
        inbox_missing,
        root_missing,
        cutoff_hour: config.cutoff_hour,
        quality: config.quality,
    }
}

/// 保存した登録から、計画に渡す受け箱・ルート（実体）と設定を取り出す
fn registered_sort(
    settings: &SortSettings,
) -> Result<(PathBuf, PathBuf, core::sort::SortConfig), String> {
    let (Some(inbox), Some(root)) = (&settings.inbox, &settings.root) else {
        return Err("受け箱とルートを登録してください".to_string());
    };
    let config = core::sort::SortConfig {
        cutoff_hour: settings.cutoff_hour,
        quality: settings.quality,
    };
    core::sort::validate_sort_config(&config).map_err(|e| format!("{e:#}"))?;
    let (inbox, root) = core::sort::validate_sort_folders(Path::new(inbox), Path::new(root))
        .map_err(|e| format!("{e:#}"))?;
    Ok((inbox, root, config))
}

#[tauri::command(async)]
pub fn load_sort_settings(app_handle: tauri::AppHandle) -> Result<SortSettings, String> {
    Ok(sanitize_settings(read_sort_settings(&app_handle)?))
}

/// 受け箱かルートを OS ネイティブのダイアログで選ばせ、登録する（`pick_output_folder` と同じ形）。
///
/// 登録されるのはダイアログの戻り値の実体パスだけ。もう一方と同じ・入れ子なら登録しない
#[tauri::command]
pub async fn pick_sort_folder(
    app_handle: tauri::AppHandle,
    target: SortFolder,
) -> Result<Option<SortSettings>, String> {
    let before = read_sort_settings(&app_handle)?;
    let (title, current) = match target {
        SortFolder::Inbox => ("受け箱を選択", &before.inbox),
        SortFolder::Root => ("振り分け先のルートを選択", &before.root),
    };

    let mut builder = app_handle.dialog().file().set_title(title);
    // 初期表示は Rust 側が保存した値だけから取る
    if let Some(dir) = current.as_deref().and_then(existing_folder) {
        builder = builder.set_directory(dir);
    }

    let Some(picked) = builder.blocking_pick_folder() else {
        return Ok(None); // ユーザーがキャンセルした
    };
    let picked = picked.into_path().map_err(|e| e.to_string())?;
    let picked = fs::canonicalize(&picked)
        .map_err(|e| format!("Cannot access {}: {}", picked.display(), e))?;

    // ダイアログを開いている間に区切り時刻・品質が保存されうるので、読み直して選んだ側だけを差し替える
    let mut saved = read_sort_settings(&app_handle)?;
    let other = match target {
        SortFolder::Inbox => &saved.root,
        SortFolder::Root => &saved.inbox,
    };
    if let Some(other) = other.as_deref().and_then(existing_folder)
        && nests(&picked, &other)
    {
        return Err(NESTED_FOLDERS.to_string());
    }

    let picked = Some(picked.to_string_lossy().into_owned());
    match target {
        SortFolder::Inbox => saved.inbox = picked,
        SortFolder::Root => saved.root = picked,
    }
    write_sort_settings(&app_handle, &saved)?;
    Ok(Some(sanitize_settings(saved)))
}

#[tauri::command(async)]
pub fn save_sort_options(
    app_handle: tauri::AppHandle,
    cutoff_hour: u8,
    quality: u8,
) -> Result<SortSettings, String> {
    core::sort::validate_sort_config(&core::sort::SortConfig {
        cutoff_hour,
        quality,
    })
    .map_err(|e| format!("{e:#}"))?;

    let mut saved = read_sort_settings(&app_handle)?;
    saved.cutoff_hour = cutoff_hour;
    saved.quality = quality;
    write_sort_settings(&app_handle, &saved)?;
    Ok(sanitize_settings(saved))
}

/// 保存した受け箱・ルート・設定で計画を立てる（何も書かない）
#[tauri::command]
pub async fn preview_sort(app_handle: tauri::AppHandle) -> Result<core::sort::SortPlan, String> {
    let (inbox, root, config) = registered_sort(&read_sort_settings(&app_handle)?)?;
    tokio::task::spawn_blocking(move || {
        core::sort::plan_sort(&inbox, &root, &config).map_err(|e| format!("{e:#}"))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// 登録したルートを、OS のファイルマネージャーで開く。**パスを引数に取らない**
/// （`open_output_folder` と同じ理由）
#[tauri::command(async)]
pub fn open_sort_root(app_handle: tauri::AppHandle) -> Result<(), String> {
    let root = read_sort_settings(&app_handle)?
        .root
        .as_deref()
        .and_then(existing_folder)
        .ok_or("ルートのフォルダーが見つかりません")?;
    open_folder(&root)
}

/// 振り分けを実行する。**上書きの確認で「やめる」を選んだら `None`**（何もしない）。
///
/// 計画は `preview_sort` の結果を使わず、**実行時の受け箱で立て直す**。一覧を出した後に
/// 受け箱やルートが変わっていても、確認ダイアログは実行する中身に対して出る（spec §9）
#[tauri::command]
pub async fn run_sort(
    app_handle: tauri::AppHandle,
    state: tauri::State<'_, ProcessingState>,
) -> Result<Option<core::sort::SortReport>, String> {
    // 変換と同時に走らせない（spec §8）。戻り値まで持ち、どの経路で抜けても戻る
    let _busy = BusyGuard::acquire(&state.busy)?;
    // 計画中・確認ダイアログ中に押された中止を捨てないよう、ここで一度だけ戻す
    state.sort_cancel.store(false, Ordering::Relaxed);

    let (inbox, root, config) = registered_sort(&read_sort_settings(&app_handle)?)?;
    let plan = tokio::task::spawn_blocking(move || {
        core::sort::plan_sort(&inbox, &root, &config).map_err(|e| format!("{e:#}"))
    })
    .await
    .map_err(|e| e.to_string())??;

    // 上書きは webview が偽装できない OS のダイアログで毎回承認する（spec §6.4・§9）。
    // `execute_sort` に `true` を渡すと計画にある上書きを**すべて**承認したことになるので、
    // ここで「上書きする」と答えたときしか渡さない
    let overwrite = if overwrite_targets(&plan).next().is_none() {
        false
    } else {
        match confirm_overwrite(&app_handle, &plan) {
            OverwriteAnswer::Overwrite => true,
            OverwriteAnswer::MoveOthers => false,
            OverwriteAnswer::Stop => return Ok(None),
        }
    };

    let cancel = Arc::clone(&state.sort_cancel);
    let report = tokio::task::spawn_blocking(move || {
        let on_progress = progress_callback(app_handle, SORT_PROGRESS_EVENT, cancel);
        core::sort::execute_sort(&plan, &config, overwrite, Some(on_progress))
            .map_err(|e| format!("{e:#}"))
    })
    .await
    .map_err(|e| e.to_string())??;

    Ok(Some(report))
}

#[tauri::command]
pub fn cancel_sort(state: tauri::State<'_, ProcessingState>) {
    state.sort_cancel.store(true, Ordering::Relaxed);
}

/// 上書きになる写真の「yymmdd/名前」（計画の順）
fn overwrite_targets(plan: &core::sort::SortPlan) -> impl Iterator<Item = String> + '_ {
    plan.items.iter().filter_map(|item| match &item.action {
        core::sort::SortAction::Move {
            folder,
            overwrite: true,
            ..
        } => Some(format!("{}/{}", folder, item.jxl_name)),
        _ => None,
    })
}

/// 上書きにならずに移る写真の枚数
fn plain_moves(plan: &core::sort::SortPlan) -> usize {
    let plain = |item: &&core::sort::SortItem| {
        matches!(
            item.action,
            core::sort::SortAction::Move {
                overwrite: false,
                ..
            }
        )
    };
    plan.items.iter().filter(plain).count()
}

/// 上書きの確認の文面。**枚数だけでなく振り分け先と名前を出す**（`confirm_delete_originals` と
/// 同じ考え）。登録が利用者の覚えと違えば、見覚えのない場所や名前で気づける
fn overwrite_message(plan: &core::sort::SortPlan) -> String {
    let targets: Vec<String> = overwrite_targets(plan).collect();
    let mut lines: Vec<String> = targets
        .iter()
        .take(SHOWN_OVERWRITES)
        .map(|t| format!("・{t}"))
        .collect();
    if targets.len() > SHOWN_OVERWRITES {
        lines.push(format!("・他 {} 件", targets.len() - SHOWN_OVERWRITES));
    }
    let dropped = plan.items.iter().filter(|i| i.drops_metadata).count();
    let dropped = if dropped > 0 {
        format!(
            "\nこのうち {dropped} 枚は、古い版にだけ付いている★・タイトル・コメントが外れます。"
        )
    } else {
        String::new()
    };
    format!(
        "上書きになる写真が {} 枚あります。\n古い版はゴミ箱へ送ります。{dropped}\n\n振り分け先: {}\n{}",
        targets.len(),
        security::display_path(&plan.root.to_string_lossy()),
        lines.join("\n")
    )
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum OverwriteAnswer {
    Overwrite,
    /// 上書きになる写真は受け箱に残し、ほかを移す（CLI の `--overwrite` なしと同じ）
    MoveOthers,
    Stop,
}

const OVERWRITE: &str = "上書きする";
const MOVE_OTHERS: &str = "上書きせず残りを移す";
const STOP: &str = "やめる";

/// 押されたボタン。独自の文言のボタンは、どの OS でもその文言で返る。
/// **知らない答え（Esc・閉じるボタンなど）は「やめる」にする**
fn overwrite_answer(result: &MessageDialogResult) -> OverwriteAnswer {
    match result {
        MessageDialogResult::Custom(label) if label == OVERWRITE => OverwriteAnswer::Overwrite,
        MessageDialogResult::Custom(label) if label == MOVE_OTHERS => OverwriteAnswer::MoveOthers,
        _ => OverwriteAnswer::Stop,
    }
}

/// 上書きの確認（OS ネイティブ）。webview の確認では代えない（spec §9）
fn confirm_overwrite(
    app_handle: &tauri::AppHandle,
    plan: &core::sort::SortPlan,
) -> OverwriteAnswer {
    // 残りが 1 枚も無ければ「残りを移す」は何もしないので、2 択にする
    let buttons = if plain_moves(plan) > 0 {
        MessageDialogButtons::YesNoCancelCustom(OVERWRITE.into(), MOVE_OTHERS.into(), STOP.into())
    } else {
        MessageDialogButtons::OkCancelCustom(OVERWRITE.into(), STOP.into())
    };
    let mut builder = app_handle
        .dialog()
        .message(overwrite_message(plan))
        .title("振り分け先の写真を上書きしますか？")
        .kind(MessageDialogKind::Warning)
        .buttons(buttons);

    if let Some(window) = app_handle.get_webview_window("main") {
        builder = builder.parent(&window);
    }

    overwrite_answer(&builder.blocking_show_with_result())
}

#[tauri::command]
pub fn cancel_processing(state: tauri::State<'_, ProcessingState>) -> Result<(), String> {
    state.cancel_flag.store(true, Ordering::Relaxed);
    Ok(())
}

#[tauri::command]
pub async fn get_exif_info(path: String) -> Result<core::ExifInfo, String> {
    let file = security::readable_image(&path)?;
    tokio::task::spawn_blocking(move || core::read_exif_info(&file).map_err(|e| format!("{e:#}")))
        .await
        .map_err(|e| e.to_string())?
}

/// プレビュー用の低解像度 Exif フレームを生成する
///
/// 縮小・描画・エンコードは core が持つ（S6-M16）。ここは境界の検証と、
/// webview がそのまま `<img src>` に使える data URI への変換だけを行う。
#[tauri::command]
pub async fn render_exif_frame_preview(
    state: tauri::State<'_, ProcessingState>,
    path: String,
    config: ExifFrameConfig,
    bg_color: core::BackgroundColor,
) -> Result<PreviewImage, String> {
    let file = security::readable_image(&path)?;
    let mut config = config;
    resolve_font_path(&mut config)?;
    let cache = Arc::clone(&state.preview_source);

    tokio::task::spawn_blocking(move || {
        let assets =
            exif_frame::ExifAssets::load(AssetDirs::default()).map_err(|e| format!("{:#}", e))?;

        let source = cached_preview_source(&cache, &file)?;
        let preview =
            core::generate_exif_frame_preview_base64(&source, &config, &bg_color, &assets)
                .map_err(|e| format!("{:#}", e))?;

        Ok(PreviewImage {
            data_url: format!("data:image/jpeg;base64,{}", preview.base64),
            // フレーム描画由来の警告（preview.warnings）は載せない。プレビューは
            // 実出力より小さい長辺で描くので、実出力ではフレームが出る写真でも
            // skip_exif に落ち、出すと偽陽性になる。捨てる判断は境界の責務（spec §8）。
            warnings: assets.warnings,
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

/// プレビューの下地の長辺（px）。フレームを付けた絵はこれより大きくなりうる
/// （計測では横長の写真が 1024 → 1024×1280）。
///
/// `core::ExifFramePreviewSource::load` が 1024 に丸めるので、これが上限。2026-11-28 の計測
/// （撮って出しの JPEG 3 枚・LrC 書き出しの JPEG XL 2 枚、release、IPC は含まない）で、
/// 下地を使い回す 2 回目（`ExifAssets::load` ＋ 描画 ＋ JPEG ＋ base64）は 1024 でも最大 24.7 ms と、
/// 採否の基準の 150 ms を大きく下回った。初回はデコードが大半を占め、400 からの増分は中央値で最大 64 ms。
/// 全回の値は計画（docs/superpowers/plans/2026-11-27-gui-darkroom-redesign.md）の実施メモ Task 10
const PREVIEW_MAX_DIMENSION: u32 = 1024;

/// 直近の 1 枚と同じ写真なら、デコード・縮小済みの下地を使い回す。
/// ロックはキャッシュを見る間と差し替える間だけ持つ（デコード中は持たない）
fn cached_preview_source(
    cache: &PreviewSourceCache,
    file: &Path,
) -> Result<Arc<core::ExifFramePreviewSource>, String> {
    let meta = fs::metadata(file).map_err(|e| e.to_string())?;
    let key: PreviewSourceKey = (file.to_path_buf(), meta.modified().ok(), meta.len());
    let lock = || cache.lock().unwrap_or_else(|e| e.into_inner());

    if let Some((cached_key, source)) = &*lock()
        && *cached_key == key
    {
        return Ok(Arc::clone(source));
    }
    let source = Arc::new(
        core::ExifFramePreviewSource::load(file, PREVIEW_MAX_DIMENSION)
            .map_err(|e| format!("{e:#}"))?,
    );
    *lock() = Some((key, Arc::clone(&source)));
    Ok(source)
}

#[tauri::command]
pub async fn list_presets() -> Result<Vec<ExifFrameConfig>, String> {
    let dirs = AssetDirs::default();
    Ok(exif_frame::preset::list_all_presets(
        dirs.user_presets_dir.as_deref(),
    ))
}

/// プリセットを保存する
///
/// 名前もフォントも webview 由来なので、保存前に境界を通す。検証せずに書くと
/// 不正な `font_path` が設定ファイルに焼き付き、CLI が同じプリセットを読むため
/// webview の生存期間を越えて残る。
///
/// `replacing` は改名の元の名前。比べるだけで、パスの組み立てには使わない
#[tauri::command]
pub async fn save_preset(config: ExifFrameConfig, replacing: Option<String>) -> Result<(), String> {
    let dir = user_presets_dir()?;
    let mut config = config;
    security::preset_name(&config.name)?;
    resolve_font_path(&mut config)?;
    exif_frame::preset::save_preset(&dir, &config, replacing.as_deref())
        .map_err(|e| format!("{e:#}"))
}

#[tauri::command]
pub async fn delete_preset(name: String) -> Result<(), String> {
    let dir = user_presets_dir()?;
    let name = security::preset_name(&name)?;
    exif_frame::preset::delete_preset(&dir, &name).map_err(|e| format!("{e:#}"))
}

fn user_presets_dir() -> Result<PathBuf, String> {
    AssetDirs::default()
        .user_presets_dir
        .ok_or_else(|| "config dir not found".to_string())
}

#[tauri::command]
pub async fn list_available_fonts() -> Result<Vec<FontInfo>, String> {
    let mut fonts = vec![FontInfo {
        display_name: "Noto Sans JP (bundled)".to_string(),
        path: None,
        is_bundled: true,
    }];

    if let Some(user_dir) = AssetDirs::default().user_fonts_dir {
        fonts.extend(scan_user_fonts(&user_dir));
    }

    Ok(fonts)
}

/// ユーザーフォントディレクトリを走査して一覧を作る。
///
/// **受け入れる集合を `security::readable_font` と一致させること。** GUI からフォントを
/// 選ぶ経路はこの一覧しか無いので、ここに出ないフォントは事実上使えない。逆にここに
/// 出るのに `readable_font` が弾くと「選べるのに保存できない」になる。拡張子を
/// `security` と同じ判定で見るのと、ディレクトリを除くのはそのため（`security` 側は `is_file` を見ている）。
///
/// 並び順は表示名で固定する。`read_dir` の順序は保証が無く、起動のたびに
/// ドロップダウンの並びが変わる。
fn scan_user_fonts(dir: &Path) -> Vec<FontInfo> {
    let mut fonts: Vec<FontInfo> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_file())
        .filter(|path| security::has_font_extension(path))
        .map(|path| FontInfo {
            display_name: format!(
                "User: {}",
                path.file_stem().unwrap_or_default().to_string_lossy()
            ),
            path: Some(path.to_string_lossy().to_string()),
            is_bundled: false,
        })
        .collect();
    fonts.sort_by(|a, b| a.display_name.cmp(&b.display_name));
    fonts
}

/// 編集対象の現在値と、箇所ごとの値の食い違いを返す
#[tauri::command]
pub async fn read_image_metadata(path: String) -> Result<core::metadata::MetadataRead, String> {
    let file = security::readable_editable_image(&path)?;
    tokio::task::spawn_blocking(move || {
        core::metadata::read_metadata_fast(&file).map_err(|e| format!("{e:#}"))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// メタデータの書き込み先を検証する。
///
/// **見るのは `metadata_roots` だけ。** 変換の出力先の承認（`pick_output_folder`）は
/// ここでは効かない ── 「出力先フォルダーを選択」のダイアログは既存写真の書き換えに
/// ついて何も言っていないので、それを書き込みの同意として使ってはならない。
///
/// コマンド本体（`#[tauri::command]` かつ `tauri::State` を取る）は単体テストから
/// 呼べないので、**どちらの集合を見るかという判断だけ**をここへ出してテスト可能にしている。
fn metadata_target(state: &ProcessingState, path: &str) -> Result<PathBuf, String> {
    security::writable_image(&state.metadata_roots, path)
}

/// メタデータ編集の承認を記録する。**足すのは `metadata_roots` だけ。**
///
/// 承認ダイアログ（`grant_metadata_editing`）は「タイトル・コメント・評価を
/// 書き込めるようにします」としか言っておらず、変換の出力先になることには触れていない。
/// `metadata_target` と対にしてここへ出してあるのは、同じ理由（コマンド本体を
/// 単体テストから呼べない）でテスト可能にするため。
fn approve_metadata_root(state: &ProcessingState, dir: PathBuf) {
    state.metadata_roots.grant(dir);
}

/// 検証付き原子的置換で書き込み、**保存直後の実際の中身を返す**
///
/// 戻り値を保存済みの値としてそのまま使えるので、フロント側が
/// 「送った値」と「ファイルの中身」を取り違えることが無い。
/// 食い違いの警告も、書き込みで揃った結果が返る。
///
/// `baseline` は編集画面が読んだ時点の値。**変えた項目だけを書く**ために要る
/// （`core::metadata::write_metadata_since`）。
#[tauri::command]
pub async fn write_image_metadata(
    state: tauri::State<'_, ProcessingState>,
    path: String,
    baseline: core::metadata::EditableMetadata,
    metadata: core::metadata::EditableMetadata,
) -> Result<core::metadata::MetadataRead, String> {
    let file = metadata_target(&state, &path)?;
    tokio::task::spawn_blocking(move || save_and_read_back(&file, &baseline, &metadata))
        .await
        .map_err(|e| e.to_string())?
}

/// `write_image_metadata` の本体。コマンド本体（`tauri::State` を取る）は単体テストから
/// 呼べないので、ここへ出してある（`metadata_target` と同じ理由）。
///
/// **保存失敗は文脈のチェーン全体（`{e:#}`）で文字列化する。** `to_string()` だと
/// 最上位の「メタデータを保存できませんでした…」しか届かず、なぜ止めたか
/// （「既存の Exif が保存で失われるか変わるため」等）が利用者に見えない。
/// 保存が返した知らせ（MakerNote の位置の変化など）は、読み戻した結果の `notices` に入れる。
/// `warnings` に混ぜない ── フロントは `warnings` があれば「保存すると揃う」とみなす
fn save_and_read_back(
    file: &Path,
    baseline: &core::metadata::EditableMetadata,
    metadata: &core::metadata::EditableMetadata,
) -> Result<core::metadata::MetadataRead, String> {
    let notices = core::metadata::write_metadata_since(file, baseline, metadata)
        .map_err(|e| format!("{e:#}"))?;
    // **読み戻しも入口を通す。** ここだけ経路が違うと、★の書き戻しの
    // 「値の出所」（絞り込み spec §5）がグリッドの★と別経路になる
    let mut read = core::metadata::read_metadata_fast(file).map_err(|e| format!("{e:#}"))?;
    read.notices = notices;
    Ok(read)
}

/// フォルダー単位でメタデータの書き込みを承認させる
///
/// **確認を OS ネイティブのダイアログで出すことが本質。** webview 内の確認は
/// 乗っ取られた状態では素通りする（`confirm_delete_originals` と同型）。
/// `folder` は webview から来るが、承認されるのは `existing_dir` が解決した実体パスで、
/// その実体パスをダイアログの文面に出すので、利用者は「見覚えのない場所」に気づける。
/// 戻り値も**解決後の実体パス**にして、フロントの表示と境界の判定を一致させる。
#[tauri::command]
pub async fn grant_metadata_editing(
    app_handle: tauri::AppHandle,
    state: tauri::State<'_, ProcessingState>,
    folder: String,
) -> Result<Option<String>, String> {
    let dir = security::existing_dir(&folder)?;

    let mut builder = app_handle
        .dialog()
        .message(format!(
            "このフォルダーの写真に、タイトル・コメント・評価を書き込めるようにします。\n\n{}\n\n書き換えるのはメタデータだけで、写真そのもの（画素）は変わりません。\n許可はアプリを終了すると消えます。",
            dir.display()
        ))
        .title("このフォルダーへの書き込みを許可しますか？")
        .kind(MessageDialogKind::Warning)
        .buttons(MessageDialogButtons::OkCancelCustom(
            "許可する".to_string(),
            "許可しない".to_string(),
        ));

    if let Some(window) = app_handle.get_webview_window("main") {
        builder = builder.parent(&window);
    }

    if !builder.blocking_show() {
        return Ok(None);
    }
    // **返すのは解決後の実体パス。** 呼び出し側が送った生の文字列を保持すると、
    // シンボリックリンク越しなどで境界とフロントの表示がずれ、
    // 「承認済みと出ているのに保存が弾かれる」になる
    let granted = security::display_path(&dir.to_string_lossy());
    approve_metadata_root(&state, dir);
    Ok(Some(granted))
}

/// 未保存の有無を Rust 側へ通知する
///
/// フロントで `onCloseRequested` を使わないのは、`core:default` に
/// `window:allow-destroy` が含まれず、webview に追加権限が要るため。
/// 「webview にプラグイン権限を与えない」という既存の前提（`security.rs`）に反する。
#[tauri::command]
pub fn set_unsaved_state(state: tauri::State<'_, ProcessingState>, unsaved: bool) {
    state.unsaved.store(unsaved, Ordering::SeqCst);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::TempDir;

    fn as_str(path: &Path) -> String {
        path.to_string_lossy().into_owned()
    }

    fn write_real_jpeg(path: &Path) {
        let img = image::RgbImage::from_pixel(4, 4, image::Rgb([120, 120, 120]));
        image::DynamicImage::ImageRgb8(img).save(path).unwrap();
    }

    fn succeeded(input_path: &str) -> core::ProcessResult {
        core::ProcessResult {
            input_path: input_path.to_string(),
            output_path: "/out/photo.jpg".to_string(),
            final_size_mb: 1.0,
            final_quality: Some(90),
            size_limit_exceeded: false,
            original_deleted: false,
            renamed: false,
            paired_jpeg: None,
            warnings: Vec::new(),
        }
    }

    // --- 変換の設定 ---

    #[test]
    fn convert_settings_survive_a_missing_folder_and_broken_values() {
        let dir = tempfile::TempDir::new().unwrap();
        let options = ConvertOptions {
            quality: 70,
            exif_frame: true,
            ..ConvertOptions::default()
        };
        let saved = |folder: &Path, options: &ConvertOptions| ConvertSettings {
            output_folder: Some(folder.to_string_lossy().into_owned()),
            options: options.clone(),
        };

        // 実在する出力先は、そのまま返して許可の対象にする
        let good = saved(dir.path(), &options);
        assert_eq!(
            usable_convert_settings(good.clone()),
            (good, Some(fs::canonicalize(dir.path()).unwrap()))
        );

        // 無くなった出力先と、フォルダーではないものは未選択にし、許可しない。ほかの設定は残す
        let file = dir.path().join("file");
        fs::write(&file, b"x").unwrap();
        for bad in [dir.path().join("gone"), file] {
            let (settings, folder) = usable_convert_settings(saved(&bad, &options));
            assert_eq!(folder, None);
            assert_eq!(settings.output_folder, None);
            assert_eq!(settings.options, options);
        }

        // 範囲外の値は既定値にする
        let broken = ConvertOptions {
            quality: 0,
            ..options
        };
        let (settings, _) = usable_convert_settings(saved(dir.path(), &broken));
        assert_eq!(settings.options, ConvertOptions::default());
    }

    // --- お気に入り ---

    /// 画面とのやり取りに使う表記（Windows では `canonicalize` の結果と違う）
    fn shown(path: &Path) -> String {
        security::display_path(&path.to_string_lossy())
    }

    #[test]
    fn a_missing_saved_favorite_does_not_block_other_changes() {
        let dir = TempDir::new().unwrap();
        let root = fs::canonicalize(dir.path()).unwrap();
        let added = root.join("added");
        fs::create_dir(&added).unwrap();
        let [gone, gone_too] = ["gone", "gone-too"].map(|n| shown(&root.join(n)));
        let saved = [gone.clone(), gone_too.clone()];

        // 追加
        assert_eq!(
            validate_favorites(&saved, &[gone.clone(), gone_too.clone(), shown(&added)]),
            Ok(vec![gone.clone(), gone_too.clone(), shown(&added)])
        );
        // 片方を外す
        assert_eq!(
            validate_favorites(&saved, std::slice::from_ref(&gone)),
            Ok(vec![gone.clone()])
        );
        // 保存していない値は、実在しなければ今までどおり断る
        assert!(validate_favorites(&[], &[gone]).is_err());
    }

    #[test]
    fn a_new_favorite_is_saved_once_as_its_real_path() {
        let dir = TempDir::new().unwrap();
        let root = fs::canonicalize(dir.path()).unwrap();
        let real = root.join("real");
        fs::create_dir(&real).unwrap();
        let spelled = as_str(&real.join("..").join("real"));
        assert_eq!(
            validate_favorites(&[shown(&real)], &[shown(&real), spelled]),
            Ok(vec![shown(&real)])
        );
    }

    /// 前の版が `\\?\` 付きで保存したお気に入りも、ツリーの行と同じ表記で返り、外せる
    #[test]
    fn favorites_saved_with_the_verbatim_prefix_can_be_removed() {
        let saved = shown_favorites(vec![r"\\?\C:\photos".into(), r"\\?\D:\old".into()]);
        assert_eq!(saved, [r"C:\photos", r"D:\old"]);
        assert_eq!(
            validate_favorites(&saved, &[r"D:\old".into()]),
            Ok(vec![r"D:\old".to_string()])
        );
    }

    // --- Exif フレームのプレビュー: 写真が変わらない限りデコードし直さない ---

    #[test]
    fn preview_source_is_reused_until_the_photo_changes() {
        let dir = TempDir::new().unwrap();
        let a = dir.path().join("a.jpg");
        let b = dir.path().join("b.jpg");
        write_real_jpeg(&a);
        write_real_jpeg(&b);
        let cache = PreviewSourceCache::default();

        let first = cached_preview_source(&cache, &a).unwrap();
        let again = cached_preview_source(&cache, &a).unwrap();
        assert!(Arc::ptr_eq(&first, &again), "同じ写真なのに読み直した");

        let other = cached_preview_source(&cache, &b).unwrap();
        assert!(!Arc::ptr_eq(&first, &other), "別の写真に前の下地を使った");

        // 書き換えられた写真は読み直す（中身もサイズも変える）
        let img = image::RgbImage::from_pixel(8, 6, image::Rgb([10, 20, 30]));
        image::DynamicImage::ImageRgb8(img).save(&b).unwrap();
        let rewritten = cached_preview_source(&cache, &b).unwrap();
        assert!(
            !Arc::ptr_eq(&other, &rewritten),
            "書き換えた写真に古い下地を使った"
        );
    }

    // --- フォルダーツリー: 子フォルダーだけを名前順で返す ---

    /// フォルダーへのシンボリックリンク（`~/Pictures -> /mnt/photos` の形）もフォルダーとして出す。
    /// ファイル・隠しフォルダー・リンク切れは出さない
    #[cfg(unix)]
    #[test]
    fn list_directory_returns_subfolders_including_symlinked_ones() {
        let dir = TempDir::new().unwrap();
        let target = TempDir::new().unwrap();
        fs::create_dir(dir.path().join("b-real")).unwrap();
        fs::create_dir(dir.path().join(".hidden")).unwrap();
        std::os::unix::fs::symlink(target.path(), dir.path().join("A-link")).unwrap();
        std::os::unix::fs::symlink(dir.path().join("missing"), dir.path().join("broken")).unwrap();
        write_real_jpeg(&dir.path().join("photo.jpg"));

        let names: Vec<String> = list_directory(as_str(dir.path()))
            .unwrap()
            .into_iter()
            .map(|e| e.name)
            .collect();

        assert_eq!(names, ["A-link", "b-real"]);
    }

    // --- 入力の仕分け: 通らなかった1件でバッチ全体を落とさない ---

    #[test]
    fn validate_inputs_processes_the_valid_images_and_reports_the_rest() {
        let dir = TempDir::new().unwrap();
        let photo = dir.path().join("photo.jpg");
        write_real_jpeg(&photo);
        let secret = dir.path().join("id_rsa");
        fs::write(&secret, b"-----BEGIN OPENSSH PRIVATE KEY-----").unwrap();
        let missing = dir.path().join("gone.jpg");

        let files = vec![as_str(&secret), as_str(&photo), as_str(&missing)];
        let (requested, inputs, failures) = validate_inputs(&files);

        // 通ったものだけが処理対象になり、実体のパスで渡る
        assert_eq!(inputs, vec![fs::canonicalize(&photo).unwrap()]);
        // 対応づけ用に、要求時の表記が同じ並びで返る
        assert_eq!(requested, vec![as_str(&photo)]);
        // 落ちた分は「無かったこと」にせず理由付きで返す
        assert_eq!(failures.len(), 2);
        assert_eq!(failures[0].input_path, as_str(&secret));
        assert!(!failures[0].error.is_empty());
        assert_eq!(failures[1].input_path, as_str(&missing));
    }

    #[test]
    fn validate_inputs_handles_an_empty_selection() {
        let (requested, inputs, failures) = validate_inputs(&[]);
        assert!(requested.is_empty());
        assert!(inputs.is_empty());
        assert!(failures.is_empty());
    }

    // --- 結果の仕分け: 成功 / 失敗 / 未処理 ---

    #[test]
    fn split_results_reports_success_under_the_path_the_caller_asked_for() {
        // core は canonicalize 済みの実体パスを返すが、UI が対応づけられるのは
        // 自分が渡した表記だけ（シンボリックリンク経由だと両者は一致しない）
        let requested = vec!["/photos/link.jpg".to_string()];
        let results = vec![Ok(succeeded("/elsewhere/real.jpg"))];

        let (succeeded_results, failures) = split_results(&requested, results);

        assert_eq!(succeeded_results.len(), 1);
        assert_eq!(succeeded_results[0].input_path, "/photos/link.jpg");
        assert!(failures.is_empty());
    }

    #[test]
    fn split_results_reports_failures_with_their_reason() {
        let requested = vec!["/photos/broken.jpg".to_string()];
        let results = vec![Err(anyhow::anyhow!("Failed to open image"))];

        let (succeeded_results, failures) = split_results(&requested, results);

        assert!(succeeded_results.is_empty());
        assert_eq!(failures.len(), 1);
        assert_eq!(failures[0].input_path, "/photos/broken.jpg");
        assert!(failures[0].error.contains("Failed to open image"));
    }

    // --- フォント一覧: security::readable_font が受ける集合と一致させる ---

    #[test]
    fn user_fonts_are_listed_regardless_of_extension_case() {
        // `readable_font` は拡張子を大小無視で受ける。一覧が区別すると
        // 「置いたのに選べない」になる（GUI からフォントを選ぶ経路はこの一覧だけ）
        let dir = TempDir::new().unwrap();
        for name in ["a.ttf", "b.TTF", "c.otf", "d.OtF"] {
            fs::write(dir.path().join(name), b"font").unwrap();
        }

        let names: Vec<String> = scan_user_fonts(dir.path())
            .into_iter()
            .map(|f| f.display_name)
            .collect();

        assert_eq!(
            names,
            vec!["User: a", "User: b", "User: c", "User: d"],
            "4 つとも出て、表示名で並ぶ"
        );
    }

    #[test]
    fn files_that_are_not_fonts_are_not_listed() {
        let dir = TempDir::new().unwrap();
        fs::write(dir.path().join("readme.txt"), b"x").unwrap();
        fs::write(dir.path().join("noext"), b"x").unwrap();
        fs::write(dir.path().join("real.ttf"), b"font").unwrap();

        let listed = scan_user_fonts(dir.path());
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].display_name, "User: real");
    }

    #[test]
    fn a_directory_named_like_a_font_is_not_listed() {
        // `readable_font` は is_file を見るので、一覧に出すと選んだ瞬間に弾かれる
        let dir = TempDir::new().unwrap();
        fs::create_dir(dir.path().join("trap.ttf")).unwrap();

        assert!(scan_user_fonts(dir.path()).is_empty());
    }

    #[test]
    fn a_missing_font_folder_lists_nothing_instead_of_failing() {
        let dir = TempDir::new().unwrap();
        assert!(scan_user_fonts(&dir.path().join("does-not-exist")).is_empty());
    }

    #[test]
    fn a_listed_font_carries_the_path_that_can_be_selected() {
        let dir = TempDir::new().unwrap();
        let font = dir.path().join("MyFont.ttf");
        fs::write(&font, b"font").unwrap();

        let listed = scan_user_fonts(dir.path());
        assert_eq!(listed[0].path.as_deref(), Some(as_str(&font).as_str()));
        assert!(!listed[0].is_bundled);
    }

    #[test]
    fn split_results_does_not_count_cancelled_files_as_failures() {
        let requested = vec!["/photos/a.jpg".to_string(), "/photos/b.jpg".to_string()];
        let results = vec![
            Ok(succeeded("/photos/a.jpg")),
            Err(anyhow::Error::new(core::Cancelled)),
        ];

        let (succeeded_results, failures) = split_results(&requested, results);

        // 前提: キャンセル分も結果として並んでいる（そもそも来ていない訳ではない）
        assert_eq!(requested.len(), 2);
        assert_eq!(succeeded_results.len(), 1);
        // 着手していないものは「失敗」ではない。要求リストとの差分で
        // 「未処理」として表示させるため、どちらにも載せない。
        assert!(failures.is_empty());
    }

    // --- 書き込みの承認: 変換の出力先とメタデータ編集は別の同意 ---

    /// **出力先フォルダーの選択は、メタデータ書き込みの承認を兼ねない。**
    ///
    /// `pick_output_folder` のダイアログは「出力先フォルダーを選択」としか言っておらず、
    /// 既存写真の書き換えについては何も述べていない。利用者が出力先に自分の写真
    /// フォルダーを選ぶのは普通の操作なので、そこを兼ねてしまうと追加の同意なしに
    /// 配下の全 JPEG・JPEG XL が書き換え可能になる。
    #[test]
    fn approving_an_output_folder_does_not_approve_metadata_writing() {
        let dir = TempDir::new().unwrap();
        let photo = dir.path().join("a.jpg");
        write_real_jpeg(&photo);
        let root = fs::canonicalize(dir.path()).unwrap();

        let state = ProcessingState::new();
        // `pick_output_folder` が承認する側だけを埋める
        state.writable_roots.grant(root.clone());

        // 前提条件: 変換の出力先としては承認済みである
        // （＝「何も承認していないから拒否された」ではない）
        assert!(security::writable_dir(&state.writable_roots, &as_str(dir.path())).is_ok());

        assert!(
            metadata_target(&state, &as_str(&photo)).is_err(),
            "出力先の承認だけでメタデータを書き換えられてはならない"
        );

        // 前提条件: `grant_metadata_editing` が承認する側を埋めれば通る
        // （＝ファイルそのものが理由で落ちているのではない）
        approve_metadata_root(&state, root);
        assert!(metadata_target(&state, &as_str(&photo)).is_ok());
    }

    /// 逆向きも兼ねない。メタデータ編集の承認は変換の出力先にならない
    #[test]
    fn approving_metadata_editing_does_not_approve_an_output_folder() {
        let dir = TempDir::new().unwrap();
        let photo = dir.path().join("a.jpg");
        write_real_jpeg(&photo);
        let root = fs::canonicalize(dir.path()).unwrap();

        let state = ProcessingState::new();
        // `grant_metadata_editing` が承認する側だけを埋める
        approve_metadata_root(&state, root);

        // 前提条件: メタデータ編集としては承認済みである
        assert!(metadata_target(&state, &as_str(&photo)).is_ok());

        assert!(security::writable_dir(&state.writable_roots, &as_str(dir.path())).is_err());
    }

    fn entry_named(name: &str) -> ImageEntry {
        ImageEntry {
            name: name.to_string(),
            path: format!("/photos/{name}"),
            width: 4000,
            height: 3000,
            size_bytes: 4_500_000,
            modified_ms: Some(1_755_000_000_000),
            created_ms: None,
            rating: None,
        }
    }

    /// **同じ小文字名を持つ 2 枚の相対順が、入力の並びに依存しない。**
    ///
    /// 現行の `sort_by_key(|a| a.name.to_lowercase())` は安定ソートなので、
    /// `A.jpg` と `a.jpg` の順は `read_dir` が返したファイルシステム順のままになる。
    /// `par_iter` にしても収集順は保たれる（`IndexedParallelIterator`）ので、
    /// これは並列化が持ち込む問題ではなく、**ついでに直す既存の欠陥**である。
    #[test]
    fn entries_with_the_same_lowercased_name_are_ordered_deterministically() {
        let mut forward = vec![entry_named("A.jpg"), entry_named("a.jpg")];
        let mut backward = vec![entry_named("a.jpg"), entry_named("A.jpg")];
        // 前提条件: 入力は実際に別の並びである（同じものを 2 回並べていない）
        assert_ne!(forward[0].name, backward[0].name);

        sort_entries(&mut forward);
        sort_entries(&mut backward);

        let names = |v: &[ImageEntry]| v.iter().map(|e| e.name.clone()).collect::<Vec<_>>();
        assert_eq!(names(&forward), names(&backward));
        // 小文字化した名前で同値なら、元の名前の昇順で決める
        assert_eq!(
            names(&forward),
            vec!["A.jpg".to_string(), "a.jpg".to_string()]
        );
    }

    /// ツリーの行も、写真の一覧と同じ規則で並ぶ
    #[test]
    fn folders_are_listed_with_numbers_in_order() {
        let dir = TempDir::new().unwrap();
        for name in ["10月", "2月", "1月"] {
            fs::create_dir(dir.path().join(name)).unwrap();
        }
        let names: Vec<_> = list_directory(as_str(dir.path()))
            .unwrap()
            .into_iter()
            .map(|entry| entry.name)
            .collect();
        assert_eq!(names, ["1月", "2月", "10月"]);
    }

    /// 小文字化した比較が第 1 キーであること（`Z.jpg` が `a.jpg` より前に来ない）
    #[test]
    fn entries_are_ordered_case_insensitively_first() {
        let mut entries = vec![entry_named("Z.jpg"), entry_named("a.jpg")];
        sort_entries(&mut entries);
        assert_eq!(entries[0].name, "a.jpg");
    }

    /// ★がファイルから読めて `ImageEntry` に載る
    #[test]
    fn list_reads_the_rating_from_the_file() {
        let dir = TempDir::new().unwrap();
        let rated = dir.path().join("rated.jpg");
        write_real_jpeg(&rated);
        core::metadata::write_metadata(
            &rated,
            &core::metadata::EditableMetadata {
                rating: Some(4),
                ..Default::default()
            },
        )
        .unwrap();
        let plain = dir.path().join("plain.jpg");
        write_real_jpeg(&plain);

        let entries = collect_image_entries(dir.path()).unwrap();

        assert_eq!(entries.len(), 2);
        let rating_of = |name: &str| {
            entries
                .iter()
                .find(|e| e.name == name)
                .unwrap_or_else(|| panic!("{name} が一覧に無い"))
                .rating
        };
        assert_eq!(rating_of("rated.jpg"), Some(4));
        assert_eq!(rating_of("plain.jpg"), None);
    }

    /// **★の読み取り失敗で一覧ごと失敗しない。**
    ///
    /// グリッドは PNG / WebP / JPEG XL / AVIF も並べるし、壊れた JPEG も混ざる。
    /// ★は一覧表示の副作用であって、一覧そのものの前提ではない
    #[test]
    fn list_survives_files_whose_rating_cannot_be_read() {
        let dir = TempDir::new().unwrap();
        write_real_jpeg(&dir.path().join("ok.jpg"));
        fs::write(dir.path().join("broken.jpg"), b"not a jpeg at all").unwrap();
        // Mac が外付けに作る付属ファイルは、壊れた写真としても並ばない
        fs::write(dir.path().join("._ok.jpg"), b"Mac OS X").unwrap();
        fs::write(
            dir.path().join("shot.png"),
            [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A],
        )
        .unwrap();

        let entries = collect_image_entries(dir.path()).unwrap();

        // 前提条件: 3 枚とも一覧に載っている（壊れた分が消えていない）
        assert_eq!(entries.len(), 3);
        for entry in &entries {
            if entry.name != "ok.jpg" {
                assert_eq!(entry.rating, None, "{} で★が付いた", entry.name);
            }
        }
    }

    /// **保存の拒否理由が境界を越えて届く。** `to_string()` では最上位の文脈
    /// （「メタデータを保存できませんでした…」）しか残らず、内側の理由が落ちる。
    /// 内側の文面には `build` の「解析できない」を使う（実書き込み経路で `preserve` の
    /// 拒否を起こす入力は作れない。計画 A-4）
    #[test]
    fn a_refused_save_reports_the_inner_reason() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("broken-exif.jpg");
        write_real_jpeg(&path);
        // SOI の直後に、TIFF として読めない Exif APP1 を差し込む
        let mut bytes = fs::read(&path).unwrap();
        let contents = b"Exif\0\0\xAA\xAA\xAA\xAA\xAA\xAA\xAA\xAA";
        let mut app1 = vec![0xFF, 0xE1];
        app1.extend(((contents.len() + 2) as u16).to_be_bytes());
        app1.extend(contents);
        bytes.splice(2..2, app1);
        fs::write(&path, &bytes).unwrap();

        let error = save_and_read_back(
            &path,
            &core::metadata::EditableMetadata::default(),
            &core::metadata::EditableMetadata {
                rating: Some(3),
                ..Default::default()
            },
        )
        .unwrap_err();

        assert!(
            error.contains("メタデータを保存できませんでした"),
            "{error}"
        );
        assert!(error.contains("既存の Exif を解析できない"), "{error}");
        assert_eq!(fs::read(&path).unwrap(), bytes, "元ファイルが変わった");
    }

    /// **保存が返した知らせは `notices` に載り、`warnings` には混ざらない。**
    /// `warnings` に混ざると、フロントが「保存すると揃う」とみなして保存ボタンを出し続ける
    #[test]
    fn a_save_notice_reaches_the_returned_notices() {
        use little_exif::exif_tag::ExifTag;
        use little_exif::filetype::FileExtension;
        use little_exif::metadata::Metadata;

        let dir = TempDir::new().unwrap();
        let path = dir.path().join("maker-note.jpg");
        write_real_jpeg(&path);
        let mut bytes = fs::read(&path).unwrap();
        let mut meta = Metadata::new();
        meta.set_tag(ExifTag::MakerNote(
            b"SONY DSC \0\0\0maker-note-body".to_vec(),
        ));
        meta.write_to_vec(&mut bytes, FileExtension::JPEG).unwrap();
        fs::write(&path, &bytes).unwrap();

        let read = save_and_read_back(
            &path,
            &core::metadata::EditableMetadata::default(),
            &core::metadata::EditableMetadata {
                title: Some("Harbor at dusk".into()),
                ..Default::default()
            },
        )
        .unwrap();

        assert_eq!(read.metadata.title.as_deref(), Some("Harbor at dusk"));
        assert!(
            read.notices.iter().any(|w| w.contains("MakerNote")),
            "{:?}",
            read.notices
        );
        assert!(read.warnings.is_empty(), "{:?}", read.warnings);
    }

    /// 開いた後にほかのアプリが付けた★が、題だけの保存で消えず、応答にも載る
    #[test]
    fn saving_a_title_keeps_a_rating_written_since_the_photo_was_opened() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("photo.jpg");
        write_real_jpeg(&path);
        let opened = core::metadata::read_metadata_fast(&path).unwrap().metadata;
        core::metadata::write_metadata(
            &path,
            &core::metadata::EditableMetadata {
                rating: Some(5),
                ..Default::default()
            },
        )
        .unwrap();

        let titled = core::metadata::EditableMetadata {
            title: Some("港".into()),
            ..opened.clone()
        };
        let read = save_and_read_back(&path, &opened, &titled).unwrap();

        assert_eq!(read.metadata.title.as_deref(), Some("港"));
        assert_eq!(read.metadata.rating, Some(5));
    }

    // --- 振り分け: 上書きの確認文面 ---

    fn moved(name: &str, folder: &str, overwrite: bool) -> core::sort::SortItem {
        core::sort::SortItem::fixture(
            name,
            None,
            Some("2026-11-23 23:41:00"),
            core::sort::SortAction::Move {
                folder: folder.to_string(),
                jpeg: core::sort::JpegSource::Generate,
                overwrite,
            },
        )
    }

    fn plan_of(items: Vec<core::sort::SortItem>) -> core::sort::SortPlan {
        core::sort::SortPlan {
            inbox: PathBuf::from("/photos/inbox"),
            root: PathBuf::from("/photos/ILCE-7RM6"),
            items,
            orphan_jpegs: Vec::new(),
        }
    }

    /// 閉じるボタン・Esc・知らない答えで、上書きも移動も始めない
    #[test]
    fn only_the_named_buttons_start_a_sort() {
        let custom = |s: &str| MessageDialogResult::Custom(s.to_string());
        for (result, answer) in [
            (custom("上書きする"), OverwriteAnswer::Overwrite),
            (custom("上書きせず残りを移す"), OverwriteAnswer::MoveOthers),
            (custom("やめる"), OverwriteAnswer::Stop),
            (custom(""), OverwriteAnswer::Stop),
            (MessageDialogResult::Cancel, OverwriteAnswer::Stop),
            (MessageDialogResult::Ok, OverwriteAnswer::Stop),
            (MessageDialogResult::Yes, OverwriteAnswer::Stop),
        ] {
            assert_eq!(overwrite_answer(&result), answer, "{result:?}");
        }
    }

    #[test]
    fn overwrite_message_counts_photos_that_lose_their_rating() {
        let mut items = vec![
            moved("a.jxl", "261121", true),
            moved("b.jxl", "261121", true),
            moved("c.jxl", "261121", true),
        ];
        items[0].drops_metadata = true;
        items[2].drops_metadata = true;
        assert_eq!(
            overwrite_message(&plan_of(items)),
            "上書きになる写真が 3 枚あります。\n古い版はゴミ箱へ送ります。\n\
             このうち 2 枚は、古い版にだけ付いている★・タイトル・コメントが外れます。\n\n\
             振り分け先: /photos/ILCE-7RM6\n\
             ・261121/a.jxl\n・261121/b.jxl\n・261121/c.jxl"
        );
    }

    /// 文面は枚数・振り分け先・先頭 5 件の「yymmdd/名前」を出し、残りは件数だけにする。
    /// **数えるのは上書きになる写真だけ**（上書きでない移動と、受け箱に残す写真は数えない）。
    /// 乗っ取られた webview が登録を差し替えていても、場所と名前が出れば利用者は気づける
    #[test]
    fn overwrite_message_lists_count_root_and_first_five_names() {
        let mut items = vec![
            moved("plain.jxl", "261120", false),
            core::sort::SortItem::fixture(
                "kept.jxl",
                None,
                None,
                core::sort::SortAction::Keep {
                    reason: core::sort::KeepReason::NoCaptureDate,
                },
            ),
        ];
        for (name, folder) in [
            ("a.jxl", "261121"),
            ("b.jxl", "261121"),
            ("c.jxl", "261122"),
            ("d.jxl", "261122"),
            ("e.jxl", "261123"),
            ("f.jxl", "261123"),
            ("g.jxl", "261124"),
        ] {
            items.push(moved(name, folder, true));
        }

        assert_eq!(
            overwrite_message(&plan_of(items)),
            "上書きになる写真が 7 枚あります。\n古い版はゴミ箱へ送ります。\n\n\
             振り分け先: /photos/ILCE-7RM6\n\
             ・261121/a.jxl\n・261121/b.jxl\n・261122/c.jxl\n・261122/d.jxl\n・261123/e.jxl\n\
             ・他 2 件"
        );

        let few = vec![
            moved("a.jxl", "261121", true),
            moved("plain.jxl", "261120", false),
            moved("b.jxl", "261122", true),
            moved("c.jxl", "261123", true),
        ];
        assert_eq!(
            overwrite_message(&plan_of(few)),
            "上書きになる写真が 3 枚あります。\n古い版はゴミ箱へ送ります。\n\n\
             振り分け先: /photos/ILCE-7RM6\n\
             ・261121/a.jxl\n・261122/b.jxl\n・261123/c.jxl",
            "5 件以下なら「他」は出ない"
        );
    }

    // --- 振り分け: 保存した登録の読み出し ---

    fn settings(inbox: Option<&Path>, root: Option<&Path>) -> SortSettings {
        SortSettings {
            inbox: inbox.map(as_str),
            root: root.map(as_str),
            inbox_missing: false,
            root_missing: false,
            cutoff_hour: 5,
            quality: 80,
        }
    }

    /// 保存後に入れ子になった（片方を他方の中へ移した等）登録は、両方とも未登録として返す。
    /// 区切り時刻と品質はそのまま返す
    #[test]
    fn sort_settings_drop_folders_that_no_longer_nest_safely() {
        let dir = TempDir::new().unwrap();
        let root = dir.path().join("root");
        let inside = root.join("inbox");
        let apart = dir.path().join("inbox");
        fs::create_dir_all(&inside).unwrap();
        fs::create_dir_all(&apart).unwrap();

        // 前提条件: 離れた 2 つなら、そのまま返る（＝何でも落とすのではない）
        let kept = sanitize_settings(settings(Some(&apart), Some(&root)));
        assert_eq!(kept.inbox, Some(as_str(&apart)));
        assert_eq!(kept.root, Some(as_str(&root)));

        let nested = sanitize_settings(settings(Some(&inside), Some(&root)));
        assert_eq!((nested.inbox, nested.root), (None, None));
        assert_eq!((nested.cutoff_hour, nested.quality), (5, 80));

        // 逆向き（ルートが受け箱の中）も同じ
        let reversed = sanitize_settings(settings(Some(&root), Some(&inside)));
        assert_eq!((reversed.inbox, reversed.root), (None, None));
    }

    /// 外付けドライブを外した等で今は無いフォルダーは、登録した場所を残したまま、見つからないと返す
    #[test]
    fn sort_settings_keep_the_place_of_a_folder_that_is_missing_now() {
        let dir = TempDir::new().unwrap();
        let root = dir.path().join("root");
        fs::create_dir_all(&root).unwrap();
        let missing = dir.path().join("unplugged");

        let read = sanitize_settings(settings(Some(&missing), Some(&root)));
        assert_eq!(read.inbox, Some(as_str(&missing)));
        assert_eq!(read.root, Some(as_str(&root)));
        assert_eq!((read.inbox_missing, read.root_missing), (true, false));

        // 戻ってくれば消える。未登録は「見つからない」ではない
        fs::create_dir_all(&missing).unwrap();
        let back = sanitize_settings(read);
        assert_eq!((back.inbox_missing, back.root_missing), (false, false));
        let none = sanitize_settings(settings(None, Some(&root)));
        assert_eq!((none.inbox, none.inbox_missing), (None, false));
    }
}
