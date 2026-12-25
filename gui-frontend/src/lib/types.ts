// Rust の DTO（`gui/src/types.rs`）を**手で写したもの**。webview は JSON しか
// 見ないので、片側だけ改名してもコンパイラは何も言わない。
//
// その食い違いを検知するのが `dto.contract.ts`（自動生成物）。Rust 側を変えると
// `cargo test` が落ち、契約を再生成すると今度はこのファイルを直すまで
// `bun run typecheck` が落ちる。手順は `dto.contract.ts` の冒頭を読むこと。

export interface FolderEntry {
  name: string;
  path: string;
}

export interface ImageEntry {
  name: string;
  path: string;
  width: number;
  height: number;
  size_bytes: number;
  /** 更新日時（UNIX epoch からのミリ秒）。null は取れなかった */
  modified_ms: number | null;
  /**
   * 作成日時（UNIX epoch からのミリ秒）。null は取れなかった。
   * **Linux では取れないファイルシステムがある**（並び順では末尾へ送る）
   */
  created_ms: number | null;
  /**
   * ★（1〜5）。null は未評価、または読めなかった。
   *
   * **`list_images` が唯一の出所。** 絞り込みにはフォルダー全件が揃っている
   * 必要があり、可視範囲を起点にする形では原理的に足りない
   */
  rating: number | null;
}

export interface ProcessingConfig {
  mode: "crop" | "pad" | "quality";
  bg_color: "white" | "black";
  quality: number;
  max_size_mb: number;
  delete_originals: boolean;
  /** 出力4:5キャンバスの幅の上限 (px)。null は無制限。常に4の倍数を送る */
  max_width: number | null;
}

export interface ProcessResult {
  input_path: string;
  output_path: string;
  final_size_mb: number;
  final_quality: number | null;
  /** 品質を下限まで下げても max_size_mb を満たせなかった */
  size_limit_exceeded: boolean;
  /** 元ファイルを消した。削除オンでも残した写真では false（理由は warnings） */
  original_deleted: boolean;
  /** 名前が使われていたので連番にした */
  renamed: boolean;
  /** 色がずれた JPEG XL と同じ写真の JPEG（写真のフォルダーからの相対パス） */
  paired_jpeg: string | null;
  /** 処理は成功したが利用者に伝えるべき事象（core は stderr へ出力しない） */
  warnings: string[];
}

/** 変換できなかったファイルと理由 */
export interface ProcessFailure {
  input_path: string;
  error: string;
}

export interface ProcessBatchResponse {
  results: ProcessResult[];
  failures: ProcessFailure[];
  /** バッチ全体に関わる警告（アセット読み込みの不備、削除のキャンセルなど） */
  warnings: string[];
}

/** Exif フレームのプレビュー */
export interface PreviewImage {
  /** <img src> にそのまま渡せる data URI */
  data_url: string;
  warnings: string[];
}

export interface ProgressPayload {
  current: number;
  total: number;
  file_name: string;
}

export interface ExifInfo {
  camera_make: string | null;
  camera_model: string | null;
  lens_model: string | null;
  focal_length: string | null;
  f_number: string | null;
  shutter_speed: string | null;
  iso: number | null;
  date_taken: string | null;
  /** EXIF Orientation (1-8)。null はタグ無し */
  orientation: number | null;
}

// Exif Frame types
export type ExifPosition = "auto" | "bottom" | "top" | "right" | "left";

export interface DisplayItems {
  maker_logo: boolean;
  lens_brand_logo: boolean;
  camera_model: boolean;
  lens_model: boolean;
  focal_length: boolean;
  f_number: boolean;
  shutter_speed: boolean;
  iso: boolean;
  date_taken: boolean;
  custom_text: boolean;
}

export interface FontConfig {
  font_path: string | null;
  primary_size: number;
  secondary_size: number;
}

export interface ExifFrameConfig {
  name: string;
  position: ExifPosition;
  items: DisplayItems;
  font: FontConfig;
  custom_text: string;
}

export interface FontInfo {
  display_name: string;
  path: string | null;
  is_bundled: boolean;
}

/**
 * 人が編集するメタデータ。
 *
 * `null` は「タグが無い」、`""` は「空文字のタグがある」を意味し、Rust 側は**区別する**。
 * 空欄で保存したら `null` を送る（＝タグを削除する）。
 */
export interface EditableMetadata {
  title: string | null;
  comment: string | null;
  /** 1〜5。null は未評価。**0 は存在しない**（RatingPercent に表現できないため） */
  rating: number | null;
}

/** 読み取り結果。項目の分け方は Rust 側 `core::metadata::MetadataRead` の説明を見る */
export interface MetadataRead {
  metadata: EditableMetadata;
  /** 箇所ごとの値の食い違い。空でなければ「保存すると揃う」 */
  warnings: string[];
  /** 保存しても必ず失敗する理由。null なら保存できる見込み */
  unwritable: string | null;
  /** 保存の後に伝えること。読んだだけなら空 */
  notices: string[];
}

/**
 * OS のテーマ変更を流すイベント名。値は Rust の `theme.rs` が持つ定数と同じ綴り。
 *
 * 型として書いておくと、Rust 側だけ変えたときに `dto.contract.ts` の再生成で
 * ここが食い違い、`bun run typecheck` が落ちる。**イベント名は画面に出ないので、
 * ずれても誰も気づかないまま OS 追従だけが死ぬ** ── それを防ぐための線である。
 */
export type OsColorSchemeChangedEvent = "os-color-scheme-changed";

/** そのイベントのペイロードと、`set_window_theme` が受け付ける綴り */
export type ColorSchemePayload = "light" | "dark";

// 撮影日での振り分け（Rust: gui/src/types.rs の SortSettings / SortFolder と core::sort）

/** 変換の設定のうち、次の起動でも使うもの。「元ファイルを削除」は入れない（毎回オフで始める） */
export interface ConvertOptions {
  mode: ProcessingConfig["mode"];
  bg_color: ProcessingConfig["bg_color"];
  quality: number;
  max_size_mb: number;
  max_width: number | null;
  exif_frame: boolean;
  /** 選んでいるプリセットの名前 */
  preset: string;
}

/** 前回の変換の設定。出力先は Rust 側が保存し、今は無いフォルダーなら null で来る */
export interface ConvertSettings {
  output_folder: string | null;
  options: ConvertOptions;
}

/**
 * 振り分けの登録と設定。受け箱とルートは**表示用**で、Rust 側が保存し Rust 側が読む。
 * 入れ子になったフォルダーは null で来る（保存値は消えていない）
 */
export interface SortSettings {
  inbox: string | null;
  root: string | null;
  /** 登録はあるが、今は見つからない（ドライブを外しているなど） */
  inbox_missing: boolean;
  root_missing: boolean;
  /** この時刻より前の撮影は前日のフォルダーへ（0〜23） */
  cutoff_hour: number;
  /** 配布用 JPEG の品質（1〜100） */
  quality: number;
}

/** `pick_sort_folder` の target */
export type SortFolder = "inbox" | "root";

/** 配布用 JPEG の用意の仕方。対の JPEG を移すか、JPEG XL から作るか */
export type JpegSource = "paired" | "generate";

/** 受け箱に残す理由 */
export type KeepReason =
  | { kind: "no_capture_date" }
  | { kind: "unreadable"; message: string }
  | { kind: "ambiguous_pair"; candidates: string[] }
  | { kind: "hdr_without_pair" }
  | { kind: "name_collision"; others: string[] }
  | { kind: "overwrite_not_approved" }
  | { kind: "trash_unavailable"; message: string }
  | { kind: "changed_after_plan" }
  | { kind: "failed"; message: string };

export type SortAction =
  | { kind: "move"; folder: string; jpeg: JpegSource; overwrite: boolean }
  | { kind: "keep"; reason: KeepReason };

export interface SortItem {
  jxl_name: string;
  paired_jpeg_name: string | null;
  /** `2026-11-23 23:41:00`。読めなければ null */
  taken_at: string | null;
  action: SortAction;
  /** 対の JPEG が JPEG XL より 1 時間を超えて古い */
  stale_pair: boolean;
  /** 上書きすると、行き先の古い版にだけ付いている★・タイトル・コメントが外れる */
  drops_metadata: boolean;
}

/** `preview_sort` の戻り値 */
export interface SortPlan {
  inbox: string;
  root: string;
  items: SortItem[];
  /** 同じ名前の JPEG XL が受け箱に無い JPEG。動かさずに残す */
  orphan_jpegs: string[];
}

export interface MovedPhoto {
  jxl_name: string;
  folder: string;
  jpeg: JpegSource;
  overwrote: boolean;
  warnings: string[];
}

export interface KeptPhoto {
  jxl_name: string;
  reason: KeepReason;
  warnings: string[];
}

/** `run_sort` の戻り値（上書きの確認で「やめる」を選んだときは null） */
export interface SortReport {
  moved: MovedPhoto[];
  kept: KeptPhoto[];
  /** 取り消しで着手しなかった写真（受け箱に元のまま残る） */
  not_started: string[];
  /** 同じ名前の JPEG XL が無いので受け箱に残した JPEG */
  orphan_jpegs: string[];
  warnings: string[];
}

/** 振り分けの進捗を流すイベント名（中身は ProgressPayload）。Rust の `SORT_PROGRESS_EVENT` と同じ綴り */
export type SortProgressEvent = "sort-progress";
