# 撮影日での振り分け 実装計画

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 受け箱の JPEG XL を撮影日（区切り時刻つき）の `ルート/yymmdd/` へ移し、配布用の JPEG を `yymmdd/jpeg/` に置く（受け箱に同名の JPEG があれば移すだけ、無ければフル解像度・SDR・sRGB で作る。対の JPEG が無い HDR の JXL は受け箱に残す）振り分けを、`core` の新モジュールと GUI の 4 つ目のモード・CLI の `sort` サブコマンドとして作る。

**Architecture:** `core/src/sort/` に、計画（受け箱の列挙・撮影日・行き先・対の JPEG・衝突・上書きの判定。画素は読まない）と実行（1 枚ずつ「一時ファイル → 検証 → 古い版をゴミ箱 → 置き換え → 受け箱から消す」）を置く。実行は計画を受け取り、一括変換と同じ専用プールとメモリ予算に乗る。JXL の読み込みは変えない（Task 1 で実物が HDR でないと分かり、利用者が変換を作らないと判断した。spec §7.2）。HDR（PQ / HLG）の判定はヘッダだけで行い、対の JPEG が無ければ受け箱に残す。GUI は Rust 側が受け箱とルートを保存し、コマンドはパスを受け取らない。

**Tech Stack:** Rust（`picture-tool-core` / `picture-tool` / `picture-tool-gui`）、jxl-oxide 0.12.6（HDR の判定に `JxlImage::hdr_type` を使う）、kamadak-exif 0.6、quick-xml 0.37、trash 5.4.0（新規）、clap 4.5、Tauri 2（dialog・store は Rust 側だけ）、Svelte 5 runes、Playwright

**Spec:** [`docs/superpowers/specs/2026-11-25-sort-by-date-design.md`](../specs/2026-11-25-sort-by-date-design.md)（以下 spec）。§3・§5・§6.4・§12 の「設計者の判断」は確定済みで、この計画では再議論しない

## Global Constraints

- **検証は `make check`。** 各タスクの終わりで exit 0 にする（clippy は `-D warnings`。**未使用コードも失敗になる**）。
  Task 4〜6 の間、`sort` の crate 内専用の部分（`date`・`scan` の内部、`jpeg`・`transfer`）は本番コードから使われないので、
  `sort/mod.rs` のそれらの `mod` 宣言に `#[cfg_attr(not(test), allow(dead_code))]` を付けて通し、**Task 7 で外す**。
  Task 3 で足す項目（`ExifPolicy::KeepAll`・`decode::jxl_xmp` とその内部・`metadata::xmp::{without_properties, DIVERGENT, MAX_XMP_PACKET_LEN}`）も、
  本番で使い始めるのは Task 5 の `sort::jpeg` なので、それぞれに同じ属性を付けて Task 3 を通し、**Task 5 で外す**
  （`allow(dead_code)` の下にある `sort::jpeg` から呼ばれれば使われている扱いになる）
- **Task 1 の結果で spec の前提が崩れたら、そこで止めて利用者に報告し、spec に戻す。** Task 2 以降に進まない
- **HDR の判定（Task 2）と、対の JPEG が無い HDR の JXL を受け箱に残す計画（Task 4）を、JPEG を作る経路（Task 5）より先に入れる。** spec §12 の
  「HDR の JXL を変換せずに JPEG にする状態を利用者に出さない」を実装の順序で満たす。HDR から SDR への変換は作らない（spec §7.2。利用者の判断。2026-11-25）
- 振り分けの規則の値（spec から逐語）: 区切り時刻の既定 **4**（0〜23 の整数。0 は暦どおり）、品質の既定 **90**（1〜100）、
  フォルダー名 **`yymmdd`**、JPEG のサブフォルダー名 **`jpeg`**、JPEG の拡張子 **`.jpg`**、対象は受け箱の**直下**の `.jxl`
  （大文字小文字を区別しない）、対の JPEG は `.jpg` / `.jpeg`（同）、名前の衝突は大文字小文字を区別せずに判定
- 一時ファイルの名前は **`.{最終的なファイル名}.picture-tool-tmp`**（例: `.20261123-DSC05534.jpg.picture-tool-tmp`）。
  行き先と同じフォルダーに作る。**`rename` による移動は使わない**（同じドライブでも常にコピー＋検証。spec §12 の任意を「使わない」に決めた）。
  コピーの検証は**バイト比較**（ハッシュの依存を足さない）
- **`core` は `eprintln!` しない。** 警告は戻り値に積む。**`core` に `unsafe` を書かない**
- **画像を開く処理はメモリ予算を借りる。** 振り分けで画素を読むのは「JPEG を作る」写真だけで、`Work::Sort` を借りる（Task 5）。
  計画（撮影日・寸法の読み取り）は画素を読まないので借りない。**1 枚の処理の中で rayon の並列 API を使わない**
- **webview からパスを受け取らない。** 振り分けのコマンドは引数にパスを取らない（spec §9）。受け箱とルートを登録するのは
  Rust 側が開く OS ネイティブのフォルダー選択ダイアログだけ。**`gui/capabilities/default.json` は変えない**
- **上書きは毎回 OS ネイティブのダイアログで承認する。拒否されたら何もしない**（上書きでない写真も動かさない）
- **ゴミ箱の操作はテストから実 OS のゴミ箱に触れない。** テストは `Discard` の差し替え（Task 6）で行う。実 OS のゴミ箱は Task 11 の手動確認だけ
- **生の色は `gui-frontend/src/styles/` の 2 ファイルだけ。** 余白・角丸・タイポはトークン経由。Svelte 5 の runes 構文。
  `data-theme` は既存の仕組みのまま
- **`gui-frontend/src/lib/dto.contract.ts` は手で編集しない。** `UPDATE_DTO_CONTRACT=1 cargo test -p picture-tool-gui contract` で再生成する
- **利用者の写真フォルダーの場所（クラウド同期フォルダー名など）を計画・コード・コミット・実施メモに書かない**（memory: user-lrc-export-setup）
- **実物の JXL は読み取り専用でスクラッチへコピーして使い、リポジトリに入れない**
- **計測は release ビルドで 5 回、中央値。値は全回分を実施メモに貼る**（memory: copy-measured-values-verbatim）。ピーク RSS は
  `/usr/bin/time -f "%M %e"`。計測の前に電源モードを確かめる（memory: check-power-profile-before-timing）。
  計測するバイナリが新版かを中身で確かめる（memory: verify-measured-binary-is-the-new-build）
- **否定形の検査（「触らない」「作らない」「残らない」）には前提条件の assert を添える**（memory: negative-assertion-tests-need-a-precondition）
- **テストを書く・直す前に `test-integrity` スキルを起動する**（グローバル指示）
- **この環境の `cargo test` は出力が要約される。** 出力が要るときはテストバイナリを直接実行してスクラッチへリダイレクトする。長いコマンドはフォアグラウンドで
- **`target/` を共有したまま並行ビルドしない**
- **e2e のロール参照は容器へスコープする**（memory: scope-role-queries-in-e2e）。e2e が 1 件も走らないときは dev サーバーの起動を疑う
- **コミットは `commit-message` スキルに従う。** `<対応の概要>` は直近 commit（`c2c7a2d`）から逐語継承して **`撮影日での振り分け`**。
  footer は `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`
- **push・PR は利用者の確認を取ってから**

### 新しい依存

| クレート | 版 | 置き場所 | 理由 |
|---|---|---|---|
| `trash` | `=5.4.0`（既定の feature） | `core/Cargo.toml` | 上書きされる古い版を OS のゴミ箱へ送る（spec §6.4）。ゴミ箱の扱いは OS ごとに挙動が違い、版で変わりうるので固定する |

`trash` 5.4.0 の挙動（計画時に `~/.cargo/registry/src/*/trash-5.4.0/src/` を読んで確認。**Windows の実機での挙動は未確認**）。
**振り分けは macOS を対象外（未検証）とする**（利用者の判断。2026-11-25）。macOS のゴミ箱の挙動は調べず、README にその旨を書く（Task 11）:

- Linux（freedesktop）: ファイルをゴミ箱のフォルダーへ `rename` する。ボリュームごとのゴミ箱が使えなければホームのゴミ箱へ移そうとし、
  それもできなければ `Err` を返す。**完全に削除する経路は無い**（`freedesktop.rs` の `delete_all_canonicalized`）
- Windows: `IFileOperation` に `FOF_NO_UI | FOF_ALLOWUNDO | FOF_WANTNUKEWARNING` を立てて消す（`windows.rs` 331 行）。
  ネットワークドライブなどゴミ箱の無い場所で、失敗を返すか完全に消すかは**ソースからは断定できない**
  （`COPYENGINE_E_RECYCLE_FORCE_NUKE` を失敗として報告する経路はある）。→ Task 7 で「その場所で試してから上書きする」方式にする
- crate の冒頭に、Linux で `getmntent` を他スレッドと同時に呼ぶと UB になりうる注意がある。→ ゴミ箱の呼び出しは
  プロセス全体の `Mutex` で 1 本に直列化する（Task 7）。core の他の依存（sysinfo は `system` だけ）はマウント情報を読まない

### エラー・理由の文言

テストは `format!("{err:#}")` に次の文字列が含まれること、または enum の値で照合する。

| 判定 | 文言 / 値 | 置き場所 |
|---|---|---|
| 区切り時刻が範囲外 | `Cutoff hour must be between 0 and 23` | `sort/mod.rs` `validate_sort_config` |
| 品質が範囲外 | `Quality must be between 1 and 100`（既存の `validate_config` と同じ文言） | 同上 |
| 受け箱とルートが同じ・入れ子 | `Inbox and root must not be the same folder or inside each other` | `sort/mod.rs` `validate_sort_folders` |
| 撮影日時が読めない | `KeepReason::NoCaptureDate` | `sort/scan.rs` |
| 中身が JXL でない・Exif が壊れている・書きかけ | `KeepReason::Unreadable { message }` | `sort/scan.rs` |
| 対の候補が 2 つ以上 | `KeepReason::AmbiguousPair { candidates }` | `sort/scan.rs` |
| HDR（PQ / HLG）の JXL で対の JPEG が無い | `KeepReason::HdrWithoutPair` | `sort/scan.rs` |
| 受け箱の中で大文字小文字だけ違う名前が同じ行き先 | `KeepReason::NameCollision { others }` | `sort/scan.rs` |
| CLI で `--overwrite` なし | `KeepReason::OverwriteNotApproved` | `sort/run.rs` |
| ゴミ箱へ送れない・ゴミ箱の無い場所 | `KeepReason::TrashUnavailable { message }` | `sort/transfer.rs` / `sort/trash.rs` |
| 変換・コピー・置き換えの失敗 | `KeepReason::Failed { message }` | `sort/transfer.rs` |
| 計画の後に行き先に同名が現れた | `KeepReason::Failed { message }`、message に `appeared in the destination` | `sort/transfer.rs` |
| 変換と振り分けの同時実行（GUI） | `変換または振り分けを実行中です` | `gui/src/commands.rs` |

## Review Focus

spec が含意するが、spec の検証項目（§11）だけでは押さえられない入力で、利用者が踏みやすい順。各行のテストは所有タスクに足してある。

1. **書きかけ・途中で切れた JXL に対の JPEG がある。** 対の JPEG がある写真は JXL をデコードしないので、spec §6.5 の「デコードに失敗して残る見込み」が
   効かず、壊れた JXL がそのまま行き先へ移る。利用者は「壊れたファイルは移らない」と期待する → Task 4 で、JXL のコンテナの箱の長さの合計が
   ファイルの長さと一致すること・対の JPEG が EOI（`FF D9`）で終わることを計画の段階で確かめ、合わなければ `Unreadable` で受け箱に残す
   （`a_truncated_jxl_with_a_paired_jpeg_stays_in_the_inbox`）。D-3（利用者が承認済み。spec §6.5 に追記済み）
2. **日本語・空白を含むファイル名**（`夜景 01.jxl`）。移動・一時ファイル・対の判定・衝突の判定が名前を壊さないこと → Task 6 `names_with_japanese_and_spaces_are_moved_intact`
3. **`DateTimeOriginal` が無く `DateTime`（更新日時）だけある Exif、値の末尾に NUL や空白がある Exif。** 前者は代用せず受け箱に残し（spec §6.1）、後者は読めること →
   Task 4 `a_jxl_with_only_datetime_stays_in_the_inbox`、`parse_accepts_trailing_nul_and_spaces`
4. **アプリが落ちて一時ファイルが残った後の再実行。** 残骸は上書きされ、今回の行き先に残っている一時ファイルは警告に出る（自動では消さない） →
   Task 7 `a_leftover_temp_file_is_overwritten_and_reported`
5. **計画の後（上書きの確認ダイアログを待つ間など）に受け箱や行き先が変わる。** 消えた写真はその 1 枚の失敗、行き先に新しく同名が現れた写真は
   上書きせずに残し、他の写真は進む → Task 6 `a_name_that_appears_in_the_destination_after_planning_is_not_overwritten`、
   Task 7 `a_photo_removed_from_the_inbox_after_planning_fails_alone`

## 計画で決めたこと（spec §12 の「実装者に任せること」と、spec に書いていないこと）

| # | 決めたこと | 理由 |
|---|---|---|
| D-1 | 同じドライブでも `rename` を使わず、常にコピーしてバイト比較で検証する | 経路を 1 本にし、失敗の試験を 1 通りで済ませる。67MP の JXL 数枚のコピーは振り分けの所要時間の主因ではない（主因は JPEG の生成） |
| D-2 | 受け箱・ルート・区切り時刻・品質は Tauri の store（ファイル名 `sort.json`、Rust に固定）に保存する | お気に入り（`favorites.json`）と同じ形で、webview から store の権限を与えずに済む |
| D-3 | 計画の段階で JXL のコンテナの完全性（箱の長さの合計＝ファイルの長さ）と、対の JPEG の EOI を確かめる | Review Focus 1。**spec §6.5 は「書き出し中のファイルを除外する仕組みは作らない」としている。これは時刻による除外ではなく、壊れたファイルを移さないための構造の確認で、所要時間はヘッダを読むだけ。利用者が承認した（2026-11-25）。spec §6.5 に追記済み** |
| D-4 | 上書きは、行き先のフォルダーごとに 1 回「その場所でゴミ箱へ送れるか」を試してから行う（Windows のみ。Linux は `trash` が完全削除しないので試さない） | spec §6.4「完全な削除になりうる場所では上書きを拒否」。ドライブの種類を OS の API で判定すると `unsafe` が要る。試験用の空ファイルをゴミ箱へ送り、ゴミ箱の一覧に現れたかで判定し、現れたら完全に消す（`purge_all`） |
| D-5 | GUI の振り分けモードは左カラム（フォルダーツリー）を出さない | spec §8 の図は rail・一覧・右パネルの 3 列。受け箱は右パネル（または一覧の見出し）で登録するので、ツリーは使わない |
| D-6 | 上書きの確認ダイアログのファイル名は先頭 5 件と「他 N 件」 | spec §6.4 で件数の閾値は実装者の判断。既存の削除の確認（フォルダー 3 件）より名前は短く数が要るので 5 |
| D-7 | CLI の `--dry-run` と結果の表示は英語の短いラベル（`move` / `generate` / `overwrite` / 理由の英語） | 既存の CLI の stdout・stderr が英語。GUI は日本語のラベルを TS 側で付ける |
| D-8 | 進捗のイベントは変換と別の名前 `sort-progress`（形は既存の `ProgressPayload`） | 変換と振り分けは同時に走らないが、片方の購読がもう片方の進捗を拾わないようにする |

---

### Task 1: 実物の LrC の JXL を確かめる（前提の確認・関門）

spec §11 冒頭と §13 の未確認を、実物で確かめる。**利用者から実物の (a) いつもの HDR の JXL が届くまで、このタスクは始められない。**
届いていなければ利用者に依頼して待つ（代わりに合成画像を使わない）。同じ写真の (b) HDR オフ・sRGB の JPEG は Task 2 Step 5 で初めて使うので、
このタスクの開始条件にしない（届いていれば同時にコピーする）。

**Files:**
- Create: `core/examples/jxl_inspect.rs`
- Modify: `docs/superpowers/plans/2026-11-25-sort-by-date.md`（末尾に「実施メモ」を作り、Task 1 の節に結果を書く）

**Interfaces:**
- Produces: `cargo run --release -p picture-tool-core --example jxl_inspect -- <file.jxl>...` が、ファイルごとに次を stdout に出す。Task 2・3・5 が結果を使う
  - コンテナの箱の一覧（種類・本体の長さ・`brob` なら内側の種類と展開後の長さ）と、箱の長さの合計とファイルの長さ。
    長さ 0（ファイル末尾まで）の箱があればそれを示す
  - Exif の有無、`DateTimeOriginal`・`DateTime`・`OffsetTimeOriginal` の値、MakerNote の有無と長さ、GPS の有無、TIFF の長さ（`output_exif::MAX_EXIF_TIFF_LEN` = 65,527 と比べる）
  - XMP の有無と長さ（APP1 に入る上限 65,504 = 65,533 − 識別子 29 と比べる）、`crs:` を含むか
  - 色の記述: `colour_encoding` が enum か ICC か、enum なら原色・白色点・伝達関数、ICC なら長さ。`JxlImage::hdr_type()`、
    `tone_mapping.intensity_target`、ビット深度（整数か浮動小数かを区別する）、寸法、向き

- [ ] **Step 1: 実物の置き場所を確かめる**

利用者が示した場所から、JXL と JPEG の対をスクラッチ（`/tmp/claude-1000/.../scratchpad/lrc/`）へ読み取り専用でコピーする。
場所そのものは実施メモに書かない（「利用者が用意した対」とだけ書く）。

- [ ] **Step 2: `jxl_inspect` を書く**

箱の列挙は `core/src/decode/isobmff.rs` と同じ規則を example の中で書く（example は crate の非公開 API を呼べないので、`jxl_oxide::JxlImage::builder().read(..)` と
`aux_boxes()`、kamadak-exif の `Reader::read_raw` を使う）。example なのでテストは書かない。

- [ ] **Step 3: 実物で実行し、結果を全部実施メモに貼る**

Run: `cargo run --release -p picture-tool-core --example jxl_inspect -- <scratch>/lrc/*.jxl > <scratch>/inspect.txt`

- [ ] **Step 4: 関門の判定を実施メモに書く**

| 確かめること | 前提どおりなら | 外れたら |
|---|---|---|
| Exif 箱があり `DateTimeOriginal` が入っている | 次へ | **止めて利用者に報告し spec に戻る**（振り分けが成り立たない） |
| 箱の長さの合計＝ファイルの長さ | D-3 の確認が誤検出しない | **止めて利用者に報告する**（D-3 の確認が正常な実物を弾く） |
| 長さ 0（ファイル末尾まで）の箱が無い | D-3 の確認が途中で切れたファイルを見分けられる | **止めて利用者に報告する**（長さ 0 の箱は途中で切れても合計が常に一致するので、D-3 の確認が実物で効かない） |
| XMP が 65,504 バイト以下 | 次へ | 実物の大半で超えるなら**止めて利用者に相談**（spec §7.3） |
| Exif の TIFF が 65,527 バイト以下 | 次へ | 超えるなら Exif なしで書かれる（既存と同じ警告）。利用者に報告して判断を仰ぐ |
| 色が enum で、`hdr_type()` が `Pq` か `Hlg` | Task 2 をそのまま進める | ICC だけなら Task 2 の Step 3 で `moxcms` feature を足す。`hdr_type()` が `None`（HDR でない）なら Task 2 は「変換不要」を確かめるだけになる。いずれも実施メモに書いて利用者に報告する |

- [ ] **Step 5: Commit**

```bash
git add core/examples/jxl_inspect.rs docs/superpowers/plans/2026-11-25-sort-by-date.md
git commit  # feat(core): 撮影日での振り分け: 実物の JPEG XL の箱と色を調べる example を足す
```

---

### Task 2: 実物の JXL の色を確かめ、HDR の JXL を判定できるようにする

Task 1 で、利用者の実物の JXL は HDR ではない（色は enum の sRGB、`hdr_type()` は `None`、輝度目標 255、整数 16bit）と分かった。
利用者の判断（2026-11-25）で **HDR から SDR への変換は作らない**（spec §7.2・§7.4）。このタスクは 2 つ:
(1) 今の読み込み（`decode::open`）で実物の JXL を 8bit の sRGB にした絵が、同じ写真の LrC の SDR・sRGB の JPEG と明らかな差がないことを数値で確かめる。
(2) HDR（PQ / HLG）の JXL をヘッダだけで判定する関数を作る（Task 4 が、対の JPEG が無い HDR の JXL を受け箱に残すのに使う）。

**Files:**
- Create: `core/src/decode/jxl_hdr.rs`
- Create: `core/examples/sdr_compare.rs`
- Create: `core/tests/fixtures/hdr_pq.jxl`、`core/tests/fixtures/hdr_hlg.jxl`（`core/tests/fixtures/make_jxl_avif.py` に生成を足す）
- Modify: `core/src/decode/mod.rs`（`mod jxl_hdr;` と、crate 内に公開する `jxl_is_hdr`）
- Modify: この計画の実施メモ
- Test: `core/src/decode/jxl_hdr.rs` の `mod tests`

**Interfaces:**
- Produces（crate 内）: `pub(crate) fn decode::jxl_is_hdr(path: &Path) -> Result<bool>` — コードストリームだけを jxl-oxide に渡し
  （`jxl::Codestream` で剥がし、署名を確かめる。`jxl_decoder` と同じ。コンテナを jxl-oxide に渡さない）、ヘッダまで読んで
  `JxlImage::hdr_type().is_some()` を返す。画素は読まない。Task 4 で `sort::scan` から使い始めるまで本番から呼ばれないので、
  Global Constraints と同じく `#[cfg_attr(not(test), allow(dead_code))]` を付け、**Task 4 で外す**
- `decode::open`・`open_with_warnings`・`probe`・`Header`・見積もりは変えない

- [ ] **Step 1: HDR のフィクスチャを作る**

`make_jxl_avif.py` に追加する。64×16 の 16bit RGB で、原色 BT.709、伝達関数を PQ / HLG として JPEG XL の色の記述（enum）に書く
（ffmpeg の libjxl なら `-color_primaries bt709 -color_trc smpte2084` / `arib-std-b67`）。画素の値は判定に使わないので何でもよい。
生成後、`jxl_inspect` で `hdr_type` が `Pq` / `Hlg` であることを確かめ、出力を実施メモに貼る。書けなければ別の手段（ImageMagick の libjxl 等）を探し、手段を実施メモに書く。

- [ ] **Step 2: 失敗するテストを書く**（`test-integrity` を起動してから）

- `pq_and_hlg_are_detected_as_hdr` — `hdr_pq.jxl`・`hdr_hlg.jxl` が `true`
- `sdr_jxl_is_not_hdr` — HDR でない既存のフィクスチャすべて（`rotated` / `split` / `nested` / `exif_o6` / `lossy_24mp` と、コンテナに包まれたもの）が `false`
- `a_non_jxl_is_an_error` — 中身が PNG のファイルで `Err`

Run: `cargo test -p picture-tool-core decode::jxl_hdr`
Expected: コンパイルエラー

- [ ] **Step 3: `jxl_hdr.rs` を実装し、テストが通ることを確かめる**

- [ ] **Step 4: 実物で色を比べる（`sdr_compare`）**

`core/examples/sdr_compare.rs <jxl> <jpg>` は、JXL を `decode::open` 相当（公開 API の `picture_tool_core` の読み込み。無ければ jxl-oxide の `JxlDecoder` を
`image` 経由で使う、今の読み込みと同じ経路）で 8bit の sRGB にし、LrC の JPEG（sRGB の ICC つき。既存の `color::to_srgb` と同じ扱い）との画素ごとの差を、
チャンネルごとの**平均と 99 パーセンタイルと最大**で出す。寸法が違えば差を取らずにそれを出す。
実物の対 7 組すべてで実行し、全値を実施メモに貼る（要約しない）。

**合格の値: 7 組すべてで、各チャンネルの平均の差が 2 以下、99 パーセンタイルが 10 以下（8bit の段階）。** JXL（XYB の非可逆）と JPEG はどちらも非可逆なので
0 にはならない。合格なら次へ進む。**外れた組があれば止めて利用者に報告する**（その組の JPEG と、JXL から作った JPEG を並べた 1 枚の画像をスクラッチに置き、
見比べてもらう）。

- [ ] **Step 5: `make check` を通して Commit**

```bash
git add core/src/decode core/examples/sdr_compare.rs core/tests/fixtures docs/superpowers/plans/2026-11-25-sort-by-date.md
git commit  # feat(core): 撮影日での振り分け: HDR の JPEG XL をヘッダで判定し、実物の色が LrC の JPEG と揃うことを確かめる
```

---

### Task 3: 配布用の JPEG に載せる Exif と XMP

spec §7.3。Exif は位置情報と個体識別のタグも残す方針を足し、JXL の XMP を読んで選別し、JPEG の APP1 に書けるようにする。
既存の変換（Instagram 用）の扱いは変えない。

**Files:**
- Modify: `core/src/output_exif.rs`（`build` に方針の引数）
- Modify: `core/src/lib.rs`（`process_image_unbudgeted` の `build` 呼び出しに `ExifPolicy::Share`）
- Modify: `core/src/decode/jxl.rs`（`raw_exif` の箱探しを共通化し `raw_xmp` を足す）、`core/src/decode/mod.rs`（`jxl_xmp`）
- Modify: `core/src/metadata/xmp.rs`（`without_properties`・`XMP_ID` の可視性）、`core/src/metadata/mod.rs`（`pub(crate) mod xmp;`）
- Modify: `core/src/encode/mod.rs`（`Embed` に `xmp`）
- Test: 各ファイルの `mod tests`

**Interfaces:**
- Produces（crate 内）:
  - `pub(crate) enum output_exif::ExifPolicy { Share, KeepAll }` と `pub(crate) fn output_exif::build(src: &Exif, width: u32, height: u32, policy: ExifPolicy) -> Result<Option<Vec<u8>>>`。
    `KeepAll` は `rewrite` の除外から **GPS（`Context::Gps`）と `IDENTIFYING_NUMBERS` だけ**を外す。他の除外と書き換えは同じ
  - `pub(crate) fn decode::jxl_xmp(path: &Path) -> Result<Option<Vec<u8>>>` — `xml ` 箱、または内側の種類が `xml ` の `brob` を、
    `MAX_EXIF_LEN`（1 MiB）の上限つきで返す。無ければ `None`
  - `pub(crate) const metadata::xmp::DIVERGENT: [(&str, &str); 7]` — `(NS_TIFF, "Orientation")`・`(NS_TIFF, "ImageWidth")`・`(NS_TIFF, "ImageLength")`・
    `(NS_EXIF, "PixelXDimension")`・`(NS_EXIF, "PixelYDimension")`・`(NS_EXIF, "ColorSpace")`・`(NS_PHOTOSHOP, "ICCProfile")`。
    URI は `http://ns.adobe.com/tiff/1.0/`・`http://ns.adobe.com/exif/1.0/`・`http://ns.adobe.com/photoshop/1.0/`
  - `pub(crate) fn metadata::xmp::without_properties(packet: &str, drop: &[(&str, &str)]) -> Result<String>` — 最上位の
    すべての `rdf:Description`（`Frame::TopDescription`）から、要素形式と属性形式の両方で該当プロパティを落とす。他は `patch` と同じく元のバイトのまま流す
  - `pub(crate) const metadata::xmp::MAX_XMP_PACKET_LEN: usize = 65_504`（APP1 の 65,533 − `XMP_ID` 29）
  - `metadata::xmp::XMP_ID` を `pub(super)` から `pub(crate)` にし、`core/src/metadata/mod.rs` の `mod xmp;` を `pub(crate) mod xmp;` にする
    （`encode` と Task 5 の `sort::jpeg` が `metadata` の外から使う）
  - `encode::Embed` に `pub xmp: Option<&'a [u8]>`（パケット本体。`XMP_ID` は含まない）。`encode_with_limit` は Exif の後に
    `add_app_segment(1, XMP_ID ++ xmp)` で書く。`Embed::NONE` と既存の呼び出しは `xmp: None`

- [ ] **Step 1: 失敗するテストを書く**（`test-integrity` を起動してから）

- `output_exif`: `keep_all_keeps_gps_and_identifying_tags`（GPS の緯度・`BodySerialNumber`・`Artist` が残る）、
  `keep_all_still_drops_makernote_thumbnail_and_offsets`（MakerNote・IFD1・`StripOffsets`・TIFF タグの XMP・`Value::Unknown` は落ち、Orientation は 1 に書き換わる）、
  `share_policy_is_unchanged`（既存のテストを `ExifPolicy::Share` で呼んで同じ結果。既存のテストは引数を足すだけで期待値を変えない）
- `decode::jxl`: `xmp_is_read_from_a_plain_box`、`xmp_is_read_from_a_brob_box`、`an_oversized_xmp_is_not_read`（1 MiB ＋ 1 で `None`）、
  `exif_is_still_read_when_an_xmp_box_comes_first`
- `metadata::xmp`: `divergent_properties_are_dropped_in_element_and_attribute_form`、`other_properties_survive_byte_for_byte`
  （`crs:` の複数行の属性を含むパケットで、落とした属性のある開始タグ以外のバイトが同じ）、`properties_in_a_nested_rdf_are_kept`（`xmpMM:Pantry` の中の `tiff:Orientation` は落とさない）
- `encode`: `xmp_is_written_as_an_app1_after_exif`（出力 JPEG の APP1 を順に読み、Exif → XMP の順で XMP_ID ＋ パケットが入っている）、
  `an_xmp_over_the_segment_limit_is_an_error`（65,505 バイトで `Err`）

Run: `cargo test -p picture-tool-core`
Expected: 新しいテストが FAIL またはコンパイルエラー

- [ ] **Step 2: 実装する**

`raw_exif` の箱の走査を `fn find_box(r, kind: &[u8; 4]) -> Result<Option<Vec<u8>>>` に括り出し（`Exif` の先頭 4 バイトの `tiff_header_offset` の処理は `raw_exif` 側に残す）、
`raw_xmp` はその結果をそのまま返す。`without_properties` は `patch` の走査（`frame_of`・`strip_owned_attributes` の属性の組み直し）を、
落とす集合を引数に取る形で共有する。`patch` の挙動とテストは変えない。

- [ ] **Step 3: `make check` を通して Commit**

```bash
git commit  # feat(core): 撮影日での振り分け: 配布用の JPEG に Exif を全部残す方針と XMP の読み取り・選別・埋め込みを足す
```

---

### Task 4: 計画（撮影日・行き先・対の JPEG・衝突・上書きの判定）

spec §6.1〜§6.4。受け箱を列挙して、写真ごとの行き先と JPEG の用意の仕方と状態を決める。画素は読まない。

**Files:**
- Create: `core/src/sort/mod.rs`（公開の型と関数）、`core/src/sort/date.rs`、`core/src/sort/scan.rs`
- Modify: `core/src/lib.rs`（`pub mod sort;`。`allow(dead_code)` は Global Constraints のとおり `sort/mod.rs` 側に付ける）
- Modify: `core/src/decode/jxl.rs`（`container_is_complete`）、`core/src/decode/mod.rs`（Task 2 で `jxl_is_hdr` に付けた `allow(dead_code)` を外す）
- Create: `core/src/sort/test_jxl.rs`（テスト用の JXL の組み立て。`sort/mod.rs` に `#[cfg(test)] pub(crate) mod test_jxl;`。Task 5〜7 のユニットテストも使う）
- Create: `core/tests/fixtures/sort_base.jxl`（素のコードストリーム 40×20。`make_jxl_avif.py` の `plain.jxl` と同じ作り方で、コミットする）

**Interfaces:**
- Produces（公開。`core::sort`）:

```rust
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub struct SortConfig { pub cutoff_hour: u8, pub quality: u8 }   // Default: { cutoff_hour: 4, quality: 90 }
pub fn validate_sort_config(config: &SortConfig) -> Result<()>;
/// 実在するディレクトリに canonicalize し、同じ・入れ子なら Err。戻り値は (inbox, root) の実体
pub fn validate_sort_folders(inbox: &Path, root: &Path) -> Result<(PathBuf, PathBuf)>;
pub fn plan_sort(inbox: &Path, root: &Path, config: &SortConfig) -> Result<SortPlan>;

#[derive(Debug, Clone, Serialize)]
pub struct SortPlan { pub inbox: PathBuf, pub root: PathBuf, pub items: Vec<SortItem>, pub warnings: Vec<String> }
#[derive(Debug, Clone, Serialize)]
pub struct SortItem {
    pub jxl_name: String,                 // 表示用（to_string_lossy）
    pub paired_jpeg_name: Option<String>,
    pub taken_at: Option<String>,         // "2026-11-23 23:41:00"
    pub action: SortAction,
    #[serde(skip)] pub(crate) jxl_path: PathBuf,
    #[serde(skip)] pub(crate) paired_jpeg_path: Option<PathBuf>,
}
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SortAction { Move { folder: String, jpeg: JpegSource, overwrite: bool }, Keep { reason: KeepReason } }
#[derive(Debug, Clone, Copy, Serialize, PartialEq)] #[serde(rename_all = "snake_case")]
pub enum JpegSource { Paired, Generate }
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum KeepReason {
    NoCaptureDate, Unreadable { message: String }, AmbiguousPair { candidates: Vec<String> }, HdrWithoutPair,
    NameCollision { others: Vec<String> }, OverwriteNotApproved, TrashUnavailable { message: String },
    Failed { message: String },
}
```

- Produces（crate 内）: `sort::date::{CaptureTime, parse_exif_datetime(&str) -> Option<CaptureTime>, folder_name(&CaptureTime, cutoff_hour: u8) -> String}`、
  `CaptureTime::display(&self) -> String`（`YYYY-MM-DD HH:MM:SS`）、`decode::jxl_container_is_complete(path) -> Result<bool>`
  （最後の箱が長さ 0（ファイル末尾まで）なら `true`。ISOBMFF として正当で、この場合は途中で切れても見分けられない。実物がこの形でないことは Task 1 の関門で確かめる）
- 並び順: `items` は `jxl_name` の小文字で昇順、同じなら元の名前で昇順（`gui/src/commands.rs` の `sort_entries` と同じ規則）

- [ ] **Step 1: 日付の失敗するテストを書く**（`test-integrity` を起動してから。spec §11 の日付の項を逐語で）

```rust
#[test] fn before_the_cutoff_goes_to_the_previous_day() {
    assert_eq!(folder("2026:11:24 03:59:59", 4), "261123");
    assert_eq!(folder("2026:11:24 04:00:00", 4), "261124");
}
#[test] fn the_spec_examples() {
    assert_eq!(folder("2026:11:23 23:00:00", 4), "261123");
    assert_eq!(folder("2026:11:24 01:30:00", 4), "261123");
}
#[test] fn crossing_a_year_and_a_month() {
    assert_eq!(folder("2027:01:01 02:00:00", 4), "261231");
    assert_eq!(folder("2028:03:01 01:00:00", 4), "280229"); // 閏年
    assert_eq!(folder("2026:03:01 01:00:00", 4), "260228");
}
#[test] fn cutoff_zero_is_the_calendar_day() { assert_eq!(folder("2026:11:24 00:00:01", 0), "261124"); }
#[test] fn parse_accepts_trailing_nul_and_spaces() { /* "2026:11:24 04:00:00\0" と末尾の空白 */ }
#[test] fn parse_rejects_blank_and_impossible_values() {
    // "    :  :     :  :  "・"0000:00:00 00:00:00"・"2026:02:30 10:00:00"・"2026:11:24 24:00:00" は None
}
```

- [ ] **Step 2: 計画の失敗するテストを書く**（`core/src/sort/scan.rs` の `mod tests`。受け箱とルートは `tempfile` の一時ディレクトリ）

`sort::test_jxl::with_metadata(exif: Option<Vec<u8>>, xmp: Option<&[u8]>) -> Vec<u8>` が `sort_base.jxl` のコードストリームを `ftyp`・`Exif`・
`xml `・`jxlc` の箱で包み、`sort::test_jxl::exif_with_date(Some("2026:11:23 23:41:00"))` が kamadak-exif の `Writer` で `DateTimeOriginal` 入りの TIFF を作る。
対の JPEG は `FF D8 … FF D9` で終わる小さな実 JPEG（`image` で書く）。テスト（各テストの冒頭で、対象の写真が受け箱にあり計画に現れたことを前提として assert する）:

- `a_jxl_moves_to_its_capture_day_folder` — `Move { folder: "261123", jpeg: Generate, overwrite: false }`、`taken_at == "2026-11-23 23:41:00"`
- `a_same_named_jpeg_is_paired_regardless_of_extension_case` — `a.jxl` ＋ `a.JPEG` → `Paired`、`paired_jpeg_name == "a.JPEG"`
- `two_pair_candidates_keep_the_photo` — `a.jpg` と `a.jpeg` → `AmbiguousPair { candidates: ["a.jpeg", "a.jpg"] }`
- `an_hdr_jxl_without_a_paired_jpeg_stays_in_the_inbox` — `hdr_pq.jxl` のコードストリームを撮影日入りの Exif と包んだ JXL だけ → `HdrWithoutPair`。
  `an_hdr_jxl_with_a_paired_jpeg_moves` — 同じ JXL ＋ 対の JPEG → `Move { jpeg: Paired, .. }`（spec §7.2。`sort::test_jxl` にコードストリームを差し替えて包む関数を足す）
- `a_jxl_without_capture_date_stays_in_the_inbox` — Exif なし → `NoCaptureDate`
- `a_jxl_with_only_datetime_stays_in_the_inbox` — `DateTime` だけ → `NoCaptureDate`（Review Focus 3）
- `a_file_named_jxl_that_is_not_jxl_is_unreadable` — 中身が PNG → `Unreadable`
- `a_truncated_jxl_with_a_paired_jpeg_stays_in_the_inbox` — `jxlc` の途中で切った JXL ＋ 正常な対の JPEG → `Unreadable`、
  `EOI_missing_paired_jpeg_stays_in_the_inbox` — 末尾の `FF D9` を落とした対の JPEG → `Unreadable`（Review Focus 1・D-3）
- `orphan_jpegs_and_subfolders_are_not_listed` — 対の無い `b.jpg`・`sub/c.jxl`・`notes.txt` は `items` に現れない（前提: 同じ受け箱の `a.jxl` は現れる）
- `case_only_different_names_with_the_same_destination_are_all_kept` — 同じ撮影日の `A.jxl` と `a.jxl` → 両方 `NameCollision`。撮影日が違えば両方 `Move`
- `an_existing_jxl_or_jpeg_in_the_destination_is_an_overwrite` — `root/261123/A.JXL` だけ、`root/261123/jpeg/a.jpg` だけ、のそれぞれで `overwrite: true`
- `the_inbox_and_root_must_not_nest` — 同じ・root が inbox の中・inbox が root の中で `validate_sort_folders` が文言どおりの `Err`
- `config_out_of_range_is_rejected` — `cutoff_hour: 24`・`quality: 0`・`quality: 101`

Run: `cargo test -p picture-tool-core sort::`
Expected: コンパイルエラー

- [ ] **Step 3: 実装する**

`plan_sort` は `validate_sort_folders` → `read_dir(inbox)`（ファイルだけ。シンボリックリンクは辿らない）→ 小文字の拡張子で `.jxl` と `.jpg`/`.jpeg` を分け、
stem の小文字で対を作る → JXL ごとに `decode::sniff` が `Jxl` か・`jxl_container_is_complete`・対の JPEG の EOI・`decode::jxl_exif` から
`DateTimeOriginal`（`In::PRIMARY` の ASCII）・対の JPEG が無ければ `decode::jxl_is_hdr`（真なら `HdrWithoutPair`）→ 行き先 `root/<folder>/` と `root/<folder>/jpeg/` を `read_dir` して小文字名の集合と照合（無いフォルダーは空）→
受け箱の中の衝突（同じ行き先の同じ小文字名）を最後に判定、の順。読めない 1 枚は `Keep` にして次へ進む（`Err` は受け箱・ルートが不正なときだけ）。

- [ ] **Step 4: テストが通ることを確かめ、`make check` を通して Commit**

```bash
git commit  # feat(core): 撮影日での振り分け: 受け箱を読んで写真ごとの行き先と状態を決める
```

---

### Task 5: 配布用の JPEG を作る（メモリ予算の見積もりを含む）

spec §7.1・§7.3・§7.4。JXL 1 枚から、フル解像度・SDR・sRGB・品質指定・サイズ上限なしの JPEG を、指定したパスに書く。

**Files:**
- Create: `core/src/sort/jpeg.rs`
- Modify: `core/src/budget/estimate.rs`（`Work::Sort`）
- Modify: `core/src/lib.rs`（計測用の `#[doc(hidden)] pub fn estimate_sort(path: &Path) -> Result<u64>`）
- Create: `core/examples/sort_peak.rs`
- Test: `core/src/sort/jpeg.rs` の `mod tests`、`core/src/budget/estimate.rs` の `mod tests`

**Interfaces:**
- Consumes: `decode::open_with_warnings`（既存。変えない）、`output_exif::build(.., ExifPolicy::KeepAll)`・`decode::jxl_xmp`・`metadata::xmp::{without_properties, DIVERGENT, MAX_XMP_PACKET_LEN}`・`Embed.xmp`（Task 3）
- Produces（crate 内）:
  - `pub(crate) fn sort::jpeg::write_distribution_jpeg(jxl: &Path, header: &decode::Header, quality: u8, dest: &Path) -> Result<Vec<String>>` —
    `dest` を `File::create`（既存の残骸は切り詰めて上書き）して書き、警告を返す。**借りない版**（借りるのは Task 7 の実行側）
  - `Work::Sort` — 区間は「デコード」「`into_rgb8`（元画像 ＋ RGB8）」「エンコード（RGB8 ＋ `encoder(p)`。元画像は `into_rgb8` で手放す）」の最大。
    候補（`candidate`）の項は無い（品質の探索をしない）
- 警告の文言（既存に揃える）: `Writing without EXIF: ...`（読めない・組めない・`MAX_EXIF_TIFF_LEN` 超え）、`Writing without XMP: XMP of {n} bytes does not fit in a JPEG segment`、
  `Writing without XMP: failed to read XMP from {path}: {e}`

- [ ] **Step 1: 失敗するテストを書く**（`test-integrity` を起動してから）

- `the_jpeg_has_the_full_resolution_and_orientation` — `rotated.jxl`（向き付き）から作った JPEG の寸法が `decode::open` の寸法と同じ
- `the_jpeg_carries_srgb_icc_and_all_exif` — GPS・`BodySerialNumber`・`DateTimeOriginal` 入りの JXL（`sort::test_jxl` で組む）から作った JPEG に、
  sRGB の ICC と、GPS の緯度と `BodySerialNumber` が残り、Orientation が 1
- `the_jpeg_carries_xmp_without_divergent_properties` — `dc:title` と `tiff:Orientation` を持つ XMP → JPEG の XMP に `dc:title` があり `tiff:Orientation` が無い
- `an_oversized_xmp_is_dropped_with_a_warning` — 65,505 バイトの XMP → XMP なしで書け、警告が `Writing without XMP: XMP of 65505 bytes`
- `quality_is_applied_without_a_size_limit` — 同じ入力の品質 50 と 95 で、95 の方が大きく、どちらも書ける
- `estimate.rs`: `sort_estimate_covers_decode_and_full_resolution_encode` — x66 相当のヘッダ（既存の `x66(ColorType::Rgb16)`）で、
  `estimate(&h, &Work::Sort)` が「デコードの区間」「`o + 3p`」「`3p + encoder(p)`」のどれ以上でもある

Run: `cargo test -p picture-tool-core sort::jpeg budget::estimate`
Expected: コンパイルエラー

- [ ] **Step 2: 実装する**

`open_with_warnings` → `into_rgb8`（元画像を手放す）→ `encode::encode_jpeg(Pixels::Rgb(&rgb), quality, &Embed { icc: Some(color::srgb_icc()), exif, xmp })` → `File::create(dest)` と
`write_all_and_flush` 相当（`lib.rs` の `write_all_and_flush` を `pub(crate)` にして使う）。XMP は UTF-8 として読めなければ警告して捨てる。

- [ ] **Step 3: テストが通ることを確かめる**

- [ ] **Step 4: 実物でピーク RSS を測る**

`core/examples/sort_peak.rs <jxl> <dest.jpg>` は `estimate_sort` を stderr に出し、1 枚を `execute_sort` 相当で作る（Task 7 前なので
`#[doc(hidden)] pub fn write_distribution_jpeg_for_measure(path, quality, dest)` を `lib.rs` に足し、予算を借りずに呼ぶ）。
実物の 67MP・16bit の JXL（Task 1 のもの）で 5 回測り、全値と見積もりを実施メモに貼る。**見積もりが実測を下回ったら係数を直す**（spec §7.4）。

- [ ] **Step 5: `make check` を通して Commit**

```bash
git commit  # feat(core): 撮影日での振り分け: JPEG XL からフル解像度・SDR の配布用 JPEG を作る
```

---

### Task 6: 1 枚の移動（一時ファイル・検証・ゴミ箱・置き換え・受け箱の削除）

spec §6.5 と §6.4 のゴミ箱。写真が消える事態を作らない順序で 1 枚を移す。失敗は段ごとに注入して試す。

**Files:**
- Create: `core/src/sort/transfer.rs`
- Test: `core/src/sort/transfer.rs` の `mod tests`

**Interfaces:**
- Consumes: `SortItem`（Task 4）、`sort::jpeg::write_distribution_jpeg`（Task 5）
- Produces（crate 内）:

```rust
pub(crate) trait Discard: Sync {
    /// 上書きの前に、そのフォルダーで古い版をゴミ箱へ送れるか確かめる（Task 7 の OS 実装は Windows でだけ試す）
    fn check_folder(&self, dir: &Path) -> Result<()>;
    fn discard(&self, path: &Path) -> Result<()>;
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Stage { WriteJpeg, CopyJxl, Discard, PlaceJpeg, PlaceJxl, RemoveInbox }
pub(crate) struct Hooks<'a> {
    pub discard: &'a dyn Discard,
    /// テストが段ごとに失敗を注入する。本番は常に Ok
    pub before: &'a (dyn Fn(Stage) -> std::io::Result<()> + Sync),
}
pub(crate) enum Outcome { Moved { overwrote: bool, warnings: Vec<String> }, Kept { reason: KeepReason, warnings: Vec<String> } }
/// `item.action` が `Move` の写真だけを受け取る。`header` は JPEG を作る写真（`Generate`）のときだけ Some
pub(crate) fn transfer(item: &SortItem, root: &Path, quality: u8, overwrite_approved: bool,
                       header: Option<&decode::Header>, hooks: &Hooks) -> Outcome;
```

段の順序（spec §6.5 を逐語で実装に落としたもの）:

1. `root/<folder>/jpeg/` を作る。`WriteJpeg`: `.<stem>.jpg.picture-tool-tmp` に対の JPEG をコピーしてバイト比較、または `write_distribution_jpeg`
2. `CopyJxl`: `root/<folder>/.<jxl名>.picture-tool-tmp` に JXL をコピーしてバイト比較
3. 行き先の同名（小文字で照合）を探し直す。あって `overwrite_approved` でない、または計画で `overwrite: false` だったのに現れたら、一時ファイルを消して
   `Failed { "... appeared in the destination" }`。あって承認済みなら `check_folder` → `Discard`（JPEG・JXL の古い版の順）。失敗したら一時ファイルを消して `TrashUnavailable`。
   古い JPEG をゴミ箱へ送った後に古い JXL で失敗したときは、行き先に古い JXL だけが残り JPEG が無い状態になるので、
   「古い JPEG はゴミ箱へ送った。行き先には古い JXL だけが残っている」旨の警告を添える
4. `PlaceJpeg` → `PlaceJxl`（一時ファイルを最終名へ `rename`）。`PlaceJxl` が失敗したら JXL の一時ファイルを消し、`Kept { Failed }` に
   「行き先には新しい JPEG だけが置かれ、JXL は受け箱に残っている（上書きなら古い JXL はゴミ箱にある）」旨の警告を添える（受け箱の JXL と対の JPEG は消さない）。
   この順序では spec §6.5 の「新しい JPEG と古い JXL」の混在は起きず、代わりにこの状態になる（写真は消えていない）
5. `RemoveInbox`: 受け箱の JXL と対の JPEG を消す。失敗は `Moved` の警告（行き先と受け箱の両方にある）

- [ ] **Step 1: 失敗するテストを書く**（`test-integrity` を起動してから）

テスト用の `Discard` は、送られたファイルを一時ディレクトリ `trash/` へ移して記録する実装と、常に失敗する実装と、2 回目だけ失敗する実装の 3 つ。
各テストの最後に「JXL のバイト列が受け箱か行き先のどちらかに必ずある」ことを共通の assert（`assert_photo_survives`）で確かめる。

- `a_paired_photo_is_moved_byte_for_byte` — 行き先の JXL と `jpeg/<stem>.jpg` が受け箱の元とバイト単位で同じ。受け箱から消えている。一時ファイルが残っていない
- `a_paired_jpeg_is_renamed_to_dot_jpg` — 受け箱の `a.JPEG` が `jpeg/a.jpg` として置かれ、中身は元のまま（spec §6.2）
- `a_generated_jpeg_is_placed_next_to_the_jxl` — `Generate` で `jpeg/<stem>.jpg` ができ、JPEG として読める（前提: 計画が `Generate` だった）
- `failure_at_each_stage_keeps_the_photo` — `WriteJpeg`・`CopyJxl`・`Discard`・`PlaceJpeg` のそれぞれで失敗を注入 → `Kept`、受け箱に JXL と対の JPEG が元のまま、
  行き先に一時ファイルが無い（前提: 注入しなければ同じ入力が `Moved` になる）
- `failure_while_placing_the_jxl_reports_a_mixed_state` — `PlaceJxl` で失敗 → `Kept`、警告に「新しい JPEG だけが置かれた」旨、受け箱の JXL が残る
- `failure_after_trashing_only_the_old_jpeg_is_reported` — 承認済みの上書きで 2 回目だけ失敗する `Discard` → `TrashUnavailable`、古い JPEG はテスト用の `trash/` にあり、
  行き先の古い JXL が元のまま、警告に「古い JXL だけが残っている」旨、受け箱の JXL と対の JPEG が元のまま
- `failure_while_removing_from_the_inbox_is_a_warning` — `RemoveInbox` で失敗 → `Moved`、警告あり、行き先にも受け箱にもある
- `an_approved_overwrite_sends_both_old_versions_to_the_trash` — 行き先の古い `A.JXL` と `jpeg/a.jpg` がテスト用の `trash/` にあり、新しいものが置かれる
- `an_overwrite_that_cannot_reach_the_trash_keeps_the_photo` — 失敗する `Discard` → `TrashUnavailable`、行き先の古い版が元のまま
- `a_name_that_appears_in_the_destination_after_planning_is_not_overwritten` — 計画は `overwrite: false`、`transfer` の前に行き先へ同名を置く → `Failed`、置いた方が元のまま（Review Focus 5）
- `names_with_japanese_and_spaces_are_moved_intact` — `夜景 01.jxl` と `夜景 01.JPG`（Review Focus 2）

Run: `cargo test -p picture-tool-core sort::transfer`
Expected: コンパイルエラー

- [ ] **Step 2: 実装し、テストが通ることを確かめる**

- [ ] **Step 3: `make check` を通して Commit**

```bash
git commit  # feat(core): 撮影日での振り分け: 写真が消えない順序で 1 枚を移す
```

---

### Task 7: 実行（専用プール・予算・キャンセル・OS のゴミ箱・残骸の警告）

**Files:**
- Create: `core/src/sort/run.rs`、`core/src/sort/trash.rs`
- Modify: `core/Cargo.toml`（`trash = "=5.4.0"`）、`core/src/sort/mod.rs`（`execute_sort` を公開。Task 4 で付けた `allow(dead_code)` を外す）、`core/src/lib.rs`（crate ドキュメントの公開 API の地図に `sort` の行）
- Test: `core/src/sort/run.rs` の `mod tests`

**Interfaces:**
- Consumes: `plan_sort`（Task 4）、`transfer`・`Discard`・`Hooks`（Task 6）、`Work::Sort`（Task 5）
- Produces（公開。`core::sort`）:

```rust
#[derive(Debug, Clone, Serialize, Default)]
pub struct SortReport { pub moved: Vec<MovedPhoto>, pub kept: Vec<KeptPhoto>, pub not_started: Vec<String>, pub warnings: Vec<String> }
#[derive(Debug, Clone, Serialize)]
pub struct MovedPhoto { pub jxl_name: String, pub folder: String, pub jpeg: JpegSource, pub overwrote: bool, pub warnings: Vec<String> }
#[derive(Debug, Clone, Serialize)]
pub struct KeptPhoto { pub jxl_name: String, pub reason: KeepReason, pub warnings: Vec<String> }
/// `overwrite` が偽なら、上書きになる写真を `OverwriteNotApproved` で残して他を進める（CLI の `--overwrite` なし）
pub fn execute_sort(plan: &SortPlan, config: &SortConfig, overwrite: bool, on_progress: Option<ProgressCallback>) -> SortReport;
```

- `sort::trash::OsTrash`（`Discard` の OS 実装）: `discard` は `trash::delete` を、プロセス全体の `static TRASH_LOCK: Mutex<()>` を取ってから呼ぶ。
  `check_folder` は Windows だけ、そのフォルダーに `.picture-tool-trash-probe` を作って `trash::delete` → `trash::os_limited::list()` に
  元の親がそのフォルダーで名前が一致する項目があれば `purge_all` して `Ok`、無ければ `Err("the Recycle Bin is not available in {dir}")`。結果は実行中フォルダーごとに覚える。
  Windows 以外は常に `Ok`（Linux の `trash` は完全に削除しない。Global Constraints の調査）
- 計画の `Keep` の写真はそのまま `kept` に入れる。`moved`・`kept`・`not_started` の合計は計画の `items` の数と一致する
- 進捗は「着手した写真」で数える（`process_batch_in` と同じく、取り消しの確認 → 予算（`Generate` のときだけ `probe` と `Work::Sort`）→ 取り消しの確認 → `transfer`）
- 終わったら、今回 `Move` だった写真の行き先フォルダー（`root/<folder>/` と `jpeg/`）にある `*.picture-tool-tmp` を列挙し、
  `Leftover temporary file: {path}` の警告にする（消さない）

- [ ] **Step 1: 失敗するテストを書く**（`test-integrity` を起動してから。`execute_with(plan, config, overwrite, on_progress, &dyn Discard, threads: Option<usize>)` を crate 内に置いて呼ぶ）

- `every_planned_photo_is_accounted_for` — 移る・残る（`NoCaptureDate`）・上書きの混ざった受け箱で、`moved + kept + not_started == items`。
  対の無い `b.jpg` と `notes.txt` は受け箱に元のまま残る（前提: 同じ受け箱の `a.jxl` は移った）
- `without_overwrite_the_overwrite_photos_stay_and_others_move` — `overwrite: false` で上書きの写真は `OverwriteNotApproved`、受け箱に残る。他は移る
- `cancelling_after_the_first_photo_leaves_the_rest_in_the_inbox` — 1 スレッド、1 枚目の進捗で `false` → 残りは `not_started` で受け箱にある（前提: 取り消さなければ全部移る）
- `a_leftover_temp_file_is_overwritten_and_reported` — 行き先に前回の `.a.jpg.picture-tool-tmp`（中身はゴミ）を置いて実行 → `a` は移り、正式な `jpeg/a.jpg` の中身が正しい。
  別の写真 `b` の残骸 `.b.jpg.picture-tool-tmp`（今回の受け箱に `b` は無い）が警告に出て、消されていない（Review Focus 4）
- `a_photo_removed_from_the_inbox_after_planning_fails_alone` — 計画の後に受け箱の 1 枚を消す → その 1 枚は `Failed`、他は移る（Review Focus 5）

Run: `cargo test -p picture-tool-core sort::run`
Expected: コンパイルエラー

- [ ] **Step 2: 実装し、テストが通ることを確かめる**

- [ ] **Step 3: `make check` を通して Commit**（`allow(dead_code)` を外した状態で clippy が通ること）

```bash
git commit  # feat(core): 撮影日での振り分け: 計画を専用プールで実行し、古い版を OS のゴミ箱へ送る
```

---

### Task 8: CLI の `sort` サブコマンド

spec §10。既存の `picture-tool -i ... -o ...` を変えずに動かしたまま足す。

**Files:**
- Modify: `cli/src/main.rs`（`Args` に `#[command(subcommand)] command: Option<Command>`、`#[command(subcommand_negates_reqs = true, args_conflicts_with_subcommands = true)]`。
  `input` は `#[arg(short, long, required = true)] input: Option<PathBuf>` に変え、変換の経路で取り出す）
- Create: `cli/src/sort.rs`（`SortArgs` と実行・表示・終了コード）
- Modify: `README.md`（CLI の節と終了コードの表に `sort`）

**Interfaces:**
- Consumes: `core::sort::{SortConfig, validate_sort_config, plan_sort, execute_sort, SortPlan, SortReport, SortAction, KeepReason}`
- Produces:
  - `picture-tool sort --inbox <DIR> --root <DIR> [--cutoff-hour 4] [--quality 90] [--overwrite] [--dry-run]`。
    `--cutoff-hour` は `value_parser!(u8).range(0..=23)`、`--quality` は `range(1..=100)`
  - `pub fn plan_line(item: &SortItem) -> String` — タブ区切りで `名前・撮影日時（無ければ "-"）・行き先（"261123" か "inbox"）・"move"/"generate"・状態（"overwrite"・理由・空）`
  - `pub fn keep_reason_text(reason: &KeepReason) -> String` — `no capture date` / `unreadable: {message}` / `ambiguous pair: a.jpg, a.jpeg` /
    `hdr without a paired jpeg` / `name collision: A.jxl` / `would overwrite (use --overwrite)` / `recycle bin unavailable: {message}` / `failed: {message}`
  - `pub fn sort_exit_code(report: &SortReport) -> ExitCode` — `kept` と `not_started` が空なら 0、それ以外 1（警告は 0 のまま）

- [ ] **Step 1: 失敗するテストを書く**（`test-integrity` を起動してから）

- `the_existing_invocation_still_parses` — `["picture-tool", "-i", "in", "-o", "out"]` が `command: None` で通る
- `sort_parses_without_input` — `["picture-tool", "sort", "--inbox", "a", "--root", "b"]` が通り、`cutoff_hour == 4`・`quality == 90`・`overwrite == false`・`dry_run == false`
- `neither_input_nor_subcommand_is_an_error` — `["picture-tool"]` が `Err`
- `cutoff_hour_out_of_range_is_rejected` — `--cutoff-hour 24` が `Err`
- `plan_lines_show_destination_and_action` — `Move { "261123", Paired, true }` と `Keep { NoCaptureDate }` の行
- `exit_code_is_one_when_any_photo_stays` — `kept` が 1 件で 1、`moved` だけで警告ありなら 0、空の報告（対象 0 枚）で 0

Run: `cargo test -p picture-tool`
Expected: FAIL / コンパイルエラー

- [ ] **Step 2: 実装する**

`--dry-run` は `plan_sort` の結果を `plan_line` で stdout に出して 0（計画の `Err` は 1）。実行は `execute_sort`、進捗は既存の変換と同じく端末のときだけ `\r` で出す。
結果は移った写真を stdout、残った写真と理由・警告を stderr。起動時の失敗（受け箱・ルートの不正）は `anyhow` の `Err` で 1。

- [ ] **Step 3: 実際の受け箱で動かす**

一時ディレクトリに `sort_base.jxl` 由来の写真 3 枚（移る・撮影日なし・上書き）を置き、`--dry-run`・`--overwrite` なし・`--overwrite` で実行し、
出力と終了コードと受け箱・ルートの中身を実施メモに貼る。`--overwrite` の確かめは Linux のホームのゴミ箱に入るので、確かめた後に利用者のゴミ箱から消す
（`~/.local/share/Trash/files/` と `info/` の該当分だけ）。

- [ ] **Step 4: README の CLI の節と終了コードを直し、`make check` を通して Commit**

```bash
git commit  # feat(cli): 撮影日での振り分け: sort サブコマンドを足す
```

---

### Task 9: GUI の Rust 側（登録の保存・コマンド・同時実行の拒否・上書きの確認）

spec §8 の Rust 側と §9。

**Files:**
- Modify: `gui/src/commands.rs`（コマンド 6 つ）、`gui/src/state.rs`（`busy`・`sort_cancel`）、`gui/src/main.rs`（`generate_handler!`）、
  `gui/src/types.rs`（`SortSettings`・`SortFolder`、`mod contract` に振り分けの DTO とイベント名）、`gui/src/security.rs`（モジュールコメントの表）
- Regenerate: `gui-frontend/src/lib/dto.contract.ts`
- Modify: `gui-frontend/src/lib/types.ts`（契約に載せる振り分けの DTO を写す。再生成した契約が import するので、同じコミットに入れないと `bun run typecheck` が落ちる）

**Interfaces:**
- Consumes: `core::sort::*`（Task 4・7）
- Produces（Tauri コマンド。**どれもパスを引数に取らない**）:

| コマンド | 引数 | 戻り値 | 内容 |
|---|---|---|---|
| `load_sort_settings` | — | `SortSettings` | store `sort.json` から読む。保存されたパスが今は無い・入れ子なら `None` にして返す（保存値は消さない） |
| `pick_sort_folder` | `target: SortFolder`（`"inbox"` / `"root"`） | `Option<SortSettings>` | Rust 側でフォルダー選択ダイアログ（題 `受け箱を選択` / `振り分け先のルートを選択`）。キャンセルで `None`。もう一方と同じ・入れ子なら `Err("受け箱とルートに、同じフォルダーや一方の中のフォルダーは選べません")` |
| `save_sort_options` | `cutoff_hour: u8, quality: u8` | `SortSettings` | `validate_sort_config` を通して保存 |
| `preview_sort` | — | `SortPlan` | 保存した受け箱・ルート・設定で `plan_sort`（`spawn_blocking`） |
| `run_sort` | — | `Option<SortReport>` | 下の順。**上書きの確認を拒否したら `None`**（何もしない） |
| `cancel_sort` | — | `()` | `sort_cancel` を立てる |

```rust
#[derive(Serialize, Deserialize)] pub struct SortSettings { pub inbox: Option<String>, pub root: Option<String>, pub cutoff_hour: u8, pub quality: u8 }
#[derive(Deserialize)] #[serde(rename_all = "lowercase")] pub enum SortFolder { Inbox, Root }
```

- `run_sort` の順: `busy` を取る（取れなければ `変換または振り分けを実行中です`）→ 保存値を読み `validate_sort_folders` → `plan_sort`（実行時の受け箱で判定し直す）→
  上書きがあれば OS ネイティブの確認（`confirm_overwrite`）→ 承認なら `execute_sort(.., overwrite: true, ..)`、拒否なら `None`。
  `sort_cancel` を `false` に戻してから実行し、進捗は `sort-progress` に `ProgressPayload` で流す。
  `plan_sort` と `execute_sort` はどちらも `spawn_blocking` の中で呼ぶ（確認ダイアログはその 2 つの間に挟む）。
  既存の `progress_callback`（`gui/src/commands.rs`）はイベント名を `processing-progress` に固定しているので、イベント名を引数に取る形に変え、
  変換は `processing-progress` と `cancel_flag`、振り分けは `sort-progress` と `sort_cancel` を渡す（変換の挙動は変えない）
- `process_images` も同じ `busy` を取る（同時実行の拒否。spec §8）。`busy` は RAII のガード（`BusyGuard`）で、panic でも戻る（`main.rs` の `PromptGuard` と同じ形）
- `fn overwrite_message(plan: &SortPlan) -> String`（純関数）: `上書きになる写真が {n} 枚あります。\n古い版はゴミ箱へ送ります。\n\n振り分け先: {root}\n{先頭 5 件の「yymmdd/名前」}\n・他 {n-5} 件`。
  ボタンは `上書きする` / `やめる`

- [ ] **Step 1: 失敗するテストを書く**（`test-integrity` を起動してから。コマンド本体ではなく純関数と状態を試す既存の形に揃える）

- `overwrite_message_lists_count_root_and_first_five_names` — 7 枚で 5 件と `他 2 件`、3 枚で `他` が出ない
- `busy_rejects_a_second_job_and_is_released_on_drop` — 取ったまま 2 回目が `Err`、ガードを落とすと取れる。panic で巻き戻しても取れる
- `sort_settings_drop_folders_that_no_longer_nest_safely` — 保存値の受け箱とルートが入れ子なら両方 `None` で返る（判定関数 `sanitize_settings` を試す）
- `contract` — 再生成した `dto.contract.ts` に `SortSettings`・`SortPlan`（`Move`/`Keep` の各理由を 1 つずつ含む代表値）・`SortReport`・`sort-progress` が載る

Run: `cargo test -p picture-tool-gui`
Expected: FAIL / コンパイルエラー

- [ ] **Step 2: 実装し、契約を再生成する**

Run: `UPDATE_DTO_CONTRACT=1 cargo test -p picture-tool-gui contract`

再生成した契約が import する振り分けの型（`SortSettings`・`SortPlan`・`SortItem`・`SortAction`・`KeepReason`・`JpegSource`・`SortReport` など）を `gui-frontend/src/lib/types.ts` に写し、`cd gui-frontend && bun run typecheck` を通す。

- [ ] **Step 3: `security.rs` のモジュールコメントの表に 3 行を足す**

| 操作 | 境界 |
|---|---|
| 振り分けの登録（受け箱・ルート） | Rust 側が開いたフォルダー選択ダイアログの戻り値だけ。Rust が保存し Rust が読む。webview はパスを渡せない |
| 振り分けの移動（受け箱から消す） | 受け箱の直下の `.jxl` と対の JPEG のうち、同じ中身が行き先にあることを確かめたものだけ。元ファイルの削除の確認は出さない（移動であって写真は失われない） |
| 振り分けの上書き | 実行ごとに OS ネイティブの確認ダイアログで承認。古い版は OS のゴミ箱へ。書き込みは登録したルートの配下だけ |

表の後に、既存の `WritableRoots` と違って登録が起動をまたいで残ること、それでも webview にできるのは「利用者が登録した受け箱の写真を、登録したルートへ移す」までであることを 1 段落で書く（spec §9）。

- [ ] **Step 4: `make check` を通して Commit**

```bash
git commit  # feat(gui): 撮影日での振り分け: 受け箱とルートの登録と、振り分けの実行コマンドを足す
```

---

### Task 10: GUI のフロント（振り分けモード）

spec §8。既存のトークンとプリミティブ（`Button`・`Card`・`Dialog`・`Select`・`Slider`・`LinearProgress` など）で組む。

**Files:**
- Modify: `gui-frontend/src/lib/api.ts`（6 関数）、`gui-frontend/src/lib/shell/modes.ts`（`"sort"`）、
  `gui-frontend/src/lib/shell/columns.ts`（`sort: { default: 320, min: 260, max: 480 }`）、`gui-frontend/src/lib/shell/AppShell.svelte`（振り分けでは左カラムとそのハンドルを出さない。D-5）、
  `gui-frontend/src/App.svelte`（モードの分岐と、変換・振り分けの実行中は他方のボタンを無効にする）、`gui-frontend/e2e/stub.ts`（振り分けのコマンド）
- Create: `gui-frontend/src/lib/sort/sortRun.svelte.ts`、`gui-frontend/src/lib/sort/SortList.svelte`（中央）、`gui-frontend/src/lib/sort/SortPanel.svelte`（右）、
  `gui-frontend/src/lib/sort/SortResultDialog.svelte`、`gui-frontend/src/lib/sort/sortLabels.ts`（理由・状態の日本語。純関数）
- Test: `gui-frontend/src/lib/sort/sortLabels.test.ts`、`gui-frontend/e2e/sort.spec.ts`、既存の `shell.spec.ts` / `a11y.spec.ts` のモード数の期待（3 → 4）

**Interfaces:**
- Consumes: Task 9 のコマンドと DTO
- Produces:
  - `modes.ts` に `{ value: "sort", label: "振り分け", icon: "⇲" }`（rail 幅 80px に収まることを e2e のスクリーンショットで確かめる）
  - `sortLabels.ts`: `keepReasonLabel(reason: KeepReason): string`（`撮影日時が読めない`・`読めない: …`・`同じ名前の JPEG が複数ある`・`HDR で対の JPEG が無い`・`名前が衝突`・`上書きを承認していない`・`ゴミ箱へ送れない`・`失敗: …`）、
    `summarize(plan: SortPlan): { photos: number; folders: number; overwrites: number; kept: number }`
  - `createSortRun()`: `settings`・`plan`・`running`・`progress`・`result` と `load()`・`pickFolder(target)`・`saveOptions()`・`refresh()`・`run()`・`cancel()`。
    一覧は開いたとき・設定を変えたとき・実行の後・「読み直す」ボタンで `preview_sort` を呼び直す（spec §8）
  - 一覧の各行: ファイル名・撮影日時・行き先・`JPEG を移す` / `JPEG を作る`・状態（`上書き` の印 / 理由）。右パネルの要約は `{photos} 枚 → {folders} フォルダー`・`うち上書き {n} 枚`・`受け箱に残る {n} 枚`

- [ ] **Step 1: 失敗するテストを書く**（`test-integrity` を起動してから）

- `sortLabels.test.ts`: `summarize` が `Move` の行き先の重複を数えない・`Keep` を枚数に入れない、`keepReasonLabel` が全理由に文言を返す
- `e2e/sort.spec.ts`（スタブの計画に、移る・作る・上書き・撮影日なし・名前の衝突を 1 行ずつ）:
  - `振り分けモードに一覧と行き先が出る` — 5 行、`261123` と `受け箱に残す`、上書きの行に `上書き` の印（一覧の容器にスコープ）
  - `要約が枚数・フォルダー数・上書き数を出す`
  - `受け箱かルートが未登録なら実行できない` — `run` ボタンが無効で、登録を促す文言がある
  - `実行すると進捗を出し、結果に移った枚数と残った理由を出す` — スタブの `run_sort` が `sort-progress` を 1 回流してから報告を返す
  - `上書きを拒否したら何も変わらない` — スタブの `run_sort` が `null` → 結果ダイアログを出さず、トーストで `上書きをやめました`、一覧はそのまま
  - `振り分けの実行中は変換を開始できない` — 変換モードの実行ボタンが無効（前提: 実行前は有効）
  - `変換の実行中は振り分けを開始できない` — 振り分けモードの実行ボタンが無効（前提: 実行前は有効）
  - `振り分けモードでは左カラムが出ない`

Run: `cd gui-frontend && bun test && bun run e2e -- sort.spec.ts`
Expected: FAIL

- [ ] **Step 2: 実装し、テストが通ることを確かめる**

Run: `cd gui-frontend && bun test && bun run typecheck && bun run e2e`
Expected: 全件 PASS（既存の spec を含む）

- [ ] **Step 3: 見た目を利用者に 1 回で見てもらう**

`vite dev` ＋ スタブで、振り分けモードの一覧（ライト・ダーク）・上書きの印・結果ダイアログのスクリーンショットを 1 枚にまとめてスクラッチに置き、利用者に見てもらう。
はみ出しは溢れ検査だけで判定しない（memory: overflow-tests-miss-flex-shrink）。

- [ ] **Step 4: `make check` を通して Commit**

```bash
git commit  # feat(gui): 撮影日での振り分け: 振り分けモードの一覧・設定・実行・結果を足す
```

---

### Task 11: 文書と実機の確認・完了条件の照合

**Files:**
- Modify: `core/src/lib.rs`（crate ドキュメント「変換は元の画像ファイルを上書きしない。削除は `delete_originals` を立てたときだけ」に、振り分けの移動（検証済みの移動で受け箱から消す）と上書き（古い版は OS のゴミ箱）を足す。公開 API の地図に `sort` の行（Task 7 で足していなければ））
- Modify: `CLAUDE.md`（「不可逆な操作」の項に「検証済みの移動（振り分けで受け箱から消すこと）は含まない。上書きは含む」を足す）
- Modify: `README.md`（振り分けモードの使い方の節。場所の例は一般名で書く。macOS では振り分けの上書き（古い版をゴミ箱へ送る・ゴミ箱の無い場所で拒否する）を確かめていないことも書く）
- Modify: `docs/README.md`（spec の状態を「実装済み」に、この計画の行の説明を実施メモに合わせる）
- Modify: `docs/superpowers/specs/2026-11-25-sort-by-date-design.md`（状態の行と §13 の未確認のうち確かめたもの。spec の本文の規則は変えない）
- Modify: この計画の実施メモ

- [ ] **Step 1: 文書を直す**

- [ ] **Step 2: Windows の実機での確認を利用者に依頼する**（このマシンでは確かめられない）

依頼する内容を 1 つの手順書にまとめて渡す:
1. `make release` 相当で GUI を作り、受け箱とルートを登録して、LrC の書き出し（JXL だけ・JXL と JPEG）で振り分けを実行する
2. 上書きの確認ダイアログが出て、拒否で何も変わらず、承認で古い版がごみ箱に入ること
3. **ネットワークドライブ（または USB メモリ）をルートにして上書きしたとき、上書きを拒否して受け箱に残ること**（D-4 の試験が効くこと。spec §13 の未確認）
4. Google フォトに `jpeg/` の JPEG を上げて、色・明るさ・撮影日時・位置情報が LrC の書き出しと同じに見えること

結果を実施メモに書く。届くまでは「未確認」として残す。

- [ ] **Step 3: spec §11 の完了条件を 1 行ずつ照合し、実施メモに表で書く**

各行に「確かめたテスト名・計測・実機の確認」と結果を書く。確かめられなかった行は「未確認」として分ける。

- [ ] **Step 4: `make check` と `bun run e2e` を通して Commit**

```bash
git commit  # docs: 撮影日での振り分け: 振り分けの移動と上書きを不変条件と README に書き、実施メモを締める
```

---

## 実施メモ

（各タスクの実施時に、決めたこと・計測の全値・spec と食い違った点をここに書く）

### Task 1: 実物の LrC の JPEG XL を確かめる

対象は利用者が用意した実物（いつもの HDR の JXL 18 枚、同じ写真の JXL と JPEG の対 7 組）。JPEG の対は Task 2 Step 5 で使うので、ここでは JXL 25 枚だけを調べた。
実行: `cargo run --release -p picture-tool-core --example jxl_inspect -- <scratch>/lrc/hdr/*.jxl <scratch>/lrc/pair_jxl/*.jxl`（25 枚すべてエラーなしで完走）。

#### 関門の判定

| 確かめること | 結果（25 枚中） | 判定 |
|---|---|---|
| Exif 箱があり `DateTimeOriginal` が入っている | Exif 箱あり 25、`DateTimeOriginal` あり 25（`OffsetTimeOriginal` は 25 枚とも `+09:00`） | 次へ |
| 箱の長さの合計＝ファイルの長さ | `match=true` 25（箱は `JXL `・`ftyp`・`jxlp`・`Exif`・`xml `・`jxlp` の並びで、`brob` は 0） | 次へ |
| 長さ 0（ファイル末尾まで）の箱が無い | `zero_len_box=false` 25（size 0 の箱 0 個。`jxlp` は 19 枚が 1 個目 13 バイト＋最後の 1 個、6 枚が 1 個目 16 バイト＋最後の 1 個） | 次へ |
| XMP が 65,504 バイト以下 | 最小 13,667・最大 18,601 バイト。すべて `crs:` を含む | 次へ |
| Exif の TIFF が 65,527 バイト以下 | 最小 910・最大 1,158 バイト。MakerNote は 25 枚とも無し、GPS は 18 枚に有り・7 枚に無し | 次へ |
| 色が enum で、`hdr_type()` が `Pq` か `Hlg` | enum 25（原色 sRGB・白色点 D65・伝達関数 **sRGB**・意図 Perceptual）。`hdr_type()` は **25 枚すべて `None`**、`intensity_target` は 255（既定値）、ビット深度は整数 16 | **外れ（`None`）**。ICC ではなく enum なので `moxcms` feature は要らない。Task 2 は「変換不要」を確かめるだけになり、利用者へ報告する |

その他: 寸法は 9984x6656（13 枚）ほか 11 通り、向きは 25 枚とも 1（縦位置の 1 枚は 6656x9984 で焼き込み済み）。

#### 判断が要る点（利用者へ報告）

- 「HDR 出力あり・HDR sRGB (Rec.709)」の JXL でも、ヘッダ上は SDR の sRGB（伝達関数 sRGB・`intensity_target` 255）で、`hdr_type()` は `None`。
  HDR の情報がヘッダに出ない書き出しなのか、画素が 1.0 を超える拡張値として入っているのかは、このタスクの検査（ヘッダだけ）では未確認。Task 2 の実画素での確認で見る。

#### 実行結果の全文

```
=== <scratch>/lrc/hdr/20261107-DSC06871.jxl
  file_len: 9608946
  box[0] JXL  header=8 body_len=4 size_field=12
  box[1] ftyp header=8 body_len=12 size_field=20
  box[2] jxlp header=8 body_len=13 size_field=21
  box[3] Exif header=8 body_len=1156 size_field=1164
  box[4] xml  header=8 body_len=13898 size_field=13906
  box[5] jxlp header=8 body_len=9593815 size_field=9593823
  boxes_total: 9608946 file_len: 9608946 match=true zero_len_box=false
  exif: present tiff_header_offset=0 tiff_len=1152 (<= 65527: true)
  DateTimeOriginal: Some("2026-11-07 04:54:22")
  DateTime: Some("2026-11-07 22:39:58")
  OffsetTimeOriginal: Some("\"+09:00\"")
  MakerNote: absent
  GPS: present (11 fields)
  xmp: present len=13898 (<= 65504: true) contains_crs=true
  colour_encoding: enum space=Rgb primaries=Srgb white_point=D65 tf=Srgb intent=Perceptual
  hdr_type: None
  intensity_target: 255
  min_nits: 0
  bit_depth: integer 16
  xyb_encoded: true
  size: 9984x6656 (with orientation 9984x6656) orientation=1
=== <scratch>/lrc/hdr/20261107-DSC06872.jxl
  file_len: 9191721
  box[0] JXL  header=8 body_len=4 size_field=12
  box[1] ftyp header=8 body_len=12 size_field=20
  box[2] jxlp header=8 body_len=13 size_field=21
  box[3] Exif header=8 body_len=1156 size_field=1164
  box[4] xml  header=8 body_len=13892 size_field=13900
  box[5] jxlp header=8 body_len=9176596 size_field=9176604
  boxes_total: 9191721 file_len: 9191721 match=true zero_len_box=false
  exif: present tiff_header_offset=0 tiff_len=1152 (<= 65527: true)
  DateTimeOriginal: Some("2026-11-07 04:58:20")
  DateTime: Some("2026-11-07 22:40:04")
  OffsetTimeOriginal: Some("\"+09:00\"")
  MakerNote: absent
  GPS: present (11 fields)
  xmp: present len=13892 (<= 65504: true) contains_crs=true
  colour_encoding: enum space=Rgb primaries=Srgb white_point=D65 tf=Srgb intent=Perceptual
  hdr_type: None
  intensity_target: 255
  min_nits: 0
  bit_depth: integer 16
  xyb_encoded: true
  size: 9984x6656 (with orientation 9984x6656) orientation=1
=== <scratch>/lrc/hdr/20261107-DSC06873.jxl
  file_len: 8329808
  box[0] JXL  header=8 body_len=4 size_field=12
  box[1] ftyp header=8 body_len=12 size_field=20
  box[2] jxlp header=8 body_len=13 size_field=21
  box[3] Exif header=8 body_len=1156 size_field=1164
  box[4] xml  header=8 body_len=13895 size_field=13903
  box[5] jxlp header=8 body_len=8314680 size_field=8314688
  boxes_total: 8329808 file_len: 8329808 match=true zero_len_box=false
  exif: present tiff_header_offset=0 tiff_len=1152 (<= 65527: true)
  DateTimeOriginal: Some("2026-11-07 05:01:53")
  DateTime: Some("2026-11-07 22:40:11")
  OffsetTimeOriginal: Some("\"+09:00\"")
  MakerNote: absent
  GPS: present (11 fields)
  xmp: present len=13895 (<= 65504: true) contains_crs=true
  colour_encoding: enum space=Rgb primaries=Srgb white_point=D65 tf=Srgb intent=Perceptual
  hdr_type: None
  intensity_target: 255
  min_nits: 0
  bit_depth: integer 16
  xyb_encoded: true
  size: 9984x6656 (with orientation 9984x6656) orientation=1
=== <scratch>/lrc/hdr/20261107-DSC06874.jxl
  file_len: 10187384
  box[0] JXL  header=8 body_len=4 size_field=12
  box[1] ftyp header=8 body_len=12 size_field=20
  box[2] jxlp header=8 body_len=13 size_field=21
  box[3] Exif header=8 body_len=1162 size_field=1170
  box[4] xml  header=8 body_len=13915 size_field=13923
  box[5] jxlp header=8 body_len=10172230 size_field=10172238
  boxes_total: 10187384 file_len: 10187384 match=true zero_len_box=false
  exif: present tiff_header_offset=0 tiff_len=1158 (<= 65527: true)
  DateTimeOriginal: Some("2026-11-07 05:10:59")
  DateTime: Some("2026-11-07 22:40:17")
  OffsetTimeOriginal: Some("\"+09:00\"")
  MakerNote: absent
  GPS: present (11 fields)
  xmp: present len=13915 (<= 65504: true) contains_crs=true
  colour_encoding: enum space=Rgb primaries=Srgb white_point=D65 tf=Srgb intent=Perceptual
  hdr_type: None
  intensity_target: 255
  min_nits: 0
  bit_depth: integer 16
  xyb_encoded: true
  size: 9984x6656 (with orientation 9984x6656) orientation=1
=== <scratch>/lrc/hdr/20261107-DSC06876.jxl
  file_len: 12527545
  box[0] JXL  header=8 body_len=4 size_field=12
  box[1] ftyp header=8 body_len=12 size_field=20
  box[2] jxlp header=8 body_len=16 size_field=24
  box[3] Exif header=8 body_len=1162 size_field=1170
  box[4] xml  header=8 body_len=13915 size_field=13923
  box[5] jxlp header=8 body_len=12512388 size_field=12512396
  boxes_total: 12527545 file_len: 12527545 match=true zero_len_box=false
  exif: present tiff_header_offset=0 tiff_len=1158 (<= 65527: true)
  DateTimeOriginal: Some("2026-11-07 05:16:12")
  DateTime: Some("2026-11-07 22:40:31")
  OffsetTimeOriginal: Some("\"+09:00\"")
  MakerNote: absent
  GPS: present (11 fields)
  xmp: present len=13915 (<= 65504: true) contains_crs=true
  colour_encoding: enum space=Rgb primaries=Srgb white_point=D65 tf=Srgb intent=Perceptual
  hdr_type: None
  intensity_target: 255
  min_nits: 0
  bit_depth: integer 16
  xyb_encoded: true
  size: 6656x9984 (with orientation 6656x9984) orientation=1
=== <scratch>/lrc/hdr/20261107-DSC06878.jxl
  file_len: 9162553
  box[0] JXL  header=8 body_len=4 size_field=12
  box[1] ftyp header=8 body_len=12 size_field=20
  box[2] jxlp header=8 body_len=16 size_field=24
  box[3] Exif header=8 body_len=1156 size_field=1164
  box[4] xml  header=8 body_len=13910 size_field=13918
  box[5] jxlp header=8 body_len=9147407 size_field=9147415
  boxes_total: 9162553 file_len: 9162553 match=true zero_len_box=false
  exif: present tiff_header_offset=0 tiff_len=1152 (<= 65527: true)
  DateTimeOriginal: Some("2026-11-07 05:24:10")
  DateTime: Some("2026-11-07 22:40:24")
  OffsetTimeOriginal: Some("\"+09:00\"")
  MakerNote: absent
  GPS: present (11 fields)
  xmp: present len=13910 (<= 65504: true) contains_crs=true
  colour_encoding: enum space=Rgb primaries=Srgb white_point=D65 tf=Srgb intent=Perceptual
  hdr_type: None
  intensity_target: 255
  min_nits: 0
  bit_depth: integer 16
  xyb_encoded: true
  size: 9785x6523 (with orientation 9785x6523) orientation=1
=== <scratch>/lrc/hdr/20261107-DSC06879.jxl
  file_len: 7325444
  box[0] JXL  header=8 body_len=4 size_field=12
  box[1] ftyp header=8 body_len=12 size_field=20
  box[2] jxlp header=8 body_len=13 size_field=21
  box[3] Exif header=8 body_len=1156 size_field=1164
  box[4] xml  header=8 body_len=13911 size_field=13919
  box[5] jxlp header=8 body_len=7310300 size_field=7310308
  boxes_total: 7325444 file_len: 7325444 match=true zero_len_box=false
  exif: present tiff_header_offset=0 tiff_len=1152 (<= 65527: true)
  DateTimeOriginal: Some("2026-11-07 05:28:12")
  DateTime: Some("2026-11-07 22:40:39")
  OffsetTimeOriginal: Some("\"+09:00\"")
  MakerNote: absent
  GPS: present (11 fields)
  xmp: present len=13911 (<= 65504: true) contains_crs=true
  colour_encoding: enum space=Rgb primaries=Srgb white_point=D65 tf=Srgb intent=Perceptual
  hdr_type: None
  intensity_target: 255
  min_nits: 0
  bit_depth: integer 16
  xyb_encoded: true
  size: 9858x6572 (with orientation 9858x6572) orientation=1
=== <scratch>/lrc/hdr/20261107-DSC06882.jxl
  file_len: 8366847
  box[0] JXL  header=8 body_len=4 size_field=12
  box[1] ftyp header=8 body_len=12 size_field=20
  box[2] jxlp header=8 body_len=16 size_field=24
  box[3] Exif header=8 body_len=1156 size_field=1164
  box[4] xml  header=8 body_len=13920 size_field=13928
  box[5] jxlp header=8 body_len=8351691 size_field=8351699
  boxes_total: 8366847 file_len: 8366847 match=true zero_len_box=false
  exif: present tiff_header_offset=0 tiff_len=1152 (<= 65527: true)
  DateTimeOriginal: Some("2026-11-07 05:38:27")
  DateTime: Some("2026-11-07 22:40:45")
  OffsetTimeOriginal: Some("\"+09:00\"")
  MakerNote: absent
  GPS: present (11 fields)
  xmp: present len=13920 (<= 65504: true) contains_crs=true
  colour_encoding: enum space=Rgb primaries=Srgb white_point=D65 tf=Srgb intent=Perceptual
  hdr_type: None
  intensity_target: 255
  min_nits: 0
  bit_depth: integer 16
  xyb_encoded: true
  size: 9878x6585 (with orientation 9878x6585) orientation=1
=== <scratch>/lrc/hdr/20261107-DSC06885.jxl
  file_len: 6844125
  box[0] JXL  header=8 body_len=4 size_field=12
  box[1] ftyp header=8 body_len=12 size_field=20
  box[2] jxlp header=8 body_len=16 size_field=24
  box[3] Exif header=8 body_len=1156 size_field=1164
  box[4] xml  header=8 body_len=13912 size_field=13920
  box[5] jxlp header=8 body_len=6828977 size_field=6828985
  boxes_total: 6844125 file_len: 6844125 match=true zero_len_box=false
  exif: present tiff_header_offset=0 tiff_len=1152 (<= 65527: true)
  DateTimeOriginal: Some("2026-11-07 05:47:11")
  DateTime: Some("2026-11-07 22:40:53")
  OffsetTimeOriginal: Some("\"+09:00\"")
  MakerNote: absent
  GPS: present (11 fields)
  xmp: present len=13912 (<= 65504: true) contains_crs=true
  colour_encoding: enum space=Rgb primaries=Srgb white_point=D65 tf=Srgb intent=Perceptual
  hdr_type: None
  intensity_target: 255
  min_nits: 0
  bit_depth: integer 16
  xyb_encoded: true
  size: 9755x6503 (with orientation 9755x6503) orientation=1
=== <scratch>/lrc/hdr/20261107-DSC06887.jxl
  file_len: 7616398
  box[0] JXL  header=8 body_len=4 size_field=12
  box[1] ftyp header=8 body_len=12 size_field=20
  box[2] jxlp header=8 body_len=13 size_field=21
  box[3] Exif header=8 body_len=1156 size_field=1164
  box[4] xml  header=8 body_len=13897 size_field=13905
  box[5] jxlp header=8 body_len=7601268 size_field=7601276
  boxes_total: 7616398 file_len: 7616398 match=true zero_len_box=false
  exif: present tiff_header_offset=0 tiff_len=1152 (<= 65527: true)
  DateTimeOriginal: Some("2026-11-07 05:51:30")
  DateTime: Some("2026-11-07 22:40:59")
  OffsetTimeOriginal: Some("\"+09:00\"")
  MakerNote: absent
  GPS: present (11 fields)
  xmp: present len=13897 (<= 65504: true) contains_crs=true
  colour_encoding: enum space=Rgb primaries=Srgb white_point=D65 tf=Srgb intent=Perceptual
  hdr_type: None
  intensity_target: 255
  min_nits: 0
  bit_depth: integer 16
  xyb_encoded: true
  size: 9984x6656 (with orientation 9984x6656) orientation=1
=== <scratch>/lrc/hdr/20261107-DSC06889.jxl
  file_len: 6532246
  box[0] JXL  header=8 body_len=4 size_field=12
  box[1] ftyp header=8 body_len=12 size_field=20
  box[2] jxlp header=8 body_len=13 size_field=21
  box[3] Exif header=8 body_len=1156 size_field=1164
  box[4] xml  header=8 body_len=13995 size_field=14003
  box[5] jxlp header=8 body_len=6517018 size_field=6517026
  boxes_total: 6532246 file_len: 6532246 match=true zero_len_box=false
  exif: present tiff_header_offset=0 tiff_len=1152 (<= 65527: true)
  DateTimeOriginal: Some("2026-11-07 05:54:58")
  DateTime: Some("2026-11-07 22:41:06")
  OffsetTimeOriginal: Some("\"+09:00\"")
  MakerNote: absent
  GPS: present (11 fields)
  xmp: present len=13995 (<= 65504: true) contains_crs=true
  colour_encoding: enum space=Rgb primaries=Srgb white_point=D65 tf=Srgb intent=Perceptual
  hdr_type: None
  intensity_target: 255
  min_nits: 0
  bit_depth: integer 16
  xyb_encoded: true
  size: 9984x5616 (with orientation 9984x5616) orientation=1
=== <scratch>/lrc/hdr/20261107-DSC06891.jxl
  file_len: 6752895
  box[0] JXL  header=8 body_len=4 size_field=12
  box[1] ftyp header=8 body_len=12 size_field=20
  box[2] jxlp header=8 body_len=13 size_field=21
  box[3] Exif header=8 body_len=1156 size_field=1164
  box[4] xml  header=8 body_len=13995 size_field=14003
  box[5] jxlp header=8 body_len=6737667 size_field=6737675
  boxes_total: 6752895 file_len: 6752895 match=true zero_len_box=false
  exif: present tiff_header_offset=0 tiff_len=1152 (<= 65527: true)
  DateTimeOriginal: Some("2026-11-07 05:58:00")
  DateTime: Some("2026-11-07 22:41:12")
  OffsetTimeOriginal: Some("\"+09:00\"")
  MakerNote: absent
  GPS: present (11 fields)
  xmp: present len=13995 (<= 65504: true) contains_crs=true
  colour_encoding: enum space=Rgb primaries=Srgb white_point=D65 tf=Srgb intent=Perceptual
  hdr_type: None
  intensity_target: 255
  min_nits: 0
  bit_depth: integer 16
  xyb_encoded: true
  size: 9984x5616 (with orientation 9984x5616) orientation=1
=== <scratch>/lrc/hdr/20261107-DSC06892.jxl
  file_len: 7579363
  box[0] JXL  header=8 body_len=4 size_field=12
  box[1] ftyp header=8 body_len=12 size_field=20
  box[2] jxlp header=8 body_len=13 size_field=21
  box[3] Exif header=8 body_len=1156 size_field=1164
  box[4] xml  header=8 body_len=14015 size_field=14023
  box[5] jxlp header=8 body_len=7564115 size_field=7564123
  boxes_total: 7579363 file_len: 7579363 match=true zero_len_box=false
  exif: present tiff_header_offset=0 tiff_len=1152 (<= 65527: true)
  DateTimeOriginal: Some("2026-11-07 05:59:46")
  DateTime: Some("2026-11-07 22:41:18")
  OffsetTimeOriginal: Some("\"+09:00\"")
  MakerNote: absent
  GPS: present (11 fields)
  xmp: present len=14015 (<= 65504: true) contains_crs=true
  colour_encoding: enum space=Rgb primaries=Srgb white_point=D65 tf=Srgb intent=Perceptual
  hdr_type: None
  intensity_target: 255
  min_nits: 0
  bit_depth: integer 16
  xyb_encoded: true
  size: 9963x6642 (with orientation 9963x6642) orientation=1
=== <scratch>/lrc/hdr/20261107-DSC06906.jxl
  file_len: 8670353
  box[0] JXL  header=8 body_len=4 size_field=12
  box[1] ftyp header=8 body_len=12 size_field=20
  box[2] jxlp header=8 body_len=13 size_field=21
  box[3] Exif header=8 body_len=1162 size_field=1170
  box[4] xml  header=8 body_len=13907 size_field=13915
  box[5] jxlp header=8 body_len=8655207 size_field=8655215
  boxes_total: 8670353 file_len: 8670353 match=true zero_len_box=false
  exif: present tiff_header_offset=0 tiff_len=1158 (<= 65527: true)
  DateTimeOriginal: Some("2026-11-07 06:24:48")
  DateTime: Some("2026-11-07 22:41:25")
  OffsetTimeOriginal: Some("\"+09:00\"")
  MakerNote: absent
  GPS: present (11 fields)
  xmp: present len=13907 (<= 65504: true) contains_crs=true
  colour_encoding: enum space=Rgb primaries=Srgb white_point=D65 tf=Srgb intent=Perceptual
  hdr_type: None
  intensity_target: 255
  min_nits: 0
  bit_depth: integer 16
  xyb_encoded: true
  size: 9718x6479 (with orientation 9718x6479) orientation=1
=== <scratch>/lrc/hdr/20261107-DSC06908.jxl
  file_len: 9652629
  box[0] JXL  header=8 body_len=4 size_field=12
  box[1] ftyp header=8 body_len=12 size_field=20
  box[2] jxlp header=8 body_len=16 size_field=24
  box[3] Exif header=8 body_len=1162 size_field=1170
  box[4] xml  header=8 body_len=13924 size_field=13932
  box[5] jxlp header=8 body_len=9637463 size_field=9637471
  boxes_total: 9652629 file_len: 9652629 match=true zero_len_box=false
  exif: present tiff_header_offset=0 tiff_len=1158 (<= 65527: true)
  DateTimeOriginal: Some("2026-11-07 06:25:46")
  DateTime: Some("2026-11-07 22:41:31")
  OffsetTimeOriginal: Some("\"+09:00\"")
  MakerNote: absent
  GPS: present (11 fields)
  xmp: present len=13924 (<= 65504: true) contains_crs=true
  colour_encoding: enum space=Rgb primaries=Srgb white_point=D65 tf=Srgb intent=Perceptual
  hdr_type: None
  intensity_target: 255
  min_nits: 0
  bit_depth: integer 16
  xyb_encoded: true
  size: 9845x6563 (with orientation 9845x6563) orientation=1
=== <scratch>/lrc/hdr/20261107-DSC06914.jxl
  file_len: 7724796
  box[0] JXL  header=8 body_len=4 size_field=12
  box[1] ftyp header=8 body_len=12 size_field=20
  box[2] jxlp header=8 body_len=13 size_field=21
  box[3] Exif header=8 body_len=1162 size_field=1170
  box[4] xml  header=8 body_len=13893 size_field=13901
  box[5] jxlp header=8 body_len=7709664 size_field=7709672
  boxes_total: 7724796 file_len: 7724796 match=true zero_len_box=false
  exif: present tiff_header_offset=0 tiff_len=1158 (<= 65527: true)
  DateTimeOriginal: Some("2026-11-07 06:30:59")
  DateTime: Some("2026-11-07 22:41:38")
  OffsetTimeOriginal: Some("\"+09:00\"")
  MakerNote: absent
  GPS: present (11 fields)
  xmp: present len=13893 (<= 65504: true) contains_crs=true
  colour_encoding: enum space=Rgb primaries=Srgb white_point=D65 tf=Srgb intent=Perceptual
  hdr_type: None
  intensity_target: 255
  min_nits: 0
  bit_depth: integer 16
  xyb_encoded: true
  size: 9984x6656 (with orientation 9984x6656) orientation=1
=== <scratch>/lrc/hdr/20261107-DSC06917.jxl
  file_len: 14066622
  box[0] JXL  header=8 body_len=4 size_field=12
  box[1] ftyp header=8 body_len=12 size_field=20
  box[2] jxlp header=8 body_len=13 size_field=21
  box[3] Exif header=8 body_len=1162 size_field=1170
  box[4] xml  header=8 body_len=13893 size_field=13901
  box[5] jxlp header=8 body_len=14051490 size_field=14051498
  boxes_total: 14066622 file_len: 14066622 match=true zero_len_box=false
  exif: present tiff_header_offset=0 tiff_len=1158 (<= 65527: true)
  DateTimeOriginal: Some("2026-11-07 06:36:22")
  DateTime: Some("2026-11-07 22:41:45")
  OffsetTimeOriginal: Some("\"+09:00\"")
  MakerNote: absent
  GPS: present (11 fields)
  xmp: present len=13893 (<= 65504: true) contains_crs=true
  colour_encoding: enum space=Rgb primaries=Srgb white_point=D65 tf=Srgb intent=Perceptual
  hdr_type: None
  intensity_target: 255
  min_nits: 0
  bit_depth: integer 16
  xyb_encoded: true
  size: 9984x6656 (with orientation 9984x6656) orientation=1
=== <scratch>/lrc/hdr/20261107-DSC06920.jxl
  file_len: 7711249
  box[0] JXL  header=8 body_len=4 size_field=12
  box[1] ftyp header=8 body_len=12 size_field=20
  box[2] jxlp header=8 body_len=16 size_field=24
  box[3] Exif header=8 body_len=1156 size_field=1164
  box[4] xml  header=8 body_len=13894 size_field=13902
  box[5] jxlp header=8 body_len=7696119 size_field=7696127
  boxes_total: 7711249 file_len: 7711249 match=true zero_len_box=false
  exif: present tiff_header_offset=0 tiff_len=1152 (<= 65527: true)
  DateTimeOriginal: Some("2026-11-07 06:40:05")
  DateTime: Some("2026-11-07 22:41:55")
  OffsetTimeOriginal: Some("\"+09:00\"")
  MakerNote: absent
  GPS: present (11 fields)
  xmp: present len=13894 (<= 65504: true) contains_crs=true
  colour_encoding: enum space=Rgb primaries=Srgb white_point=D65 tf=Srgb intent=Perceptual
  hdr_type: None
  intensity_target: 255
  min_nits: 0
  bit_depth: integer 16
  xyb_encoded: true
  size: 9815x6543 (with orientation 9815x6543) orientation=1
=== <scratch>/lrc/pair_jxl/20261031-DSC06798.jxl
  file_len: 9651515
  box[0] JXL  header=8 body_len=4 size_field=12
  box[1] ftyp header=8 body_len=12 size_field=20
  box[2] jxlp header=8 body_len=13 size_field=21
  box[3] Exif header=8 body_len=914 size_field=922
  box[4] xml  header=8 body_len=18511 size_field=18519
  box[5] jxlp header=8 body_len=9632013 size_field=9632021
  boxes_total: 9651515 file_len: 9651515 match=true zero_len_box=false
  exif: present tiff_header_offset=0 tiff_len=910 (<= 65527: true)
  DateTimeOriginal: Some("2026-10-31 14:48:45")
  DateTime: Some("2026-10-31 21:51:42")
  OffsetTimeOriginal: Some("\"+09:00\"")
  MakerNote: absent
  GPS: absent
  xmp: present len=18511 (<= 65504: true) contains_crs=true
  colour_encoding: enum space=Rgb primaries=Srgb white_point=D65 tf=Srgb intent=Perceptual
  hdr_type: None
  intensity_target: 255
  min_nits: 0
  bit_depth: integer 16
  xyb_encoded: true
  size: 9984x6656 (with orientation 9984x6656) orientation=1
=== <scratch>/lrc/pair_jxl/20261031-DSC06800.jxl
  file_len: 7896616
  box[0] JXL  header=8 body_len=4 size_field=12
  box[1] ftyp header=8 body_len=12 size_field=20
  box[2] jxlp header=8 body_len=13 size_field=21
  box[3] Exif header=8 body_len=914 size_field=922
  box[4] xml  header=8 body_len=18601 size_field=18609
  box[5] jxlp header=8 body_len=7877024 size_field=7877032
  boxes_total: 7896616 file_len: 7896616 match=true zero_len_box=false
  exif: present tiff_header_offset=0 tiff_len=910 (<= 65527: true)
  DateTimeOriginal: Some("2026-10-31 14:49:22")
  DateTime: Some("2026-10-31 21:52:00")
  OffsetTimeOriginal: Some("\"+09:00\"")
  MakerNote: absent
  GPS: absent
  xmp: present len=18601 (<= 65504: true) contains_crs=true
  colour_encoding: enum space=Rgb primaries=Srgb white_point=D65 tf=Srgb intent=Perceptual
  hdr_type: None
  intensity_target: 255
  min_nits: 0
  bit_depth: integer 16
  xyb_encoded: true
  size: 8695x5797 (with orientation 8695x5797) orientation=1
=== <scratch>/lrc/pair_jxl/20261031-DSC06801.jxl
  file_len: 12667217
  box[0] JXL  header=8 body_len=4 size_field=12
  box[1] ftyp header=8 body_len=12 size_field=20
  box[2] jxlp header=8 body_len=13 size_field=21
  box[3] Exif header=8 body_len=914 size_field=922
  box[4] xml  header=8 body_len=13667 size_field=13675
  box[5] jxlp header=8 body_len=12652559 size_field=12652567
  boxes_total: 12667217 file_len: 12667217 match=true zero_len_box=false
  exif: present tiff_header_offset=0 tiff_len=910 (<= 65527: true)
  DateTimeOriginal: Some("2026-10-31 14:49:40")
  DateTime: Some("2026-10-31 21:51:50")
  OffsetTimeOriginal: Some("\"+09:00\"")
  MakerNote: absent
  GPS: absent
  xmp: present len=13667 (<= 65504: true) contains_crs=true
  colour_encoding: enum space=Rgb primaries=Srgb white_point=D65 tf=Srgb intent=Perceptual
  hdr_type: None
  intensity_target: 255
  min_nits: 0
  bit_depth: integer 16
  xyb_encoded: true
  size: 9984x6656 (with orientation 9984x6656) orientation=1
=== <scratch>/lrc/pair_jxl/20261031-DSC06802.jxl
  file_len: 10193059
  box[0] JXL  header=8 body_len=4 size_field=12
  box[1] ftyp header=8 body_len=12 size_field=20
  box[2] jxlp header=8 body_len=13 size_field=21
  box[3] Exif header=8 body_len=914 size_field=922
  box[4] xml  header=8 body_len=13674 size_field=13682
  box[5] jxlp header=8 body_len=10178394 size_field=10178402
  boxes_total: 10193059 file_len: 10193059 match=true zero_len_box=false
  exif: present tiff_header_offset=0 tiff_len=910 (<= 65527: true)
  DateTimeOriginal: Some("2026-10-31 14:49:53")
  DateTime: Some("2026-10-31 21:52:07")
  OffsetTimeOriginal: Some("\"+09:00\"")
  MakerNote: absent
  GPS: absent
  xmp: present len=13674 (<= 65504: true) contains_crs=true
  colour_encoding: enum space=Rgb primaries=Srgb white_point=D65 tf=Srgb intent=Perceptual
  hdr_type: None
  intensity_target: 255
  min_nits: 0
  bit_depth: integer 16
  xyb_encoded: true
  size: 9984x6656 (with orientation 9984x6656) orientation=1
=== <scratch>/lrc/pair_jxl/20261031-DSC06803.jxl
  file_len: 9381495
  box[0] JXL  header=8 body_len=4 size_field=12
  box[1] ftyp header=8 body_len=12 size_field=20
  box[2] jxlp header=8 body_len=13 size_field=21
  box[3] Exif header=8 body_len=914 size_field=922
  box[4] xml  header=8 body_len=13675 size_field=13683
  box[5] jxlp header=8 body_len=9366829 size_field=9366837
  boxes_total: 9381495 file_len: 9381495 match=true zero_len_box=false
  exif: present tiff_header_offset=0 tiff_len=910 (<= 65527: true)
  DateTimeOriginal: Some("2026-10-31 14:49:58")
  DateTime: Some("2026-10-31 21:52:22")
  OffsetTimeOriginal: Some("\"+09:00\"")
  MakerNote: absent
  GPS: absent
  xmp: present len=13675 (<= 65504: true) contains_crs=true
  colour_encoding: enum space=Rgb primaries=Srgb white_point=D65 tf=Srgb intent=Perceptual
  hdr_type: None
  intensity_target: 255
  min_nits: 0
  bit_depth: integer 16
  xyb_encoded: true
  size: 9984x6656 (with orientation 9984x6656) orientation=1
=== <scratch>/lrc/pair_jxl/20261031-DSC06804.jxl
  file_len: 9295348
  box[0] JXL  header=8 body_len=4 size_field=12
  box[1] ftyp header=8 body_len=12 size_field=20
  box[2] jxlp header=8 body_len=13 size_field=21
  box[3] Exif header=8 body_len=914 size_field=922
  box[4] xml  header=8 body_len=13678 size_field=13686
  box[5] jxlp header=8 body_len=9280679 size_field=9280687
  boxes_total: 9295348 file_len: 9295348 match=true zero_len_box=false
  exif: present tiff_header_offset=0 tiff_len=910 (<= 65527: true)
  DateTimeOriginal: Some("2026-10-31 14:50:03")
  DateTime: Some("2026-10-31 21:52:14")
  OffsetTimeOriginal: Some("\"+09:00\"")
  MakerNote: absent
  GPS: absent
  xmp: present len=13678 (<= 65504: true) contains_crs=true
  colour_encoding: enum space=Rgb primaries=Srgb white_point=D65 tf=Srgb intent=Perceptual
  hdr_type: None
  intensity_target: 255
  min_nits: 0
  bit_depth: integer 16
  xyb_encoded: true
  size: 9984x6656 (with orientation 9984x6656) orientation=1
=== <scratch>/lrc/pair_jxl/20261031-DSC06806.jxl
  file_len: 10932994
  box[0] JXL  header=8 body_len=4 size_field=12
  box[1] ftyp header=8 body_len=12 size_field=20
  box[2] jxlp header=8 body_len=13 size_field=21
  box[3] Exif header=8 body_len=914 size_field=922
  box[4] xml  header=8 body_len=13675 size_field=13683
  box[5] jxlp header=8 body_len=10918328 size_field=10918336
  boxes_total: 10932994 file_len: 10932994 match=true zero_len_box=false
  exif: present tiff_header_offset=0 tiff_len=910 (<= 65527: true)
  DateTimeOriginal: Some("2026-10-31 14:50:22")
  DateTime: Some("2026-10-31 21:52:29")
  OffsetTimeOriginal: Some("\"+09:00\"")
  MakerNote: absent
  GPS: absent
  xmp: present len=13675 (<= 65504: true) contains_crs=true
  colour_encoding: enum space=Rgb primaries=Srgb white_point=D65 tf=Srgb intent=Perceptual
  hdr_type: None
  intensity_target: 255
  min_nits: 0
  bit_depth: integer 16
  xyb_encoded: true
  size: 9984x6656 (with orientation 9984x6656) orientation=1
```

#### Task 1 の結果を受けた利用者の判断（2026-11-25）

色の行が外れた（実物は HDR ではない）ことを利用者に報告し、利用者は「Task 2 は確認だけにする」を選んだ。これに合わせて spec と計画を直した:

- spec §7.2 を「HDR の JXL（変換しない）」に書き換え、§3・§7.4・§10・§11・§12・§13 の HDR の変換に関わる記述を直した
- 計画の Task 2 を「実物の JXL の色を LrC の JPEG と比べる（`sdr_compare`）＋ HDR をヘッダで判定する（`decode::jxl_is_hdr`）」に置き換えた。
  HDR から SDR への変換（旧 Step 3・5〜7：方式 A/B の比較、メモリの見積もりの再確認、README の既知の制限の更新）は行わない
- HDR（PQ / HLG）の JXL で対の JPEG が無いものは `KeepReason::HdrWithoutPair` で受け箱に残す（Task 4）。CLI と GUI の理由の文言を Task 8・10 に足した
- 関門の表の「ICC だけなら `moxcms` feature を足す」は不要になった（実物は enum）。新しい依存の表から `moxcms` feature の行を外した
- 実物の JXL は整数 16bit なので、画素が 1.0 を超える拡張値は持てない。今の読み込みとの色の一致は Task 2 Step 4 の比較で確かめる

### Task 2

#### HDR のフィクスチャの作り方

- 手段: ffmpeg 9.0.2 の libjxl。`-color_trc` / `-color_primaries` のオプションでは色の記述に書かれない（`jxl_inspect` が `tf=Srgb`・`hdr_type: None` を返した）。
  フレームの属性として `-vf format=rgb48le,setparams=color_primaries=bt709:color_trc=smpte2084`（HLG は `arib-std-b67`）で渡すと書かれる。
  `make_jxl_avif.py` はこの形で `hdr_pq.jxl`（200 バイト）・`hdr_hlg.jxl`（137 バイト）を作る。他のフィクスチャは再生成して置き換えていない
- `jxl_inspect` の出力（色の行）:

```
=== core/tests/fixtures/hdr_pq.jxl
  colour_encoding: enum space=Rgb primaries=Srgb white_point=D65 tf=Pq intent=Relative
  hdr_type: Some(Pq)
  intensity_target: 10000
  bit_depth: integer 16
  size: 64x16 (with orientation 64x16) orientation=1
=== core/tests/fixtures/hdr_hlg.jxl
  colour_encoding: enum space=Rgb primaries=Srgb white_point=D65 tf=Hlg intent=Relative
  hdr_type: Some(Hlg)
  intensity_target: 1000
  bit_depth: integer 16
  size: 64x16 (with orientation 64x16) orientation=1
```

#### Step 4: 実物の JXL と LrC の JPEG の比較（`sdr_compare`）

利用者が用意した JXL と JPEG の対 7 組（同じ現像。JXL は通常の書き出し、JPEG は HDR オフ・sRGB の ICC つき）。release ビルド。
JXL は `JxlDecoder`（`image` 経由）で 8bit の RGB にし（`to_rgb8`）、JPEG は ICC が sRGB であること（7 組すべて 3144 バイトの ICC で、
`color::is_srgb` と同じ基準で `is_srgb=true`）を確かめたうえで、変換なしの 8bit の RGB と比べた。寸法は 7 組すべてで一致した。
値は 8bit の段階での差の絶対値。`signed` は JXL − JPEG の符号つき平均（偏りの有無を見る参考値）。

```
=== 20261031-DSC06798.jxl vs 20261031-DSC06798.jpg
  jpg ICC: 3144 bytes, is_srgb=true
  size: jxl 9984x6656, jpg 9984x6656
  R: mean=1.8121 p99=7 max=66 (signed mean jxl-jpg=+0.0127)
  G: mean=1.6931 p99=7 max=24 (signed mean jxl-jpg=+0.0049)
  B: mean=1.9081 p99=8 max=71 (signed mean jxl-jpg=-0.0156)
  verdict: PASS
=== 20261031-DSC06800.jxl vs 20261031-DSC06800.jpg
  jpg ICC: 3144 bytes, is_srgb=true
  size: jxl 8695x5797, jpg 8695x5797
  R: mean=1.6870 p99=6 max=20 (signed mean jxl-jpg=-0.0324)
  G: mean=1.6222 p99=6 max=22 (signed mean jxl-jpg=+0.0269)
  B: mean=1.7635 p99=7 max=51 (signed mean jxl-jpg=-0.0915)
  verdict: PASS
=== 20261031-DSC06801.jxl vs 20261031-DSC06801.jpg
  jpg ICC: 3144 bytes, is_srgb=true
  size: jxl 9984x6656, jpg 9984x6656
  R: mean=2.0316 p99=8 max=28 (signed mean jxl-jpg=-0.0283)
  G: mean=1.9668 p99=7 max=26 (signed mean jxl-jpg=+0.0061)
  B: mean=2.1076 p99=8 max=32 (signed mean jxl-jpg=-0.0890)
  verdict: FAIL
=== 20261031-DSC06802.jxl vs 20261031-DSC06802.jpg
  jpg ICC: 3144 bytes, is_srgb=true
  size: jxl 9984x6656, jpg 9984x6656
  R: mean=1.6696 p99=7 max=28 (signed mean jxl-jpg=-0.0362)
  G: mean=1.6083 p99=7 max=37 (signed mean jxl-jpg=+0.0220)
  B: mean=1.7566 p99=8 max=47 (signed mean jxl-jpg=-0.0927)
  verdict: PASS
=== 20261031-DSC06803.jxl vs 20261031-DSC06803.jpg
  jpg ICC: 3144 bytes, is_srgb=true
  size: jxl 9984x6656, jpg 9984x6656
  R: mean=1.5879 p99=7 max=32 (signed mean jxl-jpg=-0.0982)
  G: mean=1.5171 p99=7 max=38 (signed mean jxl-jpg=+0.0356)
  B: mean=1.6570 p99=8 max=46 (signed mean jxl-jpg=-0.0789)
  verdict: PASS
=== 20261031-DSC06804.jxl vs 20261031-DSC06804.jpg
  jpg ICC: 3144 bytes, is_srgb=true
  size: jxl 9984x6656, jpg 9984x6656
  R: mean=1.5713 p99=7 max=60 (signed mean jxl-jpg=-0.0636)
  G: mean=1.4950 p99=7 max=32 (signed mean jxl-jpg=+0.0175)
  B: mean=1.6551 p99=7 max=54 (signed mean jxl-jpg=-0.1059)
  verdict: PASS
=== 20261031-DSC06806.jxl vs 20261031-DSC06806.jpg
  jpg ICC: 3144 bytes, is_srgb=true
  size: jxl 9984x6656, jpg 9984x6656
  R: mean=1.7524 p99=7 max=22 (signed mean jxl-jpg=-0.0860)
  G: mean=1.6850 p99=7 max=34 (signed mean jxl-jpg=+0.0359)
  B: mean=1.8145 p99=7 max=38 (signed mean jxl-jpg=-0.0888)
  verdict: PASS
```

**判定: 数値では 1 組が基準外、利用者の見比べで合格。** 基準は「7 組すべてで各チャンネルの平均が 2 以下、99 パーセンタイルが 10 以下」。
99 パーセンタイルは全 21 値が 6〜8 で基準内。平均は 21 値のうち 19 値が 2 以下で、`20261031-DSC06801` の R=2.0316 と B=2.1076 の 2 値だけが 2 を超えた（同じ組の G=1.9668 は基準内）。
符号つき平均は全組・全チャンネルで絶対値 0.11 未満なので、色の系統的なずれ（色相・明るさのシフト）ではなく、両方が非可逆であることによる画素ごとの揺れとみられる
（未検証の推定。画像の見比べは利用者に依頼）。
基準に従い、いったん止めて利用者に報告し、見比べ用の画像（左が JPEG、右が JXL から作った画像。1/4 に縮小）を見てもらった。

**利用者の判断（2026-11-25）: 合格。** 平均の基準 2 は計画の実行時に見積もりで決めた値で、2.11 の組（20261031-DSC06801）は並べた画像の見比べで差が無いとして合格にした。

### Task 5

配布用 JPEG（`sort::jpeg::write_distribution_jpeg`）と `Work::Sort` を足した。Task 3 が残していた一時の `allow(dead_code)`
（`ExifPolicy::KeepAll`・`jxl_xmp` と `raw_xmp`・`DIVERGENT`・`MAX_XMP_PACKET_LEN`・`without_properties`・`Embed.xmp`）は外した。
`sort::jpeg` 自身の `dead_code` 許可は `mod jpeg` の宣言に付け、Task 7 で外す。

**ピーク RSS の計測**（リリースビルド、`core/examples/sort_peak.rs`、利用者の実物 9984×6656・16bit の JPEG XL、品質 90、電源モードは tuned `balanced`）:

- 実行ファイルは直前にビルドしたもの（更新時刻 18:45:06、実行時刻 18:45:10）で、実行ごとに `estimate_sort` の行を出すことも確かめた
- 5 回の `/usr/bin/time -f "%M %e"` の出力（RSS は KB、秒）: `1982004 4.92`、`1982148 4.90`、`1980636 5.04`、`1981116 5.16`、`1981928 4.86`
- 中央値 1,981,928 KB（= 2,029,494,272 B）
- 見積もり（`estimate_sort`）2,535,540,027 B。**実測の中央値の 1.249 倍で、5 回の最大（1,982,148 KB = 2,029,719,552 B）も上回る**ので、係数は直していない
- 出力の JPEG は 14,139,261 B

**実物の XMP と Exif を新しい経路に通した結果**（`exiv2` と、箱・パケットのバイト列の照合）:

- 出力の JPEG に XMP がある（14,341 B）。入力の XMP パケットとバイト単位で一致した
- 7 つの `DIVERGENT` プロパティ（`tiff:Orientation`・`tiff:ImageWidth`・`tiff:ImageLength`・`exif:PixelXDimension`・`exif:PixelYDimension`・`exif:ColorSpace`・`photoshop:ICCProfile`）は、**この実物の入力の XMP に元から無かった**
  （各名前の素の文字列が入力に 0 件）。そのため「落ちた」ことは実物では確かめられていない。落とす動作は単体テスト
  （`the_jpeg_carries_xmp_without_divergent_properties`）で確かめた
- `crs:` は入力と出力で 240 件ずつ残った
- Task 3 のレビューで予想されていた「落とした属性があるとき、主の `rdf:Description` の開始タグが組み直される」は、**実物では起きていない**（落とすものが無く、開始タグは元のバイトのまま）。落とした場合の挙動は未確認
- Exif は `DateTimeOriginal` と `BodySerialNumber` が出力に残った。**この実物の入力には GPS も Orientation も無い**ので、実物では GPS の保持は確かめていない（単体テスト `the_jpeg_carries_srgb_icc_and_all_exif` で GPS の緯度と `BodySerialNumber`、Orientation が 1 になることを確かめた）

### Task 8

`picture-tool sort` を足した（`cli/src/sort.rs`）。既存の `-i ... -o ...` は `command: None` の経路で変わらない。

**実際の受け箱での確かめ**（一時ディレクトリ `<scratch>/cli-sort/`。`sort_base.jxl` を Exif の `DateTimeOriginal` 付きのコンテナに包んだ 3 枚:
`t8_move.jxl`＝2026:11:23 23:41:00・`t8_nodate.jxl`＝Exif なし・`t8_over.jxl`＝2026:11:23 12:00:00 で、行き先に古い版 `root/261123/t8_over.jxl`（11 B の `OLD VERSION`）を置いた）:

```
$ picture-tool sort --inbox <scratch>/cli-sort/inbox --root <scratch>/cli-sort/root --dry-run
t8_move.jxl	2026-11-23 23:41:00	261123	generate	
t8_nodate.jxl	-	inbox	move	no capture date
t8_over.jxl	2026-11-23 12:00:00	261123	generate	overwrite
exit=0
（受け箱・ルートは変わらず: inbox/{t8_move,t8_nodate,t8_over}.jxl, root/261123/t8_over.jxl）

$ picture-tool sort --inbox ... --root ...
t8_move.jxl → 261123 (generate)
t8_nodate.jxl stays in the inbox: no capture date
t8_over.jxl stays in the inbox: would overwrite (use --overwrite)

Sorted: 1 moved, 2 stayed
exit=1
inbox/t8_nodate.jxl  inbox/t8_over.jxl
root/261123/jpeg/t8_move.jpg  root/261123/t8_move.jxl  root/261123/t8_over.jxl

$ picture-tool sort --inbox ... --root ... --overwrite
t8_over.jxl → 261123 (generate) (overwrote)
t8_nodate.jxl stays in the inbox: no capture date

Sorted: 1 moved, 1 stayed
exit=1
inbox/t8_nodate.jxl
root/261123/jpeg/t8_move.jpg  root/261123/jpeg/t8_over.jpg  root/261123/t8_move.jxl  root/261123/t8_over.jxl
```

- 古い版は、`<scratch>` が `/tmp`（tmpfs）にあるため**ホームのゴミ箱ではなくそのボリュームのゴミ箱 `/tmp/.Trash-1000/`** に入った
  （`files/t8_over.jxl`＝`OLD VERSION`・`info/t8_over.jxl.trashinfo`）。この 2 件だけを消した。ホームのゴミ箱の一覧は実行の前後で同じ

### Task 11

文書を直した（`core/src/lib.rs` の crate ドキュメント、`CLAUDE.md` の不可逆な操作の項、`README.md` の `sort` の節・GUI のモード表・既知の制限、`docs/README.md`、spec の状態と §13）。
spec の本文の規則は変えていない。

**実装の経緯（ブランチ `feat/sort-by-date` のコミット）**: Task 1＝38fea8a、spec と計画の改訂（HDR の変換を作らない）＝1a63859、Task 2＝4cc56c7、Task 3＝ed9df63、Task 4＝75c9c8c、Task 5＝ee19be6、
Task 6＝867d3ce と 0e723ee（レビュー後に、受け箱の元を消す前の fsync を追加）、Task 7＝756fec3 と d61efe9（Windows のごみ箱の試験は `list()` の id の差分で数え、前回の試験用ファイルを今回のものと取り違えない）、
Task 8＝08a25b5、Task 9＝ce7ddac（テスト用に `core` の feature `fixtures` を追加）、Task 10＝0f0a431。

**確かめの範囲（制限）**:
- CI は Ubuntu だけで走る。Windows 専用のコード（`sort/trash.rs` の `probe` など）は `cargo check`（`x86_64-pc-windows-gnu`、`PKG_CONFIG_ALLOW_CROSS=1`）の型検査と clippy だけを通した。リンクも実行もしていない
- Linux のゴミ箱は、ファイルが別のボリューム（`/tmp` の tmpfs など）にあると、ホームでなくそのボリュームの `.Trash-<uid>` を使う（Task 8 で観測）
- macOS の上書きは対象外（利用者の判断）で、README に未確認と書いた

**Windows 実機の確認の依頼**: 手順書 `/tmp/claude-1000/-home-biwak-myShrimp-picture-tool/3466a21d-4bf0-4c81-b41d-01cae57e3b0d/scratchpad/windows-check.md`（7 項目）を作った。利用者へ渡すのは親エージェントが行う。
結果が届いたら、下の「未確認」の表の該当行を更新する。

#### spec §11 の照合表

「テスト」の列は関数名（`git grep "fn <名前>"` で存在を確かめたもの）。場所は括弧内。`make check` は 2026-11-25 に exit 0。

| §11 の項目 | 確かめたもの | 結果 |
|---|---|---|
| 実物の LrC の JXL を最初に確認（Exif・XMP・色） | Task 1 の `jxl_inspect`（本メモ Task 1 の節に全文） | `DateTimeOriginal` あり・XMP 13,667〜18,601 B・色は SDR の sRGB（enum）。HDR ではなかったので spec §7.2 を改訂 |
| 実物の JXL と LrC の SDR・sRGB の JPEG の画素差 | Task 2 の `sdr_compare`（本メモ Task 2 の節に 7 組の全値） | 7 組中 6 組が基準内。1 組（R=2.0316・B=2.1076）が平均の基準 2 を超え、利用者が見比べて合格 |
| HDR の判定と扱い（PQ / HLG は HDR と判定。対の JPEG が無ければ受け箱に残り、あれば移る） | `pq_and_hlg_are_detected_as_hdr`・`sdr_jxl_is_not_hdr`（`core/src/decode/jxl_hdr.rs`）、`an_hdr_jxl_without_a_paired_jpeg_stays_in_the_inbox`・`an_hdr_jxl_with_a_paired_jpeg_moves`（`core/src/sort/scan.rs`） | 合格 |
| 日付: 区切りの前後・月またぎ・年またぎ・区切り 0 時 | `before_the_cutoff_goes_to_the_previous_day`・`the_spec_examples`・`crossing_a_year_and_a_month`・`cutoff_zero_is_the_calendar_day`（`core/src/sort/date.rs`）、`the_cutoff_hour_decides_the_folder`（`scan.rs`） | 合格 |
| 日付: `DateTimeOriginal` なし | `a_jxl_without_capture_date_stays_in_the_inbox`・`a_jxl_with_only_datetime_stays_in_the_inbox`（`scan.rs`） | 合格（受け箱に残る） |
| 移動の安全: JPEG の書き込み・コピー・受け箱の削除の各段で失敗しても写真が残る | `failure_at_each_stage_keeps_the_photo`・`failure_while_placing_the_jxl_reports_a_mixed_state`・`failure_after_trashing_only_the_old_jpeg_is_reported`・`failure_while_removing_from_the_inbox_is_a_warning`・`failure_while_flushing_the_destination_keeps_the_inbox_originals`（`core/src/sort/transfer.rs`）、`every_planned_photo_is_accounted_for`・`cancelling_after_the_first_photo_leaves_the_rest_in_the_inbox`（`core/src/sort/run.rs`） | 合格。失敗の注入は差し替えたファイル操作に対して行った（実ディスク障害ではない） |
| 上書き: 拒否で何も変わらない | e2e「上書きを拒否したら何も変わらない」（`gui-frontend/e2e/sort.spec.ts`。`run_sort` が拒否を返すスタブ）、`without_overwrite_the_overwrite_photos_stay_and_others_move`（`run.rs`）、`overwrite_message_lists_count_root_and_first_five_names`（`gui/src/commands.rs`。文面のみ） | 画面側と、上書き無しの実行までは合格。**OS ネイティブの確認ダイアログそのものの拒否は未確認**（下の表） |
| 上書き: 承認で JXL と JPEG の両方が新しくなり、古い版がゴミ箱へ | `an_approved_overwrite_sends_both_old_versions_to_the_trash`・`an_existing_jxl_or_jpeg_in_the_destination_is_an_overwrite`・`a_name_that_appears_in_the_destination_after_planning_is_not_overwritten`（`transfer.rs` / `scan.rs`。ゴミ箱は差し替え）、Task 8 の実行（Linux、`/tmp/.Trash-1000/` に古い版が入った） | Linux は合格。Windows の実ゴミ箱は未確認 |
| 上書き: ゴミ箱へ送れないときは上書きせず受け箱に残る | `an_overwrite_that_cannot_reach_the_trash_keeps_the_photo`（`transfer.rs`）、`only_a_probe_that_entered_the_trash_now_counts`（`core/src/sort/trash.rs`。試験用ファイルが今回ゴミ箱に入ったときだけ成功とみなす判定） | 判定の論理は合格。ゴミ箱の無い実際の場所での挙動は未確認 |
| 対の JPEG: 同名があればバイト単位で同じものが `jpeg/` に移り、ツールが JPEG を作らない | `a_paired_photo_is_moved_byte_for_byte`（`transfer.rs`）、`a_same_named_jpeg_is_paired_regardless_of_extension_case`（`scan.rs`） | 合格 |
| 対の JPEG: 候補が 2 つ以上なら受け箱に残る | `two_pair_candidates_keep_the_photo`（`scan.rs`） | 合格 |
| 対になる JXL の無い JPEG に触らない | `orphan_jpegs_and_subfolders_are_not_listed`（`scan.rs`） | 合格 |
| メタデータ: Exif（GPS・シリアル番号）と XMP が JPEG に残る | `the_jpeg_carries_srgb_icc_and_all_exif`・`the_jpeg_carries_xmp_without_divergent_properties`・`an_oversized_xmp_is_dropped_with_a_warning`（`core/src/sort/jpeg.rs`）、Task 5 の実物の確認（本メモ Task 5 の節） | 単体テストは合格。実物では `DateTimeOriginal`・`BodySerialNumber`・XMP 14,341 B の保持を確認。GPS はコントローラーが実物 1 枚（GPS 付きの JXL）で確かめた（2026-11-25）: 生成した JPEG は 9984×6656、sRGB の ICC、GPS IFD、`DateTimeOriginal`、`BodySerialNumber`、XMP 13,898 バイトを持つ。元に Orientation が無く、出力にも Orientation タグは無い。**Orientation の書き換えと、7 つの除外対象の XMP プロパティが落ちることは、実物の入力にそれらが無かったので実物では未確認**（下の表） |
| 既存機能: JXL の読み込み結果が変わらない・Instagram 用の変換のメタデータの扱いが変わらない | `jxl_is_converted_to_jpeg`・`camera_info_is_read_from_jxl_and_avif_exif`（`core/tests/jxl_avif_input.rs`）、`jxl_and_avif_exif_is_carried_over`（`core/tests/output_quality.rs`）。**これらのテストは変更していない**（`git diff main --stat -- core/tests` に出るのはフィクスチャの追加だけ） | 既存のテストが通る。ただし `core/src/decode/jxl.rs` は Exif・XMP の箱を読む関数が組み替わっているので、箱の読み出しの変更が既存の挙動を変えていないことの根拠は、この既存テストが通ることまで |
| GUI を `vite dev` + Playwright で、一覧・上書き表示・結果表示の見た目と操作を確かめる | `gui-frontend/e2e/sort.spec.ts` の 8 件（一覧と行き先・要約・未登録で実行できない・進捗と結果・上書き拒否・振り分け中の変換の拒否・変換中の振り分けの拒否・左カラム非表示）、`sortLabels.test.ts` | `bun run e2e` は 125 件すべて合格（`sort.spec.ts` はそのうち 8 件）。見た目は e2e のスナップショットの範囲 |
| 同時実行の拒否（spec §8） | `busy_rejects_a_second_job_and_is_released_on_drop`（`gui/src/state.rs`）、e2e の 2 件（ボタンの無効化） | 合格 |
| 登録した受け箱・ルートの信頼境界（spec §9） | `sort_settings_drop_folders_that_no_longer_nest_safely`（`gui/src/commands.rs`）、`the_inbox_and_root_must_not_nest`（`core/src/sort/mod.rs`） | 合格 |
| CLI | `plan_lines_show_destination_and_action`・`exit_code_is_one_when_any_photo_stays`（`cli/src/sort.rs`）、Task 8 の実行（本メモ Task 8 の節） | 合格 |
| ピーク RSS（見積もり） | Task 5 の 5 回の計測（本メモ Task 5 の節） | 中央値 1,981,928 KB。見積もりは実測の中央値の 1.249 倍で、5 回の最大も上回った |
| `make check` が通る | `make check` | exit 0 |

#### 未確認（利用者に依頼中、または対象外）

**2026-11-30 の扱い**: Windows 実機での確認（下の表の Windows の行と、手順書の項目 1〜7）は行わず、利用者が「ひとまず OK」として受け入れた。**確かめた結果ではない**ので、下の表は未確認のまま残す。不具合が出たらこの表から確かめ直す。

| 未確認の内容 | 理由・状態 |
|---|---|
| Windows で上書きしたとき、古い JXL と JPEG がごみ箱に入り、試験用ファイル `.picture-tool-trash-probe` がごみ箱にもフォルダーにも残らない（手順書の項目 5） | Windows の実機が無い。利用者に依頼中 |
| Windows のローカルドライブで、上書きが「ゴミ箱へ送れない」と誤って拒否されない（項目 6。ごみ箱の項目の元の場所と試験用ファイルの場所をパスの文字列で比べるコードの確認） | 同上 |
| ネットワークドライブまたは USB メモリのルートで上書きしたとき、上書きを拒否して受け箱に残り、古い版も消えない（項目 3。D-4 の試験が効くか。spec §13） | 同上 |
| Windows での振り分けの基本の流れ（JXL だけ・JXL と JPEG）と、OS ネイティブの上書き確認ダイアログの拒否・承認（項目 1・2） | 同上。Windows のコードは型検査と clippy のみ。ネイティブダイアログの拒否分岐は、Linux でも自動のテストが無い（e2e はスタブ） |
| Google フォトで `jpeg/` の JPEG の色・明るさ・撮影日時・位置情報が LrC の書き出しと同じに見える（項目 4） | 利用者の目でしか判定できない。依頼中 |
| 本物の受け箱に対する CLI の `sort --dry-run` の出力（項目 7） | 同上 |
| macOS での振り分けの上書き（古い版をゴミ箱へ送る・ゴミ箱の無い場所で拒否する） | 対象外（利用者の判断）。README に未確認と書いた |
| 実物の入力での Orientation の書き換え・除外対象の XMP プロパティが落ちること | 実物にこれらが無かった。単体テストでだけ確かめた（Task 5）。GPS の保持は実物 1 枚で確かめた（上の表） |
| LINE が送信時に位置情報を消すか／LrC の版で 2 つのプリセットを 1 回で書き出せるか（spec §13 の残り） | 実装では確かめられない項目で、このタスクでは調べていない |

### 最終レビューの修正

ブランチ全体の最終レビューの指摘を 1 回でまとめて直した。

1. **行き先に大文字小文字だけ違う古い版が複数あるとき（C-1）**: `transfer.rs` の `same_name_in` が最初の 1 つしか返さず、大文字小文字を区別するファイルシステムで `a.jxl` と `A.JXL` が並ぶと、1 つだけゴミ箱へ送り、名前が完全に同じ残りを `rename` が黙って置き換えて失っていた。一致するものを全部返し、承認があれば JPEG 側・JXL 側の順に全部ゴミ箱へ送る。途中で送れなければ、送ったものと行き先に残るものを警告に並べ、写真は受け箱に残す。承認が無ければ 1 つでも一致すれば従来どおり「行き先に現れた」で残す。計画側（`scan.rs`）は前から小文字の名前の集合で判定しており、1 つでも一致すれば上書きになるので変えていない。テスト `an_approved_overwrite_sends_every_case_variant_to_the_trash`・`a_failure_partway_through_the_case_variants_names_what_remains`
2. **大文字小文字だけ違う JXL が 1 つの JPEG を奪い合う（M-1）**: `a.jxl` と `A.jxl` の撮影日が違うと行き先が分かれて名前の衝突にならず、どちらも同じ `a.jpg` を対にして 1 枚の JPEG を 2 枚の写真に配っていた。同じ小文字の stem の JXL が 2 つ以上あり、その stem に JPEG があれば、それらの JXL を全部「対の候補が複数」で受け箱に残す。テスト `case_only_different_jxls_sharing_one_jpeg_are_kept_as_ambiguous`
3. **古い版を送った後で JPEG の配置に失敗したとき（T6）**: JXL の配置の失敗と同じく「(the old versions are in the trash)」を警告に出す。テスト `failure_while_placing_the_jpeg_after_an_overwrite_says_the_old_versions_are_in_the_trash`
4. **中止の取りこぼし（T9）**: `run_sort` が中止の印を確認ダイアログの後で戻していたため、計画中・確認中に押した中止が捨てられていた。`BusyGuard` を取った直後に戻す
5. **フォルダー選択中の設定の巻き戻し（T9）**: `pick_sort_folder` がダイアログの前に読んだ設定を丸ごと書き戻し、その間に保存された区切り時刻・品質を戻していた。ダイアログの後に読み直し、選んだ側だけを差し替える（入れ子の判定も読み直した側と比べる）
6. **一覧と結果の each のキー（M-2）**: 表示名（`to_string_lossy`）は別の写真で重なりうるので、`SortList.svelte` の一覧と `SortResultDialog.svelte` の残った写真・未着手の写真を添字で区別する。e2e「表示名が同じ写真が 2 枚あっても、一覧と結果に 2 行ずつ出る」（キーを名前に戻すと 3 か所とも落ちることを確かめた）
7. **要約の説明（M-3）**: `sortLabels.ts` の上書きの説明を「行き先に同名の JPEG XL か JPEG があって」に直した
8. **CLI の集計行（T8）**: `Sorted: N moved, M stayed` を stdout から stderr へ移した（stdout は移った写真だけ。README はこの行に触れていないので変えていない）。上の Task 8 の節の出力例は当時のまま
