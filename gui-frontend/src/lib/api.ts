import { invoke } from "@tauri-apps/api/core";
import type {
  ConvertOptions,
  ConvertSettings,
  FolderEntry,
  ImageEntry,
  ProcessingConfig,
  ProcessBatchResponse,
  PreviewImage,
  ExifInfo,
  ExifFrameConfig,
  FontInfo,
  EditableMetadata,
  MetadataRead,
  SortFolder,
  SortPlan,
  SortReport,
  SortSettings,
} from "./types";

export async function listDirectory(path: string): Promise<FolderEntry[]> {
  return invoke("list_directory", { path });
}

export async function listDrives(): Promise<string[]> {
  return invoke("list_drives");
}

export async function listImages(path: string): Promise<ImageEntry[]> {
  return invoke("list_images", { path });
}

export async function getThumbnail(path: string, maxDimension: number): Promise<string> {
  return invoke("get_thumbnail", { path, maxDimension });
}

/**
 * 出力先フォルダーを選ぶ。
 *
 * ダイアログは Rust 側が開く。`@tauri-apps/plugin-dialog` をフロントから
 * 呼ばないのは、選択結果が webview を経由すると「利用者がここを選んだ」を
 * 偽装できてしまい、書き込み許可の根拠にならないため（S6-H8）。
 * 戻り値は選択されたパス。キャンセル時は null。
 */
export async function pickOutputFolder(defaultPath?: string): Promise<string | null> {
  return invoke("pick_output_folder", { defaultPath: defaultPath ?? null });
}

/**
 * お気に入りフォルダーの読み書き。
 *
 * `@tauri-apps/plugin-store` を使わないのは、その JS API が**保存先のパスを
 * webview から受け取る**ため。パスは正規化されず、`load("../../../x.json")` の
 * 形でアプリのデータディレクトリの外へ出られる。保存先を Rust 側に固定した
 * これらのコマンドだけを開けている（S6-H8）。
 */
export async function loadFavorites(): Promise<string[]> {
  return invoke("load_favorites");
}

export async function saveFavorites(favorites: string[]): Promise<void> {
  return invoke("save_favorites", { favorites });
}

export async function processImages(
  files: string[],
  outputFolder: string,
  config: ProcessingConfig,
  exifFrameConfig?: ExifFrameConfig | null,
): Promise<ProcessBatchResponse> {
  return invoke("process_images", {
    files,
    outputFolder,
    config,
    exifFrameConfig: exifFrameConfig ?? null,
  });
}

/** 前回の変換の設定。覚えてある出力先への書き込みは、Rust 側がこの中で許可する */
export async function loadConvertSettings(): Promise<ConvertSettings> {
  return invoke("load_convert_settings");
}

/** 変換の設定を保存する。出力先は渡さない（選んだときに Rust 側が保存する） */
export async function saveConvertOptions(options: ConvertOptions): Promise<void> {
  return invoke("save_convert_options", { options });
}

/** 直前の変換の出力先を、OS のファイルマネージャーで開く */
export async function openOutputFolder(): Promise<void> {
  return invoke("open_output_folder");
}

export async function cancelProcessing(): Promise<void> {
  return invoke("cancel_processing");
}

export async function getFullImage(
  path: string,
  maxWidth: number,
  maxHeight: number,
): Promise<string> {
  return invoke("get_full_image", { path, maxWidth, maxHeight });
}

/** 写真の一部を原寸から切り出す。範囲は向きを適用した見え方で、写真の幅と高さを 1 とする */
export async function getImageRegion(
  path: string,
  region: { x: number; y: number; width: number; height: number },
  maxWidth: number,
  maxHeight: number,
): Promise<string> {
  return invoke("get_image_region", { path, region, maxWidth, maxHeight });
}

export async function getExifInfo(path: string): Promise<ExifInfo> {
  return invoke("get_exif_info", { path });
}

export async function renderExifFramePreview(
  path: string,
  config: ExifFrameConfig,
  bgColor: "white" | "black",
): Promise<PreviewImage> {
  return invoke("render_exif_frame_preview", { path, config, bgColor });
}

export async function listPresets(): Promise<ExifFrameConfig[]> {
  return invoke("list_presets");
}

/** `replacing` は改名の元の名前。同じファイルになる別のプリセットがあれば、Rust が断る */
export async function savePreset(
  config: ExifFrameConfig,
  replacing: string | null = null,
): Promise<void> {
  return invoke("save_preset", { config, replacing });
}

export async function deletePreset(name: string): Promise<void> {
  return invoke("delete_preset", { name });
}

export async function listAvailableFonts(): Promise<FontInfo[]> {
  return invoke("list_available_fonts");
}

export async function readImageMetadata(path: string): Promise<MetadataRead> {
  return invoke("read_image_metadata", { path });
}

/**
 * 保存し、**保存直後の実際の中身**を返す。戻り値をそのまま「保存済みの値」に使える。
 *
 * `baseline` は読んだ時点の値。Rust は `baseline` から変わった項目だけを書き、
 * 残りはいまファイルにある値（ほかのアプリが後から付けた★など）を残す
 */
export async function writeImageMetadata(
  path: string,
  baseline: EditableMetadata,
  metadata: EditableMetadata,
): Promise<MetadataRead> {
  return invoke("write_image_metadata", { path, baseline, metadata });
}

/**
 * フォルダー単位で書き込みを承認させる。承認されたら承認済みルートの実体パス、
 * 拒否なら `null` を返す。
 *
 * 確認ダイアログは Rust 側が OS ネイティブで出す。webview 内の確認は
 * 乗っ取られた状態では素通りするため、不可逆な操作の根拠にならない（S6-H8）。
 */
export async function grantMetadataEditing(folder: string): Promise<string | null> {
  return invoke("grant_metadata_editing", { folder });
}

/**
 * 未保存の有無を Rust に伝える。終了時の確認は Rust 側が OS ネイティブで出す。
 *
 * webview で `onCloseRequested` を使うには `window:allow-destroy` が要り、
 * capabilities を `core:default` に留める前提から外れる（S6-H8 / 刷新 spec §3-4）。
 */
export async function setUnsavedState(unsaved: boolean): Promise<void> {
  return invoke("set_unsaved_state", { unsaved });
}

/**
 * 起動時の OS の明暗（`"light"` / `"dark"`）。
 *
 * Linux では webview の `prefers-color-scheme` が OS の設定を映さないため、
 * Rust が xdg-desktop-portal から読んだ値をここで受け取る。
 * 起動後の変化は `os-color-scheme-changed` イベントで届く（`gui/src/theme.rs`）。
 */
export async function osColorScheme(): Promise<string> {
  return invoke("os_color_scheme");
}

/**
 * 解決後のテーマをウィンドウへ伝える。ネイティブのダイアログと窓枠を揃えるため。
 * 実際に反映されるのは Linux だけで、他 OS では受け取って捨てる（`gui/src/theme.rs`）。
 */
export async function setWindowTheme(theme: "light" | "dark"): Promise<void> {
  return invoke("set_window_theme", { theme });
}

// 撮影日での振り分け。**どのコマンドもパスを受け取らない**（受け箱・ルートは Rust 側が
// 保存した値を使う。webview から来たパスで書き込み先を決めさせないため。security.rs）

export async function loadSortSettings(): Promise<SortSettings> {
  return invoke("load_sort_settings");
}

/** 受け箱かルートを選ぶ。ダイアログは Rust 側が開く。キャンセルなら null */
export async function pickSortFolder(target: SortFolder): Promise<SortSettings | null> {
  return invoke("pick_sort_folder", { target });
}

/** Tauri は引数名を camelCase で受ける（Rust 側は `cutoff_hour`） */
export async function saveSortOptions(cutoffHour: number, quality: number): Promise<SortSettings> {
  return invoke("save_sort_options", { cutoffHour, quality });
}

export async function previewSort(): Promise<SortPlan> {
  return invoke("preview_sort");
}

/**
 * 振り分けを実行する。上書きがあるときは Rust 側が OS ネイティブの確認を出し、
 * 断られたら null（何も動かしていない）。
 */
export async function runSort(): Promise<SortReport | null> {
  return invoke("run_sort");
}

/** 登録したルートを、OS のファイルマネージャーで開く */
export async function openSortRoot(): Promise<void> {
  return invoke("open_sort_root");
}

export async function cancelSort(): Promise<void> {
  return invoke("cancel_sort");
}
