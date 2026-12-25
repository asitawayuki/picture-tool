//! 人が編集するメタデータ（タイトル・コメント・レーティング）の読み書き。
//!
//! 既存の [`crate::read_exif_info`] が「**カメラが書いた撮影情報**を読む」のに対し、
//! こちらは「**人が書くもの**を読み書きする」。目的が違うのでモジュールを分けてある。
//!
//! 書くときは Windows 系（`XPTitle` / `XPComment` / `RatingPercent` /
//! `MicrosoftPhoto:Rating`）と MWG 系（`dc:title` / `dc:description` / `xmp:Rating`）の
//! **両方**へ同じ値を書く。両者は根拠タグが完全に分離しており、片方だけでは
//! もう一方のアプリから「未設定」に見えるため。詳細は
//! `docs/superpowers/specs/2026-08-18-metadata-editing-design.md`。
//!
//! JPEG XL は XMP だけを読み書きする（`Exif` ボックスは見ない）→
//! `docs/superpowers/specs/2026-12-10-jxl-metadata-editing-design.md`。

mod atomic;
mod exif;
pub(crate) mod header;
mod iptc;
mod jpeg;
mod jxl;
mod preserve;
pub(crate) mod xmp;

/// 読めた文字列を正規形に寄せる。**前後の空白（と NUL）は落とし、trim 後が空なら `None`。**
///
/// EXIF と XMP の両方から使う共通の trim ルール。**この計画の C1 はまさにこの非対称から
/// 生まれた実在のバグだった**: XMP 側だけ trim して EXIF 側は trim しない、という状態だと
/// 末尾に改行の付いたコメントは保存が必ず失敗し、Task 8 の食い違い警告も誤発火する。
/// EXIF・XMP のどちらが読んでも同じ結果になるよう、trim のロジックをここ1箇所に集約し、
/// 各モジュールが個別に持たない（3箇所目ができる前に統合しておく）。
/// 書き込み側も `EditableMetadata::normalized` で trim するので、
/// 保存 → 読み戻しの検証（Task 9）が一致する。
pub(crate) fn cleaned(text: &str) -> Option<String> {
    let trimmed = text.trim_matches(|c: char| c == '\0' || c.is_whitespace());
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

/// **XML 1.0 が文字として許さないものを落とす。**
///
/// 対象は「TAB/LF/CR 以外の C0 制御文字」と **U+FFFE / U+FFFF**
/// （`Char` 生成規則が両方とも除外している）。**C1 制御文字（U+0080–U+009F）と
/// DEL（U+007F）は合法なので落とさない。** 不正サロゲートは Rust の `char` に
/// 入らないので対象外。
///
/// XMP パケットは XML なので、エスケープしてもこれらの文字は入れられない
/// （`&#11;` と書いても非整形式）。webview 由来の JSON は `\u{0b}` のような文字を
/// 普通に運べるため、素通しすると**パケット全体が Adobe/expat 系のリーダーから
/// 読めなくなる**。しかも本ツールの `read()` はそれを読み戻せてしまうので、
/// 「保存 → 読み戻して一致検証」（Task 9）をすり抜ける。
///
/// **EXIF 側と XMP 側の両方から呼ぶ。** 片側だけ落とすと同じ入力から
/// 違う文字列が保存され、読み戻しの一致検証が食い違う（`cleaned` を 1 箇所に
/// 統合したのとまったく同じ理由）。`EditableMetadata::normalized`（Task 9）も
/// このヘルパを使うこと。
pub(crate) fn without_xml_forbidden_chars(text: &str) -> std::borrow::Cow<'_, str> {
    fn forbidden(c: char) -> bool {
        (c < '\u{20}' && !matches!(c, '\t' | '\n' | '\r')) || matches!(c, '\u{fffe}' | '\u{ffff}')
    }
    if text.contains(forbidden) {
        std::borrow::Cow::Owned(text.chars().filter(|c| !forbidden(*c)).collect())
    } else {
        std::borrow::Cow::Borrowed(text)
    }
}

use serde::{Deserialize, Serialize};

/// 人が編集する対象のメタデータ。
///
/// `None` は「タグが無い」、`Some("")` は「空文字のタグがある」を意味し、**区別する**。
/// UI で欄を空にして保存した場合は `None`（＝タグを削除）として扱う。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EditableMetadata {
    pub title: Option<String>,
    pub comment: Option<String>,
    /// `None` = 未評価。`Some(1..=5)`。
    /// **書き込み時に `Some(0)` は生成しない** ── `RatingPercent` では 0 が未評価を
    /// 意味するため、★0 という状態はパーセント系に表現できない。
    /// 他アプリが書いた `xmp:Rating = 0` は読み取り時のみ受け入れる
    pub rating: Option<u8>,
}

/// 読み取り結果。
///
/// core は「どちらが新しいか」を判断できない（ファイル内にその情報が無い）。
/// 優先順位で 1 つ採ったうえで、**捨てた値があった事実だけを上へ渡す**。
#[derive(Debug, Clone, Default, Serialize)]
pub struct MetadataRead {
    pub metadata: EditableMetadata,
    /// 箇所ごとの値の食い違い。**載せるのはこれだけ** ── 空でないことを「保存すると揃う」の
    /// 判定に使うので、ほかの知らせは `unwritable` か `notices` に分ける
    pub warnings: Vec<String>,
    /// 保存しても必ず失敗すると、読んだ時点で分かる理由。あるときは `warnings` を空にする
    /// （「保存すると揃います」と矛盾するため）
    pub unwritable: Option<String>,
    /// 保存の後に伝えること（[`write_metadata`] の戻り値）。読んだだけなら空
    pub notices: Vec<String>,
}

/// ★ → パーセント（Microsoft 公式の変換表）
pub(crate) fn stars_to_percent(stars: u8) -> u16 {
    match stars {
        1 => 1,
        2 => 25,
        3 => 50,
        4 => 75,
        5 => 99,
        _ => 0,
    }
}

/// パーセント → ★。`None` は未評価
pub(crate) fn percent_to_stars(percent: u16) -> Option<u8> {
    match percent {
        0 => None,
        1..=12 => Some(1),
        13..=37 => Some(2),
        38..=62 => Some(3),
        63..=87 => Some(4),
        _ => Some(5),
    }
}

use crate::decode;
use anyhow::{Context, Result};
use img_parts::Bytes;
use img_parts::jpeg::Jpeg;
use little_exif::filetype::FileExtension;
use little_exif::metadata::Metadata;
use std::fs::File;
use std::io::{BufReader, Cursor};
use std::path::Path;

/// 1 箇所ぶんの候補。`&'static str` は利用者に見せる場所の名前
type Candidate = (&'static str, Option<String>);

/// 優先順位の高い順に並んだ候補から 1 つ採る。
/// **採らなかった側に別の値があれば警告に積む**（core は判断せず事実だけを上へ渡す）
fn pick(label: &str, candidates: Vec<Candidate>, warnings: &mut Vec<String>) -> Option<String> {
    let present: Vec<Candidate> = candidates
        .into_iter()
        .filter(|(_, v)| v.is_some())
        .collect();
    let (chosen_where, chosen) = present.first()?.clone();

    let others: Vec<String> = present
        .iter()
        .skip(1)
        .filter(|(_, value)| *value != chosen)
        .map(|(place, value)| format!("{} = 「{}」", place, value.as_deref().unwrap_or("")))
        .collect();

    if !others.is_empty() {
        warnings.push(format!(
            "{}に、他のアプリが書いた別の値があります（{} を採用。ほかに {}）。保存すると揃います",
            label,
            chosen_where,
            others.join(" / ")
        ));
    }
    chosen
}

/// 画像（JPEG・JPEG XL。中身で見分ける）から、人が編集する 3 項目を読む。
///
/// 箇所ごとに値が食い違っていた場合は優先順位で 1 つ採り、
/// 捨てた値の存在を `warnings` に積む（保存できない写真では積まず、理由を `unwritable` に入れる）。
pub fn read_metadata(path: &Path) -> Result<MetadataRead> {
    let unreadable = || format!("ファイルを読めません: {}", path.display());
    let raw = std::fs::read(path).with_context(unreadable)?;
    if decode::sniff_bytes(&raw) == decode::Format::Jxl {
        return jxl::read(Cursor::new(raw)).with_context(unreadable);
    }
    read_metadata_bytes(raw, path)
}

/// 読み込み済みのバイト列から同じ 3 項目を読む。`path` はエラーメッセージのためだけに使う。
///
/// **`read_metadata`（全体読み）と `read_metadata_header`（先頭だけ読む）の共通の下地。**
/// 解析の実装がここ 1 箇所にあるので、「読む量」を変えても Exif と XMP の
/// 優先順位・警告・trim 規則は変わらない。
///
/// バイト列が JPEG として妥当であることは呼び出し側の責任なので、
/// 外向けの入口にはしない（`read_metadata` か `read_metadata_fast` を使う）。
#[doc(hidden)]
pub fn read_metadata_bytes(raw: Vec<u8>, path: &Path) -> Result<MetadataRead> {
    let mut unwritable = None;

    let jpeg = Jpeg::from_bytes(Bytes::from(raw))
        .with_context(|| format!("JPEG として読めません: {}", path.display()))?;

    // Exif が無い画像でも読み取り自体は成立させる（全項目 None になるだけ）。
    // ただし**解析に失敗したことは黙らない** ── 書き込み側の `build` は同じ状況で
    // Err にするので、保存できない理由として渡す。
    //
    // 「Exif が無い」は壊れているのとは別で、理由にしない（本ツールが変換した JPEG は
    // Exif を持たない）。その区別は `exif::parse` が付ける。
    let exif_meta = exif::parse(&jpeg).unwrap_or_else(|error| {
        unwritable = Some(format!("Exif を解析できないため保存できません（{error}）"));
        Metadata::new()
    });
    let exif_side = exif::read(&exif_meta);

    // XMP も Exif と同じく、読めなくても読み取り自体は成立させる
    let xmp_side =
        match xmp::extract(&jpeg).and_then(|packet| xmp::read_for_edit(packet.as_deref())) {
            Ok(side) => side,
            Err(error) => {
                unwritable.get_or_insert(xmp_unwritable(&error));
                xmp::XmpSide::default()
            }
        };

    Ok(assemble(&exif_side, &xmp_side, unwritable))
}

/// XMP を読めず、書き込み側も同じ理由で中止する写真の `unwritable`
fn xmp_unwritable(error: &anyhow::Error) -> String {
    format!("XMP を解析できないため保存できません（{error:#}）")
}

/// 読めた値と書けない理由から [`MetadataRead`] を組み立てる。書けない写真では食い違いを載せない
fn assemble(
    exif_side: &exif::ExifSide,
    xmp_side: &xmp::XmpSide,
    unwritable: Option<String>,
) -> MetadataRead {
    let mut warnings = Vec::new();
    let metadata = resolve(exif_side, xmp_side, &mut warnings);
    if unwritable.is_some() {
        warnings.clear();
    }
    MetadataRead {
        metadata,
        warnings,
        unwritable,
        notices: Vec::new(),
    }
}

/// Exif と XMP の生の値から、優先順位で 3 項目を決める。捨てた値があれば `warnings` に積む
fn resolve(
    exif_side: &exif::ExifSide,
    xmp_side: &xmp::XmpSide,
    warnings: &mut Vec<String>,
) -> EditableMetadata {
    let title = pick(
        "タイトル",
        vec![
            ("XMP dc:title", xmp_side.title.clone()),
            ("Exif XPTitle", exif_side.title_xp.clone()),
            ("Exif ImageDescription", exif_side.title_description.clone()),
        ],
        warnings,
    );

    let comment = pick(
        "コメント",
        vec![
            ("XMP dc:description", xmp_side.description.clone()),
            ("Exif UserComment", exif_side.comment_user.clone()),
            ("Exif XPComment", exif_side.comment_xp.clone()),
        ],
        warnings,
    );

    // ★は型が違うので、いったん文字列に寄せてから同じ仕組みに通す
    let rating = pick(
        "レーティング",
        vec![
            ("XMP xmp:Rating", xmp_side.rating.map(|s| s.to_string())),
            (
                "Exif RatingPercent",
                exif_side
                    .rating_percent
                    .and_then(percent_to_stars)
                    .map(|s| s.to_string()),
            ),
            (
                "XMP MicrosoftPhoto:Rating",
                xmp_side
                    .ms_rating_percent
                    .and_then(percent_to_stars)
                    .map(|s| s.to_string()),
            ),
        ],
        warnings,
    )
    .and_then(|s| s.parse::<u8>().ok());

    EditableMetadata {
        title,
        comment,
        rating,
    }
}

/// 拡張子だけで、編集できる形式（JPEG・JPEG XL）かを見る。**中身は見ない** ──
/// ここは「読みに行くかどうか」の分岐であって、正しさの判定ではない
/// （読み方は中身で決める。JPEG の中身の検査は `header_bytes` の SOI 検査と `read_metadata` がやる）。
/// 拡張子の条件は `gui/src/security.rs` の `readable_editable_image` と同じ。
fn has_editable_extension(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| {
            ["jpg", "jpeg", "jxl"]
                .iter()
                .any(|editable| ext.eq_ignore_ascii_case(editable))
        })
}

/// JPEG の先頭（SOI〜SOS）だけから、人が編集する 3 項目を読む。
///
/// **解析の実装は一切変えない。** `read_metadata` と同じ [`read_metadata_bytes`] に、
/// APP1 だけを写したバイト列を渡す。Exif と XMP の優先順位・警告・trim 規則は
/// `docs/superpowers/specs/2026-08-18-metadata-editing-design.md` のまま。
///
/// 手書きのセグメント走査なので、歪んだ JPEG では `Err` になる。
/// **直接呼ばず [`read_metadata_fast`] を使うこと**（フォールバックがそこにある）。
pub fn read_metadata_header(path: &Path) -> Result<MetadataRead> {
    let raw = header::header_bytes(path, header::is_app1)
        .with_context(|| format!("JPEG の先頭を読めません: {}", path.display()))?;
    read_metadata_bytes(raw, path)
}

/// **読み取りの唯一の入口。★を読むところは全部これを使う。**
///
/// 呼び出し元は 3 つ ── `list_images`（グリッドの★）、`read_image_metadata`
/// （情報パネル）、`write_image_metadata` の読み戻し。**1 つでも外すと、
/// 「保存した直後だけ正しい★／フォルダーを開き直すと違う★」という、
/// 再現条件が「保存を挟んだかどうか」になる差が出る。**
///
/// | 段 | 動き |
/// |---|---|
/// | 1 | 拡張子が JPEG・JPEG XL でなければ `Ok`（全項目 `None`） |
/// | 2 | 中身が JPEG XL なら、ボックスの見出しと `xml ` の中身だけを読んで返す（3・4 へは進まない） |
/// | 3 | [`read_metadata_header`] で先頭だけ読む。`Ok` ならそれを返す |
/// | 4 | `Err` なら [`read_metadata`]（全体読み）へフォールバック |
///
/// **段 4 が要る理由**: 手書きの走査は「境界が 0xFF で始まっていない」等で `Err` を
/// 返すが、`read_metadata` は `img_parts` / `little_exif` にバイト列ごと渡すので
/// 多少歪んでいても APP1 に辿り着けば読める。フォールバックが無いと、
/// **いままで情報パネルで開けていた写真がエラートーストになる**（編集して保存する
/// 導線ごと塞がる）。落ちるのは歪んだファイルだけなので、性能は現行以上に悪くならない。
///
/// **段 1 は意図的に `read_metadata` と非対称**（`read_metadata` は JPEG でも JPEG XL でもなければ `Err`）。
/// ★の読み取りは一覧表示の副作用なので、PNG が混ざっているだけで一覧が失敗したり
/// 警告が出たりしてはいけない。段 1 に到達するのは `list_images` からの呼び出しだけで、
/// 情報パネル側は `security::readable_editable_image` が先に JPEG・JPEG XL 以外を弾く。
pub fn read_metadata_fast(path: &Path) -> Result<MetadataRead> {
    if !has_editable_extension(path) {
        return Ok(MetadataRead::default());
    }
    // 開けないファイルはここでは扱わず、下の全体読みに理由を言わせる
    if matches!(decode::sniff(path), Ok(decode::Format::Jxl)) {
        let unreadable = || format!("ファイルを読めません: {}", path.display());
        let file = File::open(path).with_context(unreadable)?;
        return jxl::read(BufReader::new(file)).with_context(unreadable);
    }
    match read_metadata_header(path) {
        Ok(read) => Ok(read),
        Err(_) => read_metadata(path),
    }
}

impl EditableMetadata {
    /// 保存の前に、**書き込み側が実際に落とすものを先に落とす。**
    /// 前後の空白と NUL、XML 1.0 が許さない文字、空文字、★0。
    ///
    /// ここを素の `trim()` にしてはならない。読み取り側（`exif::read` / `xmp::read`）は
    /// [`cleaned`] を通り、書き込み側（`exif::apply` / `xmp` の `properties_xml`）は
    /// [`without_xml_forbidden_chars`] を通る。両方を同じ順序で通しておかないと、
    /// `atomic::verify` に渡る期待値が「実際に保存されて読み戻される値」と食い違い、
    /// **制御文字や NUL を含む入力の保存が必ず失敗する。**
    ///
    /// 順序も逆にできない。`cleaned` を先に通すと `"\u{01}"` のような入力が
    /// `Some("")` として残り、「空欄ならタグごと消す」規則が XMP 側で破れる
    /// （`exif::apply` は「フィルタ → 空判定」の順）。
    ///
    /// trim が要るのは、XMP の要素テキストが整形の改行・インデントを含むため。
    /// コメント欄は複数行入力なので、末尾改行は例外ではなく常用入力である。
    ///
    /// 空文字と★0 を `None` に寄せるのは、どちらも書き込みがタグ削除として扱い、
    /// 読み戻すと `None` が返るため。
    pub fn normalized(&self) -> EditableMetadata {
        fn tidy(text: &Option<String>) -> Option<String> {
            cleaned(&without_xml_forbidden_chars(text.as_deref()?))
        }
        EditableMetadata {
            title: tidy(&self.title),
            comment: tidy(&self.comment),
            rating: self.rating.filter(|stars| (1..=5).contains(stars)),
        }
    }
}

/// 画像のメタデータセグメントだけを差し替える。**画素は再エンコードしない。**
///
/// JPEG XL（中身で見分ける）は `xml ` ボックスだけを差し替える（無ければ足す）。`Exif` ボックスを
/// 含むほかのボックスは変えない。書けない形（`jbrd` を持つなど）は理由を付けて Err にする。
///
/// `little_exif` は `unwrap()` が多数残っており、壊れた Exif で panic しうる既知の
/// issue（#77）がある。core が panic するとアプリごと落ちるため `catch_unwind` で包む。
///
/// **既定の panic hook が stderr にメッセージを出す点だけは「core は `eprintln!` しない」
/// から外れる。** hook を差し替えるとプロセス全体（rayon のワーカーを含む）に効いてしまい、
/// 本物のバグの手掛かりを消す。panic は routine な事象ではないので、そちらを避けた。
///
/// **どの失敗経路でも元ファイルは 1 バイトも変わらない**（置き換えは検証を通ったあとの
/// `rename` だけで起き、それが最後の操作である）。その事実を利用者に伝えるのは
/// ここの責務 ── 下位の `bail!`（`xmp::patch` の「書き込み先が無い」等）は
/// 原因しか語らないので、文脈をここで 1 度だけ足す。
///
/// **`Ok` の中身は保存を止めない知らせ**（MakerNote の位置の変化、IPTC に残った別の値）。
/// 出すか捨てるかは呼び出し側（境界）が決める。
///
/// 3 項目とも `values` の値で書く。読んでから時間の空く編集画面では [`write_metadata_since`] を使う。
pub fn write_metadata(path: &Path, values: &EditableMetadata) -> Result<Vec<String>> {
    write_guarded(path, None, values)
}

/// [`write_metadata`] と同じだが、**`baseline`（編集を始めた時に読んだ値）から変えた項目だけ**を書く。
///
/// 変えていない項目は、いまファイルにある値を残す ── 開いた後にほかのアプリが付けた★や
/// コメントを、古い値で上書きしないため。同じ項目を両方が変えていたら `values` を採り、
/// 置き換えたことを戻り値で知らせる。
pub fn write_metadata_since(
    path: &Path,
    baseline: &EditableMetadata,
    values: &EditableMetadata,
) -> Result<Vec<String>> {
    write_guarded(path, Some(baseline), values)
}

fn write_guarded(
    path: &Path,
    baseline: Option<&EditableMetadata>,
    values: &EditableMetadata,
) -> Result<Vec<String>> {
    let values = values.normalized();
    let baseline = baseline.map(EditableMetadata::normalized);
    let write = || write_inner(path, baseline.as_ref(), &values);
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(write))
        .unwrap_or_else(|_| Err(anyhow::anyhow!("書き込み処理が異常終了しました")))
        .with_context(|| {
            format!(
                "メタデータを保存できませんでした（元ファイルは変更していません）: {}",
                path.display()
            )
        })
}

fn write_inner(
    path: &Path,
    baseline: Option<&EditableMetadata>,
    values: &EditableMetadata,
) -> Result<Vec<String>> {
    let original =
        std::fs::read(path).with_context(|| format!("ファイルを読めません: {}", path.display()))?;
    let is_jxl = decode::sniff_bytes(&original) == decode::Format::Jxl;
    // **比べる相手は、これから差し替えるのと同じバイト列。** 別に読み直すと、その間の変更を見落とす
    let (values, replaced) = match baseline {
        Some(baseline) => {
            let current = if is_jxl {
                jxl::read(Cursor::new(&original))?
            } else {
                read_metadata_bytes(original.clone(), path)?
            };
            merge(baseline, &current.metadata.normalized(), values)
        }
        None => (values.clone(), Vec::new()),
    };
    let patched = if is_jxl {
        jxl::build(&original, &values)?
    } else {
        build(&original, &values)?
    };
    let mut notices = atomic::replace_verified(path, &original, patched, &values)?;
    notices.extend(replaced);
    if !is_jxl {
        notices.extend(iptc::leftover(&original, &values));
    }
    Ok(notices)
}

/// 項目ごとに、`baseline` から変えていれば `wanted`、変えていなければ `current` を採る。
/// 引数はどれも正規化済みであること。2 つ目は、`current` の新しい値を置き換えた項目の知らせ
fn merge(
    baseline: &EditableMetadata,
    current: &EditableMetadata,
    wanted: &EditableMetadata,
) -> (EditableMetadata, Vec<String>) {
    fn field<T: Clone + PartialEq>(
        label: &str,
        [baseline, current, wanted]: [&Option<T>; 3],
        show: impl Fn(&T) -> String,
        notices: &mut Vec<String>,
    ) -> Option<T> {
        if wanted == baseline {
            return current.clone();
        }
        if current != baseline && current != wanted {
            let lost = current.as_ref().map_or("空欄".to_string(), show);
            notices.push(format!(
                "保存しました。ただし{label}は、写真を開いた後にほかのアプリが変えていたため、入力した値で置き換えました（ほかのアプリの値: {lost}）"
            ));
        }
        wanted.clone()
    }
    let quoted = |text: &String| format!("「{text}」");
    let mut notices = Vec::new();
    let merged = EditableMetadata {
        title: field(
            "タイトル",
            [&baseline.title, &current.title, &wanted.title],
            quoted,
            &mut notices,
        ),
        comment: field(
            "コメント",
            [&baseline.comment, &current.comment, &wanted.comment],
            quoted,
            &mut notices,
        ),
        rating: field(
            "レーティング",
            [&baseline.rating, &current.rating, &wanted.rating],
            |stars| format!("★{stars}"),
            &mut notices,
        ),
    };
    (merged, notices)
}

/// JPEG のメタデータを差し替えたバイト列を作る。**ファイルには触らない。**
///
/// XMP パケットは **`little_exif` を通す前の原本から**取り出す。順序を逆にすると、
/// EXIF の書き込みが XMP セグメントに何をするかに依存してしまう。
fn build(original: &[u8], values: &EditableMetadata) -> Result<Vec<u8>> {
    // 写真 1 枚が数十 MB になりうる。ここで作る原本の複製は `buffer`（Exif の
    // 書き込み先を兼ねる）と `jpeg` の 2 つで、戻り値の `to_vec` がもう 1 つ足す
    let mut buffer = original.to_vec();
    let jpeg = Jpeg::from_bytes(Bytes::from(original.to_vec())).context("JPEG として読めません")?;
    let packet = match xmp::extract(&jpeg)
        .context("既存の XMP を読めないため書き込みを中止しました")?
    {
        Some(existing) => xmp::patch(&existing, values)?,
        None => xmp::new_packet(values),
    };

    // **既存 Exif の解析に失敗したら、そこで止める。**
    // 空の Metadata から書き直すと little_exif は既存の Exif APP1 を丸ごと落とし、
    // MakerNote も GPS もサムネイルも消えた「本ツールの 3 タグだけの Exif」になる。
    // `atomic::verify` の `preserve::check` もこの結果を拒否する（書き込み前の全フィールドが
    // 失われるか、書き直した Exif を kamadak-exif が読めない）が、ここで止めた方が
    // 理由（「解析できない」）が正確に伝わる。**二重にあるのは意図的**:
    // ここは little_exif が読めない場合、`preserve` は kamadak-exif で比べた結果を受け持つ。
    // Exif をそもそも持たない画像では空の Metadata が返り、新しく作る。
    let mut meta = exif::parse(&jpeg).map_err(|error| {
        anyhow::anyhow!("既存の Exif を解析できないため書き込みを中止しました: {error}")
    })?;
    exif::apply(&mut meta, values);
    // little_exif は APP1 の長さを 16bit に切り詰めて書くので、超えると壊れた JPEG ができる
    // （後段の検証が止めるが、理由が「画素データが変化した」などになって伝わらない）
    let exif_len = meta.encode().context("Exif を組み立てられません")?.len();
    if exif_len > crate::output_exif::MAX_EXIF_TIFF_LEN {
        anyhow::bail!(
            "Exif が大きすぎて JPEG に入らないため書き込みを中止しました（{exif_len} バイト、上限 {} バイト）。コメントを短くすると保存できることがあります",
            crate::output_exif::MAX_EXIF_TIFF_LEN
        );
    }
    meta.write_to_vec(&mut buffer, FileExtension::JPEG)
        .context("Exif を書き込めません")?;

    let mut written =
        Jpeg::from_bytes(Bytes::from(buffer)).context("書き込み後の JPEG を読めません")?;
    xmp::install(&mut written, &packet)?;
    Ok(written.encoder().bytes().to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn fixture(name: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures")
            .join(name)
    }

    /// テンポラリに複製して返す。元のフィクスチャは書き換えない
    fn scratch(name: &str) -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(name);
        std::fs::copy(fixture(name), &path).unwrap();
        (dir, path)
    }

    #[test]
    fn reading_a_file_without_any_editable_metadata_yields_none() {
        let (_dir, path) = scratch("exif-only.jpg");

        // 前提条件: exif-only.jpg は実際に Exif を持ち、`Metadata::new_from_vec` は
        // 実データに対して解析を試みている。warnings が空なのは「解析対象が無いから」
        // ではないことを、独立実装（kamadak-exif ベースの `read_exif_info`）で裏付ける
        let exif_info = crate::read_exif_info(&path).unwrap();
        assert!(
            exif_info.camera_make.is_some() && exif_info.camera_model.is_some(),
            "前提条件が崩れている: exif-only.jpg から撮影情報が読めなかった"
        );

        let read = read_metadata(&path).unwrap();
        assert_eq!(read.metadata, EditableMetadata::default());
        assert!(read.warnings.is_empty());
    }

    /// Microsoft 公式の変換表（spec §レーティングの値変換）。
    /// 1 が 1% なのは 20% ではない ── ここを等間隔にすると Windows 側の★が 1 つずれる
    #[test]
    fn stars_map_to_the_microsoft_percent_table() {
        assert_eq!(stars_to_percent(1), 1);
        assert_eq!(stars_to_percent(2), 25);
        assert_eq!(stars_to_percent(3), 50);
        assert_eq!(stars_to_percent(4), 75);
        assert_eq!(stars_to_percent(5), 99);
    }

    #[test]
    fn percent_maps_back_through_the_official_ranges() {
        assert_eq!(percent_to_stars(0), None, "0 は未評価であって★0 ではない");
        for (percent, stars) in [
            (1, 1),
            (12, 1),
            (13, 2),
            (37, 2),
            (38, 3),
            (62, 3),
            (63, 4),
            (87, 4),
            (88, 5),
            (99, 5),
        ] {
            assert_eq!(percent_to_stars(percent), Some(stars), "{}%", percent);
        }
    }

    /// 他アプリが範囲外を書いていても落ちない
    #[test]
    fn out_of_range_percent_clamps_to_five_stars() {
        assert_eq!(percent_to_stars(100), Some(5));
        assert_eq!(percent_to_stars(65535), Some(5));
    }

    /// XML 1.0 が許さない制御文字は落ち、TAB/LF/CR と通常の文字は残る
    #[test]
    fn forbidden_control_characters_are_removed_but_tab_lf_cr_survive() {
        assert_eq!(
            without_xml_forbidden_chars("a\u{0b}b\u{0c}c\u{0}d\u{7}e"),
            "abcde"
        );
        // XML 1.0 の Char 生成規則は U+FFFE / U+FFFF も除外する
        assert_eq!(without_xml_forbidden_chars("a\u{fffe}b\u{ffff}c"), "abc");
        assert_eq!(without_xml_forbidden_chars("a\tb\nc\rd"), "a\tb\nc\rd");
        // C1 制御文字と DEL は XML 1.0 で合法。落とさない
        assert_eq!(
            without_xml_forbidden_chars("a\u{7f}b\u{85}c"),
            "a\u{7f}b\u{85}c"
        );
        // 落とすものが無ければ借用のまま（余計な確保をしない）
        assert!(matches!(
            without_xml_forbidden_chars("港"),
            std::borrow::Cow::Borrowed(_)
        ));
    }

    /// 往復して同じ★に戻ること。表を片方だけ直した事故を捕まえる
    #[test]
    fn stars_survive_a_round_trip_through_percent() {
        for stars in 1..=5u8 {
            assert_eq!(percent_to_stars(stars_to_percent(stars)), Some(stars));
        }
    }

    // --- Task 9: 書き込み ---------------------------------------------------

    /// EXIF 側・XMP 側の生の読み取り結果。**`read_metadata` は優先順位で 1 つに畳むので、
    /// 「両方に書けているか」の前提条件はこちらで確かめる**
    fn sides(path: &std::path::Path) -> (exif::ExifSide, xmp::XmpSide) {
        let raw = std::fs::read(path).unwrap();
        let meta = Metadata::new_from_vec(&raw, FileExtension::JPEG).unwrap();
        let jpeg = Jpeg::from_bytes(Bytes::from(raw)).unwrap();
        let packet = xmp::extract(&jpeg)
            .unwrap()
            .expect("XMP パケットが書かれていない");
        (exif::read(&meta), xmp::read(&packet).unwrap())
    }

    /// **末尾改行つきのコメントが保存できること。**
    /// 読み取り側が trim するので、書き込み側も trim しないと読み戻し検証が必ず落ちる
    #[test]
    fn a_comment_with_a_trailing_newline_survives_a_save() {
        let (_dir, path) = scratch("exif-only.jpg");
        write_metadata(
            &path,
            &EditableMetadata {
                comment: Some("順光。もう少し寄れた\n".into()),
                ..Default::default()
            },
        )
        .unwrap();
        let read = read_metadata(&path).unwrap();
        assert_eq!(
            read.metadata.comment.as_deref(),
            Some("順光。もう少し寄れた")
        );

        // 前提条件: コメントが EXIF 側と XMP 側の**両方**に載っていること。
        // 片側にしか無ければ候補が 1 つしか無く、食い違い警告は出ようが無い
        let (exif_side, xmp_side) = sides(&path);
        assert_eq!(
            exif_side.comment_user.as_deref(),
            Some("順光。もう少し寄れた")
        );
        assert_eq!(
            exif_side.comment_xp.as_deref(),
            Some("順光。もう少し寄れた")
        );
        assert_eq!(
            xmp_side.description.as_deref(),
            Some("順光。もう少し寄れた")
        );

        assert!(
            read.warnings.is_empty(),
            "trim の非対称で食い違い警告が出てはいけない: {:?}",
            read.warnings
        );
    }

    #[test]
    fn normalizing_trims_and_folds_empty_strings_and_zero_stars_into_none() {
        let normalized = EditableMetadata {
            title: Some("   ".into()),
            comment: Some(" 残る\n".into()),
            rating: Some(0),
        }
        .normalized();
        assert_eq!(normalized.title, None, "空白だけの欄はタグごと消す");
        assert_eq!(normalized.comment.as_deref(), Some("残る"));
        assert_eq!(normalized.rating, None);
    }

    /// **`normalized()` は書き込み側と同じ文字の落とし方をすること。**
    /// ここが素の `trim()` だと、読み戻し検証に渡す期待値が実際に保存される値と
    /// 食い違い、制御文字や NUL を含む入力の保存が必ず失敗する
    #[test]
    fn normalizing_drops_the_characters_that_the_writers_drop() {
        let normalized = EditableMetadata {
            title: Some("夕暮れ\u{0b}の港\u{0}".into()),
            comment: Some("\u{01}".into()),
            rating: None,
        }
        .normalized();
        assert_eq!(normalized.title.as_deref(), Some("夕暮れの港"));
        assert_eq!(
            normalized.comment, None,
            "落とした結果が空なら欄ごと消す（EXIF 側の「フィルタ → 空判定」と同じ順序）"
        );
    }

    /// XML が許さない文字や NUL を含む入力でも保存できること。
    /// **NUL は `to_ucs2le_nul` がそのまま埋め込み `from_ucs2le_nul` がそこで切り詰めるため、
    /// 落とさずに書くと読み戻しが必ず短くなる**
    #[test]
    fn a_value_with_forbidden_characters_still_saves() {
        let (_dir, path) = scratch("exif-only.jpg");
        write_metadata(
            &path,
            &EditableMetadata {
                title: Some("夕暮れ\u{0b}の港".into()),
                comment: Some("順光\u{0}。もう少し寄れた".into()),
                rating: Some(4),
            },
        )
        .unwrap();
        let read = read_metadata(&path).unwrap();
        assert_eq!(read.metadata.title.as_deref(), Some("夕暮れの港"));
        assert_eq!(
            read.metadata.comment.as_deref(),
            Some("順光。もう少し寄れた")
        );
    }

    /// 優先順位は XMP が先頭。業界標準であり MWG も digiKam も Lightroom もそこを見る
    #[test]
    fn xmp_wins_over_exif_and_the_discarded_value_becomes_a_warning() {
        let (_dir, path) = scratch("exif-only.jpg");

        // EXIF だけに古い値を入れる
        write_metadata(
            &path,
            &EditableMetadata {
                title: Some("old".into()),
                comment: Some("old comment".into()),
                rating: Some(2),
            },
        )
        .unwrap();
        // 前提条件: いま食い違いは無い
        assert!(read_metadata(&path).unwrap().warnings.is_empty());

        // XMP 側だけを別の値に書き換える（他アプリが編集した状況を作る）
        overwrite_xmp_only(
            &path,
            &EditableMetadata {
                title: Some("new".into()),
                comment: Some("new comment".into()),
                rating: Some(5),
            },
        );

        let read = read_metadata(&path).unwrap();
        assert_eq!(read.metadata.title.as_deref(), Some("new"));
        assert_eq!(read.metadata.comment.as_deref(), Some("new comment"));
        assert_eq!(read.metadata.rating, Some(5));
        assert_eq!(
            read.warnings.len(),
            3,
            "3 項目それぞれに警告が出る: {:?}",
            read.warnings
        );
        assert!(
            read.warnings.iter().any(|w| w.contains("old")),
            "捨てた値を文面に含める: {:?}",
            read.warnings
        );
    }

    /// 値が一致していれば警告は出ない。**保存すれば全箇所が揃うので警告は自然に消える**
    #[test]
    fn matching_values_produce_no_warning() {
        let (_dir, path) = scratch("exif-only.jpg");
        write_metadata(
            &path,
            &EditableMetadata {
                title: Some("同じ".into()),
                comment: Some("同じ".into()),
                rating: Some(3),
            },
        )
        .unwrap();

        // 前提条件: EXIF 側と XMP 側の**両方**に値が入っていること。片側にしか
        // 書けていなければ `pick` の候補が 1 つだけになり、警告が出ないのは当たり前になる
        let (exif_side, xmp_side) = sides(&path);
        assert_eq!(exif_side.title_xp.as_deref(), Some("同じ"));
        assert_eq!(exif_side.comment_user.as_deref(), Some("同じ"));
        assert_eq!(exif_side.rating_percent, Some(stars_to_percent(3)));
        assert_eq!(xmp_side.title.as_deref(), Some("同じ"));
        assert_eq!(xmp_side.description.as_deref(), Some("同じ"));
        assert_eq!(xmp_side.rating, Some(3));

        assert!(read_metadata(&path).unwrap().warnings.is_empty());
    }

    /// **★の全5段階で、往復（`stars_to_percent` → `percent_to_stars`）が誤発火を
    /// 起こさないこと。** `matching_values_produce_no_warning` は★3しか見ておらず、
    /// 特定の段階（例: 端数が生じる percent）でだけ丸めが非対称になる回帰は見逃す。
    /// `atomic::verify` に足した食い違い警告 gate（K2）は、この非対称を実際の書き込みで
    /// 誤検知する形で顕在化するので、5段階すべてを実際に保存して確かめる
    #[test]
    fn every_star_rating_round_trips_without_warnings() {
        for stars in 1..=5u8 {
            let (_dir, path) = scratch("exif-only.jpg");
            write_metadata(
                &path,
                &EditableMetadata {
                    rating: Some(stars),
                    ..Default::default()
                },
            )
            .unwrap();

            // 前提条件: EXIF 側（MicrosoftPhoto:Rating の percent）と XMP 側
            // （xmp:Rating の★そのもの）の両方に実際に値が入っていること
            let (exif_side, xmp_side) = sides(&path);
            assert_eq!(
                exif_side.rating_percent,
                Some(stars_to_percent(stars)),
                "★{stars}"
            );
            assert_eq!(xmp_side.rating, Some(stars), "★{stars}");

            let read = read_metadata(&path).unwrap();
            assert_eq!(read.metadata.rating, Some(stars), "★{stars}");
            assert!(
                read.warnings.is_empty(),
                "★{stars}: 誤発火した警告 {:?}",
                read.warnings
            );
        }
    }

    /// XMP 側だけを差し替えるテスト用ヘルパー。
    /// `write_metadata` は両方に書くので、食い違いは作れない
    fn overwrite_xmp_only(path: &std::path::Path, values: &EditableMetadata) {
        let bytes = std::fs::read(path).unwrap();
        let mut jpeg = Jpeg::from_bytes(Bytes::from(bytes)).unwrap();
        let packet = match xmp::extract(&jpeg).unwrap() {
            Some(existing) => xmp::patch(&existing, values).unwrap(),
            None => xmp::new_packet(values),
        };
        xmp::install(&mut jpeg, &packet).unwrap();
        std::fs::write(path, jpeg.encoder().bytes()).unwrap();
    }

    /// **ピクセル不変は設計の必須条件。** 回帰したら即座に落ちること
    #[test]
    fn writing_metadata_does_not_touch_a_single_pixel_byte() {
        let (_dir, path) = scratch("exif-only.jpg");
        let before = std::fs::read(&path).unwrap();
        let before_scan = before[atomic::scan_offset(&before).unwrap()..].to_vec();

        write_metadata(
            &path,
            &EditableMetadata {
                title: Some("夕暮れの港".into()),
                comment: Some("順光。もう少し寄れた".into()),
                rating: Some(4),
            },
        )
        .unwrap();

        let after = std::fs::read(&path).unwrap();
        // 前提条件: 書き込みでファイル自体は変わっていること（無変更なら不変は自明）
        assert_ne!(after, before, "メタデータが書かれていない");
        assert_eq!(
            after[atomic::scan_offset(&after).unwrap()..],
            before_scan[..]
        );
    }

    #[test]
    fn writing_metadata_round_trips_japanese() {
        let (_dir, path) = scratch("exif-only.jpg");
        let values = EditableMetadata {
            title: Some("夕暮れの港".into()),
            comment: Some("順光。もう少し寄れた".into()),
            rating: Some(4),
        };
        write_metadata(&path, &values).unwrap();
        assert_eq!(read_metadata(&path).unwrap().metadata, values);
    }

    /// 既存の XMP を持つ画像でも、**本ツールの 4 プロパティ以外は 1 文字も変えない**。
    /// 削除して作り直す実装なら Lightroom の現像設定が消える
    #[test]
    fn writing_metadata_keeps_other_namespaces_and_pixels_in_a_lightroom_file() {
        let (_dir, path) = scratch("lightroom-xmp.jpg");
        let before = std::fs::read(&path).unwrap();
        let before_scan = before[atomic::scan_offset(&before).unwrap()..].to_vec();
        // 前提条件: このフィクスチャは実際に crs: のデータを持っている
        let before_packet = xmp::extract(&Jpeg::from_bytes(Bytes::from(before.clone())).unwrap())
            .unwrap()
            .unwrap();
        assert!(
            before_packet.contains("crs:Exposure2012"),
            "前提条件が崩れている"
        );

        write_metadata(
            &path,
            &EditableMetadata {
                title: Some("夕暮れの港".into()),
                rating: Some(5),
                ..Default::default()
            },
        )
        .unwrap();

        let after = std::fs::read(&path).unwrap();
        assert_eq!(
            after[atomic::scan_offset(&after).unwrap()..],
            before_scan[..]
        );
        let after_packet = xmp::extract(&Jpeg::from_bytes(Bytes::from(after)).unwrap())
            .unwrap()
            .unwrap();
        assert!(
            after_packet.contains("crs:Exposure2012"),
            "現像設定が消えた"
        );
        assert!(after_packet.contains(r#"crs:RawFileName="DSC05240.ARW""#));
        let read = read_metadata(&path).unwrap();
        assert_eq!(read.metadata.title.as_deref(), Some("夕暮れの港"));
        assert_eq!(read.metadata.rating, Some(5));
    }

    /// 既存の XMP APP1 の `</x:xmpmeta>` の直前に `insert` を差し込む
    fn corrupt_xmp(path: &std::path::Path, insert: &[u8]) {
        let bytes = std::fs::read(path).unwrap();
        let mut jpeg = Jpeg::from_bytes(Bytes::from(bytes)).unwrap();
        let segment = jpeg
            .segments_mut()
            .iter_mut()
            .find(|s| {
                s.marker() == img_parts::jpeg::markers::APP1
                    && s.contents().starts_with(xmp::XMP_ID)
            })
            .expect("前提条件が崩れている: XMP APP1 が無い");
        let mut contents = segment.contents().to_vec();
        let at = contents
            .windows(b"</x:xmpmeta>".len())
            .position(|w| w == b"</x:xmpmeta>")
            .expect("前提条件が崩れている: </x:xmpmeta> が無い");
        contents.splice(at..at, insert.iter().copied());
        *segment = img_parts::jpeg::JpegSegment::new_with_contents(
            img_parts::jpeg::markers::APP1,
            Bytes::from(contents),
        );
        std::fs::write(path, jpeg.encoder().bytes()).unwrap();
    }

    /// **読めない XMP を「XMP が無い」と取り違えて作り直してはならない。**
    /// 作り直すと Lightroom の現像設定（`crs:`）が警告も無く全部消える。
    /// Latin-1 の `é`（0xE9）を 1 バイト含むだけで UTF-8 として読めなくなる
    #[test]
    fn writing_over_an_undecodable_xmp_fails_and_leaves_the_file_untouched() {
        let (_dir, path) = scratch("lightroom-xmp.jpg");
        corrupt_xmp(&path, b"<!-- caf\xe9 -->");
        let before = std::fs::read(&path).unwrap();
        // 前提条件: 失われうるデータが実際にある
        assert!(
            before
                .windows(b"crs:Exposure2012".len())
                .any(|w| w == b"crs:Exposure2012"),
            "前提条件が崩れている"
        );

        let result = write_metadata(
            &path,
            &EditableMetadata {
                title: Some("夕暮れの港".into()),
                ..Default::default()
            },
        );

        assert!(result.is_err(), "読めない XMP の上に保存できてしまった");
        assert_eq!(std::fs::read(&path).unwrap(), before, "ファイルが変わった");
    }

    /// 読めない XMP があっても**読み取りは成立させ、黙らない**（Exif が壊れている時と同じ扱い）。
    /// Exif 側の値はそのまま読める
    #[test]
    fn reading_an_unreadable_xmp_says_why_it_cannot_be_saved_and_keeps_the_exif_side() {
        for (label, insert) in [
            ("UTF-8 として不正", &b"<!-- caf\xe9 -->"[..]),
            ("XML として非整形式", &b"<broken>"[..]),
        ] {
            let (_dir, path) = scratch("lightroom-xmp.jpg");
            write_metadata(
                &path,
                &EditableMetadata {
                    title: Some("夕暮れの港".into()),
                    rating: Some(3),
                    ..Default::default()
                },
            )
            .unwrap();
            corrupt_xmp(&path, insert);

            let read = read_metadata(&path)
                .unwrap_or_else(|e| panic!("{label}: 読み取り全体が失敗した: {e:#}"));

            assert_eq!(
                read.metadata.title.as_deref(),
                Some("夕暮れの港"),
                "{label}"
            );
            assert_eq!(read.metadata.rating, Some(3), "{label}");
            assert!(
                read.unwritable.as_deref().is_some_and(
                    |reason| reason.starts_with("XMP を解析できないため保存できません")
                ),
                "{label}: 保存できない理由が出ない {:?}",
                read.unwritable
            );
            assert!(read.warnings.is_empty(), "{label}: {:?}", read.warnings);
        }
    }

    /// 除外（`xmp:Rating="-1"`）の付いた写真に題だけを保存しても、除外が残り、
    /// 保存後の読み戻し検証（食い違い警告を含む）も通ること
    #[test]
    fn saving_a_title_keeps_a_rejection_set_by_another_app() {
        let (_dir, path) = scratch("exif-only.jpg");
        let bytes = std::fs::read(&path).unwrap();
        let mut jpeg = Jpeg::from_bytes(Bytes::from(bytes)).unwrap();
        xmp::install(
            &mut jpeg,
            r#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"><rdf:Description rdf:about="" xmlns:xmp="http://ns.adobe.com/xap/1.0/" xmp:Rating="-1"/></rdf:RDF></x:xmpmeta>"#,
        )
        .unwrap();
        std::fs::write(&path, jpeg.encoder().bytes()).unwrap();
        assert!(sides(&path).1.rejected, "前提条件: 除外が付いている");

        let warnings = write_metadata(
            &path,
            &EditableMetadata {
                title: Some("夕暮れの港".into()),
                ..Default::default()
            },
        )
        .unwrap();

        assert!(warnings.is_empty(), "{warnings:?}");
        assert!(sides(&path).1.rejected, "除外が消えた");
        let read = read_metadata(&path).unwrap();
        assert_eq!(read.metadata.title.as_deref(), Some("夕暮れの港"));
        assert_eq!(read.metadata.rating, None);
    }

    /// 一時ファイルが残らないこと。残ると次回の書き込みで衝突しうる
    #[test]
    fn writing_metadata_leaves_no_temporary_file_behind() {
        let (dir, path) = scratch("exif-only.jpg");
        write_metadata(
            &path,
            &EditableMetadata {
                rating: Some(1),
                ..Default::default()
            },
        )
        .unwrap();
        // 前提条件: 書き込み自体は成立している（何もしていないなら残骸が無いのは自明）
        assert_eq!(read_metadata(&path).unwrap().metadata.rating, Some(1));

        let leftovers: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|name| name.contains("picture-tool.tmp"))
            .collect();
        assert!(leftovers.is_empty(), "残骸: {:?}", leftovers);
        // 名前の付け方を変えても検知できるよう、フォルダーの中身そのものを見る
        assert_eq!(entries(dir.path()), vec!["exif-only.jpg".to_string()]);
    }

    /// 書き込めない対象では**元ファイルを 1 バイトも変えずに** Err で戻ること
    #[test]
    fn a_non_jpeg_fails_without_modifying_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("broken.jpg");
        std::fs::write(&path, b"not a jpeg at all").unwrap();

        let error = write_metadata(
            &path,
            &EditableMetadata {
                rating: Some(3),
                ..Default::default()
            },
        )
        .unwrap_err();
        // 前提条件: JPEG として読めなかったことが失敗の理由である
        // （別の理由で早々に落ちていると「無変更」は自明に通ってしまう）
        assert!(
            format!("{error:#}").contains("JPEG として読めません"),
            "{error:#}"
        );
        assert_eq!(std::fs::read(&path).unwrap(), b"not a jpeg at all");
        assert_eq!(entries(dir.path()), vec!["broken.jpg".to_string()]);
    }

    /// `xmp::patch` が「書き込み先の `rdf:Description` が無い」で失敗したとき、
    /// **元ファイルが無傷であることが利用者に伝わる**こと
    #[test]
    fn a_packet_without_a_description_fails_and_says_the_original_is_untouched() {
        let (dir, path) = scratch("exif-only.jpg");
        let bytes = std::fs::read(&path).unwrap();
        let mut jpeg = Jpeg::from_bytes(Bytes::from(bytes)).unwrap();
        xmp::install(
            &mut jpeg,
            r#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><nothing-to-patch/></x:xmpmeta>"#,
        )
        .unwrap();
        std::fs::write(&path, jpeg.encoder().bytes()).unwrap();
        let before = std::fs::read(&path).unwrap();
        // 前提条件: 差し込み先の無いパケットが実際に据え付けられている
        assert!(
            xmp::extract(&Jpeg::from_bytes(Bytes::from(before.clone())).unwrap())
                .unwrap()
                .is_some(),
            "前提条件が崩れている: XMP パケットが入っていない"
        );

        let error = write_metadata(
            &path,
            &EditableMetadata {
                rating: Some(3),
                ..Default::default()
            },
        )
        .unwrap_err();
        assert!(
            format!("{error:#}").contains("元ファイルは変更していません"),
            "{error:#}"
        );
        assert_eq!(std::fs::read(&path).unwrap(), before);
        assert_eq!(entries(dir.path()), vec!["exif-only.jpg".to_string()]);
    }

    /// フォルダーの中身を名前順に並べて返す
    fn entries(dir: &std::path::Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    /// **JPEG については `read_metadata_fast` と `read_metadata` の結果は常に一致する。**
    ///
    /// 先頭経路が成功すれば同じ `read_metadata_bytes` に同じ APP1 を渡しており、
    /// 失敗すれば `read_metadata` そのものを呼ぶので、構成上そうなる。
    #[test]
    fn fast_and_full_reads_agree_on_jpeg() {
        let (_dir, path) = scratch("lightroom-xmp.jpg");
        write_metadata(
            &path,
            &EditableMetadata {
                title: Some("夕暮れの港".to_string()),
                comment: Some("テスト".to_string()),
                rating: Some(4),
            },
        )
        .unwrap();

        let full = read_metadata(&path).unwrap();
        // 前提条件: 比較対象が default でないこと。両方 default なら
        // `read_metadata_fast` が中身を読まずに Ok(None) を返しても一致してしまう
        assert_eq!(full.metadata.rating, Some(4), "前提条件が崩れている");
        assert_eq!(full.metadata.title.as_deref(), Some("夕暮れの港"));

        assert_eq!(read_metadata_fast(&path).unwrap().metadata, full.metadata);
    }

    /// 既存 fixture 2 つでも一致する（片方は Exif のみ、片方は XMP 付き）
    #[test]
    fn fast_and_full_reads_agree_on_the_fixtures() {
        for name in ["exif-only.jpg", "lightroom-xmp.jpg"] {
            let path = fixture(name);
            assert_eq!(
                read_metadata_fast(&path).unwrap().metadata,
                read_metadata(&path).unwrap().metadata,
                "{name} で食い違った"
            );
        }
    }

    /// **フォールバックが効くこと。**
    ///
    /// 前提条件として `read_metadata_header` 単体が `Err` になることを先に assert する ──
    /// 入力が実は歪んでいなければ、フォールバックを消しても緑のままになる。
    #[test]
    fn a_jpeg_the_header_scan_cannot_parse_falls_back_to_the_full_read() {
        let (_dir, path) = scratch("lightroom-xmp.jpg");
        // **読める中身を先に入れる。** 空の写真で比べると、フォールバックを消して
        // Err を握り潰す実装でも「両方 default」で一致してしまう
        write_metadata(
            &path,
            &EditableMetadata {
                rating: Some(4),
                ..Default::default()
            },
        )
        .unwrap();

        // SOI の直後にゴミを 2 バイト差し込み、セグメント境界を壊す。
        // `img_parts` は APP1 に辿り着けるが、手書きの走査は 0xFF を期待して落ちる
        // （この非対称は実測で確認済み。計画の Task 2 の実験ログ参照）
        let mut raw = std::fs::read(&path).unwrap();
        raw.splice(2..2, [0x00, 0x00]);
        std::fs::write(&path, &raw).unwrap();

        // 前提条件 1: 先頭だけの走査は失敗する
        assert!(
            read_metadata_header(&path).is_err(),
            "前提条件が崩れている: 壊したはずの JPEG を先頭走査が読めてしまった"
        );
        // 前提条件 2: 全体読みは成功し、★も生きている（＝フォールバック先が生きている）
        let full = read_metadata(&path).unwrap();
        assert_eq!(full.metadata.rating, Some(4), "前提条件が崩れている");

        assert_eq!(read_metadata_fast(&path).unwrap().metadata, full.metadata);
    }

    /// **非 JPEG は意図的に非対称にする。**
    ///
    /// `list_images` は PNG / WebP / JPEG XL / AVIF も並べる。★の読み取りは一覧表示の副作用なので、
    /// PNG が混ざっているだけで一覧が失敗したり警告が出たりしてはいけない。
    #[test]
    fn non_jpeg_is_deliberately_asymmetric() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("photo.png");
        std::fs::write(&path, [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]).unwrap();

        // 全体読みは「JPEG として読めません」で Err（現行のまま）
        assert!(read_metadata(&path).is_err());
        // 入口は Ok かつ全項目 None
        let read = read_metadata_fast(&path).unwrap();
        assert_eq!(read.metadata, EditableMetadata::default());
        assert!(read.warnings.is_empty());
    }

    #[test]
    fn fast_and_full_reads_agree_on_jxl() {
        use jxl::testing::{lrc_like, packet, refused_shapes};

        let dir = tempfile::tempdir().unwrap();
        let rated = lrc_like(Some(&packet("xmp:Rating=\"4\"", "")));
        let mut shapes = vec![
            ("rated.jxl".to_string(), rated.clone()),
            ("plain.jxl".to_string(), lrc_like(None)),
            // 拡張子と中身が食い違うもの
            ("jxl-named.jpg".to_string(), rated),
        ];
        for (refusal, data) in refused_shapes() {
            shapes.push((format!("{refusal:?}.jxl"), data));
        }
        let (_jpeg_dir, jpeg) = scratch("exif-only.jpg");
        write_metadata(
            &jpeg,
            &EditableMetadata {
                rating: Some(3),
                ..Default::default()
            },
        )
        .unwrap();
        shapes.push(("jpeg-named.jxl".to_string(), std::fs::read(&jpeg).unwrap()));

        let mut reads = std::collections::HashMap::new();
        for (name, data) in shapes {
            let path = dir.path().join(&name);
            std::fs::write(&path, data).unwrap();
            let full = read_metadata(&path).unwrap_or_else(|e| panic!("{name}: {e:#}"));
            let fast = read_metadata_fast(&path).unwrap_or_else(|e| panic!("{name}: {e:#}"));
            assert_eq!(fast.metadata, full.metadata, "{name}");
            assert_eq!(fast.warnings, full.warnings, "{name}");
            assert_eq!(fast.unwritable, full.unwritable, "{name}");
            reads.insert(name, full);
        }

        // 前提条件: 比べた中身が空ばかりではない
        assert_eq!(reads["rated.jxl"].metadata.rating, Some(4));
        assert_eq!(reads["jxl-named.jpg"].metadata.rating, Some(4));
        assert_eq!(reads["jpeg-named.jxl"].metadata.rating, Some(3));
        assert!(reads["Bare.jxl"].unwritable.is_some());
    }

    #[test]
    fn uppercase_jxl_extension_is_read() {
        use jxl::testing::{lrc_like, packet};

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("PHOTO.JXL");
        std::fs::write(&path, lrc_like(Some(&packet("xmp:Rating=\"4\"", "")))).unwrap();
        assert_eq!(read_metadata_fast(&path).unwrap().metadata.rating, Some(4));
    }

    /// **APP1 を持たない JPEG は、フォールバックへ落ちずに `Ok` かつ全項目 `None`。**
    ///
    /// これを `read_metadata_fast` で見てはならない ── 先頭走査が組み立てた
    /// バイト列を `read_metadata_bytes` が受け取れなくても、フォールバックが
    /// 全体読みで拾ってしまい**テストは緑のまま通る**。落ちていないことを
    /// 確かめたいので `read_metadata_header` 単体を見る。
    /// （本ツールが変換して出力した JPEG がこの形。`_processed` フォルダーを
    /// 開くと全写真がここを通る）
    #[test]
    fn a_jpeg_without_app1_reads_as_none_without_falling_back() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("no-app1.jpg");
        // SOI ＋ SOS ヘッダ ＋ 画素 ＋ EOI。APP1 も APP0 も持たない
        let mut raw = vec![0xFF, 0xD8, 0xFF, 0xDA, 0x00, 0x0C];
        raw.extend_from_slice(b"sos-header");
        raw.extend_from_slice(&[0x11; 256]);
        raw.extend_from_slice(&[0xFF, 0xD9]);
        std::fs::write(&path, &raw).unwrap();

        let read = read_metadata_header(&path).unwrap();
        assert_eq!(read.metadata, EditableMetadata::default());
        // **警告も出さない。** 「Exif が無い」と「Exif が壊れている」は別である
        assert!(read.warnings.is_empty(), "警告が出た: {:?}", read.warnings);
    }

    /// 拡張子が `.jpg` なのに中身が JPEG ですらないファイル。
    /// **先頭も全体も読めないので `Err`。panic はしない**
    #[test]
    fn a_file_that_is_not_a_jpeg_at_all_errors_without_panicking() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("liar.jpg");
        std::fs::write(&path, b"this is not a jpeg at all").unwrap();

        assert!(read_metadata_header(&path).is_err()); // 前提条件
        assert!(read_metadata_fast(&path).is_err());
    }

    /// **保存を止めない警告は `write_metadata` の戻り値で返る**（core は `eprintln!` しない）。
    /// MakerNote を持たない写真では空であることを対照に置く
    #[test]
    fn a_moved_maker_note_is_returned_as_a_warning() {
        let (_dir, plain) = scratch("exif-only.jpg");
        let values = EditableMetadata {
            title: Some("Harbor at dusk".into()),
            ..Default::default()
        };
        assert_eq!(
            write_metadata(&plain, &values).unwrap(),
            Vec::<String>::new(),
            "MakerNote が無ければ警告も無い"
        );

        let (_dir, path) = scratch("exif-only.jpg");
        let mut bytes = std::fs::read(&path).unwrap();
        let mut meta = Metadata::new_from_vec(&bytes, FileExtension::JPEG).unwrap();
        meta.set_tag(little_exif::exif_tag::ExifTag::MakerNote(
            b"SONY DSC \0\0\0maker-note-body".to_vec(),
        ));
        meta.write_to_vec(&mut bytes, FileExtension::JPEG).unwrap();
        std::fs::write(&path, &bytes).unwrap();

        assert_eq!(
            write_metadata(&path, &values).unwrap(),
            vec![preserve::MAKER_NOTE_MOVED.to_string()]
        );
        assert_eq!(
            read_metadata(&path).unwrap().metadata,
            values,
            "保存はされている"
        );
    }

    /// Exif は 1 つの APP1（約 64KB）に収まらないと書けない。理由をそのまま伝える
    #[test]
    fn a_comment_too_long_for_exif_is_refused_with_the_reason() {
        let (_dir, path) = scratch("exif-only.jpg");
        let before = std::fs::read(&path).unwrap();
        let values = EditableMetadata {
            comment: Some("あ".repeat(17_000)),
            ..Default::default()
        };
        let error = format!("{:#}", write_metadata(&path, &values).unwrap_err());
        assert!(error.contains("Exif が大きすぎ"), "{error}");
        assert_eq!(std::fs::read(&path).unwrap(), before);
    }

    // --- JPEG XL の書き込み -------------------------------------------------

    /// `data` を `name` で書いた作業用フォルダー
    fn jxl_scratch(name: &str, data: &[u8]) -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(name);
        std::fs::write(&path, data).unwrap();
        (dir, path)
    }

    /// ボックスを (種類, 見出しを含む全バイト) に切り分ける。
    /// **実装の走査とは独立に書く**（同じ走査で比べると、走査の誤りが両側で打ち消し合う）
    fn split_boxes(data: &[u8]) -> Vec<(String, Vec<u8>)> {
        let mut boxes = Vec::new();
        let mut at = 0;
        while at < data.len() {
            let size32 = u32::from_be_bytes(data[at..at + 4].try_into().unwrap());
            let size = match size32 {
                0 => data.len() - at,
                1 => u64::from_be_bytes(data[at + 8..at + 16].try_into().unwrap()) as usize,
                n => n as usize,
            };
            let kind = String::from_utf8_lossy(&data[at + 4..at + 8]).into_owned();
            boxes.push((kind, data[at..at + size].to_vec()));
            at += size;
        }
        boxes
    }

    fn kinds(data: &[u8]) -> Vec<String> {
        split_boxes(data)
            .into_iter()
            .map(|(kind, _)| kind)
            .collect()
    }

    fn without_xml(data: &[u8]) -> Vec<(String, Vec<u8>)> {
        let mut boxes = split_boxes(data);
        boxes.retain(|(kind, _)| kind != "xml ");
        boxes
    }

    fn xml_body(data: &[u8]) -> String {
        let (_, whole) = split_boxes(data)
            .into_iter()
            .find(|(kind, _)| kind == "xml ")
            .expect("xml ボックスが無い");
        String::from_utf8(whole[8..].to_vec()).unwrap()
    }

    fn jxl_values() -> EditableMetadata {
        EditableMetadata {
            title: Some("港".into()),
            comment: Some("夕方".into()),
            rating: Some(2),
        }
    }

    fn stars(rating: u8) -> EditableMetadata {
        EditableMetadata {
            rating: Some(rating),
            ..Default::default()
        }
    }

    const LRC_ORDER: [&str; 6] = ["JXL ", "ftyp", "jxlp", "Exif", "xml ", "jxlp"];

    /// Lightroom の現像設定のうち 2 つ（元のパケットに書かれている形のまま）
    const CRS: [&str; 2] = [
        r#"crs:RawFileName="DSC05240.ARW""#,
        r#"crs:Contrast2012="+18""#,
    ];

    #[test]
    fn saving_to_a_lightroom_jxl_round_trips_and_keeps_other_boxes() {
        use jxl::testing::{lightroom_packet, lrc_like};
        let original = lrc_like(Some(&lightroom_packet()));
        // 前提条件: LrC の並びで、保存前は値が入っていない
        assert_eq!(kinds(&original), LRC_ORDER);
        let (dir, path) = jxl_scratch("photo.jxl", &original);
        assert_eq!(
            read_metadata(&path).unwrap().metadata,
            EditableMetadata::default()
        );

        let warnings = write_metadata(&path, &jxl_values()).unwrap();

        assert!(warnings.is_empty(), "{warnings:?}");
        let read = read_metadata(&path).unwrap();
        assert_eq!(read.metadata, jxl_values());
        assert!(read.warnings.is_empty(), "{:?}", read.warnings);
        let saved = std::fs::read(&path).unwrap();
        assert_eq!(kinds(&saved), LRC_ORDER);
        assert_eq!(without_xml(&saved), without_xml(&original));
        assert_eq!(entries(dir.path()), ["photo.jxl"]);
    }

    #[test]
    fn saving_keeps_foreign_xmp_properties() {
        use jxl::testing::{lightroom_packet, lrc_like};
        let packet = lightroom_packet();
        for property in CRS {
            assert!(
                packet.contains(property),
                "前提条件が崩れている: {property}"
            );
        }
        let (_dir, path) = jxl_scratch("photo.jxl", &lrc_like(Some(&packet)));

        write_metadata(&path, &jxl_values()).unwrap();

        let saved = xml_body(&std::fs::read(&path).unwrap());
        // 前提条件: 中身は実際に書き換わっている
        assert_ne!(saved, packet);
        for property in CRS {
            assert!(saved.contains(property), "{property} が消えた");
        }
    }

    #[test]
    fn saving_twice_keeps_the_layout() {
        use jxl::testing::{lightroom_packet, lrc_like};
        let original = lrc_like(Some(&lightroom_packet()));
        let (_dir, path) = jxl_scratch("photo.jxl", &original);
        write_metadata(&path, &jxl_values()).unwrap();

        let second = EditableMetadata {
            rating: Some(5),
            ..jxl_values()
        };
        write_metadata(&path, &second).unwrap();

        let read = read_metadata(&path).unwrap();
        assert_eq!(read.metadata, second);
        assert!(read.warnings.is_empty(), "{:?}", read.warnings);
        let saved = std::fs::read(&path).unwrap();
        assert_eq!(kinds(&saved), LRC_ORDER);
        assert_eq!(without_xml(&saved), without_xml(&original));
        let body = xml_body(&saved);
        for property in CRS {
            assert!(body.contains(property), "{property} が消えた");
        }
    }

    /// 8 バイトでない見出し（64 ビット長・長さ 0）を持つ器でも、置き換える範囲を取り違えない
    #[test]
    fn saving_to_a_jxl_with_a_64_bit_and_a_to_the_end_box() {
        use jxl::testing::{container, packet, split_fixture_boxes};
        let [exif, first, mut last]: [Vec<u8>; 3] = split_fixture_boxes().try_into().unwrap();
        last[..4].copy_from_slice(&0_u32.to_be_bytes());
        let xmp = packet("xmp:Rating=\"5\"", "");
        let large = [
            &1_u32.to_be_bytes()[..],
            b"xml ",
            &(16 + xmp.len() as u64).to_be_bytes(),
            xmp.as_bytes(),
        ]
        .concat();
        let original = container(&[first, exif, large, last]);
        // 前提条件: 並びは LrC と同じで、保存前の★が読める
        assert_eq!(kinds(&original), LRC_ORDER);
        let (_dir, path) = jxl_scratch("photo.jxl", &original);
        assert_eq!(read_metadata(&path).unwrap().metadata, stars(5));

        let warnings = write_metadata(&path, &jxl_values()).unwrap();

        assert!(warnings.is_empty(), "{warnings:?}");
        let read = read_metadata(&path).unwrap();
        assert_eq!(read.metadata, jxl_values());
        assert!(read.warnings.is_empty(), "{:?}", read.warnings);
        let saved = std::fs::read(&path).unwrap();
        assert_eq!(kinds(&saved), LRC_ORDER);
        assert_eq!(without_xml(&saved), without_xml(&original));
    }

    #[test]
    fn a_jxl_without_xmp_gets_one_before_the_first_codestream_box() {
        use jxl::testing::{fixture, lrc_like};
        let cases: [(Vec<u8>, &[&str]); 2] = [
            (
                fixture("hdr_hlg.jxl"),
                &["JXL ", "ftyp", "jxll", "xml ", "jxlc"],
            ),
            (
                lrc_like(None),
                &["JXL ", "ftyp", "xml ", "jxlp", "Exif", "jxlp"],
            ),
        ];
        for (original, order) in cases {
            // 前提条件: XMP を持たない
            assert!(!kinds(&original).contains(&"xml ".to_string()));
            let (_dir, path) = jxl_scratch("photo.jxl", &original);

            write_metadata(&path, &stars(3)).unwrap();

            let saved = std::fs::read(&path).unwrap();
            assert_eq!(kinds(&saved), order);
            assert_eq!(without_xml(&saved), split_boxes(&original));
            assert_eq!(read_metadata(&path).unwrap().metadata, stars(3));
        }
    }

    #[test]
    fn saving_empty_values_to_a_jxl_without_xmp() {
        use jxl::testing::lrc_like;
        let (_dir, path) = jxl_scratch("photo.jxl", &lrc_like(None));

        write_metadata(&path, &EditableMetadata::default()).unwrap();

        let read = read_metadata(&path).unwrap();
        assert_eq!(read.metadata, EditableMetadata::default());
        assert!(read.warnings.is_empty(), "{:?}", read.warnings);
    }

    #[test]
    fn a_saved_jxl_still_decodes() {
        use jxl::testing::{fixture, lrc_like};
        for original in [lrc_like(None), fixture("hdr_hlg.jxl")] {
            let (_dir, path) = jxl_scratch("photo.jxl", &original);
            let before = crate::open_image_oriented(&path).unwrap();

            write_metadata(&path, &jxl_values()).unwrap();

            // 前提条件: ファイルは実際に書き換わっている
            assert_ne!(std::fs::read(&path).unwrap(), original);
            let after = crate::open_image_oriented(&path).unwrap();
            assert_eq!(
                (after.width(), after.height()),
                (before.width(), before.height())
            );
        }
    }

    /// 保存が中止され、元ファイルが 1 バイトも変わらず、一時ファイルも残らないこと。
    /// 返すのは利用者に見せるメッセージ
    fn assert_refused(data: &[u8], values: &EditableMetadata) -> String {
        let (dir, path) = jxl_scratch("photo.jxl", data);
        let error = format!("{:#}", write_metadata(&path, values).unwrap_err());
        assert!(error.contains("元ファイルは変更していません"), "{error}");
        assert_eq!(std::fs::read(&path).unwrap(), data, "ファイルが変わった");
        assert_eq!(entries(dir.path()), ["photo.jxl"]);
        error
    }

    #[test]
    fn refused_shapes_are_left_untouched() {
        let shapes = jxl::testing::refused_shapes();
        assert_eq!(shapes.len(), 7);
        for (refusal, data) in shapes {
            let error = assert_refused(&data, &stars(1));
            assert!(error.contains(refusal.message()), "{refusal:?}: {error}");
            // 保存の前に止まっている（一時ファイルを書いた後の検証ではない）
            assert!(!error.contains("読み戻し"), "{refusal:?}: {error}");
        }
    }

    const PACKET_TOO_LARGE: &str =
        "書き込み後の XMP が 64KB を超え、振り分けで作る JPEG に入らなくなるため保存できません";

    /// `attributes` に加えて、長さ `pad` の他名前空間の値を持つパケット
    fn padded(attributes: &str, pad: usize) -> String {
        jxl::testing::packet(
            &format!("{attributes} other:pad=\"{}\"", "a".repeat(pad)),
            "",
        )
    }

    #[test]
    fn a_packet_over_the_limit_after_patching_is_refused() {
        use jxl::testing::lrc_like;
        let titled = EditableMetadata {
            title: Some("a".repeat(1000)),
            ..stars(2)
        };
        let base = padded("", 0);
        let growth =
            |values: &EditableMetadata| xmp::patch(&base, values).unwrap().len() - base.len();
        let by_stars = growth(&stars(2));
        let by_title = growth(&titled);
        assert!(by_title > by_stars);

        let packet = padded("", xmp::MAX_XMP_PACKET_LEN - by_stars - base.len());
        assert_eq!(packet.len(), xmp::MAX_XMP_PACKET_LEN - by_stars);
        let data = lrc_like(Some(&packet));
        // 前提条件: 同じ器に★だけなら、ちょうど上限で保存できる
        let (_dir, path) = jxl_scratch("photo.jxl", &data);
        write_metadata(&path, &stars(2)).unwrap();
        assert_eq!(
            xml_body(&std::fs::read(&path).unwrap()).len(),
            xmp::MAX_XMP_PACKET_LEN
        );

        let error = assert_refused(&data, &titled);
        assert!(error.contains(PACKET_TOO_LARGE), "{error}");
    }

    #[test]
    fn a_packet_that_grows_when_divergent_properties_are_dropped_is_refused() {
        use jxl::testing::lrc_like;
        // 単一引用符の中の `"` は、属性を落として組み直すと `&quot;` に伸びる
        let attributes = format!(
            "xmlns:tiff=\"http://ns.adobe.com/tiff/1.0/\" tiff:Orientation=\"1\" other:q='{}'",
            "\"".repeat(1000)
        );
        let base_len = padded(&attributes, 0).len();
        let packet = padded(&attributes, xmp::MAX_XMP_PACKET_LEN - 1000 - base_len);
        let patched = xmp::patch(&packet, &stars(2)).unwrap();
        let distributed = xmp::without_properties(&patched, &xmp::DIVERGENT).unwrap();
        // 前提条件: 保存する中身は上限以下で、配布用に落とした後だけ超える
        assert!(
            patched.len() <= xmp::MAX_XMP_PACKET_LEN,
            "{}",
            patched.len()
        );
        assert!(
            distributed.len() > xmp::MAX_XMP_PACKET_LEN,
            "{}",
            distributed.len()
        );

        let error = assert_refused(&lrc_like(Some(&packet)), &stars(2));
        assert!(error.contains(PACKET_TOO_LARGE), "{error}");
    }

    /// 配布用に落とせば収まっても、JPEG XL に残る側が上限を超えるなら保存しない
    /// （保存すると「64KB を超える XMP」になり、次から書けなくなる）
    #[test]
    fn a_packet_that_fits_only_after_dropping_properties_is_refused() {
        use jxl::testing::lrc_like;
        let attributes = "xmlns:tiff=\"http://ns.adobe.com/tiff/1.0/\" tiff:Orientation=\"1\"";
        let base = padded(attributes, 0);
        let growth = xmp::patch(&base, &stars(2)).unwrap().len() - base.len();
        let packet = padded(
            attributes,
            xmp::MAX_XMP_PACKET_LEN + 10 - growth - base.len(),
        );
        let patched = xmp::patch(&packet, &stars(2)).unwrap();
        let distributed = xmp::without_properties(&patched, &xmp::DIVERGENT).unwrap();
        // 前提条件: 元は上限以下で、保存する中身だけが超える
        assert!(packet.len() <= xmp::MAX_XMP_PACKET_LEN, "{}", packet.len());
        assert!(patched.len() > xmp::MAX_XMP_PACKET_LEN, "{}", patched.len());
        assert!(
            distributed.len() <= xmp::MAX_XMP_PACKET_LEN,
            "{}",
            distributed.len()
        );

        let error = assert_refused(&lrc_like(Some(&packet)), &stars(2));
        assert!(error.contains(PACKET_TOO_LARGE), "{error}");
    }

    #[test]
    fn an_unparsable_xmp_is_not_overwritten() {
        use jxl::testing::{lrc_like, packet};
        let broken = packet("xmp:Rating=\"5\"", "<a></b>");
        let error = assert_refused(&lrc_like(Some(&broken)), &stars(1));
        assert!(
            error.contains("既存の XMP を読めないため書き込みを中止しました"),
            "{error}"
        );
    }

    /// 題に未定義の実体参照を含む XMP（XML としては読み進められるが、値は読めない）
    fn packet_with_unreadable_title() -> String {
        jxl::testing::packet(
            "",
            "<dc:title><rdf:Alt><rdf:li xml:lang=\"x-default\">朝&nbsp;散歩</rdf:li></rdf:Alt></dc:title>",
        )
    }

    /// 既存の JPEG に XMP を入れて書き戻す
    fn install_xmp(path: &std::path::Path, packet: &str) {
        let mut jpeg = Jpeg::from_bytes(Bytes::from(std::fs::read(path).unwrap())).unwrap();
        xmp::install(&mut jpeg, packet).unwrap();
        std::fs::write(path, jpeg.encoder().bytes()).unwrap();
    }

    /// 読めなかった題は欄に出ていないので、★を付けただけの保存で消してはならない
    #[test]
    fn rating_a_photo_with_an_unreadable_title_does_not_erase_the_title() {
        const REASON: &str = "定義されていない実体参照";
        let error = assert_refused(
            &jxl::testing::lrc_like(Some(&packet_with_unreadable_title())),
            &stars(4),
        );
        assert!(error.contains(REASON), "{error}");

        let (_dir, path) = scratch("exif-only.jpg");
        install_xmp(&path, &packet_with_unreadable_title());
        let before = std::fs::read(&path).unwrap();
        let error = format!("{:#}", write_metadata(&path, &stars(4)).unwrap_err());
        assert!(error.contains(REASON), "{error}");
        assert_eq!(std::fs::read(&path).unwrap(), before, "ファイルが変わった");
    }

    // --- 読んだ後にほかのアプリが書き換えた写真への保存 ---

    fn edited(title: &str, comment: &str, rating: Option<u8>) -> EditableMetadata {
        let text = |t: &str| (!t.is_empty()).then(|| t.to_string());
        EditableMetadata {
            title: text(title),
            comment: text(comment),
            rating,
        }
    }

    /// JPEG と JPEG XL の両方で、`stored` を持つ写真を作って `check` に渡す
    fn for_both_formats(stored: &EditableMetadata, check: impl Fn(&Path)) {
        let (_dir, jpeg) = scratch("exif-only.jpg");
        let (_jxl_dir, jxl) = jxl_scratch(
            "photo.jxl",
            &jxl::testing::lrc_like(Some(&jxl::testing::lightroom_packet())),
        );
        for path in [jpeg, jxl] {
            write_metadata(&path, stored).unwrap();
            check(&path);
        }
    }

    #[test]
    fn fields_left_alone_keep_what_another_app_wrote_since_opening() {
        let opened = edited("古い題", "古い注", None);
        let on_disk = edited("古い題", "ほかのアプリの注", Some(5));
        for_both_formats(&on_disk, |path| {
            let wanted = edited("新しい題", "古い注", None);
            let notices = write_metadata_since(path, &opened, &wanted).unwrap();

            assert_eq!(
                read_metadata(path).unwrap().metadata,
                edited("新しい題", "ほかのアプリの注", Some(5)),
                "{}",
                path.display()
            );
            assert!(notices.is_empty(), "{notices:?}");
        });
    }

    #[test]
    fn a_field_changed_on_both_sides_takes_the_input_and_says_what_it_replaced() {
        let opened = edited("古い題", "", Some(1));
        let on_disk = edited("ほかのアプリの題", "", Some(5));
        for_both_formats(&on_disk, |path| {
            let wanted = edited("新しい題", "", None);
            let notices = write_metadata_since(path, &opened, &wanted).unwrap();

            assert_eq!(
                read_metadata(path).unwrap().metadata,
                edited("新しい題", "", None)
            );
            assert_eq!(notices.len(), 2, "{notices:?}");
            assert!(notices[0].contains("タイトル"), "{notices:?}");
            assert!(notices[0].contains("「ほかのアプリの題」"), "{notices:?}");
            assert!(notices[1].contains("レーティング"), "{notices:?}");
            assert!(notices[1].contains("★5"), "{notices:?}");
        });
    }

    /// 消す操作も「変えた」に入る。両方が同じ値にしたときは何も失われないので知らせない
    #[test]
    fn clearing_a_field_is_a_change_and_agreeing_edits_are_silent() {
        let opened = edited("題", "注", Some(2));
        let on_disk = edited("題", "注", Some(4));
        for_both_formats(&on_disk, |path| {
            let notices = write_metadata_since(path, &opened, &edited("", "注", Some(4))).unwrap();
            assert_eq!(
                read_metadata(path).unwrap().metadata,
                edited("", "注", Some(4))
            );
            assert!(notices.is_empty(), "{notices:?}");
        });
    }

    /// 食い違いのある写真は、何も変えずに保存しても揃う
    #[test]
    fn saving_without_changes_settles_a_mismatch() {
        let (_dir, path) = scratch("exif-only.jpg");
        write_metadata(&path, &stars(3)).unwrap();
        install_xmp(&path, &jxl::testing::packet("xmp:Rating=\"5\"", ""));
        let before = read_metadata(&path).unwrap();
        // 前提条件: 食い違いが出ている（XMP は★5、Exif は★3）
        assert_eq!(before.warnings.len(), 1, "{:?}", before.warnings);

        write_metadata_since(&path, &before.metadata, &before.metadata).unwrap();

        let after = read_metadata(&path).unwrap();
        assert_eq!(after.metadata.rating, Some(5));
        assert!(after.warnings.is_empty(), "{:?}", after.warnings);
        assert_eq!(sides(&path).0.rating_percent, Some(99));
    }

    // --- 保存できないと読んだ時点で分かる写真 ---

    /// `unwritable` が立つ写真は実際に保存が失敗し、立たない写真は保存できる
    #[test]
    fn unwritable_matches_whether_saving_fails() {
        let no_description = r#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"/></x:xmpmeta>"#;
        let good = jxl::testing::packet("xmp:Rating=\"4\"", "");
        for (label, packet, writable) in [
            ("書き込み先が無い", no_description, false),
            ("題を読めない", &packet_with_unreadable_title(), false),
            ("中身が空", " ", true),
            ("普通", &good, true),
        ] {
            let (_dir, jpeg) = scratch("exif-only.jpg");
            install_xmp(&jpeg, packet);
            let (_jxl_dir, jxl) = jxl_scratch("photo.jxl", &jxl::testing::lrc_like(Some(packet)));
            for path in [jpeg, jxl] {
                let reason = read_metadata_fast(&path).unwrap().unwritable;
                let label = format!("{label}: {} {reason:?}", path.display());
                assert_eq!(reason.is_none(), writable, "{label}");
                assert_eq!(
                    write_metadata(&path, &stars(2)).is_ok(),
                    writable,
                    "{label}"
                );
            }
        }
    }

    // --- IFD の構造が壊れた Exif ---

    /// `exif-only.jpg` の TIFF（リトルエンディアン、IFD0 は位置 8 に 10 件）を書き換えた写真
    fn with_patched_tiff(patches: &[(usize, &[u8])]) -> (tempfile::TempDir, PathBuf) {
        let (dir, path) = scratch("exif-only.jpg");
        let mut bytes = std::fs::read(&path).unwrap();
        let tiff = bytes.windows(6).position(|w| w == b"Exif\0\0").unwrap() + 6;
        assert_eq!(
            &bytes[tiff..tiff + 10],
            b"II*\0\x08\0\0\0\x0a\0",
            "前提条件"
        );
        for (at, value) in patches {
            bytes[tiff + at..tiff + at + value.len()].copy_from_slice(value);
        }
        std::fs::write(&path, &bytes).unwrap();
        (dir, path)
    }

    /// 構造の壊れた Exif は、読み取りでは保存できない理由になり、保存では元に触れずに失敗する。
    /// **検査を外すとメモリを使い切る形を含む。外して試すときは上限を付けて走らせる**
    #[test]
    fn broken_ifd_structures_are_reported_instead_of_being_followed() {
        // IFD0 の「次の IFD」の欄は 8 + 2 + 10 * 12 = 130
        const NEXT: usize = 130;
        // 位置 128 は 0 件の IFD として読め、その「次」の欄がちょうど 130 に重なる
        let self_loop: &[(usize, &[u8])] = &[(NEXT, &[128, 0, 0, 0])];
        let back_to_ifd0: &[(usize, &[u8])] = &[(NEXT, &[8, 0, 0, 0])];
        // 0 件の IFD を 6 バイトおきに 17 個つなぐ（循環はしない）
        let chain: Vec<u8> = (1..=17u32)
            .flat_map(|i| {
                let next = if i == 17 { 0 } else { 1000 + i * 6 };
                [&[0, 0][..], &next.to_le_bytes()].concat()
            })
            .collect();
        let too_many: &[(usize, &[u8])] = &[(1000, &chain), (NEXT, &1000u32.to_le_bytes())];
        // 10 件目が ExifIFD を指す。9 件目も同じ内容にする
        let duplicated: &[(usize, &[u8])] = &[(
            8 + 2 + 8 * 12,
            &[0x69, 0x87, 4, 0, 1, 0, 0, 0, 250, 0, 0, 0],
        )];

        for (patches, reason) in [
            (self_loop, "IFD が循環しています"),
            (back_to_ifd0, "IFD が循環しています"),
            (too_many, "IFD が多すぎます"),
            (duplicated, "同じ種類の IFD が重複しています"),
        ] {
            let (_dir, path) = with_patched_tiff(patches);
            let before = std::fs::read(&path).unwrap();
            for read in [read_metadata(&path), read_metadata_fast(&path)] {
                assert_eq!(
                    read.unwrap().unwritable.as_deref(),
                    Some(format!("Exif を解析できないため保存できません（{reason}）").as_str())
                );
            }
            let error = format!("{:#}", write_metadata(&path, &stars(3)).unwrap_err());
            assert!(error.contains(reason), "{error}");
            assert_eq!(std::fs::read(&path).unwrap(), before);
        }
    }

    /// IFD1（サムネイル）のように、循環しない「次の IFD」は今までどおり読める
    #[test]
    fn a_second_ifd_is_still_accepted() {
        let (_dir, path) = with_patched_tiff(&[(1000, &[0; 6]), (130, &1000u32.to_le_bytes())]);
        assert_eq!(read_metadata(&path).unwrap().unwritable, None);
    }
}
