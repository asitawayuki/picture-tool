use picture_tool_core as core;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FolderEntry {
    pub name: String,
    pub path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImageEntry {
    pub name: String,
    pub path: String,
    pub width: u32,
    pub height: u32,
    pub size_bytes: u64,
    /// 更新日時（UNIX epoch からのミリ秒）。取れなければ `None`
    pub modified_ms: Option<i64>,
    /// 作成日時（UNIX epoch からのミリ秒）。**取れない環境がある** ──
    /// Linux の btime は統計情報を持たないファイルシステムがあり、
    /// `Metadata::created()` が `Err` を返す。並び順では `None` を末尾へ送る
    pub created_ms: Option<i64>,
    /// ★（1〜5）。`None` は未評価、または読めなかった。
    ///
    /// **`list_images` が唯一の出所。** 以前は可視範囲ぶんを別コマンド
    /// （`read_image_ratings`）で取りに行っていたが、先頭だけ読む軽量経路
    /// （`core::metadata::read_metadata_fast`）ができたので一覧に畳んだ。
    /// 絞り込みに使うには**フォルダー全件**が揃っている必要があり、
    /// 可視範囲を起点にする形では原理的に足りない
    pub rating: Option<u8>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProgressPayload {
    pub current: usize,
    pub total: usize,
    pub file_name: String,
}

/// 振り分けの進捗を流すイベント名（中身は [`ProgressPayload`]）。変換の
/// `processing-progress` と分けてあるのは、片方の購読がもう片方の進捗を拾わないため
pub const SORT_PROGRESS_EVENT: &str = "sort-progress";

/// 振り分けの登録（受け箱・ルート）と設定。store `sort.json` に Rust 側が保存し、Rust 側が読む。
///
/// 受け箱とルートは**表示用**。webview がこの値をコマンドへ送り返す経路は無い
/// （振り分けのコマンドはどれもパスを引数に取らない。`security.rs` のモジュールコメント）。
/// 読み出し時に、入れ子になったフォルダーは `None` にして返す（保存値は消さない）
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SortSettings {
    pub inbox: Option<String>,
    pub root: Option<String>,
    /// 登録はあるが、今は見つからない（外付けドライブを外している・名前が変わった）。
    /// 返すたびに確かめる値で、保存した値は使わない
    #[serde(default)]
    pub inbox_missing: bool,
    #[serde(default)]
    pub root_missing: bool,
    pub cutoff_hour: u8,
    pub quality: u8,
}

impl Default for SortSettings {
    fn default() -> Self {
        let config = core::sort::SortConfig::default();
        Self {
            inbox: None,
            root: None,
            inbox_missing: false,
            root_missing: false,
            cutoff_hour: config.cutoff_hour,
            quality: config.quality,
        }
    }
}

/// 変換の設定のうち、次の起動でも使うもの。store `convert.json` に Rust 側が保存する。
///
/// **「元ファイルを削除」は持たない。** 前回の設定のまま、気付かずに元を消さないため、毎回オフで始める
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConvertOptions {
    pub mode: core::ConversionMode,
    pub bg_color: core::BackgroundColor,
    pub quality: u8,
    pub max_size_mb: usize,
    pub max_width: Option<u32>,
    pub exif_frame: bool,
    /// 選んでいるプリセットの名前
    pub preset: String,
}

impl Default for ConvertOptions {
    fn default() -> Self {
        Self {
            mode: core::ConversionMode::Crop,
            bg_color: core::BackgroundColor::White,
            quality: 90,
            max_size_mb: 8,
            max_width: None,
            exif_frame: false,
            preset: core::exif_frame::ExifFrameConfig::default().name,
        }
    }
}

/// 起動時に復元する変換の設定（`load_convert_settings` の戻り値と、store の中身）
///
/// 出力先は書き込みの許可を兼ねるので、`pick_output_folder` だけが保存する。保存の
/// `save_convert_options` は [`ConvertOptions`] しか受け取らない（webview からパスを送る経路が無い）
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ConvertSettings {
    pub output_folder: Option<String>,
    pub options: ConvertOptions,
}

/// `pick_sort_folder` でどちらを選ぶか
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SortFolder {
    Inbox,
    Root,
}

/// 変換できなかったファイルと理由
#[derive(Debug, Clone, Serialize)]
pub struct ProcessFailure {
    pub input_path: String,
    pub error: String,
}

/// `process_images` の戻り値
///
/// 以前は成功分だけを返し、失敗は件数だけを `processing-error` イベントで
/// 流していた。フロントエンドはそのイベントを購読しておらず、失敗の理由は
/// どこにも出ていなかった（死に配線）。イベントは購読漏れが起きうるので、
/// 戻り値に載せて必ず届くようにした（S6-M15）。
#[derive(Debug, Clone, Serialize)]
pub struct ProcessBatchResponse {
    pub results: Vec<core::ProcessResult>,
    pub failures: Vec<ProcessFailure>,
    /// バッチ全体に関わる警告（アセット読み込みの不備、削除のキャンセルなど）
    pub warnings: Vec<String>,
}

/// Exif フレームのプレビュー
#[derive(Debug, Clone, Serialize)]
pub struct PreviewImage {
    /// `<img src>` にそのまま渡せる data URI
    pub data_url: String,
    /// アセット読み込み時の警告（カスタム model_map の不備など）
    pub warnings: Vec<String>,
}

/// Rust ⇄ TypeScript の境界の形を固定する。
///
/// `gui-frontend/src/lib/types.ts` は、ここと core の DTO を**手で写したもの**である。
/// 写し間違いも、片側だけの改名も、コンパイラは何も言わない ── webview は JSON しか
/// 見ないので、`size_bytes` を `size` に変えても `make check` も e2e も全部通り、
/// 実機で初めて壊れる。
///
/// そこで、Rust が実際に serde で吐く形を TypeScript のリテラルとして書き出し、
/// `gui-frontend/src/lib/dto.contract.ts` にコミットしておく。
///
/// - Rust 側を変えると、このテストが「生成物と食い違う」で落ちる
/// - 生成し直すと、今度は TS 側の型注釈（手書きの `types.ts`）に合わなくなり
///   `bun run typecheck` が落ちる
///
/// **2 つを別々に書いているからこそ検査になる**（片方から他方を導くと同語反復になる）。
///
/// 検知できないもの: TS 側の型が Rust より**広い**場合（`string` に対して
/// `string | null` と書いてある等）と、`invoke` の引数名（`maxDimension` →
/// `max_dimension`）。前者は安全側、後者は未対応。
#[cfg(test)]
mod contract {
    use super::*;
    use picture_tool_core::exif_frame::{
        DisplayItems, ExifFrameConfig, ExifPosition, FontConfig, FontInfo,
    };
    use picture_tool_core::metadata::{EditableMetadata, MetadataRead};
    use picture_tool_core::sort::{
        JpegSource, KeepReason, KeptPhoto, MovedPhoto, SortAction, SortItem, SortPlan, SortReport,
    };
    use picture_tool_core::{BackgroundColor, ConversionMode, ExifInfo, ProcessingConfig};
    use serde::Serialize;
    use serde_json::Value;

    /// 生成物の置き場。TS 側から `./dto.contract` として import される
    const GENERATED: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../gui-frontend/src/lib/dto.contract.ts"
    );

    /// 書き出す 1 件。`const <name>: <ts_type> = <value>;` になる
    struct Entry {
        name: &'static str,
        ts_type: &'static str,
        /// 何を代表させている値なのかを TS 側にも残す
        note: &'static str,
        value: Value,
    }

    fn entry<T: Serialize>(
        name: &'static str,
        ts_type: &'static str,
        note: &'static str,
        value: T,
    ) -> Entry {
        Entry {
            name,
            ts_type,
            note,
            value: serde_json::to_value(value).expect("DTO は必ず JSON になる"),
        }
    }

    /// serde が enum をどう綴るか（`rename_all` の効き目）を固定する
    fn variants<T: Serialize>(values: &[T]) -> Value {
        Value::Array(
            values
                .iter()
                .map(|v| serde_json::to_value(v).unwrap())
                .collect(),
        )
    }

    /// 残す理由を 1 つずつ。**網羅を `match` で縛る** ── 理由が増えたのにここへ足し忘れると
    /// コンパイルが落ちる（契約に載らない理由は、TS 側で表示できないまま実機で初めて出る）
    fn every_keep_reason() -> Vec<KeepReason> {
        let reasons = vec![
            KeepReason::NoCaptureDate,
            KeepReason::Unreadable {
                message: "Failed to read Exif".to_string(),
            },
            KeepReason::AmbiguousPair {
                candidates: vec!["a.jpg".to_string(), "a.JPEG".to_string()],
            },
            KeepReason::HdrWithoutPair,
            KeepReason::NameCollision {
                others: vec!["A.jxl".to_string()],
            },
            KeepReason::OverwriteNotApproved,
            KeepReason::TrashUnavailable {
                message: "ゴミ箱へ送れませんでした".to_string(),
            },
            KeepReason::ChangedAfterPlan,
            KeepReason::Failed {
                message: "書き込めませんでした".to_string(),
            },
        ];
        for reason in &reasons {
            match reason {
                KeepReason::NoCaptureDate
                | KeepReason::Unreadable { .. }
                | KeepReason::AmbiguousPair { .. }
                | KeepReason::HdrWithoutPair
                | KeepReason::NameCollision { .. }
                | KeepReason::OverwriteNotApproved
                | KeepReason::TrashUnavailable { .. }
                | KeepReason::ChangedAfterPlan
                | KeepReason::Failed { .. } => {}
            }
        }
        reasons
    }

    fn indent(level: usize) -> String {
        "  ".repeat(level)
    }

    /// JSON を TypeScript のリテラルとして書く。
    /// キーは snake_case の識別子しか来ないので引用符は付けない
    fn ts_literal(value: &Value, level: usize) -> String {
        match value {
            Value::Null => "null".to_string(),
            Value::Bool(b) => b.to_string(),
            Value::Number(n) => n.to_string(),
            Value::String(s) => serde_json::to_string(s).unwrap(),
            Value::Array(items) => {
                if items.is_empty() {
                    return "[]".to_string();
                }
                let inline = items.iter().all(|i| !matches!(i, Value::Object(_)));
                if inline {
                    let body: Vec<String> = items.iter().map(|i| ts_literal(i, level)).collect();
                    format!("[{}]", body.join(", "))
                } else {
                    let body: Vec<String> = items
                        .iter()
                        .map(|i| format!("{}{}", indent(level + 1), ts_literal(i, level + 1)))
                        .collect();
                    format!("[\n{},\n{}]", body.join(",\n"), indent(level))
                }
            }
            Value::Object(map) => {
                if map.is_empty() {
                    return "{}".to_string();
                }
                let body: Vec<String> = map
                    .iter()
                    .map(|(k, v)| {
                        format!("{}{}: {}", indent(level + 1), k, ts_literal(v, level + 1))
                    })
                    .collect();
                format!("{{\n{},\n{}}}", body.join(",\n"), indent(level))
            }
        }
    }

    fn render(entries: &[Entry], imports: &[&str]) -> String {
        let mut out = String::new();
        out.push_str(
            "// このファイルは自動生成される。**手で編集しない。**\n\
             //\n\
             // 生成元は `gui/src/types.rs` の `mod contract`。Rust が serde で実際に吐く\n\
             // JSON を、TypeScript のリテラルとして書き出したものである。手書きの\n\
             // `types.ts` に代入しているので、Rust 側と TS 側が食い違うと\n\
             // `bun run typecheck` が落ちる（境界の形を突き合わせる唯一の場所）。\n\
             //\n\
             // 再生成:\n\
             //   UPDATE_DTO_CONTRACT=1 cargo test -p picture-tool-gui contract\n\
             //\n\
             // 生成し直したら、`types.ts` の側も同じ変更を入れること。\n\
             //\n\
             // 載せる範囲は DTO の形だけではない。**画面に出ない綴り**（イベント名\n\
             // `os-color-scheme-changed` と、その \"light\" / \"dark\" ペイロード）も\n\
             // ここに置いてある。ずれても画面は普通に描画されるので、他に気づく\n\
             // 手立てが無い。\n\
             //\n\
             // `e2e/stub.ts` の応答も**この契約から形を取る**。スタブに形を書き写すと\n\
             // 写しが 3 つ目に増え、スタブだけが古い形のまま緑を出し続ける。\n\
             //\n\
             // 検知できないもの:\n\
             //   - TS 側の型が Rust より広い場合（代入は通る。安全側なので許容）\n\
             //   - `invoke` の引数名（`maxDimension` → `max_dimension`）。未対応\n\n",
        );
        out.push_str("import type {\n");
        for name in imports {
            out.push_str(&format!("  {},\n", name));
        }
        out.push_str("} from \"./types\";\n");
        for e in entries {
            out.push_str(&format!(
                "\n/** {} */\nexport const {}: {} = {};\n",
                e.note,
                e.name,
                e.ts_type,
                ts_literal(&e.value, 0)
            ));
        }
        out
    }

    fn contract() -> String {
        let entries = vec![
            entry(
                "folderEntry",
                "FolderEntry",
                "フォルダーツリーの 1 行",
                FolderEntry {
                    name: "photos".to_string(),
                    path: "/home/user/photos".to_string(),
                },
            ),
            entry(
                "imageEntry",
                "ImageEntry",
                "写真グリッドの 1 枚",
                // `created_ms` を `None` にしてあるのは、**取れない環境の綴りを
                // 契約に残すため**。serde は Option::None をキーごと消さずに
                // `null` と書く ── TS 側の `number | null` はこの事実に依存する
                ImageEntry {
                    name: "photo.jpg".to_string(),
                    path: "/home/user/photos/photo.jpg".to_string(),
                    width: 4000,
                    height: 3000,
                    size_bytes: 4_500_000,
                    modified_ms: Some(1_755_000_000_000),
                    created_ms: None,
                    rating: Some(3),
                },
            ),
            entry(
                "processingConfigWithMaxWidth",
                "ProcessingConfig",
                "出力幅の上限あり（4 の倍数で送る）",
                ProcessingConfig {
                    mode: ConversionMode::Crop,
                    bg_color: BackgroundColor::White,
                    quality: 90,
                    max_size_mb: 8,
                    delete_originals: false,
                    max_width: Some(1000),
                },
            ),
            entry(
                "processingConfigUnlimited",
                "ProcessingConfig",
                "出力幅の上限なし（max_width は null で送る）",
                ProcessingConfig {
                    mode: ConversionMode::Pad,
                    bg_color: BackgroundColor::Black,
                    quality: 75,
                    max_size_mb: 1,
                    delete_originals: true,
                    max_width: None,
                },
            ),
            entry(
                "processResultCompressed",
                "ProcessResult",
                "品質を下げて収めた 1 枚（警告つき）",
                picture_tool_core::ProcessResult {
                    input_path: "/in/photo.jpg".to_string(),
                    output_path: "/out/photo.jpg".to_string(),
                    final_size_mb: 1.5,
                    final_quality: Some(72),
                    size_limit_exceeded: false,
                    original_deleted: false,
                    renamed: false,
                    paired_jpeg: None,
                    warnings: vec!["EXIF を読めませんでした".to_string()],
                },
            ),
            entry(
                "processResultOverLimit",
                "ProcessResult",
                "下限品質でも上限に収まらなかった 1 枚（final_quality は null になりうる）",
                picture_tool_core::ProcessResult {
                    input_path: "/in/huge.jpg".to_string(),
                    output_path: "/out/huge.jpg".to_string(),
                    final_size_mb: 12.0,
                    final_quality: None,
                    size_limit_exceeded: true,
                    original_deleted: false,
                    renamed: true,
                    paired_jpeg: Some("jpeg/huge.jpg".to_string()),
                    warnings: Vec::new(),
                },
            ),
            entry(
                "processFailure",
                "ProcessFailure",
                "変換できなかった 1 件",
                ProcessFailure {
                    input_path: "/in/broken.jpg".to_string(),
                    error: "Failed to open image".to_string(),
                },
            ),
            entry(
                "processBatchResponse",
                "ProcessBatchResponse",
                "process_images の戻り値",
                ProcessBatchResponse {
                    results: vec![picture_tool_core::ProcessResult {
                        input_path: "/in/photo.jpg".to_string(),
                        output_path: "/out/photo.jpg".to_string(),
                        final_size_mb: 1.5,
                        final_quality: Some(90),
                        size_limit_exceeded: false,
                        original_deleted: true,
                        renamed: false,
                        paired_jpeg: None,
                        warnings: Vec::new(),
                    }],
                    failures: vec![ProcessFailure {
                        input_path: "/in/broken.jpg".to_string(),
                        error: "Failed to open image".to_string(),
                    }],
                    warnings: vec!["元ファイルの削除は中止されました".to_string()],
                },
            ),
            entry(
                "processBatchResponseAllSucceeded",
                "ProcessBatchResponse",
                "失敗も警告も無い場合（空配列で来る。フィールドごと欠けることはない）",
                ProcessBatchResponse {
                    results: Vec::new(),
                    failures: Vec::new(),
                    warnings: Vec::new(),
                },
            ),
            entry(
                "previewImage",
                "PreviewImage",
                "Exif フレームのプレビュー",
                PreviewImage {
                    data_url: "data:image/jpeg;base64,/9j/4AAQ".to_string(),
                    warnings: vec!["model_map_custom.json を読めませんでした".to_string()],
                },
            ),
            entry(
                "progressPayload",
                "ProgressPayload",
                "processing-progress イベントの中身",
                ProgressPayload {
                    current: 3,
                    total: 40,
                    file_name: "photo.jpg".to_string(),
                },
            ),
            entry(
                "exifInfoFilled",
                "ExifInfo",
                "全項目が読めた場合",
                ExifInfo {
                    camera_make: Some("SONY".to_string()),
                    camera_model: Some("ILCE-7M4".to_string()),
                    lens_model: Some("FE 35mm F1.4 GM".to_string()),
                    focal_length: Some("35mm".to_string()),
                    f_number: Some("f/1.4".to_string()),
                    shutter_speed: Some("1/250s".to_string()),
                    iso: Some(400),
                    date_taken: Some("2026-08-19 10:00:00".to_string()),
                    orientation: Some(1),
                },
            ),
            entry(
                "exifInfoEmpty",
                "ExifInfo",
                "Exif が無い場合。全項目が null で来る（キーごと消えるのではない）",
                ExifInfo::default(),
            ),
            entry(
                "exifFrameConfigWithUserFont",
                "ExifFrameConfig",
                "利用者が足したフォントを指すプリセット",
                ExifFrameConfig {
                    name: "my-preset".to_string(),
                    position: ExifPosition::Bottom,
                    items: DisplayItems::default(),
                    font: FontConfig {
                        font_path: Some(
                            "/home/user/.config/picture-tool/assets/fonts/x.ttf".to_string(),
                        ),
                        primary_size: 0.5,
                        secondary_size: 0.25,
                    },
                    custom_text: "Shot on film".to_string(),
                },
            ),
            entry(
                "exifFrameConfigWithBundledFont",
                "ExifFrameConfig",
                "同梱フォントを使うプリセット（font_path は null）",
                ExifFrameConfig {
                    // 寸法は 2 進で丸め誤差の出ない値を使う。`FontConfig::default()` の
                    // 0.025 は f32 → f64 で 0.02500000037252903 に化け、
                    // 生成物に意味の無い差分を残す（形の検査には値は関係ない）
                    font: FontConfig {
                        font_path: None,
                        primary_size: 0.25,
                        secondary_size: 0.125,
                    },
                    ..ExifFrameConfig::default()
                },
            ),
            entry(
                "fontInfoUser",
                "FontInfo",
                "assets/fonts/ に置かれたフォント",
                FontInfo {
                    display_name: "User: MyFont".to_string(),
                    path: Some(
                        "/home/user/.config/picture-tool/assets/fonts/MyFont.ttf".to_string(),
                    ),
                    is_bundled: false,
                },
            ),
            entry(
                "fontInfoBundled",
                "FontInfo",
                "同梱フォント（path は null）",
                FontInfo {
                    display_name: "Noto Sans JP (bundled)".to_string(),
                    path: None,
                    is_bundled: true,
                },
            ),
            entry(
                "editableMetadataFilled",
                "EditableMetadata",
                "3 項目とも入っている",
                EditableMetadata {
                    title: Some("夕暮れの港".to_string()),
                    comment: Some("順光。もう少し寄れた".to_string()),
                    rating: Some(4),
                },
            ),
            entry(
                "editableMetadataEmpty",
                "EditableMetadata",
                "タグが 1 つも無い（null と空文字は別物）",
                EditableMetadata::default(),
            ),
            entry(
                "metadataRead",
                "MetadataRead",
                "他のアプリが書いた別の値を検出した場合",
                MetadataRead {
                    metadata: EditableMetadata {
                        title: Some("夕暮れの港".to_string()),
                        comment: None,
                        rating: Some(4),
                    },
                    warnings: vec![
                        "コメントに、他のアプリが書いた別の値があります（XMP dc:description を採用。ほかに Exif XPComment = 「古い注」）。保存すると揃います".to_string(),
                    ],
                    unwritable: None,
                    notices: vec![],
                },
            ),
            entry(
                "metadataReadUnwritable",
                "MetadataRead",
                "保存できないと分かっている写真（理由は warnings に混ぜない）",
                MetadataRead {
                    metadata: EditableMetadata::default(),
                    warnings: vec![],
                    unwritable: Some("この JPEG XL はメタデータを入れる器（コンテナ）を持たないため保存できません".to_string()),
                    notices: vec![],
                },
            ),
            // enum の綴り。`#[serde(rename_all = ...)]` を外すと "Crop" になり、
            // TS の union に無いので typecheck が落ちる
            Entry {
                name: "conversionModes",
                ts_type: "ProcessingConfig[\"mode\"][]",
                note: "変換モードの綴り（serde の rename_all を固定する）",
                value: variants(&[
                    ConversionMode::Crop,
                    ConversionMode::Pad,
                    ConversionMode::Quality,
                ]),
            },
            Entry {
                name: "backgroundColors",
                ts_type: "ProcessingConfig[\"bg_color\"][]",
                note: "背景色の綴り",
                value: variants(&[BackgroundColor::White, BackgroundColor::Black]),
            },
            Entry {
                name: "exifPositions",
                ts_type: "ExifPosition[]",
                note: "Exif フレームの配置位置の綴り",
                value: variants(&[
                    ExifPosition::Auto,
                    ExifPosition::Bottom,
                    ExifPosition::Top,
                    ExifPosition::Right,
                    ExifPosition::Left,
                ]),
            },
            entry(
                "convertSettings",
                "ConvertSettings",
                "前回の変換の設定（load_convert_settings の戻り値）",
                ConvertSettings {
                    output_folder: Some("/home/user/Pictures/out".to_string()),
                    options: ConvertOptions {
                        mode: ConversionMode::Pad,
                        bg_color: BackgroundColor::Black,
                        quality: 80,
                        max_size_mb: 4,
                        max_width: Some(2000),
                        exif_frame: true,
                        preset: "film".to_string(),
                    },
                },
            ),
            entry(
                "convertSettingsDefault",
                "ConvertSettings",
                "まだ何も保存していないとき（出力先と出力幅の上限は null で来る）",
                ConvertSettings::default(),
            ),
            entry(
                "sortSettings",
                "SortSettings",
                "振り分けの登録（load_sort_settings などの戻り値）",
                SortSettings {
                    inbox: Some("/home/user/LrC".to_string()),
                    root: Some("/home/user/Pictures/ILCE-7RM6".to_string()),
                    inbox_missing: false,
                    root_missing: false,
                    cutoff_hour: 4,
                    quality: 90,
                },
            ),
            entry(
                "sortSettingsUnregistered",
                "SortSettings",
                "未登録、または入れ子になった登録（受け箱・ルートが null で来る）",
                SortSettings {
                    inbox: None,
                    root: None,
                    inbox_missing: false,
                    root_missing: false,
                    cutoff_hour: 0,
                    quality: 100,
                },
            ),
            Entry {
                name: "sortFolders",
                ts_type: "SortFolder[]",
                note: "pick_sort_folder の target の綴り",
                value: variants(&[SortFolder::Inbox, SortFolder::Root]),
            },
            entry(
                "sortPlan",
                "SortPlan",
                "preview_sort の戻り値。移す 2 通り（対の JPEG を移す / 作って上書き）と、残す理由を 1 つずつ",
                SortPlan {
                    inbox: "/home/user/LrC".into(),
                    root: "/home/user/Pictures/ILCE-7RM6".into(),
                    orphan_jpegs: vec!["20261123-DSC05530.jpg".to_string()],
                    items: {
                        let mut items = vec![
                            SortItem::fixture(
                                "20261123-DSC05534.jxl",
                                Some("20261123-DSC05534.jpg"),
                                Some("2026-11-23 23:41:00"),
                                SortAction::Move {
                                    folder: "261123".to_string(),
                                    jpeg: JpegSource::Paired,
                                    overwrite: false,
                                },
                            ),
                            SortItem::fixture(
                                "20261124-DSC05536.jxl",
                                None,
                                Some("2026-11-24 09:30:00"),
                                SortAction::Move {
                                    folder: "261124".to_string(),
                                    jpeg: JpegSource::Generate,
                                    overwrite: true,
                                },
                            ),
                        ];
                        items.extend(every_keep_reason().into_iter().map(|reason| {
                            SortItem::fixture("kept.jxl", None, None, SortAction::Keep { reason })
                        }));
                        items
                    },
                },
            ),
            entry(
                "sortReport",
                "SortReport",
                "run_sort の戻り値（承認されたとき）",
                SortReport {
                    moved: vec![MovedPhoto {
                        jxl_name: "20261124-DSC05536.jxl".to_string(),
                        folder: "261124".to_string(),
                        jpeg: JpegSource::Generate,
                        overwrote: true,
                        warnings: vec!["ICC を読めませんでした".to_string()],
                    }],
                    kept: vec![KeptPhoto {
                        jxl_name: "20261124-DSC05537.jxl".to_string(),
                        reason: KeepReason::TrashUnavailable {
                            message: "ゴミ箱へ送れませんでした".to_string(),
                        },
                        warnings: Vec::new(),
                    }],
                    not_started: vec!["20261124-DSC05538.jxl".to_string()],
                    orphan_jpegs: vec!["20261123-DSC05530.jpg".to_string()],
                    warnings: vec!["受け箱を同期できませんでした".to_string()],
                },
            ),
            entry(
                "sortReportEmpty",
                "SortReport",
                "何も無かった場合（空配列で来る。フィールドごと欠けることはない）",
                SortReport::default(),
            ),
            entry(
                "sortProgressEvent",
                "SortProgressEvent",
                "振り分けの進捗を流すイベント名（中身は ProgressPayload）",
                SORT_PROGRESS_EVENT,
            ),
            entry(
                "osColorSchemeChangedEvent",
                "OsColorSchemeChangedEvent",
                "OS のテーマ変更を流すイベント名（gui/src/theme.rs）",
                crate::theme::OS_SCHEME_CHANGED_EVENT,
            ),
            entry(
                "colorSchemes",
                "ColorSchemePayload[]",
                "そのイベントのペイロードと set_window_theme が受け付ける綴り",
                vec![crate::theme::LIGHT, crate::theme::DARK],
            ),
        ];

        render(
            &entries,
            &[
                "ColorSchemePayload",
                "ConvertSettings",
                "EditableMetadata",
                "ExifFrameConfig",
                "ExifInfo",
                "ExifPosition",
                "FolderEntry",
                "FontInfo",
                "ImageEntry",
                "MetadataRead",
                "OsColorSchemeChangedEvent",
                "PreviewImage",
                "ProcessBatchResponse",
                "ProcessFailure",
                "ProcessResult",
                "ProcessingConfig",
                "ProgressPayload",
                "SortFolder",
                "SortPlan",
                "SortProgressEvent",
                "SortReport",
                "SortSettings",
            ],
        )
    }

    #[test]
    fn the_typescript_contract_matches_what_rust_serializes() {
        let generated = contract();

        if std::env::var_os("UPDATE_DTO_CONTRACT").is_some() {
            std::fs::write(GENERATED, &generated).expect("生成物を書けない");
            return;
        }

        let committed = std::fs::read_to_string(GENERATED).unwrap_or_default();
        assert_eq!(
            committed, generated,
            "\n境界の DTO が dto.contract.ts と食い違っている。\n\
             Rust 側を変えたなら:\n  \
             UPDATE_DTO_CONTRACT=1 cargo test -p picture-tool-gui contract\n\
             で生成し直し、gui-frontend/src/lib/types.ts にも同じ変更を入れること\n\
             （入れ忘れると bun run typecheck が落ちる）。\n"
        );
    }
}
