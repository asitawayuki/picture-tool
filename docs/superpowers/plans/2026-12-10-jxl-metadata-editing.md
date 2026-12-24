# JPEG XL のメタデータ編集 実装計画

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** LrC が書き出した JPEG XL（ISO BMFF の器を持つもの）の `xml ` ボックスに、タイトル・コメント・★を読み書きする。情報モードの編集と、一覧の★（表示・絞り込み）の両方に効かせる。

**Architecture:** `core/src/metadata/jxl.rs` を新設し、器のボックスを切り分ける走査（見出しの読み方は `decode::isobmff::read_header` を共有）・書けない形の判定・読み取り・差し替え・「`xml ` 以外のボックスが不変」の検査を置く。`metadata` の入口（`read_metadata` / `read_metadata_fast` / `write_metadata` と `atomic` の検証）は**拡張子ではなく中身**で JPEG と JPEG XL を分ける。JPEG XL の値の選び方は、JPEG と同じ解決関数に**空の Exif 側**を渡して得る。GUI は信頼境界の検証関数と `isEditableImage` に `.jxl` を足すだけ。

**Tech Stack:** Rust（`picture-tool-core` / `picture-tool-gui`）、既存の `metadata::xmp`（quick-xml）、Svelte 5 runes、Playwright。新しい依存は足さない

**Spec:** [`docs/superpowers/specs/2026-12-10-jxl-metadata-editing-design.md`](../specs/2026-12-10-jxl-metadata-editing-design.md)（以下 spec）。「方式」（XMP だけ・Exif ボックスは読みも書きもしない）・「やらないこと」・対の JPEG と振り分けの扱いは利用者が決めた。この計画では再議論しない

## Global Constraints

- **検証は `make check`。** 各タスクの終わりで exit 0 にする（clippy は `-D warnings`。未使用コードも失敗する。
  Task 1 で足す走査は Task 2 まで本番から使われないので、`metadata/mod.rs` の `mod jxl;` に
  `#[cfg_attr(not(test), allow(dead_code))]` を付けて通し、**Task 3 の終わりで外す**。
  Task 1 で `decode::jxl` に足す `MAX_XMP_LEN` も、使うのが `metadata::jxl` だけなので同じ属性を付け、Task 3 で外す）
- **元写真を壊す経路を作らない。** 書けない形はすべて `Err` で中止し、元ファイルは 1 バイトも変えない。置き換えは
  既存の `atomic::replace_verified`（一時ファイル → `sync_all` → 読み戻して検証 → `rename`）だけで起こす
- **Exif ボックスは読まない・書かない。** `little_exif` を JPEG XL に使わない（spec「方式」A）
- **ボックスの見出しの読み方は `core/src/decode/isobmff.rs` の `read_header` を共有する。** 2 系統目を書かない（spec「書き込み」2）
- 中止の理由の文面と、情報モードで選んだ時点の警告の文面は**同じ文字列**（spec「読み取り」の太字の段落）。
  `jbrd` の文面は spec の例を逐語で使う: **「この JPEG XL は JPEG から可逆変換したもので、メタデータを書き込むと元の JPEG に戻せなくなるため保存できません」**
- 読み取りの XMP の上限は **1MiB（`1 << 20` バイト）**。振り分けの `find_box` と同じ値を共有する（spec「読み取り」）。
  書き込みの上限は **`metadata::xmp::MAX_XMP_PACKET_LEN`（65,504 バイト）**。元の `xml ` の中身がこれを超える JPEG XL は「読むが書かない」形（D-10）
- 保存失敗の文面「メタデータを保存できませんでした（元ファイルは変更していません）」は既存のまま（`write_metadata` の `with_context`）
- **webview から来たパスは `gui/src/security.rs` の検証関数を通す。** 書き込み先の承認は既存の OS ネイティブのダイアログのまま。
  `gui/capabilities/default.json` は変えない
- **`core` は `eprintln!` しない。** 伝える事象は `warnings` に積む。`core` に `unsafe` を書かない
- **Svelte 5 の runes 構文。生の色は `gui-frontend/src/styles/` の 2 ファイルだけ**
- **`gui-frontend/src/lib/dto.contract.ts` は手で編集しない**（この計画では DTO を変えないので再生成も要らない見込み。変わったら `UPDATE_DTO_CONTRACT=1 cargo test -p picture-tool-gui contract`）
- **利用者の写真フォルダーの場所を計画・コード・コミット・実施メモに書かない**（memory: user-lrc-export-setup）。
  実物の JPEG XL は**スクラッチへコピーしてから**使い、リポジトリに入れない（memory: real-lrc-jxl-sample-location。
  クラウドのマウントは読み込みが遅い。コピーは数枚に絞る）
- **否定形の検査（「変わらない」「読まない」「出ない」）には前提条件の assert を添える**（memory: negative-assertion-tests-need-a-precondition）
- **テストを書く・直す前に `test-integrity` スキルを起動する**（グローバル指示）。下の各タスクのテストは spec から導いた。名前と assert を変えるときは spec に戻って理由を書く
- この環境の `cargo test` は出力が要約される。出力が要るときはテストバイナリを直接実行してスクラッチへリダイレクトする（memory: cargo-test-output-is-summarized）
- e2e は `cd gui-frontend && bun run e2e`（ポートが塞がっていれば `E2E_PORT=5199`）。1 件も走らないときは dev サーバーの起動を疑う（memory: vite-dev-fails-with-inotify-exhaustion）。
  `pgrep playwright` で待たない（別プロジェクトも走らせる）
- **コミットは `commit-message` スキルに従う。** `<対応の概要>` は直近 commit から逐語継承して **`JPEG XL のメタデータ編集`**。
  footer は `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`（サブエージェントにも依頼文で固定し、git で確かめる。memory: subagent-commit-footer-drifts）
- **push・PR は利用者の確認を取ってから**

## 計画時に決めたこと（spec が実装者に任せた点を含む）

| # | 決定 | 理由 |
|---|---|---|
| D-1 | 走査・判定・読み・書き・不変検査を `core/src/metadata/jxl.rs` 1 つに置く | spec「実装者に任せること」。JPEG 側が `xmp.rs` / `atomic.rs` に分かれているのは Exif と XMP の 2 系統があるためで、JPEG XL は XMP の 1 系統だけ |
| D-2 | `decode` の `isobmff` を `pub(crate) mod`、`read_header` / `skip` / `BoxHeader` を `pub(crate)` にする。見出しの長さ（8 か 16）は `read_header` を変えず、前後の `stream_position()` の差で得る | `read_header` の戻り値を変えると AVIF 側にも波及する |
| D-3 | 形式の判定は `decode::sniff_bytes` を `pub(crate)` にして使う（先頭が `FF 0A` か器のシグネチャなら JPEG XL）。`read_metadata`・`write_metadata`・`atomic` の検証はこれだけで分ける。`read_metadata_fast` は**拡張子で読みに行くかを決め**（`.jpg` / `.jpeg` / `.jxl`。大文字小文字を区別しない）、**読み方は中身で決める** | 一時ファイルの拡張子は `tmp`（spec「書き込みの安全性」）。拡張子と中身が食い違うファイルでも、全体読みと先頭読みが同じ結果を返す |
| D-4 | JPEG XL の値の解決は、`read_metadata_bytes` の `pick` 3 本を `fn resolve(exif: &ExifSide, xmp: &XmpSide, warnings: &mut Vec<String>) -> EditableMetadata` に切り出し、`ExifSide::default()` を渡して得る | 空の Exif 側を渡すと、優先順位は spec「読み取りの優先順位」の表（`dc:title` / `dc:description` / `xmp:Rating` → `MicrosoftPhoto:Rating`）そのものになる。食い違い警告の文面と trim 規則が JPEG と 1 箇所で揃う |
| D-5 | 切れたファイル・ボックスが壊れている・コードストリームのボックス（`jxlc` / `jxlp`）が 1 つも無い・ボックスが 1024 個を超える、は 1 つの理由「壊れている」にまとめる。**読み取りでは `Err` にせず、全項目 `None` と警告**にする。`Err` は I/O の失敗だけ | 情報パネルで理由を見せられる（`Err` だとエラートーストになり、欄は編集できる顔のまま）。一覧は `Err` でも `None` でも★を出さないだけで同じ |
| D-6 | 走査するボックス数の上限は **1024**（超えたら「壊れている」） | spec「実装者に任せること」。実物は 6 個。8 バイトのボックスを並べた細工で 1 枚ごとに大量の seek を起こさせない |
| D-7 | 理由が重なったときの順: 器なし → 壊れている → `xml ` が 2 つ以上 → 圧縮された XMP → XMP が 1MiB 超 → XMP が 65,504 バイト超 → `jbrd`。最初の 1 つだけを警告・中止の理由にする | 最後の 2 つは「読むが書かない」なので後ろに置く。それより前の理由があれば読まない |
| D-8 | `brob` の中身が `jbrd` のものも `jbrd` として扱う | 書き込むと元の JPEG に戻せなくなる点は同じ。読む側のコストは 4 バイトだけ |
| D-9 | 書くボックスの見出しは常に 8 バイト（`size` 32 ビット）。差し替えは元の `xml ` と同じ位置、挿入は最初の `jxlc` / `jxlp` の直前 | 書くパケットは 65,504 バイト以下なので 64 ビット長は要らない。位置は spec「書き込み」4 |
| D-10 | 読み取りの 1MiB の上限は `decode::jxl` に `pub(crate) const MAX_XMP_LEN: u64 = MAX_EXIF_LEN;` として置き、`metadata::jxl` の判定はそれを見る。**書き込みの上限は 1MiB ではなく `metadata::xmp::MAX_XMP_PACKET_LEN`（65,504 バイト）**。(1) 元の `xml ` の中身がこれを超える形は `jbrd` と同じく「読むが書かない」理由にし、選んだ時点で警告する。(2) 保存では、組み立てた後のパケットと、それから `xmp::without_properties(…, &xmp::DIVERGENT)` で 7 プロパティを落としたものの**両方**がこれ以下でなければ中止する | spec の「保存できたのに振り分けで XMP が落ちる経路を作らない」を満たすため（spec が上限の値を実装者に任せ、1MiB を超えないことだけを決めている範囲での決定）。振り分けで配布用 JPEG を作る `sort::jpeg::distribution_xmp` は、`find_box` の 1MiB の後に、7 プロパティを落としたパケットが `MAX_XMP_PACKET_LEN` を超えると XMP を丸ごと写さない。落とす処理は、属性を落とした開始タグを組み直すときに残る属性値をエスケープし直すので（`strip_owned_attributes`）、元より長くなりうる。そのため落とした後の長さも見る。(1) が無いと、64KB を超える XMP の写真は入力より前に保存できないと分からない。(1) の判定は元の長さで行うので、落とすと収まる写真も保存できない側に倒れる（保守的。LrC の実物は約 14KB で当たらない）。(2) の組み立て後の長さの検査が無いと、保存した直後の写真が (1) に当たって読み戻しの検証で中止される。**残り**: 元の長さは上限以下でも、7 プロパティを落とすと伸びて上限を超える XMP（単一引用符の属性値に `"` を多数含むもの）は、選んだ時点で警告が出ないまま保存で必ず中止される。判定には中身の解析が要り、一覧の読み取りに毎回それを足すことになるので、警告は出さない（保存は安全に中止され、元写真は変わらない） |
| D-11 | `gui/src/security.rs` の `readable_jpeg` を **`readable_editable_image`** に改名する | spec「GUI と信頼境界」。フロントの `isEditableImage` と同じ語にそろえる |
| D-12 | 「保存」の押せない理由の文面を「この形式には書き込めません（JPEG・JPEG XL のみ）」にする | 既存の文面が「JPEG のみ」と言い切っているため |
| D-13 | 実物での確認（spec「完了の条件」）は、環境変数 `PICTURE_TOOL_REAL_JXL_DIR` で渡したフォルダーの `.jxl` をコピーして回す `#[ignore]` の結合テストと、GUI での目視に分ける | 実物の場所をリポジトリに書かずに、機械で確かめられる条件（バイト不変・`crs:` の保全・デコード）を毎回同じ手順で確かめられる。★が一覧に出る・絞り込みに掛かるのは人が見る |

## Review Focus

- **LrC の実物の `xml ` は、自前で作った XMP より大きく複雑。** `crs:` の現像設定・パディング（`<?xpacket end="w"?>` の前の空白）を持つパケットを差し替えても、本ツールの 4 プロパティ以外が残り、2 回続けて保存しても位置と他のボックスが変わらないこと → Task 3 のテストは `lightroom-xmp.jpg` から取り出した実物の LrC パケットを `xml ` に入れて使い、2 回保存のテストを持つ。Task 4 で実物でも確かめる
- **クラウドのマウント上の一覧。** 先頭読みが画像データ（約 9.6MB の `jxlp`）を読まないこと → Task 2 に、読んだバイト数を数える `Read` で包んだテストを置く
- **拡張子と中身の食い違い**（`.jxl` という名前の JPEG、一時ファイルの `.tmp`）で、全体読みと先頭読みが違う結果を返したり、保存の検証が必ず失敗したりしないこと → Task 2 の一致テストに含め、Task 3 の保存テストが一時ファイル経由の検証を通る
- **`xml ` を持たない JPEG XL に、全欄を空のまま保存する。** 空のパケットを入れて読み戻すと全項目 `None` で、検証を通ること → Task 3
- **`.JXL`（大文字）の拡張子。** 一覧の★・信頼境界・フロントの判定のどれもが通すこと → Task 2・5・6

---

## ファイル構成

| ファイル | 変更 | 責務 |
|---|---|---|
| `core/src/decode/mod.rs` | 変更 | `isobmff` / `jxl` を `pub(crate) mod` に、`sniff_bytes` を `pub(crate)` に |
| `core/src/decode/isobmff.rs` | 変更 | `BoxHeader`（とフィールド）・`read_header`・`skip` を `pub(crate)` に |
| `core/src/decode/jxl.rs` | 変更 | `CONTAINER_SIGNATURE` を `pub(crate)` に。`MAX_XMP_LEN` を足し、`find_box` の上限の名前の根拠にする |
| `core/src/metadata/jxl.rs` | 新規 | 走査（`Layout`）・書けない理由（`Refusal`）・`read`・`build`・`same_boxes_except_xmp`、テスト用の器の組み立て |
| `core/src/metadata/mod.rs` | 変更 | `resolve` の切り出し、入口の形式の分岐、モジュールコメントと `read_metadata_fast` の表の更新 |
| `core/src/metadata/atomic.rs` | 変更 | 画素不変の事前検査と、読み戻し後の保全検査を形式で分ける |
| `core/tests/metadata_integration.rs` | 変更 | 実物の JPEG XL での `#[ignore]` テスト（Task 4） |
| `gui/src/security.rs` | 変更 | `readable_jpeg` → `readable_editable_image`（`.jxl` を通す） |
| `gui/src/commands.rs` | 変更 | 呼び出し名の追従 |
| `gui-frontend/src/lib/panels/metadataValues.ts`・`blockers.ts`・`App.svelte`・`MetadataPanel.svelte` | 変更 | `.jxl` を編集可能に。理由の文面。変数名 `editingIsJpeg` → `editingIsEditable` |
| `gui-frontend/e2e/stub.ts`・`e2e/metadata.spec.ts` | 変更 | `jxlIndexes` の追加と JPEG XL の編集の e2e |
| `README.md`・`docs/README.md` | 変更 | 「JPEG のみ」の 3 箇所。計画と spec の索引 |

---

### Task 1: 器の走査と書けない形の判定

**Files:**
- Modify: `core/src/decode/mod.rs`（`mod isobmff;` `mod jxl;` → `pub(crate) mod`、`fn sniff_bytes` → `pub(crate) fn`）
- Modify: `core/src/decode/isobmff.rs`（`BoxHeader` とフィールド、`read_header`、`skip` を `pub(crate)`）
- Modify: `core/src/decode/jxl.rs`（`CONTAINER_SIGNATURE` を `pub(crate)`、`pub(crate) const MAX_XMP_LEN: u64 = MAX_EXIF_LEN;` を足し `find_box` / `read_capped` の doc から参照）
- Create: `core/src/metadata/jxl.rs`
- Modify: `core/src/metadata/mod.rs`（`#[cfg_attr(not(test), allow(dead_code))] mod jxl;`）

**Interfaces:**
- Produces（Task 2・3 が使う。すべて `metadata::jxl` 内の `pub(super)`）:
  ```rust
  pub(super) struct BoxSpan {
      pub kind: [u8; 4],
      /// `brob` のときだけ中身の種類（本体が 4 バイト未満なら None）
      pub brob_inner: Option<[u8; 4]>,
      pub start: u64,       // 見出しの先頭
      pub body_start: u64,  // 中身の先頭
      pub end: u64,         // 次のボックスの先頭（長さ 0 のボックスはファイル末尾）
  }
  #[derive(Debug, Clone, Copy, PartialEq, Eq)]
  pub(super) enum Refusal { Bare, Broken, MultipleXmp, CompressedXmp, TooLargeXmp, TooLargeForJpeg, JpegReconstruction }
  impl Refusal { pub(super) fn still_readable(self) -> bool }  // TooLargeForJpeg と JpegReconstruction だけ true
  impl Refusal { pub(super) fn message(self) -> &'static str }
  pub(super) struct Layout { pub boxes: Vec<BoxSpan>, pub refusal: Option<Refusal> }
  /// I/O の失敗だけが Err。形の問題はすべて `refusal` に入る
  pub(super) fn scan(r: impl Read + Seek) -> io::Result<Layout>
  impl Layout { pub(super) fn xmp(&self) -> Option<&BoxSpan> }  // `xml ` がちょうど 1 つで、理由が無いか still_readable のときそれ
  pub(super) const MAX_BOXES: usize = 1024;
  #[cfg(test)] pub(super) mod testing {
      pub fn boxed(kind: &[u8; 4], body: &[u8]) -> Vec<u8>;            // 8 バイト見出し
      pub fn container(boxes: &[Vec<u8>]) -> Vec<u8>;                 // シグネチャ + ftyp + boxes
      pub fn split_fixture_boxes() -> Vec<Vec<u8>>;                   // fixtures/split.jxl の ftyp より後のボックス（Exif, jxlp#0, jxlp#1）
      pub fn lrc_like(xmp: Option<&str>) -> Vec<u8>;                  // signature ftyp jxlp#0 Exif [xml ] jxlp#1（spec の実測の並び。xmp None なら xml を入れない）
      pub fn lightroom_packet() -> String;                            // fixtures/lightroom-xmp.jpg の XMP（xmp::extract で取り出す）。★・タイトル・説明は持たない
      pub fn tiff_with_image_description(text: &str) -> Vec<u8>;      // 手で組む最小の TIFF（II、IFD0 に ImageDescription 1 エントリ）
      pub fn exif_box(tiff: &[u8]) -> Vec<u8>;                        // `Exif` ボックス（中身は 4 バイトのオフセット 0 + tiff）
  }
  ```
- `Refusal::message` の文面（spec「読み取り」。理由を言う）:
  - `Bare`: 「この JPEG XL はメタデータを入れる器（コンテナ）を持たないため保存できません」
  - `Broken`: 「この JPEG XL は途中で切れているか、ボックスの並びが壊れているため保存できません」
  - `MultipleXmp`: 「この JPEG XL は XMP を 2 つ以上持っていて、どれに書くか決められないため保存できません」
  - `CompressedXmp`: 「この JPEG XL の XMP は圧縮されていて、このツールでは読み書きできないため保存できません」
  - `TooLargeXmp`: 「この JPEG XL の XMP は 1MiB を超えていて、このツールでは読み書きできないため保存できません」
  - `TooLargeForJpeg`: 「この JPEG XL の XMP は 64KB を超えていて、保存すると振り分けで作る JPEG に XMP が入らなくなるため保存できません」
  - `JpegReconstruction`: Global Constraints の逐語の文面

- [ ] **Step 1: 失敗するテストを書く**（`core/src/metadata/jxl.rs` の `mod tests`。入力は `testing` の組み立て器で作る）

  | テスト | assert |
  |---|---|
  | `lrc_layout_is_writable_and_finds_the_single_xmp` | `lrc_like(Some(..))` で `refusal == None`、`xmp().unwrap().kind == *b"xml "`、`boxes` の種類の並びが `["JXL ", "ftyp", "jxlp", "Exif", "xml ", "jxlp"]` |
  | `spans_cover_the_file_without_gaps` | 各 `boxes[i].end == boxes[i+1].start`、最後の `end` がファイル長、先頭の `start == 0` |
  | `a_64_bit_and_a_to_the_end_box_are_split` | `size == 1`（16 バイト見出し）の `xml ` で `body_start - start == 16` かつ中身が元の本体と一致。最後の `jxlp` を `size == 0` にしたものも `refusal == None` で `end` がファイル長 |
  | `a_bare_codestream_is_refused_as_bare` | `fixtures/lossy_24mp.jxl`（`FF 0A`）で `refusal == Some(Bare)`。JPEG のバイト列（`exif-only.jpg`）も `Bare` |
  | `truncation_is_refused_as_broken` | `lrc_like` を、見出しの途中・本体の途中の 2 か所で切ったものが両方 `Some(Broken)`（`Err` ではない） |
  | `a_container_without_codestream_is_broken` | `container(&[boxed(b"xml ", ..)])` が `Some(Broken)` |
  | `too_many_boxes_are_broken` | `MAX_BOXES` 個の 8 バイトの `free` ボックス＋`jxlc` で `Some(Broken)`。**前提条件**: `MAX_BOXES - 10` 個なら `refusal == None` |
  | `two_xmp_boxes_are_refused` | `xml ` を 2 つ入れて `Some(MultipleXmp)`、`xmp() == None` |
  | `a_compressed_xmp_is_refused` | `boxed(b"brob", b"xml " + 任意)` を入れて `Some(CompressedXmp)`。**前提条件**: `brob(Exif)`（`fixtures/rotated.jxl`）は `None` |
  | `an_xmp_over_1mib_is_refused` | 中身 `MAX_XMP_LEN + 1` バイトの `xml ` で `Some(TooLargeXmp)`、`xmp()` は `None` |
  | `an_xmp_over_the_jpeg_limit_is_read_only` | 中身 `MAX_XMP_PACKET_LEN + 1` バイトで `Some(TooLargeForJpeg)`、`xmp()` は `Some`。ちょうど `MAX_XMP_PACKET_LEN` バイトは `None`。`MAX_XMP_LEN` バイトちょうども `TooLargeForJpeg`（1MiB 超ではない） |
  | `jbrd_is_refused_last` | `jbrd` を足した `lrc_like` で `Some(JpegReconstruction)`、`xmp()` は `Some`。`brob(jbrd)` も同じ。`jbrd` と `xml ` 2 つの両方なら `Some(MultipleXmp)`（D-7） |
  | `messages_say_why` | `JpegReconstruction.message()` が Global Constraints の文字列と完全一致。7 つの文面が互いに異なる。`still_readable` が真なのは `TooLargeForJpeg` と `JpegReconstruction` だけ |

- [ ] **Step 2: 落ちることを確かめる**
  Run: `cargo test -p picture-tool-core metadata::jxl`
  Expected: `scan` などが未定義でコンパイルエラー

- [ ] **Step 3: 実装する**
  `scan` は、シグネチャ（`decode::jxl::CONTAINER_SIGNATURE`）でなければ `Bare` を返す。シグネチャ自体も `JXL ` ボックスとして `boxes[0]` に入れる。
  ファイル長は `seek(End(0))` で得て、各ボックスで `start = stream_position()`、`decode::isobmff::read_header`、`body_start = stream_position()`、
  `end = body_start + body_len`（`None` ならファイル長）。`end > ファイル長`・`read_header` の `Err` は `Broken`。
  `brob` は本体が 4 バイト以上なら種類を 4 バイト読む。本体は `isobmff::skip` で飛ばし、**中身は読まない**。
  理由は D-7 の順で 1 つだけ決める（`TooLargeXmp` は `xml ` の `end - body_start > MAX_XMP_LEN`、`TooLargeForJpeg` は `> MAX_XMP_PACKET_LEN`）

- [ ] **Step 4: 通ることを確かめる**
  Run: `cargo test -p picture-tool-core metadata::jxl && cargo test -p picture-tool-core decode`
  Expected: PASS（`decode` 側の既存テストも通る）

- [ ] **Step 5: `make check` を通してコミット**
  ```bash
  git add core/src/decode core/src/metadata/jxl.rs core/src/metadata/mod.rs
  git commit   # feat(core): JPEG XL のメタデータ編集: 器のボックスを切り分け、書けない形を見分ける
  ```

### Task 2: JPEG XL の XMP を読む（全体読み・先頭読み）

**Files:**
- Modify: `core/src/metadata/jxl.rs`（`read`）
- Modify: `core/src/metadata/mod.rs`（`resolve` の切り出し、`read_metadata` / `read_metadata_fast` の分岐、`has_jpeg_extension` → `has_editable_extension`、モジュール doc と `read_metadata_fast` の段の表）

**Interfaces:**
- Consumes: Task 1 の `scan` / `Layout` / `Refusal` / `testing`
- Produces:
  ```rust
  // metadata/mod.rs（private。jxl から super::resolve で呼ぶ）
  fn resolve(exif: &exif::ExifSide, xmp: &xmp::XmpSide, warnings: &mut Vec<String>) -> EditableMetadata
  // metadata/jxl.rs
  /// 全体読み・先頭読みの共通の実装。Err は I/O の失敗だけ
  pub(super) fn read(r: impl Read + Seek) -> io::Result<MetadataRead>
  ```
- 公開 API の振る舞い（シグネチャは変えない）:
  - `read_metadata(path)`: 全体を読み、`decode::sniff_bytes` が JPEG XL なら `jxl::read(Cursor::new(raw))`、それ以外は今の `read_metadata_bytes`
  - `read_metadata_fast(path)`: 拡張子が `.jpg` / `.jpeg` / `.jxl` 以外は `Ok(default)`（今のまま）。先頭 64 バイトで `sniff_bytes` し、JPEG XL なら `jxl::read(BufReader::new(File))`、それ以外は今の先頭読み＋フォールバック

- [ ] **Step 1: 失敗するテストを書く**（`jxl.rs` の `mod tests` と `mod.rs` の `mod tests`。ファイルが要るものは tempdir に書く）

  | テスト | assert |
  |---|---|
  | `reads_title_comment_and_rating_from_the_xmp_box` | `dc:title` = 「港」、`dc:description` = 「夕方」、`xmp:Rating` = 4 を持つ `lrc_like` から 3 項目がそのまま、`warnings` が空 |
  | `the_lightroom_packet_reads_its_rating` | `lightroom_packet()` に `xmp::patch` で★4 を入れたパケットを `lrc_like` に入れると★4・タイトルとコメントは `None`・警告なし。**前提条件**: 元の `lightroom_packet()` を入れた `lrc_like` では★が `None`（★を入れたことが値の出どころである） |
  | `microsoft_rating_is_the_fallback_and_a_disagreement_warns` | `MicrosoftPhoto:Rating` = 75 だけなら★4・警告なし。`xmp:Rating` = 3 と 99 なら★3 で警告 1 つ（JPEG と同じ文面の「レーティングに、他のアプリが書いた別の値があります」で始まる） |
  | `the_exif_box_is_never_read` | `exif_box(&tiff_with_image_description("exif title"))` を Exif ボックスにした（TIFF に `ImageDescription` = 「exif title」を持ち、`xml ` に `dc:title` が無い）JPEG XL でタイトル `None`・警告なし。**前提条件**: その TIFF を `::exif::Reader::new().read_raw` で読むと（`metadata::exif` モジュールと名前が衝突するので先頭に `::`） `ImageDescription` が「exif title」 |
  | `no_xmp_box_reads_as_none_without_warning` | `lrc_like(None)` と `fixtures/exif_o6.jxl` で全項目 `None`、`warnings` 空 |
  | `refused_shapes_read_as_none_with_the_reason` | `Bare` / `Broken` / `MultipleXmp` / `CompressedXmp` / `TooLargeXmp` の各形で全項目 `None`、`warnings == [refusal.message()]`。**`xml ` の中身には `xmp:Rating="5"` を入れておく**（値を読んでしまう実装を落とすため） |
  | `read_only_shapes_read_values_and_warn` | `jbrd` 付き、および `xml ` の中身が `MAX_XMP_PACKET_LEN` を超える（他名前空間の値で水増しした正しいパケットで★5）形で★5 を読み、`warnings == [その理由の message()]` |
  | `an_unparsable_xmp_warns` | `xml ` の中身が UTF-8 でない・XML として壊れている、の 2 つで全項目 `None`、警告が「XMP を解析できませんでした」で始まる |
  | `reading_does_not_touch_the_image_data` | 4MiB の `jxlp` を持つ器を、読んだバイト数を数える `Read + Seek` で包んで `jxl::read` に渡し、読んだ量が 64KiB 未満。**前提条件**: ★が読めている |
  | `fast_and_full_reads_agree_on_jxl` | 上の各形（XMP あり・なし・7 つの理由・`.jxl` という名前の JPEG・`.jpg` という名前の JPEG XL）をファイルにして、`read_metadata_fast` と `read_metadata` の `metadata` と `warnings` が等しい。**前提条件**: 少なくとも 1 つは★が `Some`、1 つは `warnings` が空でない |
  | `uppercase_jxl_extension_is_read` | `PHOTO.JXL` の★が `read_metadata_fast` で読める |
  | 既存 `non_jpeg_is_deliberately_asymmetric` | 変えずに通ること（PNG は今のまま） |

- [ ] **Step 2: 落ちることを確かめる**
  Run: `cargo test -p picture-tool-core metadata`
  Expected: 新しいテストが FAIL（JPEG XL の全体読みは「JPEG として読めません」、先頭読みは全項目 `None`）

- [ ] **Step 3: 実装する**
  `resolve` は `read_metadata_bytes` の `pick` 3 本をそのまま移したもの（JPEG の振る舞いは変えない）。
  `jxl::read` は `scan` → 理由が `still_readable` でなければ `None` と `message()` の警告 → `xmp()` が無ければ `None`・警告なし →
  `xml ` の中身だけを `seek` して読み、`str::from_utf8` と `xmp::read` が失敗すれば JPEG と同じ「XMP を解析できませんでした: …」→
  `resolve(&ExifSide::default(), …)`。読むが書かない理由の警告は `resolve` の警告より前に置く

- [ ] **Step 4: 通ることを確かめる**
  Run: `cargo test -p picture-tool-core metadata && cargo test -p picture-tool-core --test metadata_integration`
  Expected: PASS（JPEG の既存テストも全部）

- [ ] **Step 5: `make check` を通してコミット**（`feat(core): JPEG XL のメタデータ編集: xml ボックスからタイトル・コメント・★を読む`）

### Task 3: JPEG XL の XMP を書く（差し替え・挿入・検証）

**Files:**
- Modify: `core/src/metadata/jxl.rs`（`build`・`same_boxes_except_xmp`）
- Modify: `core/src/metadata/mod.rs`（`write_inner` を中身で分岐。`write_metadata` の doc に JPEG XL の行を足す。`mod jxl` の `allow(dead_code)` を外す）
- Modify: `core/src/metadata/atomic.rs`（形式で分ける）

**Interfaces:**
- Consumes: Task 1・2
- Produces:
  ```rust
  /// 差し替えたバイト列を作る。ファイルには触らない。書けない形は Refusal::message() を理由にした Err
  pub(super) fn build(original: &[u8], values: &EditableMetadata) -> anyhow::Result<Vec<u8>>
  /// `xml ` を除いたボックスの並びが、同じ順序・同じバイト列で一致するか。違えば Err
  pub(super) fn same_boxes_except_xmp(original: &[u8], written: &[u8]) -> anyhow::Result<()>
  ```
- `replace_verified` のシグネチャは変えない。中で `decode::sniff_bytes(original)` で分ける:
  JPEG は今のまま（事前の `scan_offset` 比較と `preserve::check`）。JPEG XL は事前検査なし、`verify` の最後で**一時ファイルを読み戻したバイト列**に対して `same_boxes_except_xmp`（警告は返さない）。
  値の読み戻し（`read_metadata(temp)`）と「警告が出たら中止」は両形式で共通のまま

- [ ] **Step 1: 失敗するテストを書く**（`mod.rs` の `mod tests` に `write_metadata` 越しのもの、`atomic.rs` に検証のもの）

  | テスト | assert |
  |---|---|
  | `saving_to_a_lightroom_jxl_round_trips_and_keeps_other_boxes` | `lrc_like(Some(&lightroom_packet()))` に タイトル「港」・コメント「夕方」・★2 を保存 → `read_metadata` が同じ値・警告なし。保存後の**ファイル**の `xml ` 以外のボックスが元と同じ順序・同じバイト列（テスト内で独立に切り分けて比べる。`same_boxes_except_xmp` を使わない）。`xml ` は元と同じ位置（並びの 5 番目） |
  | `saving_keeps_foreign_xmp_properties` | 保存後の `xml ` の中身に、元のパケットの `crs:` のプロパティ（テストで元のパケットから 2 つ選んで名前と値を固定）がそのまま残る |
  | `saving_twice_keeps_the_layout` | 2 回目（★だけ変える）でも上の 2 つが成り立つ |
  | `a_jxl_without_xmp_gets_one_before_the_first_codestream_box` | `fixtures/hdr_hlg.jxl`（`ftyp jxll jxlc`）に保存 → 並びが `JXL  ftyp jxll xml  jxlc`。`lrc_like(None)` では `jxlp#0` の直前（`ftyp` の直後） |
  | `saving_empty_values_to_a_jxl_without_xmp` | `lrc_like(None)` に全欄 `None` を保存して `Ok`、読み戻すと全項目 `None`・警告なし |
  | `a_saved_jxl_still_decodes` | 保存した `split.jxl` 由来の器と `hdr_hlg.jxl` を `crate::open_image_oriented` で開けて、寸法が保存前と同じ |
  | `build_refuses_each_shape_with_its_reason`（`jxl.rs`） | Task 2 の 7 つの理由の形（読むが書かない 2 つを含む）それぞれで `jxl::build` が `Err` で、その `to_string()` が `message()` と完全一致 |
  | `refused_shapes_are_left_untouched` | 同じ 7 つの形それぞれで `write_metadata` が `Err`、メッセージ（`{e:#}`）に「元ファイルは変更していません」と `message()` の両方を含み、**「読み戻し」を含まない**（保存前に止まったこと）。ファイルのバイト列が元と同じで、フォルダーに一時ファイルが残らない |
  | `a_packet_over_the_limit_after_patching_is_refused` | 水増し前のパケット `base`（他名前空間の 1 プロパティの値を伸ばせる正しいパケット）について、★2 だけの `xmp::patch` 後の伸び `gs` と、★2＋1000 文字のタイトルの伸び `gt`（`gt > gs` を assert）をテスト内で測る。値を伸ばして長さを `MAX_XMP_PACKET_LEN - gs` にしたパケットを `xml ` に持つ器へ、★2＋そのタイトルを保存すると `Err`、ファイル不変。**前提条件**: 同じ器に★2 だけの保存は通る。`base` は `DIVERGENT` のプロパティを持たない |
  | `a_packet_that_grows_when_divergent_properties_are_dropped_is_refused` | 最上位の `rdf:Description` に `tiff:Orientation="1"` と、単一引用符で `"` を多数含む他名前空間の属性を持つパケットで、長さが `MAX_XMP_PACKET_LEN` 以下・`without_properties(…, &DIVERGENT)` 後が上限超えになるよう値を調整した器に★2 を保存 → `Err`、ファイル不変。**前提条件**: 2 つの長さが実際にそうなっていることをテスト内で assert |
  | `an_unparsable_xmp_is_not_overwritten` | `xml ` が壊れた XML のとき `Err`（「既存の XMP を読めないため書き込みを中止しました」を含む）、ファイル不変 |
  | `replace_verified_refuses_a_jxl_whose_other_boxes_changed`（`atomic.rs`） | `build` の結果の `jxlp` の 1 バイトを反転させたものを `replace_verified` に渡すと `Err`、元ファイル不変。**前提条件**: 反転前のものは `Ok` |
  | `replace_verified_refuses_a_jxl_that_lost_a_box`（`atomic.rs`） | `Exif` ボックスを落とした（ほかは正しい）バイト列で `Err`、元ファイル不変 |

- [ ] **Step 2: 落ちることを確かめる**
  Run: `cargo test -p picture-tool-core metadata`
  Expected: 新しいテストが FAIL（JPEG XL の保存は「JPEG として読めません」）

- [ ] **Step 3: 実装する**
  `build`: `scan(Cursor::new(original))` → 理由があれば `bail!("{}", refusal.message())` →
  `xmp()` があれば中身を `from_utf8` して `xmp::patch`（失敗は `context("既存の XMP を読めないため書き込みを中止しました")`）、無ければ `xmp::new_packet` →
  パケット、または `xmp::without_properties(&packet, &xmp::DIVERGENT)` が `xmp::MAX_XMP_PACKET_LEN` を超えれば「書き込み後の XMP が 64KB を超え、振り分けで作る JPEG に入らなくなるため保存できません」で中止 →
  `boxes` を順に写し（`original[start..end]`）、`xml ` は 8 バイト見出しの新しいボックスに置き換え、無ければ最初の `jxlc` / `jxlp` の直前に入れる。
  `write_inner` は `sniff_bytes(&original)` が JPEG XL なら `jxl::build`、それ以外は今の `build`。
  `same_boxes_except_xmp`: 両方を `scan`（どちらかに理由があれば `Err`）、`xml ` を除いたスライスの列を比べ、違えば「`xml` 以外のボックスが変化したため書き込みを中止しました」

- [ ] **Step 4: 通ることを確かめる**
  Run: `cargo test -p picture-tool-core metadata && cargo test -p picture-tool-core --test metadata_integration`
  Expected: PASS

- [ ] **Step 5: 検証を 1 つずつ外して落ちることを確かめる**（記録は実施メモへ）
  (a) `same_boxes_except_xmp` の呼び出しを外す → `replace_verified_refuses_a_jxl_*` が落ちる。
  (b) 挿入位置を末尾にする → `a_jxl_without_xmp_gets_one_*` が落ちる。
  (c) `build` の理由での中止を `jbrd` だけ外す → `build_refuses_each_shape_with_its_reason` と `refused_shapes_are_left_untouched`（「読み戻し」を含む）が落ちる。戻して PASS を確かめる

- [ ] **Step 6: `make check` を通してコミット**（`feat(core): JPEG XL のメタデータ編集: xml ボックスを差し替え、ほかのボックスの不変を確かめて保存する`）

### Task 4: 実物の LrC の JPEG XL で core を確かめる

**Files:**
- Modify: `core/tests/metadata_integration.rs`（`#[ignore]` のテスト 1 つ）
- Modify: この計画（末尾の「実施メモ」）

**Interfaces:**
- Consumes: 公開 API の `read_metadata` / `read_metadata_fast` / `write_metadata` / `open_image_oriented`

- [ ] **Step 1: テストを書く** — `#[test] #[ignore] fn real_lrc_jxl_round_trip()`。`PICTURE_TOOL_REAL_JXL_DIR` が無ければ panic（無言で通さない）。フォルダー直下の `.jxl` を tempdir へコピーし、各ファイルで:
  1. **前提条件**: 箱の並びが spec の実測（`JXL ` `ftyp` `jxlp` `Exif` `xml ` `jxlp`）で、`xml ` の中身に `crs:` を含む
  2. `read_metadata_fast` と `read_metadata` が `metadata` と `warnings` で一致
  3. タイトル「テスト」・コメント「確認」・★3 を保存して `Ok`、読み戻しが一致・警告なし
  4. 保存前後で `xml ` 以外のボックスがバイト単位で一致（**テスト内に独立に書いた切り分け**で比べる。`metadata::jxl` を使わない）
  5. 保存前の `xml ` に含まれていた `crs:` の属性・要素の名前の集合が、保存後の `xml ` にも全部ある
  6. `open_image_oriented` で開け、寸法が保存前と同じ
- [ ] **Step 2: 実物をコピーして回す。** memory: real-lrc-jxl-sample-location のフォルダーから **3 枚以上**（★の付いたものを含める。★の有無は `exiftool -XMP:Rating` か本ツールの `read_metadata_fast` で確かめる）をスクラッチの新しいフォルダーへコピーし、
  `PICTURE_TOOL_REAL_JXL_DIR=<そのフォルダー> cargo test -p picture-tool-core --release --test metadata_integration real_lrc_jxl_round_trip -- --ignored` を実行。
  Expected: PASS。**実施メモに、枚数・各ファイルの `xml ` の保存前後のバイト数・所要時間を貼る（ファイルの場所は書かない）**。
  落ちたら Task 5 に進まず、原因を Task 1〜3 に戻して直す
- [ ] **Step 3: `make check` を通してコミット**（`test(core): JPEG XL のメタデータ編集: 実物の LrC の書き出しで保存を確かめるテストを足す`）

### Task 5: 信頼境界に `.jxl` を通す

**Files:**
- Modify: `gui/src/security.rs`（`readable_jpeg` → `readable_editable_image`、doc、テスト）
- Modify: `gui/src/commands.rs`（`read_image_metadata` の呼び出し名）

**Interfaces:**
- Produces: `pub fn readable_editable_image(raw: &str) -> Result<PathBuf, String>`（`.jpg` / `.jpeg` / `.jxl`、大文字小文字を区別しない、**リンク解決後の実体**の拡張子で判定）。`writable_image` はこれの上に乗る（変えない）。拒否の文面は「Metadata editing supports JPEG and JPEG XL only: …」

- [ ] **Step 1: 失敗するテストを書く**（`gui/src/security.rs` の `mod tests`。JPEG XL は `core/tests/fixtures/split.jxl` を `env!("CARGO_MANIFEST_DIR")` から辿ってコピー）
  - `writable_image_accepts_an_existing_jxl_under_an_approved_folder`: `a.jxl` と `B.JXL` が `Ok`
  - `writable_image_rejects_a_jxl_named_symlink_whose_target_is_a_png`（unix）: 既存の `.jpg` 名のリンクのテストと同じ形で、リンク名だけ `.jxl`。**前提条件**: `readable_image` は通る
  - 既存の `writable_image_rejects_formats_the_metadata_module_cannot_handle`（PNG）はそのまま通る
- [ ] **Step 2: 落ちることを確かめる** — Run: `cargo test -p picture-tool-gui security` / Expected: 新テストがコンパイルエラーか FAIL
- [ ] **Step 3: 改名と条件の追加。** `grep -rn 'readable_jpeg\|JPEG だけ\|JPEG のみ\|JPEG only' gui/src core/src gui-frontend/src` の当たりを、JPEG と JPEG XL（器を持つもの）・新しい名前に直す。少なくとも `security.rs` のモジュールコメントの脅威モデルの表（「書き込み（メタデータ編集）」の行）・`readable_jpeg` の doc・テストの区切りコメント「承認済みルート配下の既存 JPEG のみ」、`core/src/metadata/mod.rs` の `has_editable_extension` の doc と `read_metadata_fast` の doc（「情報パネル側は `security::readable_jpeg` が先に非 JPEG を弾く」）、`gui-frontend/src/lib/panels/metadataValues.ts` の `isEditableImage` の doc と `metadataValues.test.ts` のコメント（フロントの判定と文面は Task 6 で変えるが、Rust 側の名前への参照はここで直す）
- [ ] **Step 4: 通ることを確かめる** — Run: `cargo test -p picture-tool-gui` / Expected: PASS
- [ ] **Step 5: `make check` を通してコミット**（`feat(gui): JPEG XL のメタデータ編集: 読み書きのコマンドに JPEG XL を通す`）

### Task 6: フロントで JPEG XL を編集可能にする・README

**Files:**
- Modify: `gui-frontend/src/lib/panels/metadataValues.ts`（`isEditableImage`）・`metadataValues.test.ts`
- Modify: `gui-frontend/src/lib/panels/blockers.ts`・`blockers.test.ts`（D-12 の文面）
- Modify: `gui-frontend/src/App.svelte`（`editingIsJpeg` → `editingIsEditable`、241 行付近のコメント）、`src/lib/panels/MetadataPanel.svelte` の props のコメント、`src/lib/browser/gridFilter.ts` 冒頭のコメント（「JPEG の先頭だけを読む」）
- Modify: `gui-frontend/e2e/stub.ts`（`jxlIndexes?: number[]`。`pngIndexes` と同じ流れで拡張子を `jxl` に。`indexOfPath` の正規表現を `/(\d+)\.(?:jpg|png|jxl)$/` に）
- Modify: `gui-frontend/e2e/metadata.spec.ts`（既存の「JPEG のみ」の文面の追従と新しいテスト）
- Modify: `README.md`（12 行目の機能一覧・16 行目の対応フォーマットの注記・291 行目の AVIF の既知の制限の「★の読み書きは JPEG のみ」を、JPEG と JPEG XL に。AVIF は今のまま「未評価」）

**Interfaces:**
- Consumes: Task 5 のコマンドの振る舞い（e2e ではスタブが代わる）
- Produces: `isEditableImage(name)` が `/\.(jpe?g|jxl)$/i` と同じ集合で真

- [ ] **Step 1: 失敗するテストを書く**
  - `metadataValues.test.ts`: テスト名を「JPEG と JPEG XL を編集できる」にし、真に `a.jxl` `a.JXL` を、偽に `a.jxl.png` `a.avif` を足す
  - `blockers.test.ts`: 期待の文面を D-12 に
  - `metadata.spec.ts` に `test("JPEG XL も編集して保存できる")`: `installTauriStub(page, { imageCount: 4, jxlIndexes: [1] })`、2 枚目（`photo-0001.jxl`）を選ぶ。
    **前提条件**: パネルに `photo-0001.jxl` が見える。D-12 の文面が出ない、「許可する…」→ タイトルを入れて「保存」が押せ、押すと「未保存の変更があります」が消える。
    ロール参照は右パネル（`[data-region="right"]`）とグリッド（`listbox` 名「写真」）にスコープする
  - 既存の `non-JPEG shows its reason` は文面を D-12 に追従（PNG で理由が出る検査はそのまま）
- [ ] **Step 2: 落ちることを確かめる** — Run: `cd gui-frontend && bun test src/lib/panels && bun run e2e -- metadata` / Expected: 追加・変更したテストが FAIL
- [ ] **Step 3: 実装する**（上の Files のとおり。`stub.ts` の `read_image_metadata` / `write_image_metadata` は拡張子を見ていないので変えない）
- [ ] **Step 4: 通ることを確かめる** — Run: `cd gui-frontend && bun test && bun run e2e` / Expected: 全 PASS
- [ ] **Step 5: `make check` を通してコミット**（`feat(gui-frontend): JPEG XL のメタデータ編集: 情報モードで JPEG XL を編集できるようにする`）

### Task 7: GUI で確かめる・文書を閉じる

**Files:**
- Modify: `docs/README.md`（spec の行の「未実装」→「実装済み」、計画の行の説明）
- Modify: この計画（末尾に「実施メモ」）

- [ ] **Step 1: GUI で人が見る点を 1 つにまとめて利用者に渡す。** `make dev` で、Task 4 でコピーしたフォルダーを開き:
  (a) LrC で★を付けた写真の★が一覧に出て、★の絞り込みに掛かる（保存していない写真で）
  (b) 情報モードで JPEG XL を選ぶと欄が有効で、保存した値が別の写真を挟んで戻っても残る
  (c) コピーした写真に `jbrd` 付きや器なしの JPEG XL を混ぜた場合、選んだ時点で理由の警告が出る（器なしは `core/tests/fixtures/lossy_24mp.jxl` をコピーして使える）
  機械で確かめられる点は Task 4 で済ませ、ここには人の目でしか判定できない点だけを書く
- [ ] **Step 2: spec「完了の条件」の照合表を実施メモに書く。** 各行に、確かめたテスト名か手順と結果を書き、確かめていない行（LrC が書き換えた XMP を読むか・Windows のエクスプローラー。spec「未確認のこと」）は「未確認」に分ける。D-10 の「残り」の形は「書き込めない形は選んだ時点で警告が出る」の例外として書く
- [ ] **Step 3: `make check` を通してコミット**（`docs: JPEG XL のメタデータ編集: …`）

---

## 実施メモ

### Task 3

検証を 1 つずつ外し、`metadata::` のテストが落ちることを確かめた（毎回ファイルを戻した）。

| 外したもの | 落ちたテストと落ち方 |
|---|---|
| (a) `same_boxes_except_xmp` の呼び出し | `replace_verified_refuses_a_jxl_whose_other_boxes_changed` / `..._that_lost_a_box`: 壊れた結果で置き換わる |
| (b) 挿入位置を末尾に | `a_jxl_without_xmp_gets_one_before_the_first_codestream_box`: 並びの不一致 |
| (c) `build` の中止を `jbrd` だけ外す | `build_refuses_each_shape_with_its_reason`: `Ok` になる。`refused_shapes_are_left_untouched`: 保存前でなく読み戻しの検証で止まり失敗 |
| (d) 属性を落とした後の長さの検査 | `a_packet_that_grows_when_divergent_properties_are_dropped_is_refused`: `Ok` になる |
| (e) 属性を落とす前の長さの検査 | `a_packet_that_fits_only_after_dropping_properties_is_refused`: 保存前でなく読み戻しの検証で止まり失敗 |

残り: ボックスがちょうど 1024 個で `xml ` の無い JPEG XL は、選んだ時点で警告が出ず、保存は一時ファイルの検証で中止される（元写真は変わらない）。

### Task 4

LrC が書き出した実物 4 枚（コピー）で `real_lrc_jxl_round_trip` を release で実行した（2026-12-24）。

| 写真 | 保存前の★ | `xml ` の中身（保存前 → 後、バイト） | `crs:` の名前の数 | 寸法 | 保存の時間 |
|---|---|---|---|---|---|
| 写真 1 | 4 | 13,675 → 13,754 | 139 | 9984x6656 | 7 ms |
| 写真 2 | 4 | 13,675 → 13,754 | 139 | 9984x6656 | 22 ms |
| 写真 3 | 3 | 13,898 → 13,958 | 139 | 9984x6656 | 20 ms |
| 写真 4 | 2 | 13,728 → 13,804 | 140 | 9984x6656 | 7 ms |

結果: PASS（テスト全体 38.41 秒）。4 枚とも、ボックスの並びは spec の実測どおり、先頭読みと全体読みが一致、
保存した値を警告なしで読み戻せ、`xml ` 以外のボックスはバイト単位で不変、`crs:` の名前は欠けず、開いた寸法は同じ。

### Task 7

spec「完了の条件」の照合:

| 条件 | 確かめたもの | 結果 |
|---|---|---|
| 実物の JPEG XL（コピー）に 3 項目を保存でき、読み戻せる | `real_lrc_jxl_round_trip`（実物 4 枚） | 満たす |
| `xml ` 以外のボックスがバイト単位で同じ | 同上。合成した器では `saving_to_a_lightroom_jxl_round_trips_and_keeps_other_boxes` ほか | 満たす |
| 本ツールの 4 プロパティ以外（`crs:` など）が残る | 実物では `crs:` の名前の集合だけを比べた。値は `saving_keeps_foreign_xmp_properties`（2 つの項目） | 満たす（実物の値は比べていない） |
| LrC で付けた★が、保存していない写真で一覧に出て、絞り込みに掛かる | 読み取りは実物 4 枚で確かめた。画面は未確認 | 読み取りのみ |
| 中止すべき形で元のファイルが変わらない | `refused_shapes_are_left_untouched`（7 つの形） | 満たす |
| 書き込めない形は、選んだ時点で理由の警告が出る | `refused_shapes_read_as_none_with_the_reason`・`read_only_shapes_read_values_and_warn`。画面は e2e（スタブ）。例外は下の「残り」 | 満たす（例外あり） |
| 全体読みと先頭読みが同じ結果を返す | `fast_and_full_reads_agree_on_jxl`、実物 4 枚 | 満たす |
| 保存した JPEG XL をこのツールが開ける | `a_saved_jxl_still_decodes`、実物 4 枚 | 満たす |

全体レビューの後に、計画から変えたもの:

- 読むが書かない形では、★の食い違い警告を積まない（Task 2 Step 3 は、理由の警告の後に並べるとしていた）。
  「保存できません」と「保存すると揃います」が並んで矛盾するため
- 警告は「タイトルとコメント」の節の外に出す。節を畳んでいると、保存できない理由が見えなかった

残り（どれも元写真は変わらない。最後の 2 つは別の性質）:

- 選んだ時点で警告が出ず、保存で中止される形: ボックスがちょうど 1024 個で `xml ` が無いもの（上の Task 3）、
  7 プロパティを落とすと伸びて 64KB を超える XMP（D-10）、`xml ` の中身が `rdf:Description` を持たないもの（JPEG でも同じ）
- 一覧が JPEG XL の画像データを読まないことを、`read_metadata_fast` 越しに固定するテストは無い。形式の分岐が消えても
  全体読みに落ちて同じ値が返るので、遅くなるだけで気づけない
- **振り分けの実行中に受け箱の写真を保存すると、保存した内容が黙って消えうる。** コピーの検証の後、受け箱から消す前に保存が入る場合で、
  順序を固定して再現した。実行中は進捗ダイアログが画面を覆うので、普通の操作では届かない。対の JPEG では以前から同じ

未確認:

- GUI での目視（一覧の★と絞り込み・保存した値が残ること・書けない形の警告）
- 書き換えた JPEG XL の XMP を LrC が読むか、Windows のエクスプローラーが表示するか（spec「未確認のこと」）
- Windows の実機での保存
