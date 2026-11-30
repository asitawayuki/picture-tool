# GUI 暗室リデザイン 実装計画

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** GUI を「暗室」（上部タブ・無彩色の暗い面・開閉できる見出しのインスペクター）の骨組みに作り直し、点検の指摘 F1〜F17 を解消し、一覧と同じ場所で 1 枚表示に切り替えられるようにする（全画面モーダルは廃止）。

**Architecture:** フロントエンド（Svelte 5）の作り直しが中心で、Rust の変更は `PREVIEW_MAX_DIMENSION` の値と doc コメントだけ。判定の式（押せない理由・1 枚表示の送り先・フレームの dirty）は runes を含まない純粋なモジュールに置き、`bun test` で仕様から検査する。画面の配線は e2e（Playwright・`vite dev`・`e2e/stub.ts`）で検査する。状態は今どおり App が持ち、`viewMode`・`samplePath`・フレームの保留操作を足す。

**Tech Stack:** Svelte 5 runes、TypeScript、Vite、bun test、Playwright（Chromium）、`@material/material-color-utilities` 0.4.0（色の生成）、Tauri 2（Rust 側は定数のみ）

**Spec:** [`docs/superpowers/specs/2026-11-27-gui-darkroom-redesign-design.md`](../specs/2026-11-27-gui-darkroom-redesign-design.md)（以下 spec）。方向性 B・情報モードの形・全画面モーダルの廃止・「退けた手段」・§0 の置き換え表は確定済みで、この計画では再議論しない。モックは同名の `-mockup.html`（骨組みのスケッチ。色・寸法の正ではない）

## Global Constraints

- **検証は `make check`**（lint / stylelint / cargo-deny / cargo test / typecheck / bun test）。各タスクの終わりで exit 0。
  加えて **`cd gui-frontend && CHOKIDAR_USEPOLLING=true bun run e2e`** を全件通す（inotify が飽和している機体がある。
  ポートが塞がっていれば `E2E_PORT=5199` を併用）。e2e が 1 件も走らないときはテストではなく dev サーバーの起動を疑う
- **各タスクの終わりでアプリが動くこと**（spec §10）。途中のタスクで機能を消したままにしない
- **生の色は `gui-frontend/src/styles/tokens.css` と生成物 `color-tokens.css` だけ。** 新しい色ロールは
  `scripts/generate-color-tokens.ts` で生成し（`bun run gen:colors`）、`src/styles/contrast.test.ts` に組を足す。
  余白・角丸・タイポもトークン経由（部品固有の内部寸法だけは例外）。`style:color={...}` と TS からの色の代入もしない
- **`data-theme` は常に明示的に書く**（`theme.svelte.ts` の `commit()` の仕組みのまま）
- **新しい Tauri コマンド・権限・capabilities を足さない。** `gui/capabilities/default.json` は変えない
- **`core/` と `cli/` は変えない。** 例外は `core/src/lib.rs` の `ExifFramePreview::warnings` の doc コメントだけ（Task 10）
- **`gui-frontend/src/lib/dto.contract.ts` は手で編集しない**（本計画は DTO を変えない）
- **Svelte 5 の runes 構文**（`$state` / `$derived` / `$effect` / `$props` / `$bindable`）
- **ライブラリを足さない**（実行時の依存・Web フォント・アイコンフォントを含む。アイコンのパスはリポジトリに直接持つ）
- **反目標（spec）**: 写真の横に彩度の高い広い面を出さない／既存の機能を黙って消さない（ズーム・フィルムストリップ・
  変換モードでの選択の切り替え・未保存ガード・右パネルの折りたたみ・カラム幅の変更と永続化）／**e2e の検査を弱めて緑にしない**
  （役割名やラベルを変えたら検査を書き直して同じ強さを保つ。書き直した検査は、何を見ていたかをコミットの本文に書く）
- **e2e のロール参照は容器へスコープする**（`page.getByRole("option")` を裸で書かない。memory: scope-role-queries-in-e2e）
- **否定形の検査（「動かない」「出ない」「消えない」）には前提条件の assert を添える**（memory: negative-assertion-tests-need-a-precondition）。
  消える状態の「出ないこと」はリトライしない方法で履歴を取り、**欠陥を戻して落ちることを確かめる**（memory: playwright-cannot-see-transient-states）
- **レイアウトの検査は `scrollWidth <= clientWidth` で判定しない。** 部品ごとに実幅（`getBoundingClientRect().width`）が
  自然幅（`scrollWidth`）を下回らないことを見て、スクリーンショットを撮って目で見る（memory: overflow-tests-miss-flex-shrink）
- **スクリーンショットは `page.screenshot({ animations: "disabled" })` で撮る**（パネルの 150ms フェードの途中を撮らない）
- **テストを書く・直す前に `test-integrity` スキルを起動する**（グローバル指示）
- **コミットは `commit-message` スキルに従う。** `<対応の概要>` は直近 commit（`b60d4c7`）から逐語継承して **`GUI 暗室リデザイン`**。
  footer は `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`
- **push・PR は利用者の確認を取ってから**
- **利用者の写真フォルダー・LrC の書き出しの場所を、計画・コード・コミット・実施メモに書かない**（Task 10 の計測。場所は memory:
  user-photo-folder-for-measurement / real-lrc-jxl-sample-location）。実写真は読み取り専用で使い、リポジトリに入れない
- **`docs/tmp/` と `.superpowers/` は読まない・触らない**
- **Rust ⇄ TS の `invoke` 境界は codegraph でも LSP でも追えない。** コマンド名を grep で追う。
  サブエージェントに調査を投げるときは、この制約をプロンプトに直接書く（リポジトリの CLAUDE.md）

### 文言（spec から逐語。テストはこの文字列で照合する）

| 場所 | 文言 |
|---|---|
| 変換の理由の行 | `振り分けの実行中は変換できません` / `写真を選ぶと変換できます` / `出力先を選ぶと変換できます`（リンク `出力先を選択…`） |
| 情報の理由の行 | `この形式には書き込めません（JPEG のみ）` / `このフォルダーへの書き込みが未許可です`（リンク `許可する…`） |
| 情報の保存中 | 押したボタンの文言を `保存しています…` に替える |
| 振り分けの理由の行 | `受け箱とルートを登録すると実行できます` / `変換の実行中は振り分けできません` / `振り分けられる写真がありません` |
| 中央の空の状態 | `フォルダーを開いてください` ＋ `左の一覧からフォルダーを選ぶと、写真がここに並びます` / `このフォルダーには写真がありません` / `条件に合う写真がありません` |
| 情報インスペクターの空 | `グリッドで写真を 1 枚選んでください` |
| 情報の許可済み | `書き込み許可済み` |
| 1 枚表示の位置 | `n / N`（今の形）。絞り込みの外では `絞り込みの外` |
| 表示の切り替え | `一覧` / `1 枚` |
| 変換の出力先 | 見出しの横に `未選択`（注意色） |
| 変換の Exif フレーム | `フレームで未保存の変更があります（変換には保存済みの内容が使われます）` |
| フレームの pad の注記 | `変換モードが Crop のため、フレームは出力されません`（`Crop` / `Quality` は実際の値）＋ ボタン `Pad にする` |
| フレームの見本なし | `変換か情報でフォルダーを開くと、見本を選べます`（フォルダー未選択）。フォルダーはあるが見本が無いときは `下のストリップから見本の写真を選んでください`（D-12） |
| 振り分けの一覧の要約 | `N 件 · 移す a · 残す b · 上書き c`（上書きは注意色）＋ `読み直す`。状態列の普通の移動は `移動` |
| フレームの保存の理由の行 | `プリセット名を入力してください`（計画で足した。D-17）/ `同じ名前のプリセットが既にあります`（今の文言から句点を除く） |
| 進捗の購読の失敗 | `変換の進捗の購読に失敗しました: …` / `振り分けの進捗の購読に失敗しました: …` |
| テーマ | `テーマ: ダーク（押すとライト）` の形（ツールチップと `aria-label` に同じ文字列） |
| インスペクターの見出し | 変換: `変換モード` / `出力` / `Exif フレーム` / `出力先` / `元ファイル`。情報: `タイトルとコメント` / `レーティング` / `撮影情報`。フレーム: `背景色（変換と共通）` / `配置` / `表示項目` / `フォント` / `カスタムテキスト` |

## Review Focus

spec が求めるがどのタスクのテストも直接は触らない入力のうち、利用者に効きやすいもの（多い順）。各行のテストは担当タスクに足してある。

1. **1 枚表示のままフォルダーを変える・変換の結果を閉じて一覧を読み直す**: 前の写真を出し続けたりエラーにならず、一覧に戻る。見本写真も外れる → Task 7 `loupe returns to grid when the folder changes`
2. **フレームだけが dirty のままウィンドウを閉じる**: 終了時の確認が出る（`set_unsaved_state(true)` が Rust へ届く）。情報が dirty でないときも → Task 8 `frame-only dirty reaches set_unsaved_state`
3. **ツールチップを出したまま、そのボタンが消える**（変換 → フレームで右パネルの開閉ボタンが消える、など）: ツールチップが画面に取り残されない → Task 2 `tooltip is removed with its anchor`
4. **見出しの開閉の保存値が壊れている・`localStorage` が使えない**: 既定（開。撮影情報・フォント・カスタムテキストだけ閉）で出る → Task 2 `parseSectionOpen` のテスト
5. **1 枚表示中に検索で絞り込み、出している写真が外れる**（保存による★の書き戻し以外の経路）: 一覧へ戻らず `絞り込みの外` を出し、→ で絞り込みの中の次へ進む → Task 7 `loupe keeps showing a photo filtered out by search`

---

## 計画で決めたこと（spec §11 の「実装者に任せること」と、spec に書いていないこと）

| # | 決めたこと | 理由 |
|---|---|---|
| D-1 | **`PREVIEW_MAX_DIMENSION` の候補は 400 / 800 / 1024。** spec §6 は 400 / 800 / 1200 を測るとするが、`core::ExifFramePreviewSource::load` は `max_dimension.clamp(1, 1024)` で 1024 を上限に丸める（`core/src/lib.rs` 962 行）。1200 にするには `core` を変える必要があり、spec の非目標（`core` の変更は doc コメントだけ）に反する。1024 で dpr 2 の約 1200 実 px に届かなければ、spec §6 のとおりその事実を実施メモに書く | 計画時に `core/src/lib.rs` を読んで確認。spec を書いた時点で見落としていた制約 |
| D-2 | §6 の計測は**リポジトリ外のスクラッチの cargo プロジェクト**（`picture-tool-core` を path 依存）で、`ExifFramePreviewSource::load` ＋ `generate_exif_frame_preview_base64` を呼んで測る。IPC と data URI の往復は含まない（Rust 側の所要時間）。リポジトリにコードを足さない | `core/examples/` に足すと `core` の変更になる。コマンドの中身（`commands.rs` の `render_exif_frame_preview`）と同じ 2 関数を呼べば、測りたい「デコード込み／下地キャッシュあり」が分けて取れる |
| D-3 | 押せない理由は純粋なモジュール `lib/panels/blockers.ts` が**唯一の判定式**を持ち、「押せるか」はその戻り値が `null` かで決める（`canProcess` などを別の式で書かない） | spec §4-1「理由の表示と無効化が同じ式から導かれること」を構造で保証する |
| D-4 | 理由の文言は、spec の表で「今の文言」とされた振り分けの 0 枚も含め、**句点なし**に揃える（`振り分けられる写真がありません`） | 1 行の理由として並ぶ文の体裁を揃える。語は今の文言のまま |
| D-5 | 情報の主ボタンのラベルは**今の `保存して次の写真へ` のまま**（spec 本文の「保存して次へ」は略記として読む） | spec の文言の変更（§4-3）に含まれておらず、e2e 約 10 箇所がこの名前で引いている |
| D-6 | アイコンは **Lucide**（ISC ライセンス）の線画を写す。`lib/ui/icons.ts` に `d` 属性の配列として持ち、`circle` / `rect` / `line` / `polyline` は `path` の `d` に直して入れる。`{@html}` は使わない。取得元の版と ISC の表記を `icons.ts` 冒頭に書く | spec §3-4 の「単色の線画・線幅を揃える」に、塗りの形で描かれた Material Symbols より線で描かれた Lucide が合う（spec は「Material Symbols など」と出典を限っていない） |
| D-7 | ツールチップは Svelte の action `use:tooltip={text}`（`lib/ui/tooltip.ts`）で、要素を `document.body` 直下に描く。表示はホバー 500ms 後・キーボードフォーカス（`:focus-visible`）では即時。離れる・blur・Esc・アンカーの破棄で消す。位置はアンカーの下、入らなければ上、左右は画面内に寄せる。ツールチップ要素は `aria-hidden="true"`・`data-tooltip` を持つ（名前は `aria-label` が持つので読み上げを二重にしない）。`IconButton` の `title` 属性は外す | カラムは `overflow: hidden` なので、カラムの中に描くと切れる。spec §3-5「OS の `title` ではなく自前で描く」 |
| D-8 | 見出しの開閉は `lib/ui/Section.svelte`。閉じた中身は `{#if}` で描かない。保存キーは `picture-tool.section.<id>.open.v1`（値 `"true"` / `"false"`）。`<id>` は Task 2 の表のとおり | spec §11 で保存キーは実装者の判断。読めない・壊れた値は既定へ（`storage.ts` と同じ方針） |
| D-9 | 新しい色ロールは 6 つ: `selection` / `on-selection`（広い選択面。primary と同じ色相で chroma を落とす）、`rating`（★）、`caution`（未保存の印・`未選択`・`上書き`）。`caution` は文字にも使うので面の上で 4.5:1、`rating` は記号だけなので 3:1 を検査する。`selection` の chroma は `primary-container` の半分以下を検査で縛る | spec §3-1 の 3 段。§11 でロール名と生成パラメータは実装者の判断。「彩度を落とした」を数値で固定しないと、生成パラメータを触ったときに F10 が黙って戻る |
| D-10 | 1 枚表示の部品は `lib/browser/Loupe.svelte`（`PhotoViewer.svelte` を置き換えて消す）。ストリップは `lib/browser/FilmStrip.svelte` に切り出し、1 枚表示とフレームの見本で共有する。送り先の計算は純粋なモジュール `lib/browser/loupeNav.ts` | フレームの見本ストリップ（spec §5-3）と 1 枚表示のストリップは同じ部品で足りる。送り先の規則（spec §2-1）は分岐が多く、UI を起動せずに検査したい |
| D-11 | `viewMode` を `grid` に戻すのは**ハンドラーの中で書く**（`loadFolder`・`refreshFolder`・`applyModeChange`）。`$effect` で `images` を見て書き戻す形にしない | App の既存の規則（「絞り込み設定は effect の中から書かない」）と同じく、effect から state を書くとフラッシュの順序に依存する |
| D-12 | フレームの中央で、フォルダーはあるが見本が無いときの文言は `下のストリップから見本の写真を選んでください` | spec §4-2「今の文言を §5-3 のストリップに合わせて直す」。今の文言は右パネルの「見本写真」を指していて、そのカードは消える |
| D-13 | フレームで、編集中のプリセットそのものを一覧で押し直したときは何もしない（ダイアログも出さない） | 情報モードの「編集中のタイルの再クリックは何もしない」（Task 15 裁定 T4）と同じ。押し直すたびに破棄の確認が出るのを避ける |
| D-14 | 幅の保存キーは Task 3 で `v2` に上げ、既定幅は Task 6 で実測して決める（キーは 2 度上げない） | §7-2 の合格条件はヘッダーの 1 段化（Task 6）の後でないと測れない。`v2` の値を持つ利用者はこのブランチが出るまで居ない |
| D-15 | 狭いヘッダーで減らす順は、(1) サイズのスライダーを隠す、(2) 検索欄をアイコンボタンに畳み、押すとヘッダーの下にポップオーバーで入力欄を出す（検索中はアイコンを押下状態に）、の 2 段。閾値は Task 6 で実測して決める | spec §11 で畳む順は実装者の判断。ポップオーバーにすればヘッダーの行幅を食わず、残る部品を潰さない |
| D-16 | 1 枚表示の本体は `role="region"`・`aria-label="1 枚表示"`・`tabindex="-1"`。e2e は今の `getByRole("dialog", { name: "画像プレビュー" })` をこれに読み替える | モーダルの廃止で `dialog` ロールが無くなる。名前付きの領域にすれば検査のスコープを同じ強さで保てる |
| D-17 | フレームの保存の理由に「名前が空」の行を足す（`プリセット名を入力してください`）。今の UI では空の名前は改名の確定で弾かれて起きないが、`frame.canSave` が判定に含めているので、理由の式も同じ条件を持つ | D-3（無効化と理由を同じ式から導く）を保つため |
| D-18 | タスクの順序は spec §10 から次の点で並べ替えた: インスペクター（spec の 3・6）を変換・振り分け（Task 4）と情報（Task 5）に分けてヘッダー（Task 6）より前に置き、フレーム（spec の 7）を未保存の扱い（Task 8）・画面（Task 9）・Rust の計測（Task 10）に分けた。各タスクの終わりでアプリが動くことは spec §10 のまま守る | Task 6 の既定幅の実測（§7-2 の 3 つ目はフッターの見え方）に、インスペクターの最終形が入っている必要がある。フレームの画面は Task 7 の `FilmStrip` を使う。Task 10 の計測は画面の作業と独立している |

---

## ファイル構成

| ファイル | 状態 | 役目 |
|---|---|---|
| `gui-frontend/scripts/generate-color-tokens.ts` | 変更 | 新ロール 4 種（6 値）を生成 |
| `gui-frontend/src/styles/color-tokens.css` | 再生成 | 生成物 |
| `gui-frontend/src/styles/tokens.css` | 変更 | 新ロールの割り当て（4 ブロック）・形状トークン・`--rail-width` の削除 |
| `gui-frontend/src/styles/contrast.test.ts` | 変更 | 新ロールの組と chroma の検査 |
| `gui-frontend/src/lib/ui/Icon.svelte` / `icons.ts` | 新規 | 線画アイコン |
| `gui-frontend/src/lib/ui/tooltip.ts` | 新規 | ツールチップの action |
| `gui-frontend/src/lib/ui/Section.svelte` / `sectionState.ts` / `sectionState.test.ts` | 新規 | 開閉できる見出しと保存値の解釈 |
| `gui-frontend/src/lib/ui/Button.svelte` / `IconButton.svelte` / `SegmentedButton.svelte` | 変更 | 形状・無効状態・アイコン・ツールチップ・選択肢ごとの無効 |
| `gui-frontend/src/lib/shell/TopBar.svelte` | 新規 | タブ・テーマ・右パネルの開閉 |
| `gui-frontend/src/lib/shell/NavigationRail.svelte` | 削除 | |
| `gui-frontend/src/lib/shell/AppShell.svelte` / `modes.ts` / `theme.ts` / `theme.svelte.ts` / `columns.ts` | 変更 | |
| `gui-frontend/src/lib/panels/blockers.ts` / `blockers.test.ts` | 新規 | 押せない理由の唯一の判定式 |
| `gui-frontend/src/lib/panels/BlockerLine.svelte` | 新規 | 理由の 1 行＋リンク |
| `gui-frontend/src/lib/browser/GridHeader.svelte` | 変更 | `PhotoGrid` の外へ出し、1 段・畳み・表示の切り替え |
| `gui-frontend/src/lib/browser/CenterEmpty.svelte` | 新規 | 中央の空の状態 |
| `gui-frontend/src/lib/browser/loupeNav.ts` / `loupeNav.test.ts` | 新規 | 1 枚表示の送り先と位置 |
| `gui-frontend/src/lib/browser/Loupe.svelte` / `FilmStrip.svelte` | 新規 | 1 枚表示 |
| `gui-frontend/src/lib/browser/PhotoViewer.svelte` | 削除 | |
| `gui-frontend/src/lib/panels/frameValues.ts` / `frameValues.test.ts` | 新規 | 下書きとディスク上のプリセットの比較 |
| `gui-frontend/src/lib/panels/frameDraft.svelte.ts` / `presets.svelte.ts` | 変更 | dirty・saving・保存の成否 |
| `gui-frontend/src/App.svelte` ほか各パネル・`e2e/*.spec.ts` | 変更 | |
| `gui/src/commands.rs` / `gui/src/state.rs` / `core/src/lib.rs` | 変更 | 定数 1 つと doc コメント |

---

### Task 1: 色ロール・形状・無効状態（F4・F10）

**Files:**
- Modify: `gui-frontend/scripts/generate-color-tokens.ts`、`gui-frontend/src/styles/color-tokens.css`（再生成）、`gui-frontend/src/styles/tokens.css`
- Modify: `gui-frontend/src/lib/ui/Button.svelte`、`IconButton.svelte`、`SegmentedButton.svelte`
- Modify（広い選択面と印の色の付け替え）: `lib/browser/FolderTree.svelte`（選択中の行）、`lib/panels/PresetList.svelte`（`.item.active`）、`lib/panels/FramePanel.svelte`（`.chip.on`）、`lib/browser/PhotoGrid.svelte`（`.stars` → rating、`.unsaved-mark` → caution、`.thumb` の角丸）、`lib/panels/MetadataPanel.svelte`（`.unsaved` → caution）
- Test: `gui-frontend/src/styles/contrast.test.ts`、`gui-frontend/e2e/gallery.spec.ts`

**Interfaces:**
- Produces: CSS 変数 `--md-sys-color-selection` / `--md-sys-color-on-selection` / `--md-sys-color-rating` / `--md-sys-color-caution`（明暗 4 ブロックすべてに割り当て）。
  形状トークン `--shape-control`（ボタン・セグメントの外枠。4〜6px の範囲で決める）、`--shape-segment-inner`（セグメントの中の選択面。3〜4px）、
  `--shape-thumb`（サムネイル。2〜4px）。`--md-sys-shape-corner-full` は残す（チェックの円・トグルのつまみが使う）

- [ ] **Step 1: コントラストの検査を足す（失敗する）**

`contrast.test.ts` の「21 ロール」の前提条件を 25 ロール（`selection`・`on-selection`・`rating`・`caution` を足す）に直し、`pairsUnderTest()` に足す:

```ts
pairs.push({ fg: "on-selection", bg: "selection", min: 4.5 });
for (const bg of SURFACES) {
  pairs.push({ fg: "caution", bg, min: 4.5 }); // 「未選択」「上書き」は文字
  pairs.push({ fg: "rating", bg, min: 3 });    // ★は記号だけ
}
```

別の `describe("広い選択面は彩度を落とす（spec §3-1 / F10）")` に、明暗それぞれで
`Hct.fromInt(argbFromHex(selection)).chroma <= Hct.fromInt(argbFromHex(primaryContainer)).chroma / 2` を検査するテストを置く
（`@material/material-color-utilities` から `Hct` と `argbFromHex` を import）。
前提条件として `primary-container` の chroma が 0 より大きいこと（両方 0 で成立しないように）。

- [ ] **Step 2: 走らせて落ちることを確かめる**

Run: `cd gui-frontend && bun test src/styles/contrast.test.ts`
Expected: FAIL（ロールが 21 個しか無い・`selection` が undefined）

- [ ] **Step 3: 生成スクリプトに 4 ロールを足す**

`ROLES` は `MaterialDynamicColors` の組を写す今の形のまま、その後ろに自前の 4 ロールを `TonalPalette.fromHueAndChroma(hue, chroma).tone(t)` で作る
（`selection` は primary の色相・低い chroma、`rating` は黄系、`caution` は琥珀系。トーンは明暗で別に決め、Step 1 の検査を満たす値にする）。
ファイル冒頭の「secondary / tertiary は定義しない」のコメントを、spec §3-1 で解除したことと 4 ロールの用途に書き直す。`bun run gen:colors` で再生成。

- [ ] **Step 4: `tokens.css` の 4 ブロックに割り当て、形状トークンを足す**

4 ブロック（`:root, :root[data-theme="dark"]` / メディアクエリ / `[data-theme="light"]` / もう一方）すべてに 4 ロールを足す。
冒頭の「本刷新で使うのは OS 追従の経路だけ（手動切替は入れない）」は事実と違う（手動切替は実装済み）ので直す。

- [ ] **Step 5: 部品の形状と無効状態を直す**

- `Button` / `IconButton`: 角丸を `--shape-control` に。無効状態は要素全体の `opacity: 0.38` をやめ、塗りは `on-surface` の 12%、
  文字とアイコンは `on-surface` の 38%、枠線は `on-surface` の 12%（`color-mix(in srgb, var(--md-sys-color-on-surface) 12%, transparent)` の形）。
  `text` / `outlined` / `standard` は塗りを持たないので文字と枠だけ。`danger` の無効も同じ灰色になる
- `SegmentedButton`: 外枠 `--shape-control`、中の選択面は `--shape-segment-inner` で外枠から 2〜3px 内側に浮かせる（区切り線をやめる）。
  選択面の色は `selection` / `on-selection`。無効は上と同じ値
- 選択中のフォルダー行・プリセット行・オンのチップの塗りを `selection` / `on-selection` に。★を `rating`、未保存の印（タイル・インスペクター）を `caution` に
  （ダイアログ・トーストの error は変えない）。サムネイルの角丸を `--shape-thumb` に
- 形状トークン以外の `corner-full` の残り（チェックの円、Switch のつまみ）はそのまま

- [ ] **Step 6: 検査を通す**

Run: `cd gui-frontend && bun test && bun run lint:css && bun run typecheck`
Expected: PASS（コントラストの全組・chroma・面の無彩色）

- [ ] **Step 7: ギャラリーで無効状態を目で見る**

`e2e/gallery.spec.ts` に `disabled Button has no hue`（無効の filled ボタンの `color` と `background-color` が R=G=B か、透明）を足す。
前提条件として、同じギャラリーの有効な filled ボタンの背景は R≠G または G≠B であること（primary の色相が出ている）。
スクリーンショット（明暗）を撮って、無効が「薄い有効ボタン」に見えないことを目で見る。

Run: `cd gui-frontend && CHOKIDAR_USEPOLLING=true bun run e2e gallery`
Expected: PASS

- [ ] **Step 8: `make check` と e2e 全件 → コミット**

```bash
git add gui-frontend/scripts gui-frontend/src gui-frontend/e2e
git commit   # 例: feat(gui): GUI 暗室リデザイン: 低彩度の選択面・★と注意の色・四角い部品・無彩色の無効状態
```

---

### Task 2: `Icon`・ツールチップ・`Section` とギャラリー（F11・F13 の土台）

**Files:**
- Create: `gui-frontend/src/lib/ui/Icon.svelte`、`icons.ts`、`tooltip.ts`、`Section.svelte`、`sectionState.ts`、`sectionState.test.ts`
- Modify: `lib/ui/IconButton.svelte`、`lib/ui/Button.svelte`（`icon` を `IconName` に）、`lib/ui/SegmentedButton.svelte`（`icon` を `IconName` に）、
  `src/Gallery.svelte`、`e2e/gallery.spec.ts`
- Modify（記号・絵文字の置き換え）: `lib/browser/FolderTree.svelte`（⭐ 💾 📁 📂）、`lib/panels/PresetList.svelte`（🗑 ＋）、
  `lib/browser/GridFilterBar.svelte`（↑ ↓）、`lib/browser/PhotoGrid.svelte`（📷・✓）、`lib/panels/MetadataPanel.svelte`（📷）、
  `lib/browser/GridHeader.svelte`（右パネルの開閉の ◨ ◧ を `panel-close` / `panel-open` に。`IconButton` の `icon` が `IconName` になるので、置き換えないと型検査が落ちる。ボタン自体は Task 3 でトップバーへ移す）。
  rail（⇄ ℹ ▣ ⇲ 🖥 ☀ 🌙）は Task 3、`PhotoViewer`（✕ ‹ ›）は Task 7 で消える

**Interfaces:**
- Produces:
  - `type IconName`（`icons.ts` が export）。少なくとも `convert` `info` `frame` `sort` `theme-system` `theme-light` `theme-dark`
    `panel-open` `panel-close` `folder` `folder-open` `star` `save` `add` `delete` `edit` `close` `chevron-left` `chevron-right`
    `arrow-up` `arrow-down` `search` `grid` `loupe` `check` `image`
  - `Icon.svelte`: `{ name: IconName; size?: number /* 既定 18 */ }`。`<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">`
  - `tooltip.ts`: `export function tooltip(node: HTMLElement, text: string): { update(text: string): void; destroy(): void }`
  - `IconButton.svelte`: `icon: IconName`（文字列の記号をやめる）。`label` を `aria-label` とツールチップに使う（`title` は外す）
  - `sectionState.ts`: `export function sectionStorageKey(id: SectionId): string`（`picture-tool.section.${id}.open.v1`）、
    `export function parseSectionOpen(raw: string | null, defaultOpen: boolean): boolean`、`export const SECTION_DEFAULT_OPEN: Record<SectionId, boolean>`
  - `type SectionId` = `"convert.mode" | "convert.output" | "convert.frame" | "convert.destination" | "convert.originals" | "metadata.text" | "metadata.rating" | "metadata.exif" | "frame.background" | "frame.position" | "frame.items" | "frame.font" | "frame.customText" | "sort.inbox" | "sort.root" | "sort.options" | "sort.summary"`。
    既定で閉じるのは `metadata.exif` / `frame.font` / `frame.customText` だけ（spec §1-3）
  - `Section.svelte`: `{ id: SectionId; title: string; aside?: Snippet; children: Snippet }`。見出しは `<h3><button type="button" aria-expanded aria-controls>`。`aside` は見出しの右に出す小さな注記（「未選択」など）

- [ ] **Step 1: 保存値の解釈のテストを書く（失敗する）**

`sectionState.test.ts`（Review Focus 4）:

```ts
test("保存値が無ければ既定に従う", () => {
  expect(parseSectionOpen(null, true)).toBe(true);
  expect(parseSectionOpen(null, false)).toBe(false);
});
test("明示した値は既定に勝つ", () => {
  expect(parseSectionOpen("false", true)).toBe(false);
  expect(parseSectionOpen("true", false)).toBe(true);
});
test("壊れた値は既定へ落とす", () => {
  for (const raw of ["", "1", "TRUE", "{}", "null"]) {
    expect(parseSectionOpen(raw, true)).toBe(true);
    expect(parseSectionOpen(raw, false)).toBe(false);
  }
});
test("既定で閉じるのは撮影情報・フォント・カスタムテキストだけ（spec §1-3）", () => {
  const closed = Object.entries(SECTION_DEFAULT_OPEN).filter(([, open]) => !open).map(([id]) => id).sort();
  expect(closed).toEqual(["frame.customText", "frame.font", "metadata.exif"]);
});
test("見出しごとに別のキーになる", () => {
  expect(sectionStorageKey("metadata.exif")).not.toBe(sectionStorageKey("frame.font"));
});
```

- [ ] **Step 2: 走らせて落ちることを確かめる** — Run: `cd gui-frontend && bun test src/lib/ui/sectionState.test.ts` / Expected: FAIL（モジュールが無い）

- [ ] **Step 3: `sectionState.ts` と `Section.svelte` を実装する**

`Section` は `readStorage` / `writeStorage`（`lib/shell/storage.ts`）で読み書きする。閉じた中身は描かない（D-8）。
見出しの下に区切り線（`outline-variant` 1px）を引き、`Card` の箱は使わない。

- [ ] **Step 4: `icons.ts` と `Icon.svelte` を作る**

Lucide の SVG を固定版でスクラッチへ取得し（例: `https://unpkg.com/lucide-static@<版>/icons/<name>.svg`）、`d` 属性の配列を写す（D-6）。
`icons.ts` 冒頭に取得元の URL・版・ISC ライセンスの全文を置く。

- [ ] **Step 5: ツールチップの action を作り、`IconButton` に入れる**

D-7 の挙動。遅延と位置は `tooltip.ts` の定数に置く。色は `inverse-surface` / `inverse-on-surface`、角丸と余白はトークン。

- [ ] **Step 6: 記号・絵文字を置き換える**

この Task の Files に挙げた場所を `Icon` に替え、`grep -rnP '[\x{2190}-\x{2BFF}\x{1F300}-\x{1FAFF}]' gui-frontend/src` で残りを洗う。
残すもの（文字として意味があるもの: ★ の評価表示、`·` などの区切り）はその理由をコミットの本文に書く。

- [ ] **Step 7: ギャラリーに 3 部品と状態を足し、e2e を足す**

`Gallery.svelte` に `Icon`（全 `IconName`）・`IconButton`（ツールチップ・無効・フォーカス）・`Section`（開・閉）の節を足す（`data-specimen`）。
`e2e/gallery.spec.ts` に足す:

- `tooltip appears on hover and keyboard focus`: ホバーで 500ms 後に `[data-tooltip]` がそのボタンの `aria-label` と同じ文字で出る。
  Tab でフォーカスすると即座に出る。前提条件: 操作の前は `[data-tooltip]` が 0 件
- `tooltip is removed with its anchor`（Review Focus 3）: ツールチップを出した状態でそのボタンを消す（ギャラリーに消せる見本を置く）と `[data-tooltip]` が 0 件になる。
  前提条件: 消す直前に 1 件出ている
- `section toggles and remembers its state`: 見出しを押すと `aria-expanded` と中身の有無が変わり、リロード後も保たれる
- 「すべての節が描画される」の節の一覧に 3 部品を足す

Run: `cd gui-frontend && CHOKIDAR_USEPOLLING=true bun run e2e gallery` / Expected: PASS

- [ ] **Step 8: `make check` と e2e 全件 → コミット**（例: `feat(gui): GUI 暗室リデザイン: 線画のアイコン・ツールチップ・開閉できる見出しを足す`）

---

### Task 3: トップバー・rail の撤去・テーマの既定と巡回・右パネルの開閉の移設（F12・F13）

**Files:**
- Create: `gui-frontend/src/lib/shell/TopBar.svelte`
- Delete: `gui-frontend/src/lib/shell/NavigationRail.svelte`
- Modify: `lib/shell/AppShell.svelte`、`lib/shell/modes.ts`、`lib/shell/theme.ts`、`lib/shell/theme.svelte.ts`、`lib/shell/theme.test.ts`、
  `lib/shell/columns.ts`、`lib/shell/columns.test.ts`、`lib/browser/GridHeader.svelte`（開閉ボタンを外す）、`lib/browser/PhotoGrid.svelte`（同 props を外す）、
  `lib/Toast.svelte`（`--rail-width` を外す）、`src/styles/tokens.css`（`--rail-width` を消す）、`src/App.svelte`
- Test: `e2e/shell.spec.ts`、`e2e/theme.spec.ts`、`e2e/a11y.spec.ts`、`src/lib/shell/theme.test.ts`、`src/lib/shell/columns.test.ts`

**Interfaces:**
- Consumes: `Icon` / `IconButton`（Task 2）
- Produces:
  - `modes.ts`: `MODES: { value: AppMode; label: string; icon: IconName }[]`、`export function canCollapseRight(mode: AppMode): boolean`（convert / metadata だけ true）
  - `theme.ts`: `THEME_PREFERENCES = ["dark", "light", "system"]`、`parseTheme` の既定 `"dark"`、`THEME_ICONS: Record<ThemePreference, IconName>`、
    `export function themeHint(current: ThemePreference): string`（`テーマ: ダーク（押すとライト）` の形）
  - `columns.ts`: `WIDTHS_STORAGE_KEY = "picture-tool.layout.widths.v2"`（既定幅はこの Task では今の値のまま。D-14）
  - `TopBar.svelte`: `{ mode: AppMode; onModeChange: (m: AppMode) => void; theme: ThemePreference; onThemeCycle: () => void; rightCollapsed: boolean; onToggleRight: () => void }`。
    ルートに `data-region="topbar"`。中に `<nav aria-label="モード">`（モードのボタンだけ。選択中は `aria-current="page"`・下線＋文字色）と、
    `<nav>` の外の右端にテーマの `IconButton` と右パネルの開閉の `IconButton`（`canCollapseRight(mode)` のときだけ。ラベル `右パネルを畳む` / `右パネルを開く`、`toggle`・`pressed={rightCollapsed}`）
  - `AppShell.svelte`: 縦に TopBar ＋ カラムの行。`showRight = !canCollapseRight(mode) || !layout.rightPanelCollapsed`。左のドラッグは行の `rect.left` から測る（`RAIL_WIDTH` を消す）

- [ ] **Step 1: 純粋な部分のテストを書き直す（失敗する）**

`theme.test.ts`（既存の巡回・既定の検査を新しい仕様に書き直す）:

- `parseTheme(null)` と壊れた値（`""`・`"auto"`・`"DARK"`）が `"dark"`（spec §3-1）。保存値 `"system"` / `"light"` / `"dark"` はそのまま
- `nextTheme` が dark → light → system → dark と巡る（3 回で元に戻る）。**既定から 1 回押した先がライト**であること
- `themeHint("dark") === "テーマ: ダーク（押すとライト）"`、`themeHint("system") === "テーマ: システム（押すとダーク）"`

`columns.test.ts` に `WIDTHS_STORAGE_KEY` が `v1` のキーと違うこと（`"picture-tool.layout.widths.v1"` を文字列で書いて比べる）を足す。
`modes.ts` 用に `canCollapseRight` のテスト（4 モードの真理値表。convert / metadata だけ true）を `src/lib/shell/modes.test.ts` に新規で置く。

- [ ] **Step 2: 走らせて落ちることを確かめる** — Run: `cd gui-frontend && bun test src/lib/shell` / Expected: FAIL

- [ ] **Step 3: `theme.ts`・`modes.ts`・`columns.ts` を直す**

`THEME_PREFERENCES` の doc の理由を書き直す（既定のダークから 1 回でライトに変わる順。今の順だと OS がダークの利用者には押しても見た目が変わらない）。
`theme.svelte.ts` の `cycle()` の doc も。`modes.ts` の「rail 幅 80px に収めるため」の注記を、トップバーに移った今の理由に直す。
`columns.ts` の doc（「rail 80 + 左 max + 右 max」）を直す。

- [ ] **Step 4: `TopBar.svelte` を作り、`AppShell` から rail を外す**

高さは約 40px（トップバー固有の寸法として部品内に書いてよい）。`App.svelte` は `PhotoGrid` に渡していた
`rightPanelCollapsed` / `onToggleRightPanel` を外し、`AppShell` → `TopBar` へ渡す。`GridHeader` の開閉ボタンを消す
（畳んだときの主ボタンはヘッダーに残す。今の `primaryAction` のまま）。`Toast` の左端は `var(--space-4)`。

- [ ] **Step 5: e2e を書き直す（同じ強さを保つ）**

- `shell.spec.ts`「rail の 4 destination が切り替わる」→ トップバーのタブで切り替わる（`getByRole("navigation", { name: "モード" })` のまま）
- `shell.spec.ts`・`theme.spec.ts` の「rail のラベルが 80px に収まる」→ `topbar labels are not squashed`: 4 つのタブとテーマ・開閉ボタンについて、
  1100×800 と 1440×800 で各タブの実幅が自然幅（`scrollWidth`）以上、高さが 1 行分。テーマの 3 状態それぞれで同じ検査
- `theme.spec.ts` の巡回の検査 → 既定（保存値なし）で `data-theme="dark"`・ラベル `テーマ: ダーク`、押すとライト → システム → ダーク。
  「起動時に OS がダークならシステム追従で暗く始まる」「システム追従は OS の切り替えに追従する」は、先に `localStorage` に `"system"` を入れて起動する形に直す。
  `§3-1: 保存値があればそれが勝つ` を足す（`"light"` を入れて起動 → `data-theme="light"`。前提条件: 保存値なしの起動では dark）。
  テーマのボタンを探す場所を `[data-region="topbar"]` の中に直す（`<nav>` の中には無い）。面色の比較は rail ではなくトップバーの背景で
- `a11y.spec.ts`「ライトとダークの両方でスクリーンショットを撮る」は明暗を `page.emulateMedia` だけで切り替えており、既定がダークになると `light` の回もダークで描かれる。
  `localStorage` のテーマの保存値（`THEME_STORAGE_KEY` に `"light"` / `"dark"`）を入れてから起動する形に直し、撮る前に `html` の `data-theme` がその値であることを確かめる
- `a11y.spec.ts` の Tab 順 → `RANK = { topbar: 0, left: 1, center: 2, right: 3 }`。加えてトップバーの中で、モードのタブ 4 つ → テーマ → 右パネルの開閉 の順にフォーカスが進むこと
- `shell.spec.ts`「localStorage に壊れた値…」→ 壊れた値を `WIDTHS_STORAGE_KEY`（import して使う）に書く。クランプの検査（folder は min、convert は既定）はそのまま。
  加えて `v1 widths are ignored`: `v1` のキーに妥当な幅（folder 300）を入れて起動すると既定幅で出る（前提条件: 同じ値を `v2` に入れると 300 で出る）
- `shell.spec.ts`「右パネルを畳んでも開くボタンと主アクションが残る」→ 開閉ボタンはトップバーにある。加えて
  `frame and sort ignore a saved collapsed state`: 変換で畳んだ後にフレーム・振り分けへ移ると右パネル（`[data-region="right"]`）が出ていて、開閉ボタンが 0 件。
  前提条件: 変換では畳んだ結果 `[data-region="right"]` が 0 件
- `errors.spec.ts` などの `rail` という変数名は `modes` に改名する（振る舞いは変えない）

Run: `cd gui-frontend && CHOKIDAR_USEPOLLING=true bun run e2e` / Expected: 全件 PASS

- [ ] **Step 6: `make check` → コミット**（例: `feat(gui)!: GUI 暗室リデザイン: rail をトップバーのタブに替え、既定のテーマをダークにする`。BREAKING: 幅の保存キーが v2 になり、全員が一度だけ既定幅に戻る）

---

### Task 4: 押せない理由とインスペクターの見出し（変換・振り分け）（F2）

**Files:**
- Create: `gui-frontend/src/lib/panels/blockers.ts`、`blockers.test.ts`、`BlockerLine.svelte`
- Modify: `lib/panels/ConvertPanel.svelte`、`lib/sort/SortPanel.svelte`、`lib/sort/sortRun.svelte.ts`、`lib/browser/GridHeader.svelte`、`src/App.svelte`
- Test: `e2e/convert.spec.ts`、`e2e/sort.spec.ts`、`e2e/shell.spec.ts`

**Interfaces:**
- Consumes: `Section`（Task 2）
- Produces（`blockers.ts`）:

```ts
export type BlockerAction = "pick-output" | "grant";
/** 押せない理由。message が null の行は「無効だが理由の行は出さない」（spec §4-1 の表） */
export interface Blocker { message: string | null; action: BlockerAction | null }
export function convertBlocker(s: { processing: boolean; sorting: boolean; selectedCount: number; outputFolder: string }): Blocker | null;
export function metadataBlocker(s: { editable: boolean; canWrite: boolean; saving: boolean; dirty: boolean }): Blocker | null;
export function sortBlocker(s: { registered: boolean; running: boolean; converting: boolean; plan: SortPlan | null }): Blocker | null;
export const BLOCKER_ACTION_LABELS: Record<BlockerAction, string>; // { "pick-output": "出力先を選択…", grant: "許可する…" }
```

- `App.svelte`: `canProcess = convertBlocker(...) === null`。`sortRun.svelte.ts` の `canRun` も `sortBlocker({ ..., converting: false }) === null` から導き、
  App が振り分けに渡すのは `sortBlocker({ ..., converting: convert.processing })`（D-3。`summarize(plan).photos > 0` の判定は `sortBlocker` の中へ）
- `BlockerLine.svelte`: `{ blocker: Blocker | null; onAction: (a: BlockerAction) => void }`。`message` が null なら何も描かない。リンクは `Button variant="text"`
- 各パネルは `blocker` と `onBlockerAction` を受け、フッター（`.action`）の主ボタンの上に `BlockerLine` を置く。右パネルを畳んでいる間は `GridHeader` の主ボタンの脇に同じ `BlockerLine`

- [ ] **Step 1: 判定式のテストを書く（失敗する）**

`blockers.test.ts`。spec §4-1 の表を行ごとにテストにする（期待値は表の文言をそのまま書く）。主なもの:

```ts
const ready = { processing: false, sorting: false, selectedCount: 3, outputFolder: "/out" };
test("変換: すべて揃えば押せる", () => expect(convertBlocker(ready)).toBeNull());
test("変換: 実行中は押せないが理由の行は出さない", () =>
  expect(convertBlocker({ ...ready, processing: true })).toEqual({ message: null, action: null }));
test("変換: 振り分けの実行中", () =>
  expect(convertBlocker({ ...ready, sorting: true })?.message).toBe("振り分けの実行中は変換できません"));
test("変換: 写真が 0 枚", () =>
  expect(convertBlocker({ ...ready, selectedCount: 0 })?.message).toBe("写真を選ぶと変換できます"));
test("変換: 出力先が未選択ならリンクを添える", () =>
  expect(convertBlocker({ ...ready, outputFolder: "" })).toEqual({ message: "出力先を選ぶと変換できます", action: "pick-output" }));
test("変換: 複数の理由では上の行が勝つ", () => {
  expect(convertBlocker({ ...ready, sorting: true, selectedCount: 0, outputFolder: "" })?.message).toBe("振り分けの実行中は変換できません");
  expect(convertBlocker({ ...ready, selectedCount: 0, outputFolder: "" })?.message).toBe("写真を選ぶと変換できます");
});
```

情報（JPEG でない → 未許可（リンク `grant`）→ 保存中（message null）→ 変更なし（message null）の順。JPEG でなく未許可でも JPEG の理由が勝つ）と、
振り分け（未登録 → 変換の実行中 → 振り分けの実行中（null）→ `plan === null`（読み込み中・失敗。null）→ 移す写真が 0 枚 の順。
**`plan` に「受け箱に残す」だけの行があるとき 0 枚扱い**になること＝`summarize` の `photos` と同じ数え方）も同じ形で全行。
`BLOCKER_ACTION_LABELS` の 2 文言も検査する。

- [ ] **Step 2: 走らせて落ちることを確かめる** — Run: `cd gui-frontend && bun test src/lib/panels/blockers.test.ts` / Expected: FAIL

- [ ] **Step 3: `blockers.ts` を実装し、`canProcess` と `sort.canRun` をそこから導く**

- [ ] **Step 4: 変換と振り分けのインスペクターを `Section` に、フッターに理由の行を置く**

`ConvertPanel`: `Card` を `Section`（`convert.mode` / `convert.output` / `convert.frame` / `convert.destination` / `convert.originals`）に替える。
`出力先` の `aside` に、未選択のとき `未選択`（`caution`）。フッターに `BlockerLine`。リンク `pick-output` は App の `convert.pickOutput(currentFolder)`。
`SortPanel`: 同じく `Section`（`sort.inbox` / `sort.root` / `sort.options` / `sort.summary`）。フッターの今の 2 つのヒント（未登録・0 枚）は `BlockerLine` に置き換えて消す。
右パネルを畳んでいる間の理由の行は、App の `collapsedPrimaryAction` スニペットの中に主ボタンと並べて `BlockerLine` を置く（この Task では `PhotoGrid` も `GridHeader` も触らない。Task 6 で `GridHeader` が `blocker` を直接受ける形に替える）。

- [ ] **Step 5: e2e を足す・直す**

- `convert.spec.ts` に `reason line follows the blocking condition`（F2）: フォルダーを開いた直後 `写真を選ぶと変換できます` が出て主ボタンが無効 →
  1 枚選ぶと `出力先を選ぶと変換できます` と `出力先を選択…` に替わる → リンクを押す（スタブのフォルダー選択）と理由の行が消え、主ボタンが押せる。
  前提条件: 各段で主ボタンの `disabled` を確かめる（理由が消えたのに押せない、を拾う）
- `sort.spec.ts`「受け箱かルートが未登録なら実行できない」に理由の行の文言を足す。`変換の実行中は振り分けできません`（`holdProcess`）と、
  振り分けの実行中は変換の理由の行に `振り分けの実行中は変換できません`（`holdSort`）が出ることを既存の 2 テストに足す
- `shell.spec.ts` の折りたたみの検査に、畳んだ状態でもヘッダーに理由の行（`写真を選ぶと変換できます`）が出ることを足す
- 見出しの名前が変わった検査（`Card` の見出しで引いていたもの）は新しい見出しで引き直す

Run: `cd gui-frontend && CHOKIDAR_USEPOLLING=true bun run e2e` / Expected: 全件 PASS

- [ ] **Step 6: `make check` → コミット**（例: `feat(gui): GUI 暗室リデザイン: 押せない理由をフッターに出し、変換と振り分けの設定を見出しで区切る`）

---

### Task 5: 情報インスペクター（F3・F16 のパネル側）

**Files:**
- Modify: `lib/panels/MetadataPanel.svelte`、`src/App.svelte`
- Test: `e2e/metadata.spec.ts`、`e2e/gridFilter.spec.ts`

**Interfaces:**
- Consumes: `metadataBlocker`・`BlockerLine`（Task 4）、`Section`（Task 2）
- Produces: `MetadataPanel` の props に `blocker: Blocker | null`・`onBlockerAction`・`showThumbnail: boolean`（Task 7 が 1 枚表示のとき false を渡す。この Task では常に true）。
  `onGrant` は `onBlockerAction("grant")` に統合して消す。`canSave` は `metadataBlocker(...) === null` で導く。
  App の `collapsedPrimaryAction` の情報の `保存` も、今の独自の式（`!canWriteEditing || !editingIsJpeg || !metadata.isDirty || metadata.saving`）をやめて同じ `metadataBlocker(...) === null` から導き、脇に `BlockerLine` を置く

- [ ] **Step 1: 並びを spec §5-2 にする**

上から: ヘッダー部（サムネイル〔`showThumbnail` のときだけ〕・ファイル名・寸法・未保存の印〔`caution`〕・許可済みなら `書き込み許可済み`）→
`Section metadata.text`（タイトルとコメント・食い違いの警告）→ `Section metadata.rating` → `Section metadata.exif`（既定で閉）→
フッター（`BlockerLine` ＋ `保存して次の写真へ`〔主〕と `保存`）。今の「書き込みの許可」カードと「編集できない形式」カードは消す
（理由はフッターの 1 行に移る）。写真が未選択のときはパネル中央に `グリッドで写真を 1 枚選んでください` だけを出し、フッターごと出さない。

- [ ] **Step 2: 保存中の文言**

パネルの中で最後に押したボタン（`"save" | "saveAndNext" | null`）を持ち、`draft.saving` の間そのボタンの文言を `保存しています…` にする。
パネル外（未保存ガードのダイアログ・ヘッダー）から始まった保存では `保存` の文言を替える。ヘッダーの `保存`（右パネルを畳んだとき）は、それ自身が押されたら替える。

- [ ] **Step 3: e2e を直す・足す**

- `このフォルダーへの書き込みを許可...` を引いている箇所（`metadata.spec.ts` 9 箇所・`gridFilter.spec.ts` 3 箇所）を、フッターのリンク `許可する…` に直す
- 「spec §5-2 の 7 要素がすべて場所を持つ」→ 新しい並び（ヘッダー部・3 見出し・フッター）が上から順に並ぶこと（各要素の `boundingBox().y` が単調増加）
- 「撮影情報は実データが出る」→ 先に `撮影情報` の見出しを開く。加えて既定で閉じていること（前提条件として見出しはある）
- `grant link sits in the footer at 1440×800`（F3）: 既定の 1440×800 で、未許可の写真を開くと `このフォルダーへの書き込みが未許可です` と `許可する…` がスクロールせずに画面内（`toBeInViewport`）。
  許可すると理由の行が消え、ヘッダー部に `書き込み許可済み`
- `saving label replaces the pressed button`: スタブの書き込みを止める手段が無ければ `stub.ts` に `holdWrite`（`write_image_metadata` を `__releaseHeld()` まで返さない）を足し、
  `保存して次の写真へ` を押すとそのボタンが `保存しています…`、`保存` は元の文言のまま。放すと戻る
- `collapsed header save follows the same reason`: 情報モードで右パネルを畳むと、ヘッダーに `このフォルダーへの書き込みが未許可です` と無効の `保存` が出る。
  ヘッダーの `許可する…` で許可し、タイトルを書き換えると理由の行が消えて `保存` が押せる。前提条件: 畳む前の右パネルでも同じ理由が出ている
- `non-JPEG shows its reason`: PNG を開くと `この形式には書き込めません（JPEG のみ）`（スタブに PNG が無ければ足す）

Run: `cd gui-frontend && CHOKIDAR_USEPOLLING=true bun run e2e metadata gridFilter` → 全件 / Expected: PASS

- [ ] **Step 4: `make check` → コミット**（例: `feat(gui): GUI 暗室リデザイン: 情報インスペクターを並べ替え、書き込みの許可をフッターの理由へ移す`）

---

### Task 6: グリッドヘッダーの 1 段化・空の状態・既定幅（F5・F6・F7・F16・§7-2）

**Files:**
- Modify: `lib/browser/GridHeader.svelte`、`lib/browser/GridFilterBar.svelte`、`lib/browser/PhotoGrid.svelte`、`lib/ui/SegmentedButton.svelte`、`lib/shell/columns.ts`、`src/App.svelte`
- Create: `lib/browser/CenterEmpty.svelte`
- Test: `e2e/gridFilter.spec.ts`（段組みの検査の置き換え）、`e2e/shell.spec.ts`、`e2e/convert.spec.ts`

**Interfaces:**
- Produces:
  - `GridHeader` は `PhotoGrid` の子をやめ、App の中央の列の上端に置く（spec §2-4）。props:
    `{ viewMode: "grid" | "loupe"; onViewModeChange: (v) => void; loupeAvailable: boolean; disabled: boolean; totalCount; unfilteredCount; selectedCount; hiddenSelectedCount; selectionMode; onClearSelection; filters: Snippet; tileWidth: number /* bindable */; rightPanelCollapsed: boolean; primaryAction?: Snippet; blocker: Blocker | null; onBlockerAction }`
  - サムネイルの目標幅 `tileWidth` は App が持ち（今は `PhotoGrid` の `targetTileWidth`）、`PhotoGrid` は prop で受ける
  - `SegmentedButton` の option に `disabled?: boolean`（選択肢ごとの無効。`一覧 | 1 枚` の `1 枚` に使う）
  - `GridFilterBar`: `disabled: boolean` を受ける。見出しを値の中に入れる（`並び順: 名前`・`評価: すべて`、検索はプレースホルダー `ファイル名`）。
    `aria-label` は今のラベル（`検索` / `並び順` / `評価`）を保つ。向きは `IconButton`（`arrow-up` / `arrow-down`、ラベルは今のまま）
  - `CenterEmpty.svelte`: `{ title: string; detail?: string }`
- この Task では `viewMode` は常に `grid`（切り替えの UI は出すが、`1 枚` は Task 7 まで `loupeAvailable=false` で無効）

- [ ] **Step 1: 空の状態の e2e を書く（失敗する）**

`convert.spec.ts`（または新規 `e2e/empty.spec.ts`）:

- `startup shows the next step`（F7）: 起動直後（フォルダー未選択）の中央に `フォルダーを開いてください` と `左の一覧からフォルダーを選ぶと、写真がここに並びます`。
  ヘッダーの検索・並び順・評価・サイズが無効（`toBeDisabled`）
- `empty folder`: `imageCount: 0` で開くと `このフォルダーには写真がありません`。前提条件: `フォルダーを開いてください` は消えている
- `no match`（F16）: 一致しない検索で `条件に合う写真がありません`。前提条件: 検索前は写真のタイルが 1 枚以上ある
- 情報モードで写真を選ばずに入ると、右に `グリッドで写真を 1 枚選んでください` が出て `保存` ボタンが 0 件

- [ ] **Step 2: 走らせて落ちることを確かめる** — Run: `cd gui-frontend && CHOKIDAR_USEPOLLING=true bun run e2e empty` / Expected: FAIL

- [ ] **Step 3: ヘッダーを 1 段にし、`PhotoGrid` の外へ出す**

左から: `一覧 | 1 枚`（`SegmentedButton`、ラベル `表示`）→ 枚数・選択枚数・全解除・隠れた選択の注記 → 右寄せで検索・並び順・向き・評価・サイズ（一覧のときだけ）
→ 畳んだときの主ボタンと理由の行。`grid-template-areas` の 2 段の仕組みは消す。コンテナクエリは**ヘッダー自身の幅**で切る
（`container-type: inline-size` を中央の列の箱に付ける）。D-15 の 2 段の畳み（スライダーを隠す → 検索をアイコン＋ポップオーバー）。

- [ ] **Step 4: 空の状態を出す**

App の中央: フォルダー未選択（`currentFolder === ""`）・0 枚（`images.length === 0` かつ読み込み済み）・絞り込みで 0 枚（`visibleImages.length === 0` かつ `images.length > 0`）で
`CenterEmpty` を出す（ヘッダーは出したまま）。読み込み中の 0 枚を「写真がありません」と誤表示しないよう、`loadFolder` の応答待ちを表す状態を App に足す。

- [ ] **Step 5: 既定幅と畳みの閾値を実測で決める（§7-2）**

1100×800 と 1440×800 で、左右の既定幅の候補を変えながら次を測る一時の spec（`e2e/_measure-widths.spec.ts`。`e2e/stub.ts` を import。**コミットしない**。走らせるのは `CHOKIDAR_USEPOLLING=true bun run e2e _measure-widths`）を書き、
結果の表（候補ごとの各部品の実幅・自然幅・列数・フッターの位置）を実施メモに全行貼る:

1. 変換・情報のヘッダーの各部品（切り替え・枚数群・検索・並び順・向き・評価・サイズ・畳んだときの主ボタン）の実幅 ≥ 自然幅
2. 変換・情報のグリッドが 2 列以上（サイズ既定 200px）
3. インスペクターのフッター（理由の行＋主ボタン）が 800px の高さでスクロールせずに見える（変換・情報・フレーム・振り分け）

表を実施メモへ貼ったら `e2e/_measure-widths.spec.ts` を消し、`git status` に出ないことを確かめてから先へ進む
（残すと `make check` の型検査と e2e 全件が、後の Task で DOM が変わったときに巻き込まれて落ちる）。
3 つを満たす既定幅と、畳みの閾値を `columns.ts` の `COLUMN_SPECS` と `GridHeader` に入れる。`COLUMN_SPECS` の min / max は
「minWidth 1100 で左 max ＋ 右 max を引いてもグリッドに 1 列分が残る」を保つ（今の doc の規則。rail の 80px が空いた分を反映）。
スクリーンショットを撮って目で見る（memory: overflow-tests-miss-flex-shrink）。

- [ ] **Step 6: 段組みの e2e を置き換える**

`gridFilter.spec.ts` の「グリッドヘッダーの段組み」を置き換える:

- `header parts keep their natural width`: 1100×800 と 1440×800、**変換と情報の両方**、既定幅で、ヘッダーに出ている各部品の
  `getBoundingClientRect().width >= scrollWidth - 1`、高さが 1 行分。前提条件: 各部品の自然幅 > 0。畳んだ部品は「出ていない」ことを確かめたうえで検査から外す
- `header is a single row`: ヘッダーの高さが今の約 127px（spec §9）より低い固定の上限以下（Step 5 の実測値から決める。目安はモックの 1 段）
- `grid has at least two columns at default widths`: 同じ 4 条件で、1 行目のタイルの `y` が同じものが 2 枚以上
- `inspector footer is visible without scrolling`: 同じ 2 幅・4 モードで主ボタンが `toBeInViewport`
- スクリーンショット（`grid-header-1100.png` / `grid-header-1440.png`）を `e2e/__screenshots__/` に撮る（今の `grid-header-1600.png` は消す）

`shell.spec.ts` の幅の数値（`240` / `220` / `320` など）は `COLUMN_SPECS` を import して書く形に直す（数値を写さない）。
`getByLabel("検索")` 系の検査が通ることを確かめる（狭い幅で検索を畳むなら、その検査はアイコンを押してから入力する形に直す）。

Run: `cd gui-frontend && CHOKIDAR_USEPOLLING=true bun run e2e` / Expected: 全件 PASS

- [ ] **Step 7: `make check` → コミット**（例: `feat(gui): GUI 暗室リデザイン: グリッドのヘッダーを 1 段にし、空の状態と既定幅を決め直す`）

---

### Task 7: 1 枚表示（`PhotoViewer` の置き換え）とキー操作・§7-2b

**Files:**
- Create: `lib/browser/loupeNav.ts`、`loupeNav.test.ts`、`Loupe.svelte`、`FilmStrip.svelte`
- Delete: `lib/browser/PhotoViewer.svelte`
- Modify: `lib/browser/PhotoGrid.svelte`（Enter・ダブルクリック・保留中の reveal）、`src/App.svelte`、`lib/panels/MetadataPanel.svelte`（`showThumbnail`）
- Test: `e2e/grid.spec.ts`（全画面プレビュー系の読み替え）、`e2e/metadata.spec.ts`、新規 `e2e/loupe.spec.ts`、`e2e/scroll.spec.ts`

**Interfaces:**
- Consumes: `GridHeader` の `viewMode` / `loupeAvailable`（Task 6）、`Icon`（Task 2）
- Produces:

```ts
// loupeNav.ts
/** spec §2-1: visible の並びで隣。current が visible に無ければ sortImages(all, sort) の中で current より後ろ（前）にある最初の visible の写真 */
export function neighborPath(all: readonly ImageEntry[], visible: readonly ImageEntry[], sort: GridSort, current: string, direction: 1 | -1): string | null;
/** 「n / N」。current が visible に無ければ null（＝「絞り込みの外」） */
export function loupePosition(visible: readonly ImageEntry[], current: string): { index: number; total: number } | null;
```

  - `FilmStrip.svelte`: `{ images: ImageEntry[]; currentPath: string | null; selectedPaths?: Set<string>; thumbnailFor; onRequestThumbnail; onPick: (path: string) => void; label: string }`。
    今の `PhotoViewer` のストリップ（`STRIP_THUMB` 96・`STRIP_WINDOW` 20 を `pinned` で要求・`aria-current`・roving tabindex・`scrollIntoView` で中央へ）をそのまま移す
  - `Loupe.svelte`: `{ image: ImageEntry; images: ImageEntry[] /* visibleImages */; position: {index,total} | null; selectionMode; selectedPaths; thumbnailFor; onRequestThumbnail; onToggleSelect: (img) => void; onPick: (path: string) => void; onStep: (d: 1 | -1) => void; hasPrev: boolean; hasNext: boolean; onExit: () => void }` と `export function focusBody(): void`。
    本体は D-16。キーは本体の `onkeydown` だけで受ける（`svelte:window` で受けない。マウスの移動と離しだけ window）
  - `PhotoGrid`: `onOpenLoupe: (image: ImageEntry) => void`（Enter とダブルクリック）、`pendingReveal: string | null`、`onRevealDone: () => void`
  - App: `viewMode = $state<"grid" | "loupe">("grid")`、`loupePath = $derived(mode === "convert" ? focusedPath : mode === "metadata" ? editingPath : null)`、`pendingReveal = $state<string | null>(null)`

- [ ] **Step 1: 送り先の規則のテストを書く（失敗する）**

`loupeNav.test.ts`。並び順は `gridFilter.ts` の `sortImages` に任せ、期待値は具体的なパスで書く（並べ替えの式を写さない）:

- visible の中では隣へ: `[a, b, c]` で b から → c、← a。端では null
- current が visible に無い（絞り込みの外）: all = `[a, b, c, d]`（名前順）、visible = `[a, d]`、current = b → `→` は d、`←` は a。current = c → `→` d、`←` a
- 絞り込みの外で後ろに visible が無い: all = `[a, b]`、visible = `[a]`、current = b → `→` null、`←` a
- 降順の並び（`{ key: "name", desc: true }`）でも「後ろ」は並びの後ろ: all = `[a, b, c]`、visible = `[a]`、current = b → `→` a（降順では c, b, a）、`←` null
- `loupePosition`: visible の中なら `{ index: 1, total: 3 }`（1 始まりにするかは表示側。ここは 0 始まりの index を返し、表示が +1 する）、外なら null

- [ ] **Step 2: 走らせて落ちることを確かめる** — Run: `cd gui-frontend && bun test src/lib/browser/loupeNav.test.ts` / Expected: FAIL

- [ ] **Step 3: `loupeNav.ts` を実装する**

- [ ] **Step 4: `FilmStrip` と `Loupe` を作り、App に配線する**

spec §2・§2-2 の表のとおり（Exif の重ね表示は写真の左上・両モード、情報バーは写真とストリップの間、‹ › は写真の左右、送りの待ち `NAV_SETTLE_MS` 80 はそのまま、
選択のトグル `✓ 選択済み` / `選択` は変換モードだけ、ストリップのクリックは移動で選択を変えない）。モーダル（`role="dialog"`・focusTrap・scrim・閉じるボタン）は作らない。
App の配線:

- 一覧 → 1 枚: ヘッダーの切り替え・タイルのダブルクリック・Enter。押した写真が `loupePath` と違えば先に `handleFocus(image)`（情報では未保存ガードを通る）。`loupePath === null` なら切り替えは無効
- ← → と ‹ ›: `neighborPath(images, visibleImages, gridSort, loupePath, d)` の先を `handleFocus(...)` に渡す（変換は `focusedPath`、情報は未保存ガード付きで `editingPath` と `focusedPath`）
- ストリップのクリック: 同じく `handleFocus`
- 1 枚 → 一覧（切り替え・ズームしていないときの Esc）: `viewMode = "grid"`、`pendingReveal = loupePath`
- `viewMode` を `grid` に戻す経路（D-11）: `loadFolder`（常に）、`refreshFolder`（出している写真が `images` から消えたとき）、`applyModeChange`
  （情報へ入るときは spec §2-1 のとおり先に `focusedPath !== null` なら `editingPath = focusedPath`。そのうえで**変換か情報へ入ったときだけ**、移った先の `loupePath` が null なら grid。
  フレーム・振り分けへ入るときは `viewMode` に触れない ── spec §2 は `viewMode` を変換と情報で共有するとし、grid に戻すのはフォルダーの変更と出す写真が無いときだけなので、
  1 枚表示のまま変換 → フレーム → 変換と往復すると 1 枚表示に戻る）
- `applyModeChange` の「`editingPath === null` のときだけ `focusedPath` を採る」を「`focusedPath !== null` なら常に合わせる」に変える（spec §2-1・§0）
- 情報の 1 枚表示で、インスペクターの `保存` / `保存して次の写真へ` が成功したら `loupe.focusBody()`（未保存ガードのダイアログからの保存では呼ばない）
- 1 枚表示のとき `MetadataPanel` に `showThumbnail={false}`、ヘッダーのサイズのスライダーを隠す

`PhotoGrid` の保留中の reveal（spec §2-4）: `$effect`（`$effect.pre` ではない）で、`pendingReveal !== null && containerWidth > 0 && viewportHeight > 0` になったら一度だけ
`revealPath(pendingReveal)` を呼んで `onRevealDone()`。`gridScrollTop` の復元は今の `$effect.pre` のまま。

キー（spec §2-3）: 本体の中にフォーカスがあるときだけ。`input` / `textarea` / `select` / `contenteditable` が target なら何もしない。
Space は変換モードで選択のトグル（target が `BUTTON` なら既定の動作に任せる。今の `PhotoViewer` と同じ）。Esc はズーム中ならズーム解除、そうでなければ一覧へ。Enter は使わない。
1 枚表示に切り替えたとき・ストリップや ‹ › や写真を押したときはフォーカスを本体の中に置く。

- [ ] **Step 5: 既存の全画面プレビューの検査を読み替える（強さを落とさない）**

`grid.spec.ts`:

- 「Space は選択、Enter はプレビュー」→ Enter で `getByRole("region", { name: "1 枚表示" })` が出て、グリッド（`listbox`）が 0 件
- 「フィルムストリップが現在位置を示し、クリックで送れる」「枠が実データで埋まる」「← → で送れ、Esc で閉じる」「連打で送っても止まった先だけ取りに行く」
  「矩形ドラッグで拡大し、クリックで解除する」→ スコープを 1 枚表示の領域に替える。連打の検査は `window.dispatchEvent` ではなく
  **本体の要素に**キーイベントを送る（window で受けなくなったので、window に送ると何も起きずに通ってしまう。前提条件として 1 回目の送りで `2 / 3000` に進むことを確かめる）

`metadata.spec.ts`「変換モードのクリックは editingPath を動かさない」を、spec §7-3 のとおり `entering info follows the last touched photo` に**置き換える**:
変換で A（0 枚目）を触る → 情報で B（3 枚目）を開く → 変換で C（6 枚目）を触る → 情報へ移ると C が出る。前提条件: 情報で B を開いた直後は B が出ている。
同じファイルで、この検査が別に見ていることを理由に確認を省いているコメントがあれば直し、省いた確認が要るなら戻す。

- [ ] **Step 6: 1 枚表示の e2e を書く（`e2e/loupe.spec.ts`）**

spec §7-3 の §2・§2-3・§2-1 の項目と Review Focus 1・5。主なもの:

- `enter and double-click open, Esc returns and reveals the photo`: グリッドの**末尾近く**（3,000 枚の 2,990 枚目付近。End キーで行く）で Enter → 1 枚表示 → ← で 1 枚戻す → Esc →
  一覧に戻り、表示していた写真のタイルが `toBeInViewport`。前提条件: 1 枚表示に入る直前のスクロール位置では、戻した写真の行が可視範囲の外になるよう、Enter の前に数行スクロールしておく
- `zoom first, then exit`: ズーム中の Esc はズーム解除だけ（1 枚表示のまま）、もう一度の Esc で一覧
- `arrow keys in info go through the unsaved guard`: 情報の 1 枚表示でタイトルを書きかけて本体にフォーカスを戻し → で未保存ガードが出る。キャンセルすると写真は送られない
- `keys outside the loupe body do not move the photo`（spec §2-3。否定形）: フォーカスを、ヘッダーの検索欄・`一覧 | 1 枚`・評価（`role="slider"`）・カラム幅のハンドル・
  インスペクターのボタンとテキスト入力に置いて ← → Space Esc を押しても、`n / N` と表示モードが変わらない。評価では★だけが変わる。
  前提条件: 同じキーを本体に送ると写真が送られる（同じテストの中で先に確かめる）
- `Esc closes the guard dialog only`: 未保存ガードのダイアログを Esc で閉じても 1 枚表示のまま
- `rating a filtered-out photo keeps the loupe`（spec §2-1）: 「未評価だけ」で絞り込み → 1 枚表示で★を付けて `保存` → 1 枚表示のまま `絞り込みの外`、
  フォーカスは本体（`document.activeElement` が本体の中）。クリックし直さずに → で次の未評価の写真へ進む。前提条件: 保存前はその写真が `n / N` を出している
- `loupe keeps showing a photo filtered out by search`（Review Focus 5）: 1 枚表示で検索を入れて出している写真を外す → 一覧へ戻らず `絞り込みの外`、→ で絞り込みの中の次へ
- `loupe returns to grid when the folder changes`（Review Focus 1）: 1 枚表示のまま別のフォルダーを開くと一覧に戻る。変換の結果を閉じて読み直し、出していた写真が消えた場合も一覧に戻る
  （`convert.spec.ts` の「結果を閉じると一覧を読み直し…」の仕組みを使う）
- `loupe survives a trip through frame`: 変換の 1 枚表示のままフレームへ移って戻ると、同じ写真の 1 枚表示のまま
- `loupe toggle is disabled without a photo`: 情報で写真を選ばずに入ると `1 枚` が無効。変換の 1 枚表示のまま、写真の無い状態で情報へ移ると一覧に戻る
- 情報の 1 枚表示ではインスペクターにサムネイルが出ない

Run: `cd gui-frontend && CHOKIDAR_USEPOLLING=true bun run e2e` / Expected: 全件 PASS

- [ ] **Step 7: §7-2b の計測**

`scroll.spec.ts` の「3,000 枚・フィルムストリップを開いた状態」を、spec §7-2b の 1 つ目（3,000 枚・1 枚表示で → を押し続けたとき）に置き換える
（指標は `scrollPerf.ts` の `rAF` 間隔の p95 と 32ms 超の割合、3 回の中央値。前提条件: ストリップの枠が 3,000 個 DOM にある）。
2 つ目（フレームの見本ストリップ）は Task 9 で足す。32ms 超の割合が 0 でなければ（1 tick の差は許す）、`FilmStrip` を仮想化してから測り直す。
全回の値を実施メモに貼る。

- [ ] **Step 8: `make check` → コミット**（例: `feat(gui)!: GUI 暗室リデザイン: 全画面プレビューをやめ、グリッドの場所で 1 枚表示に切り替える`）

---

### Task 8: フレームの未保存の扱い（F1）

**Files:**
- Create: `lib/panels/frameValues.ts`、`frameValues.test.ts`
- Modify: `lib/panels/frameDraft.svelte.ts`、`lib/panels/FramePanel.svelte`（保存ボタンの条件と理由の行）、`lib/panels/PresetList.svelte`（未保存の印）、
  `lib/panels/ConvertPanel.svelte`（Exif フレームの注記）、`lib/panels/blockers.ts`（`frameBlocker` を足す）、`src/App.svelte`
- Modify（Rust の doc コメントだけ）: `gui/src/state.rs` の `unsaved`
- Test: `e2e/frame.spec.ts`、`e2e/metadata.spec.ts`（未保存の通知）、`src/lib/panels/blockers.test.ts`

**Interfaces:**
- Produces:

```ts
// frameValues.ts
/** 保存時と同じ正規化（name の前後空白を除く）をし、キー順に依らない文字列にする */
export function frameFingerprint(config: ExifFrameConfig): string;
// blockers.ts
export function frameBlocker(s: { saving: boolean; nameEmpty: boolean; conflict: boolean; dirty: boolean }): Blocker | null;
// 順: 保存中（message null）→ 名前が空「プリセット名を入力してください」→ 衝突「同じ名前のプリセットが既にあります」→ 変更なし（message null）
```

  - `frameDraft`: `get isDirty(): boolean`（spec §5-3 の定義。＋で作った下書き・改名中・`frameFingerprint` がディスク上のプリセットと違う。
    `select` が一覧に名前を見つけられず既定値から起こした下書きは、編集されるまで false）、`get isPristineFallback(): boolean`、`get saving(): boolean`、
    `save(): Promise<boolean>`（今の `Promise<void>` を改める）、`reselectIfPristineFallback(name: string): void`
  - App: `pendingFrameLeave = $state<(() => void) | null>(null)`、`frameGuarded(action)`、`handleFrameSaveAndLeave()`。
    `setUnsavedState(metadata.isDirty || frame.isDirty)`

- [ ] **Step 1: 純粋な部分のテストを書く（失敗する）**

`frameValues.test.ts`: キーの順だけが違う 2 つの設定が同じ指紋、`name` の前後空白だけが違うものが同じ指紋、`items` の 1 項目・`font.primary_size`・`custom_text`・`position`
が違うとそれぞれ別の指紋（各フィールドを 1 つずつ変える表のテスト。1 つでも見落とすと編集が「未保存でない」に化けて F1 が戻る）。
`blockers.test.ts` に `frameBlocker` の全行と優先順。

- [ ] **Step 2: 走らせて落ちることを確かめる** — Run: `cd gui-frontend && bun test src/lib/panels` / Expected: FAIL

- [ ] **Step 3: `frameValues.ts`・`frameDraft` の dirty / saving / 成否を実装する**

App の `onMount` の `presets.reload()` を `presets.reload().then(() => frame.reselectIfPristineFallback(presets.selectedName))` にする（spec §5-3。読み込み前にフレームへ入った場合）。
背景色（`convert.config.bg_color`）は dirty の対象にしない。

- [ ] **Step 4: ガードとダイアログを配線する**

- `PresetList` の `onSelect` / `onCreate` を `frameGuarded` で包む。編集中のプリセットの押し直しは何もしない（D-13）
- dirty のとき `UnsavedChangesDialog`（`name` は下書きの名前、`canSave={frame.canSave}`、`saving={frame.saving}`）。
  「保存して移動」は保留中の操作を `await` の前に固定し、保存に失敗したらダイアログを閉じず移動もしない（情報の `handleSaveAndLeave` と同じ形）
- モードの移動ではダイアログを出さない（下書きは保たれる）
- `FramePanel` の保存ボタンは `frameBlocker(...) === null` のときだけ押せる。今の `nameConflict` の `role="alert"` の段落は `BlockerLine` に置き換える
- `PresetList` の項目に、dirty のとき未保存の印（`caution`）
- `ConvertPanel` の `Exif フレーム` で、選んでいるプリセット（`presets.selectedName`）が `frame.editingName` と同じで `frame.isDirty` なら、選択の横に未保存の印と
  `フレームで未保存の変更があります（変換には保存済みの内容が使われます）`
- `gui/src/state.rs` の `unsaved` の doc を「メタデータの下書き、またはフレームの下書き」に直す（Rust の文言は変えない）

- [ ] **Step 5: e2e を書く（`frame.spec.ts`）**

spec §7-3 の F1・§5-3 と Review Focus 2。主なもの:

- `switching preset with edits asks first`: 前提条件として、編集前の「日時」チップが `aria-pressed="false"` で未保存の印が 0 件 → 「日時」を入れると印が出る →
  別のプリセットを押すとダイアログ → `破棄して移動` で移り、元のプリセットへ戻ると「日時」は `false` に戻っている
- `save and leave keeps the edit`: 同じ流れで `保存して移動` → 移った先から戻ると「日時」が `true`
- `plus also asks first`: ＋でも同じダイアログ（破棄・保存の両方）
- `failed save keeps the dialog and the draft`: `stub.ts` に `failSavePreset`（`save_preset` を reject）を足し、`保存して移動` で失敗 → ダイアログが残り、下書きの「日時」も残る、移っていない
- `no dialog when moving between modes`: dirty のまま変換へ移り、戻ると下書きが残っていて、その間ダイアログは 0 件
- `save is enabled only when dirty`: 何も触らない状態で `保存` が無効、触ると押せる
- `no false dirty when entering before presets load`: プリセット一覧の応答を遅らせて（スタブに遅延が無ければ足す）フレームへ先に入り、応答後も未保存の印が 0 件で、保存も衝突にならない
  （前提条件: 応答後の一覧に同名の `default` がある）
- `frame-only dirty reaches set_unsaved_state`（Review Focus 2）: 情報は触らずにフレームだけ編集すると `set_unsaved_state` に `true` が送られ、破棄で `false`
  （`metadata.spec.ts` の「未保存の有無が Rust へ伝わる」と同じ読み方）
- `convert shows the frame draft note`: フレームで default を編集したまま変換へ移ると、Exif フレームのプリセット選択の横に注記が出る。保存すると消える

Run: `cd gui-frontend && CHOKIDAR_USEPOLLING=true bun run e2e frame metadata` → 全件 / Expected: PASS

- [ ] **Step 6: `make check` → コミット**（例: `feat(gui): GUI 暗室リデザイン: フレームの下書きに未保存ガードを掛ける`）

---

### Task 9: フレームの画面（✎・見本ストリップ・pad の注記・見出し）（F8・F9 の表示・F14）

**Files:**
- Modify: `lib/panels/PresetList.svelte`、`lib/panels/FramePanel.svelte`、`lib/panels/FramePreview.svelte`、`src/App.svelte`
- Test: `e2e/frame.spec.ts`、`e2e/scroll.spec.ts`

**Interfaces:**
- Consumes: `FilmStrip`（Task 7）、`Section`・`IconButton`（Task 2）、`frameDraft`（Task 8）
- Produces:
  - App: `samplePath = $state<string | null>(null)`。`applyModeChange("frame")` で `focusedPath !== null` なら `samplePath = focusedPath`。
    `loadFolder` で `null`、`refreshFolder` で消えていたら `null`。ストリップの `onPick` は `samplePath` だけを動かす（`focusedPath` に触れない）
  - `FramePreview`: `{ config; bgColor; imagePath: string | null /* samplePath */; folderOpen: boolean }`
  - `FramePanel`: `onPickSample` と `sampleName` を外す。`convertMode: ConvertMode` と `onUsePad: () => void` を足す

- [ ] **Step 1: e2e を書く（失敗する）**

- `rename via the pencil button`（F14）: 同梱でないプリセットの ✎（`<名前> の名前を変更`）で入力欄が出て、Enter で改名（既存の「改名は改名であって複製ではない」と同じ確かめ方）。
  同梱の `default` には ✎ も削除も 0 件。ダブルクリックでの改名も残っている。`ダブルクリックで改名できます` の注記が 0 件
- `pad note follows the convert mode`（F8）: 変換モードが crop のとき最上部に `変換モードが Crop のため、フレームは出力されません` と `Pad にする`。押すと注記が消え、
  変換モードへ戻ると `Pad` が選ばれている。quality では `Quality` の文で出る。pad では 0 件（前提条件: crop で出ていること）。
  今の「pad モード限定の注記が出る」はこれに置き換える
- `sample strip changes only the sample`（spec §5-3）: フレームの見本ストリップで別の写真を押すとプレビューの要求（`render_exif_frame_preview` の `path`）がその写真になる。
  情報モードへ移ってもグリッドの太枠（`aria-selected="true"`）は元の写真のまま。前提条件: ストリップを押す前の要求は元の写真
- `entering frame adopts the last touched photo`: 変換で 3 枚目を触ってからフレームへ入ると見本は 3 枚目
- `changing folder drops the sample`: 見本を選んだ後に別のフォルダーを開くと見本なし（`下のストリップから見本の写真を選んでください`）。プレビューの要求が前のフォルダーの写真で出ない
- `no folder message`: フォルダー未選択でフレームへ入ると `変換か情報でフォルダーを開くと、見本を選べます`
- `preview fills the center`: プレビューの `img` の幅か高さが中央の領域の内寸（余白を引いた値）と 2px 以内で一致する（縦横比を保ったまま一杯）。スクリーンショットを撮る
- 見出しの名前（`配置` など）で引いていた既存の検査を直す。`背景色（変換と共通）` がプリセットの見出しと別にあること

- [ ] **Step 2: 走らせて落ちることを確かめる** — Run: `cd gui-frontend && CHOKIDAR_USEPOLLING=true bun run e2e frame` / Expected: FAIL

- [ ] **Step 3: 実装する**

- `PresetList`: 項目の右に ✎（`edit`）と削除（`delete`）の `IconButton`（同梱は出さない）。✎ はダブルクリックと同じ `startRename`。左下の注記を消す
- `FramePanel`: 最上部に pad の注記（`convert.config.mode !== "pad"` のときだけ。`Pad にする` は `convert.config.mode = "pad"`）。
  `Section`（`frame.background` / `frame.position` / `frame.items` / `frame.font` / `frame.customText`）。見本写真のカードと今の pad の注記を消す
- `FramePreview`: 中央いっぱいに縦横比を保って出し（`stale` の薄さは今のまま）、下に `FilmStrip`（`images={visibleImages}`・`currentPath={samplePath}`）

- [ ] **Step 4: §7-2b の 2 つ目を測る**

`scroll.spec.ts` に「3,000 枚・フレームモードで見本ストリップを端から端までスクロール」を足す（Task 7 と同じ指標・合否）。全回の値を実施メモへ。

Run: `cd gui-frontend && CHOKIDAR_USEPOLLING=true bun run e2e` / Expected: 全件 PASS

- [ ] **Step 5: `make check` → コミット**（例: `feat(gui): GUI 暗室リデザイン: フレームに見本のストリップと改名ボタンを置き、pad の注記を変換モードに合わせる`）

---

### Task 10: プレビューの生成サイズを測って上げる（F9 の Rust 側・§6）

**Files:**
- Modify: `gui/src/commands.rs`（`PREVIEW_MAX_DIMENSION` とその上の「長辺 400px 固定」のコメント）、`core/src/lib.rs`（`ExifFramePreview::warnings` の doc コメントだけ）
- Modify: `gui-frontend/src/lib/panels/FramePreview.svelte`（「長辺 400px 固定」のコメント）
- 計測コード: スクラッチ（D-2。リポジトリに入れない）

**Interfaces:**
- Consumes: `picture_tool_core::exif_frame::ExifAssets::load(AssetDirs::default())`、`picture_tool_core::ExifFramePreviewSource::load(path, max_dimension)`、`picture_tool_core::generate_exif_frame_preview_base64(&source, &config, &bg, &assets)`、
  `picture_tool_core::exif_frame::{ExifAssets, AssetDirs}`（`commands.rs` の `render_exif_frame_preview` と同じ呼び方）

- [ ] **Step 1: 電源モードを確かめる**

Run: `powerprofilesctl get; cat /sys/firmware/acpi/platform_profile`
Expected: `power-saver` でないこと。power-saver なら利用者に切り替えを頼んで待つ（memory: check-power-profile-before-timing）

- [ ] **Step 2: スクラッチの計測プログラムを書く**

スクラッチに cargo プロジェクトを作り、`picture-tool-core` を path 依存にする（`target` はリポジトリと共有しない）。
長辺 400 / 800 / 1024（D-1）それぞれで、(a) 初回 = `ExifAssets::load` ＋ `load` ＋ `generate`、(b) 2 回目 = 同じ `source` で `ExifAssets::load` ＋ `generate`
（コマンドは毎回 `ExifAssets::load` を呼ぶので、実物と同じく含める）、を 5 回ずつ測り中央値を出す。
`source` の保持メモリは、`ExifFramePreviewSource` の画像が非公開なので、元画像の寸法（向きを適用した後）と長辺から縮小後の幅 × 高さを求め、
画素あたりのバイト数を掛けて出す（`core` に getter を足さない）。画素あたりのバイト数は、同じ写真を `picture_tool_core::open_image_oriented` で開いた
`DynamicImage::color().bytes_per_pixel()` から取り（`resize` は画素形式を保つ）、その `ColorType` も表の列に入れる。release ビルド。
写真は利用者の撮って出しの JPEG（`DSC` を含む名前）と、LrC 書き出しの JPEG XL を各 2 枚以上（場所は memory。スクラッチへ読み取り専用でコピー）。

- [ ] **Step 3: 測って値を決める**

2 回目が 150ms 以内に収まる最大の候補を採る（迷ったら小さい側）。既定のウィンドウ 1440×800・Task 9 の中央の領域の実 px（CSS px × `devicePixelRatio`）と比べ、
拡大表示になるか（dpr 1 と 2 の両方）を書く。届かなければその事実（D-1 の 1024 の上限を含む）を実施メモに書く。全回の値を表で貼る（ファイル名は書いてよい、場所は書かない）。

- [ ] **Step 4: 定数とコメントを直す**

`PREVIEW_MAX_DIMENSION` を決めた値に。`commands.rs` と `core/src/lib.rs` の「長辺 400px 固定なので…偽陽性」を、値を書かない形（「プレビューは実出力より小さい長辺で描くので」）に直す
（判断は変えない）。`FramePreview.svelte` のコメントも同じ。

- [ ] **Step 5: `make check` → コミット**（例: `perf(gui): GUI 暗室リデザイン: フレームのプレビューの長辺を <値>px に上げる`。本文に計測の要約）

---

### Task 11: 振り分けの要約と状態列・進捗の購読の文言（F15・F17）

**Files:**
- Modify: `lib/sort/SortList.svelte`、`lib/sort/sortLabels.ts`、`lib/sort/sortLabels.test.ts`、`lib/panels/convertRun.svelte.ts`、`lib/sort/sortRun.svelte.ts`
- Test: `e2e/sort.spec.ts`、`src/lib/sort/sortLabels.test.ts`

**Interfaces:**
- Produces: `sortLabels.ts` に `export function listSummary(plan: SortPlan): { total: number; move: number; keep: number; overwrite: number }`
  （`summarize` の `photos` / `kept` / `overwrites` と同じ数え方。`total` は `plan.items.length`）。表示の組み立ては `SortList` が行う

- [ ] **Step 1: テストを書く（失敗する）**

`sortLabels.test.ts` に、移す 3（うち上書き 1）・残す 2 の計画で `{ total: 5, move: 3, keep: 2, overwrite: 1 }`。全部残す計画で `move: 0`。
`sort.spec.ts` に `header summarizes the plan`: 一覧の上に `5 件 · 移す 3 · 残す 2 · 上書き 1` の形（スタブの計画の実際の数で）と `読み直す`、
一覧の上に受け箱のパスが**出ない**（前提条件: インスペクターには同じパスが出ている）。普通に移す行の状態列が `移動`。
F17: `errors.spec.ts`（スタブ無し）で、変換と振り分けの購読の失敗トーストが別の文（`変換の進捗の購読に失敗しました` / `振り分けの進捗の購読に失敗しました`）で 1 件ずつ出る

- [ ] **Step 2: 走らせて落ちることを確かめる** — Run: `cd gui-frontend && bun test src/lib/sort && CHOKIDAR_USEPOLLING=true bun run e2e sort errors` / Expected: FAIL

- [ ] **Step 3: 実装する**（上書きの数は `caution`。状態列の `移動` は `on-surface-variant`）

- [ ] **Step 4: 走らせて通ることを確かめる → `make check` → コミット**（例: `feat(gui): GUI 暗室リデザイン: 振り分けの一覧の上を件数の要約にし、購読の失敗を言い分ける`）

---

### Task 12: 仕上げ（基準画像・WebKitGTK の目視・文書・完了条件の照合）

**Files:**
- 撮り直し（gitignore されていてコミットしない）: `e2e/__screenshots__/*.png`
- Modify: `docs/superpowers/specs/2026-08-19-gui-redesign-design.md`、`docs/superpowers/specs/2026-08-12-output-width-limit-design.md`、
  `docs/superpowers/specs/2026-09-08-grid-filtering-design.md`、`docs/README.md`、`README.md`、本計画の実施メモ

- [x] **Step 1: 基準画像を撮り直す**

`a11y.spec.ts` と `gallery.spec.ts` の撮影を走らせ、4 モード × 明暗（`data-theme` を明示）を撮り直す。消えたモーダルの画像があれば消す。全枚を目で見る。

- [ ] **Step 2: WebKitGTK で目視する（spec §7-4）**（見る点の一覧は実施メモの Task 12。**利用者の目視待ち**）

`make dev` で起動し、Chromium の結果で代えずに見る: アイコン・ツールチップ・無効状態の色（`color-mix`）、ヘッダーのコンテナクエリでの畳み、
1 枚表示のズームとストリップのスクロール、フレームのプレビューが中央いっぱいに出ること。**人の目でしか判定できないので利用者に見てもらう**
（見る点を 1 つの一覧にまとめて渡す）。結果を実施メモへ。

- [x] **Step 3: 文書を直す**

- 刷新 spec: §0 の表の各行の節に「→ 暗室リデザイン spec §n が置き換えた」の注記
- 出力幅の上限指定 spec §6: プレビューの長辺を上げたことで、上限が小さいとき「プレビューではフレームが出るのに実出力では出ない」向きのずれが増えること（spec §6 の例）を書き足す。
  ずれを近似として許す判断は変えない
- グリッドの絞り込み spec: 「消えた写真を『次』に復元する仕組みは作らない」に、1 枚表示の ← → の例外（spec §0）を書き足す
- `docs/README.md`: 暗室リデザイン spec の状態を「実装済み」に、本計画を「直近の実装計画」の先頭に（内容の要約・実施メモの在り処）
- リポジトリ直下の `README.md`: rail と「rail 下端のテーマ」の記述をトップバーに、1 枚表示の操作（ダブルクリック・Enter・Esc・← →）を足す

- [x] **Step 4: 完了条件の照合**

spec §8 の F1〜F17、§7-2・§7-2b・§7-3・§7-4 の各項目について、満たしたことを示すテスト名か実測値・目視の記録を表で実施メモに書く。確かめられなかったものは「未確認」として分ける。

- [x] **Step 5: `make check` と e2e 全件 → コミット**（例: `docs(docs): GUI 暗室リデザイン: 実施メモと関連 spec・README を更新する`）

---

## 実施メモ

（実装中に追記する。計測値は全回分を貼る）

### Task 6: グリッドヘッダーの 1 段化・空の状態・既定幅

計測: 2026-11-27、`vite dev` + Playwright（Chromium）、`e2e/stub.ts` のスタブ（300 枚）、高さ 800。
一時の spec（`e2e/_measure-widths.spec.ts`）で取り、表を貼ったあと消した。各部品の欄は「実幅/自然幅（`scrollWidth`）」、
`畳み` は `display: none`、`なし` は描いていない、`**溢れ**` は部品の右端がヘッダーの右端を越えたもの。
フッターの y は主ボタンの上端–下端（800 以下ならスクロールせずに見える）。

#### 1 回目: 枚数群を縮めない 1 段・畳みはヘッダー全体の幅で 2 段（D-15 のまま）

| 窓幅 | モード | 左 | 右 | 状態 | ヘッダー幅 | ヘッダー高 | 右寄せ枠の幅 | 切替 | 枚数群 | 畳んだ絞り込み | 検索アイコン | 検索 | 並び順 | 向き | 評価 | サイズ | 主ボタン群 | 列数 | フッター（y） |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 1100 | 変換 | 200 | 280 | 0 枚選択 | 620 | 59 | — | 110.2/110 | 35.7/36 | — | 40/40 | 畳み | 132/132 | 40/40 | 202/202 **溢れ** | 畳み | なし | 2 | 主ボタン 748–788・理由 724 |
| 1100 | 変換 | 200 | 280 | 2 枚選択・2 枚非表示・10/300 | 620 | 59 | — | 110.2/110 | 302.4/302 | — | 40/40 | 畳み | 132/132 **溢れ** | 40/40 **溢れ** | 202/202 **溢れ** | 畳み | なし | 2 | 主ボタン 748–788・理由 724 |
| 1100 | 変換 | 200 | 300 | 0 枚選択 | 600 | 59 | — | 110.2/110 | 35.7/36 | — | 40/40 | 畳み | 132/132 | 40/40 | 202/202 **溢れ** | 畳み | なし | 2 | 主ボタン 748–788・理由 724 |
| 1100 | 変換 | 200 | 300 | 2 枚選択・2 枚非表示・10/300 | 600 | 59 | — | 110.2/110 | 302.4/302 | — | 40/40 | 畳み | 132/132 **溢れ** | 40/40 **溢れ** | 202/202 **溢れ** | 畳み | なし | 2 | 主ボタン 748–788・理由 724 |
| 1100 | 変換 | 200 | 320 | 0 枚選択 | 580 | 59 | — | 110.2/110 | 35.7/36 | — | 40/40 | 畳み | 132/132 | 40/40 | 202/202 **溢れ** | 畳み | なし | 2 | 主ボタン 748–788・理由 724 |
| 1100 | 変換 | 200 | 320 | 2 枚選択・2 枚非表示・10/300 | 580 | 59 | — | 110.2/110 | 302.4/302 | — | 40/40 | 畳み | 132/132 **溢れ** | 40/40 **溢れ** | 202/202 **溢れ** | 畳み | なし | 2 | 主ボタン 748–788・理由 724 |
| 1100 | 情報 | 200 | 300 | 1 枚編集中 | 600 | 59 | — | 110.2/110 | 35.7/36 | — | 40/40 | 畳み | 132/132 | 40/40 | 202/202 **溢れ** | 畳み | なし | 2 | 主ボタン 700–740・理由 632 / 保存 主ボタン 748–788・理由 632 |
| 1100 | 情報 | 200 | 320 | 1 枚編集中 | 580 | 59 | — | 110.2/110 | 35.7/36 | — | 40/40 | 畳み | 132/132 | 40/40 | 202/202 **溢れ** | 畳み | なし | 2 | 主ボタン 700–740・理由 632 / 保存 主ボタン 748–788・理由 632 |
| 1100 | 情報 | 200 | 340 | 1 枚編集中 | 560 | 59 | — | 110.2/110 | 35.7/36 | — | 40/40 | 畳み | 132/132 | 40/40 | 202/202 **溢れ** | 畳み | なし | 2 | 主ボタン 700–740・理由 632 / 保存 主ボタン 748–788・理由 632 |
| 1100 | 情報 | 200 | 360 | 1 枚編集中 | 540 | 59 | — | 110.2/110 | 35.7/36 | — | 40/40 | 畳み | 132/132 | 40/40 | 202/202 **溢れ** | 畳み | なし | 2 | 主ボタン 700–740・理由 652 / 保存 主ボタン 748–788・理由 652 |
| 1100 | 変換 | 220 | 280 | 0 枚選択 | 600 | 59 | — | 110.2/110 | 35.7/36 | — | 40/40 | 畳み | 132/132 | 40/40 | 202/202 **溢れ** | 畳み | なし | 2 | 主ボタン 748–788・理由 724 |
| 1100 | 変換 | 220 | 280 | 2 枚選択・2 枚非表示・10/300 | 600 | 59 | — | 110.2/110 | 302.4/302 | — | 40/40 | 畳み | 132/132 **溢れ** | 40/40 **溢れ** | 202/202 **溢れ** | 畳み | なし | 2 | 主ボタン 748–788・理由 724 |
| 1100 | 変換 | 220 | 300 | 0 枚選択 | 580 | 59 | — | 110.2/110 | 35.7/36 | — | 40/40 | 畳み | 132/132 | 40/40 | 202/202 **溢れ** | 畳み | なし | 2 | 主ボタン 748–788・理由 724 |
| 1100 | 変換 | 220 | 300 | 2 枚選択・2 枚非表示・10/300 | 580 | 59 | — | 110.2/110 | 302.4/302 | — | 40/40 | 畳み | 132/132 **溢れ** | 40/40 **溢れ** | 202/202 **溢れ** | 畳み | なし | 2 | 主ボタン 748–788・理由 724 |
| 1100 | 変換 | 220 | 320 | 0 枚選択 | 560 | 59 | — | 110.2/110 | 35.7/36 | — | 40/40 | 畳み | 132/132 | 40/40 | 202/202 **溢れ** | 畳み | なし | 2 | 主ボタン 748–788・理由 724 |
| 1100 | 変換 | 220 | 320 | 2 枚選択・2 枚非表示・10/300 | 560 | 59 | — | 110.2/110 | 302.4/302 | — | 40/40 | 畳み | 132/132 **溢れ** | 40/40 **溢れ** | 202/202 **溢れ** | 畳み | なし | 2 | 主ボタン 748–788・理由 724 |
| 1100 | 情報 | 220 | 300 | 1 枚編集中 | 580 | 59 | — | 110.2/110 | 35.7/36 | — | 40/40 | 畳み | 132/132 | 40/40 | 202/202 **溢れ** | 畳み | なし | 2 | 主ボタン 700–740・理由 632 / 保存 主ボタン 748–788・理由 632 |
| 1100 | 情報 | 220 | 320 | 1 枚編集中 | 560 | 59 | — | 110.2/110 | 35.7/36 | — | 40/40 | 畳み | 132/132 | 40/40 | 202/202 **溢れ** | 畳み | なし | 2 | 主ボタン 700–740・理由 632 / 保存 主ボタン 748–788・理由 632 |
| 1100 | 情報 | 220 | 340 | 1 枚編集中 | 540 | 59 | — | 110.2/110 | 35.7/36 | — | 40/40 | 畳み | 132/132 | 40/40 | 202/202 **溢れ** | 畳み | なし | 2 | 主ボタン 700–740・理由 632 / 保存 主ボタン 748–788・理由 632 |
| 1100 | 情報 | 220 | 360 | 1 枚編集中 | 520 | 59 | — | 110.2/110 | 35.7/36 | — | 40/40 | 畳み | 132/132 | 40/40 | 202/202 **溢れ** | 畳み | なし | 2 | 主ボタン 700–740・理由 652 / 保存 主ボタン 748–788・理由 652 |
| 1100 | 変換 | 240 | 280 | 0 枚選択 | 580 | 59 | — | 110.2/110 | 35.7/36 | — | 40/40 | 畳み | 132/132 | 40/40 | 202/202 **溢れ** | 畳み | なし | 2 | 主ボタン 748–788・理由 724 |
| 1100 | 変換 | 240 | 280 | 2 枚選択・2 枚非表示・10/300 | 580 | 59 | — | 110.2/110 | 302.4/302 | — | 40/40 | 畳み | 132/132 **溢れ** | 40/40 **溢れ** | 202/202 **溢れ** | 畳み | なし | 2 | 主ボタン 748–788・理由 724 |
| 1100 | 変換 | 240 | 300 | 0 枚選択 | 560 | 59 | — | 110.2/110 | 35.7/36 | — | 40/40 | 畳み | 132/132 | 40/40 | 202/202 **溢れ** | 畳み | なし | 2 | 主ボタン 748–788・理由 724 |
| 1100 | 変換 | 240 | 300 | 2 枚選択・2 枚非表示・10/300 | 560 | 59 | — | 110.2/110 | 302.4/302 | — | 40/40 | 畳み | 132/132 **溢れ** | 40/40 **溢れ** | 202/202 **溢れ** | 畳み | なし | 2 | 主ボタン 748–788・理由 724 |
| 1100 | 変換 | 240 | 320 | 0 枚選択 | 540 | 59 | — | 110.2/110 | 35.7/36 | — | 40/40 | 畳み | 132/132 | 40/40 | 202/202 **溢れ** | 畳み | なし | 2 | 主ボタン 748–788・理由 724 |
| 1100 | 変換 | 240 | 320 | 2 枚選択・2 枚非表示・10/300 | 540 | 59 | — | 110.2/110 | 302.4/302 | — | 40/40 | 畳み | 132/132 **溢れ** | 40/40 **溢れ** | 202/202 **溢れ** | 畳み | なし | 2 | 主ボタン 748–788・理由 724 |
| 1100 | 情報 | 240 | 300 | 1 枚編集中 | 560 | 59 | — | 110.2/110 | 35.7/36 | — | 40/40 | 畳み | 132/132 | 40/40 | 202/202 **溢れ** | 畳み | なし | 2 | 主ボタン 700–740・理由 632 / 保存 主ボタン 748–788・理由 632 |
| 1100 | 情報 | 240 | 320 | 1 枚編集中 | 540 | 59 | — | 110.2/110 | 35.7/36 | — | 40/40 | 畳み | 132/132 | 40/40 | 202/202 **溢れ** | 畳み | なし | 2 | 主ボタン 700–740・理由 632 / 保存 主ボタン 748–788・理由 632 |
| 1100 | 情報 | 240 | 340 | 1 枚編集中 | 520 | 59 | — | 110.2/110 | 35.7/36 | — | 40/40 | 畳み | 132/132 | 40/40 | 202/202 **溢れ** | 畳み | なし | 2 | 主ボタン 700–740・理由 632 / 保存 主ボタン 748–788・理由 632 |
| 1100 | 情報 | 240 | 360 | 1 枚編集中 | 500 | 59 | — | 110.2/110 | 35.7/36 | — | 40/40 | 畳み | 132/132 | 40/40 | 202/202 **溢れ** | 畳み | なし | 2 | 主ボタン 700–740・理由 652 / 保存 主ボタン 748–788・理由 652 |
| 1100 | 変換（右を畳む） | 200 | — | 1 枚選択 | 900 | 59 | — | 110.2/110 | 184/184 | — | 畳み | 168/168 | 132/132 | 40/40 | 202/202 **溢れ** | 140/140 **溢れ** | 412.3/412 **溢れ** | 4 | — |
| 1100 | 情報（右を畳む） | 200 | — | 1 枚編集中 | 900 | 59 | — | 110.2/110 | 35.7/36 | — | 畳み | 168/168 | 132/132 | 40/40 | 202/202 | 140/140 **溢れ** | 416/416 **溢れ** | 4 | — |
| 1100 | 変換（右を畳む） | 220 | — | 1 枚選択 | 880 | 59 | — | 110.2/110 | 184/184 | — | 畳み | 168/168 | 132/132 | 40/40 | 202/202 **溢れ** | 140/140 **溢れ** | 412.3/412 **溢れ** | 4 | — |
| 1100 | 情報（右を畳む） | 220 | — | 1 枚編集中 | 880 | 59 | — | 110.2/110 | 35.7/36 | — | 畳み | 168/168 | 132/132 | 40/40 | 202/202 | 140/140 **溢れ** | 416/416 **溢れ** | 4 | — |
| 1100 | 変換（右を畳む） | 240 | — | 1 枚選択 | 860 | 59 | — | 110.2/110 | 184/184 | — | 畳み | 168/168 | 132/132 | 40/40 | 202/202 **溢れ** | 140/140 **溢れ** | 412.3/412 **溢れ** | 4 | — |
| 1100 | 情報（右を畳む） | 240 | — | 1 枚編集中 | 860 | 59 | — | 110.2/110 | 35.7/36 | — | 畳み | 168/168 | 132/132 | 40/40 | 202/202 | 140/140 **溢れ** | 416/416 **溢れ** | 4 | — |
| 1440 | 変換 | 200 | 280 | 0 枚選択 | 960 | 59 | — | 110.2/110 | 35.7/36 | — | 畳み | 168/168 | 132/132 | 40/40 | 202/202 | 140/140 | なし | 4 | 主ボタン 748–788・理由 724 |
| 1440 | 変換 | 200 | 280 | 2 枚選択・2 枚非表示・10/300 | 960 | 59 | — | 110.2/110 | 302.4/302 | — | 畳み | 168/168 | 132/132 | 40/40 | 202/202 **溢れ** | 140/140 **溢れ** | なし | 4 | 主ボタン 748–788・理由 724 |
| 1440 | 変換 | 200 | 300 | 0 枚選択 | 940 | 59 | — | 110.2/110 | 35.7/36 | — | 畳み | 168/168 | 132/132 | 40/40 | 202/202 | 140/140 | なし | 4 | 主ボタン 748–788・理由 724 |
| 1440 | 変換 | 200 | 300 | 2 枚選択・2 枚非表示・10/300 | 940 | 59 | — | 110.2/110 | 302.4/302 | — | 畳み | 168/168 | 132/132 | 40/40 | 202/202 **溢れ** | 140/140 **溢れ** | なし | 4 | 主ボタン 748–788・理由 724 |
| 1440 | 変換 | 200 | 320 | 0 枚選択 | 920 | 59 | — | 110.2/110 | 35.7/36 | — | 畳み | 168/168 | 132/132 | 40/40 | 202/202 | 140/140 | なし | 4 | 主ボタン 748–788・理由 724 |
| 1440 | 変換 | 200 | 320 | 2 枚選択・2 枚非表示・10/300 | 920 | 59 | — | 110.2/110 | 302.4/302 | — | 畳み | 168/168 | 132/132 | 40/40 | 202/202 **溢れ** | 140/140 **溢れ** | なし | 4 | 主ボタン 748–788・理由 724 |
| 1440 | 情報 | 200 | 300 | 1 枚編集中 | 940 | 59 | — | 110.2/110 | 35.7/36 | — | 畳み | 168/168 | 132/132 | 40/40 | 202/202 | 140/140 | なし | 4 | 主ボタン 700–740・理由 632 / 保存 主ボタン 748–788・理由 632 |
| 1440 | 情報 | 200 | 320 | 1 枚編集中 | 920 | 59 | — | 110.2/110 | 35.7/36 | — | 畳み | 168/168 | 132/132 | 40/40 | 202/202 | 140/140 | なし | 4 | 主ボタン 700–740・理由 632 / 保存 主ボタン 748–788・理由 632 |
| 1440 | 情報 | 200 | 340 | 1 枚編集中 | 900 | 59 | — | 110.2/110 | 35.7/36 | — | 畳み | 168/168 | 132/132 | 40/40 | 202/202 | 140/140 **溢れ** | なし | 4 | 主ボタン 700–740・理由 632 / 保存 主ボタン 748–788・理由 632 |
| 1440 | 情報 | 200 | 360 | 1 枚編集中 | 880 | 59 | — | 110.2/110 | 35.7/36 | — | 畳み | 168/168 | 132/132 | 40/40 | 202/202 | 140/140 **溢れ** | なし | 4 | 主ボタン 700–740・理由 652 / 保存 主ボタン 748–788・理由 652 |
| 1440 | 変換 | 220 | 280 | 0 枚選択 | 940 | 59 | — | 110.2/110 | 35.7/36 | — | 畳み | 168/168 | 132/132 | 40/40 | 202/202 | 140/140 | なし | 4 | 主ボタン 748–788・理由 724 |
| 1440 | 変換 | 220 | 280 | 2 枚選択・2 枚非表示・10/300 | 940 | 59 | — | 110.2/110 | 302.4/302 | — | 畳み | 168/168 | 132/132 | 40/40 | 202/202 **溢れ** | 140/140 **溢れ** | なし | 4 | 主ボタン 748–788・理由 724 |
| 1440 | 変換 | 220 | 300 | 0 枚選択 | 920 | 59 | — | 110.2/110 | 35.7/36 | — | 畳み | 168/168 | 132/132 | 40/40 | 202/202 | 140/140 | なし | 4 | 主ボタン 748–788・理由 724 |
| 1440 | 変換 | 220 | 300 | 2 枚選択・2 枚非表示・10/300 | 920 | 59 | — | 110.2/110 | 302.4/302 | — | 畳み | 168/168 | 132/132 | 40/40 | 202/202 **溢れ** | 140/140 **溢れ** | なし | 4 | 主ボタン 748–788・理由 724 |
| 1440 | 変換 | 220 | 320 | 0 枚選択 | 900 | 59 | — | 110.2/110 | 35.7/36 | — | 畳み | 168/168 | 132/132 | 40/40 | 202/202 | 140/140 **溢れ** | なし | 4 | 主ボタン 748–788・理由 724 |
| 1440 | 変換 | 220 | 320 | 2 枚選択・2 枚非表示・10/300 | 900 | 59 | — | 110.2/110 | 302.4/302 | — | 畳み | 168/168 | 132/132 | 40/40 | 202/202 **溢れ** | 140/140 **溢れ** | なし | 4 | 主ボタン 748–788・理由 724 |
| 1440 | 情報 | 220 | 300 | 1 枚編集中 | 920 | 59 | — | 110.2/110 | 35.7/36 | — | 畳み | 168/168 | 132/132 | 40/40 | 202/202 | 140/140 | なし | 4 | 主ボタン 700–740・理由 632 / 保存 主ボタン 748–788・理由 632 |
| 1440 | 情報 | 220 | 320 | 1 枚編集中 | 900 | 59 | — | 110.2/110 | 35.7/36 | — | 畳み | 168/168 | 132/132 | 40/40 | 202/202 | 140/140 **溢れ** | なし | 4 | 主ボタン 700–740・理由 632 / 保存 主ボタン 748–788・理由 632 |
| 1440 | 情報 | 220 | 340 | 1 枚編集中 | 880 | 59 | — | 110.2/110 | 35.7/36 | — | 畳み | 168/168 | 132/132 | 40/40 | 202/202 | 140/140 **溢れ** | なし | 4 | 主ボタン 700–740・理由 632 / 保存 主ボタン 748–788・理由 632 |
| 1440 | 情報 | 220 | 360 | 1 枚編集中 | 860 | 59 | — | 110.2/110 | 35.7/36 | — | 畳み | 168/168 | 132/132 | 40/40 | 202/202 | 140/140 **溢れ** | なし | 4 | 主ボタン 700–740・理由 652 / 保存 主ボタン 748–788・理由 652 |
| 1440 | 変換 | 240 | 280 | 0 枚選択 | 920 | 59 | — | 110.2/110 | 35.7/36 | — | 畳み | 168/168 | 132/132 | 40/40 | 202/202 | 140/140 | なし | 4 | 主ボタン 748–788・理由 724 |
| 1440 | 変換 | 240 | 280 | 2 枚選択・2 枚非表示・10/300 | 920 | 59 | — | 110.2/110 | 302.4/302 | — | 畳み | 168/168 | 132/132 | 40/40 | 202/202 **溢れ** | 140/140 **溢れ** | なし | 4 | 主ボタン 748–788・理由 724 |
| 1440 | 変換 | 240 | 300 | 0 枚選択 | 900 | 59 | — | 110.2/110 | 35.7/36 | — | 畳み | 168/168 | 132/132 | 40/40 | 202/202 | 140/140 **溢れ** | なし | 4 | 主ボタン 748–788・理由 724 |
| 1440 | 変換 | 240 | 300 | 2 枚選択・2 枚非表示・10/300 | 900 | 59 | — | 110.2/110 | 302.4/302 | — | 畳み | 168/168 | 132/132 | 40/40 | 202/202 **溢れ** | 140/140 **溢れ** | なし | 4 | 主ボタン 748–788・理由 724 |
| 1440 | 変換 | 240 | 320 | 0 枚選択 | 880 | 59 | — | 110.2/110 | 35.7/36 | — | 畳み | 168/168 | 132/132 | 40/40 | 202/202 | 140/140 **溢れ** | なし | 4 | 主ボタン 748–788・理由 724 |
| 1440 | 変換 | 240 | 320 | 2 枚選択・2 枚非表示・10/300 | 880 | 59 | — | 110.2/110 | 302.4/302 | — | 畳み | 168/168 | 132/132 | 40/40 | 202/202 **溢れ** | 140/140 **溢れ** | なし | 4 | 主ボタン 748–788・理由 724 |
| 1440 | 情報 | 240 | 300 | 1 枚編集中 | 900 | 59 | — | 110.2/110 | 35.7/36 | — | 畳み | 168/168 | 132/132 | 40/40 | 202/202 | 140/140 **溢れ** | なし | 4 | 主ボタン 700–740・理由 632 / 保存 主ボタン 748–788・理由 632 |
| 1440 | 情報 | 240 | 320 | 1 枚編集中 | 880 | 59 | — | 110.2/110 | 35.7/36 | — | 畳み | 168/168 | 132/132 | 40/40 | 202/202 | 140/140 **溢れ** | なし | 4 | 主ボタン 700–740・理由 632 / 保存 主ボタン 748–788・理由 632 |
| 1440 | 情報 | 240 | 340 | 1 枚編集中 | 860 | 59 | — | 110.2/110 | 35.7/36 | — | 畳み | 168/168 | 132/132 | 40/40 | 202/202 | 140/140 **溢れ** | なし | 4 | 主ボタン 700–740・理由 632 / 保存 主ボタン 748–788・理由 632 |
| 1440 | 情報 | 240 | 360 | 1 枚編集中 | 840 | 59 | — | 110.2/110 | 35.7/36 | — | 畳み | 168/168 | 132/132 | 40/40 | 202/202 | 140/140 **溢れ** | なし | 3 | 主ボタン 700–740・理由 652 / 保存 主ボタン 748–788・理由 652 |
| 1440 | 変換（右を畳む） | 200 | — | 1 枚選択 | 1240 | 59 | — | 110.2/110 | 184/184 | — | 畳み | 168/168 | 132/132 | 40/40 | 202/202 | 140/140 | 412.3/412 **溢れ** | 5 | — |
| 1440 | 情報（右を畳む） | 200 | — | 1 枚編集中 | 1240 | 59 | — | 110.2/110 | 35.7/36 | — | 畳み | 168/168 | 132/132 | 40/40 | 202/202 | 140/140 | 416/416 **溢れ** | 5 | — |
| 1440 | 変換（右を畳む） | 220 | — | 1 枚選択 | 1220 | 59 | — | 110.2/110 | 184/184 | — | 畳み | 168/168 | 132/132 | 40/40 | 202/202 | 140/140 | 412.3/412 **溢れ** | 5 | — |
| 1440 | 情報（右を畳む） | 220 | — | 1 枚編集中 | 1220 | 59 | — | 110.2/110 | 35.7/36 | — | 畳み | 168/168 | 132/132 | 40/40 | 202/202 | 140/140 | 416/416 **溢れ** | 5 | — |
| 1440 | 変換（右を畳む） | 240 | — | 1 枚選択 | 1200 | 59 | — | 110.2/110 | 184/184 | — | 畳み | 168/168 | 132/132 | 40/40 | 202/202 | 140/140 | 412.3/412 **溢れ** | 5 | — |
| 1440 | 情報（右を畳む） | 240 | — | 1 枚編集中 | 1200 | 59 | — | 110.2/110 | 35.7/36 | — | 畳み | 168/168 | 132/132 | 40/40 | 202/202 | 140/140 | 416/416 **溢れ** | 5 | — |
| 2600 | 変換（自然幅） | 既定 | 既定 | convert-0sel | 2040 | 59 | — | 110.2/110 | 35.7/36 | — | 畳み | 168/168 | 132/132 | 40/40 | 202/202 | 140/140 | なし | 9 | — |
| 2600 | 変換（自然幅） | 既定 | 既定 | convert-1sel | 2040 | 59 | — | 110.2/110 | 184/184 | — | 畳み | 168/168 | 132/132 | 40/40 | 202/202 | 140/140 | なし | 9 | — |
| 2600 | 変換（自然幅） | 既定 | 既定 | convert-worst | 2040 | 59 | — | 110.2/110 | 302.4/302 | — | 畳み | 168/168 | 132/132 | 40/40 | 202/202 | 140/140 | なし | 9 | — |

1 回目のフレーム・振り分けの行は、計測の spec の不備（理由の行が無いパネルで `boundingBox` を待ち続けた）で取れなかった。2 回目で取った。

**1 回目から分かったこと（設計を変えた理由）**

- **1100 では D-15 の 2 段を畳み切っても入らない。** 検索をアイコンにした段の必要幅は、0 枚選択で 644px
  （切替 110 ＋ 枚数 36 ＋ 検索アイコン 40 ＋ 並び順 132 ＋ 向き 40 ＋ 評価 202 ＋ 間 ＋ 余白）、1 枚選択で 792px。
  1100 のヘッダー幅は候補のどれでも 540〜620px で、評価が右端からはみ出した（表の `**溢れ**`）。
  左右を min（180 ＋ 260）まで絞っても 660px で、1 枚選択の 792px に届かない
- **枚数群の幅は状態で 36 → 184 → 302px と動く**（選択 0 → 1 枚 → 隠れた選択の注記）。ヘッダー全体の幅で
  畳みの段を決めると、写真を選ぶ・検索で選択が隠れるたびに段が変わり、**検索欄に打っている途中で欄が畳まれる**
- **右パネルを畳んだときの主ボタン群は 412〜416px**。ヘッダー全体の幅で切る固定の閾値では、これの有無を区別できない

**2 回目の形（採用）**

- 畳みの段は**右寄せの枠（`.tools`）の幅**で切る（コンテナ `filters`）。枠の幅は「ヘッダー − 切替 − 枚数群 − 主ボタン群」
  なので、主ボタン群の有無は自動で効く
- ~~変換モードでは枚数群の幅を 200px 予約する~~ → **修正 1 でやめた**（下の「修正 1」）。予約は隠れた選択の注記を省略記号で切っていた
- **3 段目を足した**（D-15 は 2 段）: 検索・並び順・向き・評価をまとめて 1 つのアイコン（`絞り込みと並べ替え`）に畳み、
  ポップオーバーで出す。1100 では 2 段目までだと入らない（上の 644 / 792px）ため
- 閾値 = その段で出ている部品の自然幅の和 ＋ 余裕 16px。WebKitGTK の字形で幅が少し違っても溢れないための余裕
  - サイズを出す: 枠 ≥ 714px（絞り込み群 566 ＋ 間 12 ＋ スライダー 120 ＋ 16）。スライダーは 140 → 120px に詰めた
  - 検索欄を出す: 枠 ≥ 582px（検索 168 ＋ 並び順 132 ＋ 向き 40 ＋ 評価 202 ＋ 間 8×3 ＋ 16）
  - 並び順・向き・評価を出す: 枠 ≥ 454px（検索アイコン 40 ＋ 並び順 ＋ 向き ＋ 評価 ＋ 間 ＋ 16）

#### 2 回目: 右寄せの枠で 3 段に畳む（採用した形）

| 窓幅 | モード | 左 | 右 | 状態 | ヘッダー幅 | ヘッダー高 | 右寄せ枠の幅 | 切替 | 枚数群 | 畳んだ絞り込み | 検索アイコン | 検索 | 並び順 | 向き | 評価 | サイズ | 主ボタン群 | 列数 | フッター（y） |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 1100 | 変換 | 200 | 280 | 0 枚選択 | 620 | 59 | 261.8 | 110.2/110 | 200/200 | 40/40 | 畳み | 畳み | 畳み | 畳み | 畳み | 畳み | なし | 2 | 主ボタン 748–788・理由 724 |
| 1100 | 変換 | 200 | 280 | 1 枚選択 | 620 | 59 | 261.8 | 110.2/110 | 200/200 | 40/40 | 畳み | 畳み | 畳み | 畳み | 畳み | 畳み | なし | 2 | 主ボタン 748–788・理由 724 |
| 1100 | 変換 | 200 | 280 | 2 枚選択・2 枚非表示・10/300 | 620 | 59 | 261.8 | 110.2/110 | 200/200 | 40/40 | 畳み | 畳み | 畳み | 畳み | 畳み | 畳み | なし | 2 | 主ボタン 748–788・理由 724 |
| 1100 | 変換 | 200 | 300 | 0 枚選択 | 600 | 59 | 241.8 | 110.2/110 | 200/200 | 40/40 | 畳み | 畳み | 畳み | 畳み | 畳み | 畳み | なし | 2 | 主ボタン 748–788・理由 724 |
| 1100 | 変換 | 200 | 300 | 1 枚選択 | 600 | 59 | 241.8 | 110.2/110 | 200/200 | 40/40 | 畳み | 畳み | 畳み | 畳み | 畳み | 畳み | なし | 2 | 主ボタン 748–788・理由 724 |
| 1100 | 変換 | 200 | 300 | 2 枚選択・2 枚非表示・10/300 | 600 | 59 | 241.8 | 110.2/110 | 200/200 | 40/40 | 畳み | 畳み | 畳み | 畳み | 畳み | 畳み | なし | 2 | 主ボタン 748–788・理由 724 |
| 1100 | 情報 | 200 | 290 | 1 枚編集中 | 610 | 59 | 416.1 | 110.2/110 | 35.7/36 | 40/40 | 畳み | 畳み | 畳み | 畳み | 畳み | 畳み | なし | 2 | 主ボタン 700–740・理由 632 / 保存 主ボタン 748–788・理由 632 |
| 1100 | 情報 | 200 | 300 | 1 枚編集中 | 600 | 59 | 406.1 | 110.2/110 | 35.7/36 | 40/40 | 畳み | 畳み | 畳み | 畳み | 畳み | 畳み | なし | 2 | 主ボタン 700–740・理由 632 / 保存 主ボタン 748–788・理由 632 |
| 1100 | 情報 | 200 | 320 | 1 枚編集中 | 580 | 59 | 386.1 | 110.2/110 | 35.7/36 | 40/40 | 畳み | 畳み | 畳み | 畳み | 畳み | 畳み | なし | 2 | 主ボタン 700–740・理由 632 / 保存 主ボタン 748–788・理由 632 |
| 1100 | 変換 | 220 | 280 | 0 枚選択 | 600 | 59 | 241.8 | 110.2/110 | 200/200 | 40/40 | 畳み | 畳み | 畳み | 畳み | 畳み | 畳み | なし | 2 | 主ボタン 748–788・理由 724 |
| 1100 | 変換 | 220 | 280 | 1 枚選択 | 600 | 59 | 241.8 | 110.2/110 | 200/200 | 40/40 | 畳み | 畳み | 畳み | 畳み | 畳み | 畳み | なし | 2 | 主ボタン 748–788・理由 724 |
| 1100 | 変換 | 220 | 280 | 2 枚選択・2 枚非表示・10/300 | 600 | 59 | 241.8 | 110.2/110 | 200/200 | 40/40 | 畳み | 畳み | 畳み | 畳み | 畳み | 畳み | なし | 2 | 主ボタン 748–788・理由 724 |
| 1100 | 変換 | 220 | 300 | 0 枚選択 | 580 | 59 | 221.8 | 110.2/110 | 200/200 | 40/40 | 畳み | 畳み | 畳み | 畳み | 畳み | 畳み | なし | 2 | 主ボタン 748–788・理由 724 |
| 1100 | 変換 | 220 | 300 | 1 枚選択 | 580 | 59 | 221.8 | 110.2/110 | 200/200 | 40/40 | 畳み | 畳み | 畳み | 畳み | 畳み | 畳み | なし | 2 | 主ボタン 748–788・理由 724 |
| 1100 | 変換 | 220 | 300 | 2 枚選択・2 枚非表示・10/300 | 580 | 59 | 221.8 | 110.2/110 | 200/200 | 40/40 | 畳み | 畳み | 畳み | 畳み | 畳み | 畳み | なし | 2 | 主ボタン 748–788・理由 724 |
| 1100 | 情報 | 220 | 290 | 1 枚編集中 | 590 | 59 | 396.1 | 110.2/110 | 35.7/36 | 40/40 | 畳み | 畳み | 畳み | 畳み | 畳み | 畳み | なし | 2 | 主ボタン 700–740・理由 632 / 保存 主ボタン 748–788・理由 632 |
| 1100 | 情報 | 220 | 300 | 1 枚編集中 | 580 | 59 | 386.1 | 110.2/110 | 35.7/36 | 40/40 | 畳み | 畳み | 畳み | 畳み | 畳み | 畳み | なし | 2 | 主ボタン 700–740・理由 632 / 保存 主ボタン 748–788・理由 632 |
| 1100 | 情報 | 220 | 320 | 1 枚編集中 | 560 | 59 | 366.1 | 110.2/110 | 35.7/36 | 40/40 | 畳み | 畳み | 畳み | 畳み | 畳み | 畳み | なし | 2 | 主ボタン 700–740・理由 632 / 保存 主ボタン 748–788・理由 632 |
| 1100 | 変換（右を畳む） | 200 | — | 1 枚選択 | 900 | 59 | 117.5 | 110.2/110 | 200/200 | 40/40 | 畳み | 畳み | 畳み | 畳み | 畳み | 畳み | 412.3/412 | 4 | — |
| 1100 | 情報（右を畳む） | 200 | — | 1 枚編集中 | 900 | 59 | 278.1 | 110.2/110 | 35.7/36 | 40/40 | 畳み | 畳み | 畳み | 畳み | 畳み | 畳み | 416/416 | 4 | — |
| 1100 | 変換（右を畳む） | 220 | — | 1 枚選択 | 880 | 59 | 97.5 | 110.2/110 | 200/200 | 40/40 | 畳み | 畳み | 畳み | 畳み | 畳み | 畳み | 412.3/412 | 4 | — |
| 1100 | 情報（右を畳む） | 220 | — | 1 枚編集中 | 880 | 59 | 258.1 | 110.2/110 | 35.7/36 | 40/40 | 畳み | 畳み | 畳み | 畳み | 畳み | 畳み | 416/416 | 4 | — |
| 1440 | 変換 | 200 | 280 | 0 枚選択 | 960 | 59 | 601.8 | 110.2/110 | 200/200 | 畳み | 畳み | 168/168 | 132/132 | 40/40 | 202/202 | 畳み | なし | 4 | 主ボタン 748–788・理由 724 |
| 1440 | 変換 | 200 | 280 | 1 枚選択 | 960 | 59 | 601.8 | 110.2/110 | 200/200 | 畳み | 畳み | 168/168 | 132/132 | 40/40 | 202/202 | 畳み | なし | 4 | 主ボタン 748–788・理由 724 |
| 1440 | 変換 | 200 | 280 | 2 枚選択・2 枚非表示・10/300 | 960 | 59 | 601.8 | 110.2/110 | 200/200 | 畳み | 畳み | 168/168 | 132/132 | 40/40 | 202/202 | 畳み | なし | 4 | 主ボタン 748–788・理由 724 |
| 1440 | 変換 | 200 | 300 | 0 枚選択 | 940 | 59 | 581.8 | 110.2/110 | 200/200 | 畳み | 40/40 | 畳み | 132/132 | 40/40 | 202/202 | 畳み | なし | 4 | 主ボタン 748–788・理由 724 |
| 1440 | 変換 | 200 | 300 | 1 枚選択 | 940 | 59 | 581.8 | 110.2/110 | 200/200 | 畳み | 40/40 | 畳み | 132/132 | 40/40 | 202/202 | 畳み | なし | 4 | 主ボタン 748–788・理由 724 |
| 1440 | 変換 | 200 | 300 | 2 枚選択・2 枚非表示・10/300 | 940 | 59 | 581.8 | 110.2/110 | 200/200 | 畳み | 40/40 | 畳み | 132/132 | 40/40 | 202/202 | 畳み | なし | 4 | 主ボタン 748–788・理由 724 |
| 1440 | 情報 | 200 | 290 | 1 枚編集中 | 950 | 59 | 756.1 | 110.2/110 | 35.7/36 | 畳み | 畳み | 168/168 | 132/132 | 40/40 | 202/202 | 120/120 | なし | 4 | 主ボタン 700–740・理由 632 / 保存 主ボタン 748–788・理由 632 |
| 1440 | 情報 | 200 | 300 | 1 枚編集中 | 940 | 59 | 746.1 | 110.2/110 | 35.7/36 | 畳み | 畳み | 168/168 | 132/132 | 40/40 | 202/202 | 120/120 | なし | 4 | 主ボタン 700–740・理由 632 / 保存 主ボタン 748–788・理由 632 |
| 1440 | 情報 | 200 | 320 | 1 枚編集中 | 920 | 59 | 726.1 | 110.2/110 | 35.7/36 | 畳み | 畳み | 168/168 | 132/132 | 40/40 | 202/202 | 120/120 | なし | 4 | 主ボタン 700–740・理由 632 / 保存 主ボタン 748–788・理由 632 |
| 1440 | 変換 | 220 | 280 | 0 枚選択 | 940 | 59 | 581.8 | 110.2/110 | 200/200 | 畳み | 40/40 | 畳み | 132/132 | 40/40 | 202/202 | 畳み | なし | 4 | 主ボタン 748–788・理由 724 |
| 1440 | 変換 | 220 | 280 | 1 枚選択 | 940 | 59 | 581.8 | 110.2/110 | 200/200 | 畳み | 40/40 | 畳み | 132/132 | 40/40 | 202/202 | 畳み | なし | 4 | 主ボタン 748–788・理由 724 |
| 1440 | 変換 | 220 | 280 | 2 枚選択・2 枚非表示・10/300 | 940 | 59 | 581.8 | 110.2/110 | 200/200 | 畳み | 40/40 | 畳み | 132/132 | 40/40 | 202/202 | 畳み | なし | 4 | 主ボタン 748–788・理由 724 |
| 1440 | 変換 | 220 | 300 | 0 枚選択 | 920 | 59 | 561.8 | 110.2/110 | 200/200 | 畳み | 40/40 | 畳み | 132/132 | 40/40 | 202/202 | 畳み | なし | 4 | 主ボタン 748–788・理由 724 |
| 1440 | 変換 | 220 | 300 | 1 枚選択 | 920 | 59 | 561.8 | 110.2/110 | 200/200 | 畳み | 40/40 | 畳み | 132/132 | 40/40 | 202/202 | 畳み | なし | 4 | 主ボタン 748–788・理由 724 |
| 1440 | 変換 | 220 | 300 | 2 枚選択・2 枚非表示・10/300 | 920 | 59 | 561.8 | 110.2/110 | 200/200 | 畳み | 40/40 | 畳み | 132/132 | 40/40 | 202/202 | 畳み | なし | 4 | 主ボタン 748–788・理由 724 |
| 1440 | 情報 | 220 | 290 | 1 枚編集中 | 930 | 59 | 736.1 | 110.2/110 | 35.7/36 | 畳み | 畳み | 168/168 | 132/132 | 40/40 | 202/202 | 120/120 | なし | 4 | 主ボタン 700–740・理由 632 / 保存 主ボタン 748–788・理由 632 |
| 1440 | 情報 | 220 | 300 | 1 枚編集中 | 920 | 59 | 726.1 | 110.2/110 | 35.7/36 | 畳み | 畳み | 168/168 | 132/132 | 40/40 | 202/202 | 120/120 | なし | 4 | 主ボタン 700–740・理由 632 / 保存 主ボタン 748–788・理由 632 |
| 1440 | 情報 | 220 | 320 | 1 枚編集中 | 900 | 59 | 706.1 | 110.2/110 | 35.7/36 | 畳み | 畳み | 168/168 | 132/132 | 40/40 | 202/202 | 畳み | なし | 4 | 主ボタン 700–740・理由 632 / 保存 主ボタン 748–788・理由 632 |
| 1440 | 変換（右を畳む） | 200 | — | 1 枚選択 | 1240 | 59 | 457.5 | 110.2/110 | 200/200 | 畳み | 40/40 | 畳み | 132/132 | 40/40 | 202/202 | 畳み | 412.3/412 | 5 | — |
| 1440 | 情報（右を畳む） | 200 | — | 1 枚編集中 | 1240 | 59 | 618.1 | 110.2/110 | 35.7/36 | 畳み | 畳み | 168/168 | 132/132 | 40/40 | 202/202 | 畳み | 416/416 | 5 | — |
| 1440 | 変換（右を畳む） | 220 | — | 1 枚選択 | 1220 | 59 | 437.5 | 110.2/110 | 200/200 | 40/40 | 畳み | 畳み | 畳み | 畳み | 畳み | 畳み | 412.3/412 | 5 | — |
| 1440 | 情報（右を畳む） | 220 | — | 1 枚編集中 | 1220 | 59 | 598.1 | 110.2/110 | 35.7/36 | 畳み | 畳み | 168/168 | 132/132 | 40/40 | 202/202 | 畳み | 416/416 | 5 | — |
| 2600 | 変換（自然幅） | 既定 | 既定 | convert-0sel | 2040 | 59 | 1681.8 | 110.2/110 | 200/200 | 畳み | 畳み | 168/168 | 132/132 | 40/40 | 202/202 | 120/120 | なし | 9 | — |
| 2600 | 変換（自然幅） | 既定 | 既定 | convert-1sel | 2040 | 59 | 1681.8 | 110.2/110 | 200/200 | 畳み | 畳み | 168/168 | 132/132 | 40/40 | 202/202 | 120/120 | なし | 9 | — |
| 2600 | 変換（自然幅） | 既定 | 既定 | convert-worst | 2040 | 59 | 1681.8 | 110.2/110 | 200/200 | 畳み | 畳み | 168/168 | 132/132 | 40/40 | 202/202 | 120/120 | なし | 9 | — |

フレーム・振り分け（フッターだけを見る。中央にグリッドのヘッダーは無い）:

| 窓幅 | フレームの右 | 振り分けの右 | フレームの主ボタン（y） | 振り分けの主ボタン（y） |
|---|---|---|---|---|
| 1100 | 320 | 280 | 748–788 | 748–788 |
| 1100 | 360 | 320 | 748–788 | 748–788 |
| 1440 | 320 | 280 | 748–788 | 748–788 |
| 1440 | 360 | 320 | 748–788 | 748–788 |

**決めた既定幅**（`columns.ts` の `COLUMN_SPECS`）: 左（フォルダー）200、変換 280、情報 300。プリセット 220・フレーム 360・振り分け 320 は据え置き
（フッターはどの候補でも 788 で見えており、変える根拠が無い）。

- 1440: 変換は枠 601.8px で検索欄まで 1 段に並ぶ（サイズは畳む。変換で 300 にすると枠 581.8px で検索も畳まれる）。
  情報は枠 746.1px でサイズまで並ぶ（320 だと 726.1px で閾値 714 との差が 12px しかない）
- 1100: 変換・情報とも 3 段目（アイコン 1 つ）。列数 2、フッターは 788 で見える
- 右パネルを畳んだ 1100: 主ボタン群（412px）が入り、絞り込みは 3 段目に畳まれる
- `COLUMN_SPECS` の max: 情報を 520 → 500 にした。フォルダー 400 ＋ 情報 520 では 1100 の窓でグリッドが 180px になり、
  doc の「1 列分（200px）が残る」を割っていた（rail を外す前は 100px で、もっと割っていた）。`columns.test.ts` に組み合わせごとの検査を足した

**ヘッダーの高さ**: 59px（1 段）。spec §9 の旧ヘッダー（2 段。下端 y=126 で、当時はトップバーが無いので高さ約 127px）より低い。
e2e の上限は 64px にした（1 段＝部品の高さ 42 ＋ 上下の余白 16 ＋ 境界線 1 ＝ 59。部品が 2 行に折れれば 42 × 2 を超えるので、64 で区別できる）。

**目視**（スクリーンショットを自分で開いて確かめた）: 1100 / 1440 × 明暗、変換・情報、右を畳んだ 1100、1100 のポップオーバー。
部品の潰れ・重なりは無い。ポップオーバーはヘッダーの直下・右寄せに出て、グリッドの上に重なる。

#### 修正 1（レビュー後）: 枚数群の予約をやめ、入力中の検索欄は `:focus-within` で保つ

レビューの指摘: 予約 200px は、隠れた選択の注記が出た状態（枚数群の自然幅 302px）で約 100px を省略記号で切り、
「（N 枚は非表示）」の大半が見えなくなっていた（1440 の変換でも起きる）。予約の目的は「打っている途中に検索欄が畳まれて
入力が途切れる」ことの防止だったので、その原因を直接塞いだ:

- 枚数群は縮めない（`flex: none`、選択の文に省略記号を使わない）。伸びた分は右寄せの枠が縮んで部品を畳む
- 2 段目の検索欄・3 段目のまとめたポップオーバーは、`.open` に加えて `:focus-within` の間も出したままにする。
  同じ入力欄なので、フォーカスと入力を保ったままポップオーバーへ移る
- 右寄せの枠の幅が選択の有無で変わるので、変換では選択の状態で段が変わる（1440: 0 枚選択はサイズまで並ぶ、
  1 枚選択でサイズを畳む、注記が出ると検索欄も畳む）

計測（2026-11-27、同じ環境。スタブ 20 枚・既定幅・変換。欄は「実幅/自然幅」）:

| 窓幅 | 状態 | ヘッダー幅 | ヘッダー高 | 右寄せ枠の幅 | view | status | count | selected | clear | filters-toggle | search-toggle | search | sort | direction | rating | size | primary |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 1100 | 0 枚選択 | 620 | 59 | 433 | 110.2/110 | 28.9/29 | 28.9/29 | なし | なし | 40/40 | 畳み | 畳み | 畳み | 畳み | 畳み | 畳み | なし |
| 1100 | 1 枚選択 | 620 | 59 | 284.7 | 110.2/110 | 177.2/177 | 28.9/29 | 58/58 | 66.3/66 | 40/40 | 畳み | 畳み | 畳み | 畳み | 畳み | 畳み | なし |
| 1100 | 2 枚選択・2 枚非表示・1/20 | 620 | 59 | 173.1 | 110.2/110 | 288.7/289 | 46.4/46 | 152/152 | 66.3/66 | 40/40 | 畳み | 畳み | 畳み | 畳み | 畳み | 畳み | なし |
| 1440 | 0 枚選択 | 960 | 59 | 773 | 110.2/110 | 28.9/29 | 28.9/29 | なし | なし | 畳み | 畳み | 168/168 | 132/132 | 40/40 | 202/202 | 120/120 | なし |
| 1440 | 1 枚選択 | 960 | 59 | 624.7 | 110.2/110 | 177.2/177 | 28.9/29 | 58/58 | 66.3/66 | 畳み | 畳み | 168/168 | 132/132 | 40/40 | 202/202 | 畳み | なし |
| 1440 | 2 枚選択・2 枚非表示・1/20 | 960 | 59 | 513.1 | 110.2/110 | 288.7/289 | 46.4/46 | 152/152 | 66.3/66 | 畳み | 40/40 | 畳み | 132/132 | 40/40 | 202/202 | 畳み | なし |

注記が出た状態でも、選択の文（`2 枚選択中（2 枚は非表示）`）は 152/152 で切れていない。既定幅は変えていない。

### Task 7: 1 枚表示（`PhotoViewer` の置き換え）とキー操作・§7-2b

#### §7-2b の 1 つ目（3,000 枚・1 枚表示で → を押し続けたとき）

計測: 2026-11-28、`vite dev` + Playwright（Chromium）、viewport 1440×800、`e2e/stub.ts` のスタブ（3,000 枚）。
電源は `tuned-adm active` = `balanced`（`powerprofilesctl` はこの機体に無い。`/sys/firmware/acpi/platform_profile` も無い。
CPU の EPP は `balance_performance`）。測り方は `e2e/scroll.spec.ts` の「3,000 枚・1 枚表示で → を押し続けたとき」:
1 枚表示の本体へ 33ms ごとに `ArrowRight` の keydown を送りながら 6 秒間の `rAF` 間隔を取る（`scrollPerf.ts` の `measureKeyHold`）。
前提条件としてストリップの枠が 3,000 個 DOM にあること（仮想化していない）と、送った後に `1 / 3000` が消えていることを見ている。

| 回 | 実行 | p95 (ms) | 32ms 超の割合 | フレーム数 |
|---|---|---|---|---|
| 1 | 単体（1 回目） | 16.799999999999272 | 0 | 360 |
| 2 | 単体（1 回目） | 16.799999999999272 | 0.002785515320334262 | 359 |
| 3 | 単体（1 回目） | 16.799999999999272 | 0 | 360 |
| 中央値 | 単体（1 回目） | 16.799999999999272 | 0 | — |
| 1 | 全件 e2e の中 | 16.799999999999727 | 0 | 360 |
| 2 | 全件 e2e の中 | 16.700000000000728 | 0 | 360 |
| 3 | 全件 e2e の中 | 16.799999999999272 | 0 | 360 |
| 中央値 | 全件 e2e の中 | 16.799999999999272 | 0 | — |
| 1 | 単体（2 回目。検査を整理した後） | 16.700000000000728 | 0 | 360 |
| 2 | 単体（2 回目） | 16.700000000000728 | 0 | 360 |
| 3 | 単体（2 回目） | 16.700000000000728 | 0 | 360 |
| 中央値 | 単体（2 回目） | 16.700000000000728 | 0 | — |

32ms 超のフレームの割合（3 回の中央値）はどの実行でも 0 で、合格条件を満たす。`FilmStrip` は仮想化していない。
単体 1 回目の 2 回目にだけ 1 フレーム（359 中 1）が 32ms を超えた。検査は中央値が 0 であることを見る
（「1 tick の差は許す」は p95 の量子化の話なので、落ちたフレームには許容を持たせていない）。

2 つ目（フレームの見本ストリップ）は Task 9 で足す。

#### 決めたこと

- `一覧 | 1 枚` の radio にフォーカスがあるとき、← → は radio 自身の操作（表示の切り替え）になる。ネイティブの radio の
  動作なので止めない。spec §2-3 の「写真を動かさない」は、1 枚表示へ戻して同じ位置に居ることで見ている
- 一覧へ戻るときの reveal は `$effect` の中で直接書くと届かなかった（幅が入った同じフラッシュでは DOM の列指定が
  `repeat(1, 1fr)`・`scrollHeight` 79,185px のまま。要る高さは約 23 万 px）。`tick()` で描き直しを待ってから書く
- 情報の 1 枚表示で、右パネルを畳んだときのヘッダーの `保存` が成功したときも本体へフォーカスを戻す
  （spec §2-1 の「保存」はインスペクターに限っていない。未保存ガードのダイアログからの保存では戻さない）
- `loupe toggle is disabled without a photo` の後半（変換の 1 枚表示のまま、写真の無い状態で情報へ移ると一覧に戻る）は
  e2e で見ていない。UI からその状態を作れないため: 変換の 1 枚表示は `focusedPath` が非 null でないと出ず、情報へ入ると
  それを `editingPath` に採るので、情報で写真が無い状態にならない。`focusedPath` を null にする経路（`loadFolder`・
  `refreshFolder`）は自分で一覧へ戻す。spec §2-1 のガードとして `applyModeChange` には残し、e2e は前半（情報で写真を
  選ばずに入ると `1 枚` が無効、選ぶと有効）だけを見る
- （修正 1 回目）`refreshFolder` の一覧へ戻す判定を「読み直しの後の `loupePath` が null」から「読み直しの前の `loupePath` が
  一覧から消えた」に替えた。前者は、読み直しを待つ間にフレームへ移ると（モードとして出す写真が無いので）写真が残っていても
  一覧へ落ちる。e2e `loupe survives a trip through frame while the folder reloads` で見る

### Task 9: フレームの画面（✎・見本ストリップ・pad の注記・見出し）

#### §7-2b の 2 つ目（3,000 枚・フレームモードで見本ストリップを端から端までスクロール）

計測: 2026-11-28、`vite dev` + Playwright（Chromium）、viewport 1440×800、`e2e/stub.ts` のスタブ（3,000 枚）。
電源は `tuned-adm active` = `balanced`（計測の前に確認。Task 7 と同じ機体・同じ設定）。測り方は `e2e/scroll.spec.ts` の
「3,000 枚・フレームモードで見本ストリップを端から端までスクロールしたとき」: ストリップ（`aria-label="見本の写真"`）の
`scrollLeft` を 6 秒かけて 0 から端まで rAF ごとに等量ずつ進め、rAF 間隔を取る（`scrollPerf.ts` の `measureScroll` に横軸の引数を足した）。
前提条件として枠が 3,000 個 DOM にあること（仮想化していない）、横に 10,000px 超溢れていること、測った後に `scrollLeft` が
溢れ幅の 90% を超えていることを見ている。なお `FilmStrip` が要求するサムネイルは現在位置の前後 20 枚だけなので、
スクロールで通り過ぎる枠は画像なしの枠（DOM の数と配置の負荷を測っている）。

| 回 | 実行 | p95 (ms) | 32ms 超の割合 | フレーム数 |
|---|---|---|---|---|
| 1 | scroll.spec だけ | 16.799999999999955 | 0 | 360 |
| 2 | scroll.spec だけ | 16.799999999999272 | 0 | 360 |
| 3 | scroll.spec だけ | 16.799999999999272 | 0 | 360 |
| 中央値 | scroll.spec だけ | 16.799999999999272 | 0 | — |
| 1 | 全件 e2e の中 | 16.799999999999727 | 0 | 360 |
| 2 | 全件 e2e の中 | 16.700000000000728 | 0 | 360 |
| 3 | 全件 e2e の中 | 16.799999999999272 | 0 | 360 |
| 中央値 | 全件 e2e の中 | 16.799999999999272 | 0 | — |

32ms 超のフレームの割合は全回で 0。合格条件を満たすので `FilmStrip` は仮想化していない。同じ回の 1 枚表示（Task 7）の
計測も 0 のまま（16.7 / 16.8 / 16.7）。

#### 決めたこと

- `FramePreview` の絵は `container-type: size` の領域の内寸から `min(100cqw, 100cqh * 縦横比)` で幅を決める
  （縦横比は `onload` の `naturalWidth / naturalHeight`）。`max-width/max-height: 100%` だと 400px の絵が拡大されず「一杯」にならない
- pad の注記の面は `surface-container-high` ＋ 左に `caution` の線にした（`primary-container` だと暗いテーマで彩度の高い面になる。
  spec の反目標）
- `FramePanel` の `convertMode` の型は `ProcessingConfig["mode"]`（`ConvertMode` という型は無い）

### Task 10: プレビューの生成サイズを測って上げる（F9 の Rust 側・§6）

#### 計測（D-2）

計測: 2026-11-28、`tuned-adm active` = `balanced`（`powerprofilesctl` はこの機体に無く、`/sys/firmware/acpi/platform_profile` も無い。
CPU の EPP は `balance_performance`）。リポジトリ外のスクラッチの cargo プロジェクトで `picture-tool-core` を path 依存にし、
リポジトリと同じ `[profile.release]`（`lto = true` / `codegen-units = 1` / `strip = true`）でビルドした。`target` は共有していない。
計測した実行ファイルが直前のビルドであることは、実行時に出す印（2 回目は `v2-outdims`）で確かめた。

- 初回 = `ExifAssets::load(AssetDirs::default())` ＋ `ExifFramePreviewSource::load(path, 長辺)` ＋ `generate_exif_frame_preview_base64`
- 2 回目 = 同じ `source` で `ExifAssets::load` ＋ `generate_exif_frame_preview_base64`（`render_exif_frame_preview` が下地のキャッシュに当たったときと同じ）
- フレームの設定は `ExifFrameConfig::default()`、背景は `White`。IPC と data URI の往復は含まない（Rust 側の所要時間）
- 各候補で初回と 2 回目を 1 組として 5 組測り、中央値を取った。写真ごとに 400 → 800 → 1024 の順
- 写真: 利用者の撮って出しの JPEG 3 枚（`DSC` を含む名前）と LrC 書き出しの JPEG XL（HDR）2 枚。スクラッチへ読み取り専用でコピーして使った
- 下地の保持メモリ（`source` の画素バッファ）は、`open_image_oriented` で開いた画像の寸法（向きを適用した後）から
  `resize(長辺, 長辺)` と同じ式で縮小後の幅 × 高さを求め、`DynamicImage::color().bytes_per_pixel()` を掛けた（`core` に getter は足していない）
- 「出力」は 2 回目の base64 をデコードした JPEG の寸法。1 回目の実行では取っていない（—）。1 回目の実行の途中で
  Playwright の 1 件（約 2 秒、下の中央の領域の実測）が重なった。2 回目の実行は単独
- フレーム描画由来の警告（`warnings`）は全行で空（どの長辺でも `skip_exif` に落ちていない）

| 実行 | 写真 | 元（向き適用後） | ColorType | B/px | 長辺 | 下地 | 下地の保持 (B) | 初回 中央値 (ms) | 初回 全回 (ms) | 2 回目 中央値 (ms) | 2 回目 全回 (ms) | 出力 | base64 (B) |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 1 | 20240812-DSC03492.jpg | 7008x4672 | Rgb8 | 3 | 400 | 400x267 | 320400 | 303.9 | 313.9, 310.3, 303.9, 303.0, 301.9 | 7.3 | 7.5, 7.3, 7.2, 7.3, 7.3 | — | 48884 |
| 1 | 20240812-DSC03492.jpg | 7008x4672 | Rgb8 | 3 | 800 | 800x533 | 1279200 | 325.8 | 326.1, 325.8, 325.3, 327.1, 325.6 | 16.1 | 16.0, 16.3, 16.1, 16.1, 15.8 | — | 148984 |
| 1 | 20240812-DSC03492.jpg | 7008x4672 | Rgb8 | 3 | 1024 | 1024x683 | 2098176 | 348.1 | 349.0, 348.0, 348.1, 348.2, 348.1 | 23.3 | 23.3, 23.1, 23.5, 23.2, 23.5 | — | 228972 |
| 1 | 20260505-DSC06657.jpg | 4672x7008 | Rgb8 | 3 | 400 | 267x400 | 320400 | 484.2 | 484.2, 483.5, 484.8, 489.2, 483.2 | 7.0 | 7.0, 7.0, 7.1, 7.1, 7.0 | — | 88288 |
| 1 | 20260505-DSC06657.jpg | 4672x7008 | Rgb8 | 3 | 800 | 533x800 | 1279200 | 507.4 | 508.0, 507.4, 506.0, 507.9, 507.1 | 15.4 | 15.4, 15.4, 15.4, 15.6, 15.5 | — | 375352 |
| 1 | 20260505-DSC06657.jpg | 4672x7008 | Rgb8 | 3 | 1024 | 683x1024 | 2098176 | 529.6 | 529.6, 529.6, 529.1, 530.0, 529.6 | 23.2 | 23.3, 23.2, 24.0, 22.9, 23.1 | — | 626088 |
| 1 | 20260627-DSC02908.jpg | 6656x9984 | Rgb8 | 3 | 400 | 267x400 | 320400 | 730.6 | 731.1, 730.3, 731.0, 729.4, 730.6 | 7.2 | 7.1, 7.2, 7.2, 7.2, 7.1 | — | 97384 |
| 1 | 20260627-DSC02908.jpg | 6656x9984 | Rgb8 | 3 | 800 | 533x800 | 1279200 | 774.6 | 775.2, 773.0, 775.4, 773.9, 774.6 | 15.7 | 15.7, 15.7, 15.6, 15.8, 15.6 | — | 390308 |
| 1 | 20260627-DSC02908.jpg | 6656x9984 | Rgb8 | 3 | 1024 | 683x1024 | 2098176 | 772.4 | 773.9, 772.9, 772.3, 772.4, 772.2 | 22.9 | 22.9, 23.1, 22.8, 22.9, 23.1 | — | 636716 |
| 1 | 20261107-DSC06871.jxl | 9984x6656 | Rgb16 | 6 | 400 | 400x267 | 640800 | 4007.4 | 4019.9, 4007.4, 4000.0, 4010.9, 4003.8 | 7.3 | 7.3, 7.3, 7.4, 7.3, 7.3 | — | 40544 |
| 1 | 20261107-DSC06871.jxl | 9984x6656 | Rgb16 | 6 | 800 | 800x533 | 2558400 | 4035.4 | 4043.5, 4033.6, 4033.9, 4035.4, 4036.3 | 16.1 | 16.1, 16.3, 16.1, 16.2, 16.1 | — | 138868 |
| 1 | 20261107-DSC06871.jxl | 9984x6656 | Rgb16 | 6 | 1024 | 1024x683 | 4196352 | 4038.0 | 4039.8, 4031.8, 4027.6, 4038.0, 4040.1 | 23.7 | 23.8, 23.7, 23.7, 23.7, 23.8 | — | 219964 |
| 1 | 20261107-DSC06876.jxl | 6656x9984 | Rgb16 | 6 | 400 | 267x400 | 640800 | 3890.1 | 3896.2, 3890.1, 3890.1, 3885.9, 3898.1 | 6.7 | 6.7, 6.7, 6.7, 6.7, 6.7 | — | 54112 |
| 1 | 20261107-DSC06876.jxl | 6656x9984 | Rgb16 | 6 | 800 | 533x800 | 2558400 | 3896.2 | 3888.9, 3910.1, 3896.2, 3885.0, 3945.2 | 13.7 | 13.6, 13.7, 13.7, 13.7, 13.7 | — | 184028 |
| 1 | 20261107-DSC06876.jxl | 6656x9984 | Rgb16 | 6 | 1024 | 683x1024 | 4196352 | 3900.5 | 3896.1, 3905.5, 3909.4, 3899.4, 3900.5 | 19.7 | 19.8, 19.8, 19.7, 19.6, 19.7 | — | 283944 |
| 2 | 20240812-DSC03492.jpg | 7008x4672 | Rgb8 | 3 | 400 | 400x267 | 320400 | 294.7 | 301.7, 300.5, 294.5, 294.2, 294.7 | 7.4 | 7.5, 7.3, 7.4, 7.4, 7.4 | 400x500 | 48884 |
| 2 | 20240812-DSC03492.jpg | 7008x4672 | Rgb8 | 3 | 800 | 800x533 | 1279200 | 325.6 | 325.6, 323.3, 324.3, 327.8, 325.7 | 16.1 | 16.1, 16.1, 16.1, 16.1, 16.2 | 800x1000 | 148984 |
| 2 | 20240812-DSC03492.jpg | 7008x4672 | Rgb8 | 3 | 1024 | 1024x683 | 2098176 | 347.1 | 347.1, 347.2, 347.3, 346.8, 345.8 | 23.7 | 23.6, 23.7, 23.7, 23.6, 23.9 | 1024x1280 | 228972 |
| 2 | 20260505-DSC06657.jpg | 4672x7008 | Rgb8 | 3 | 400 | 267x400 | 320400 | 475.2 | 475.0, 475.7, 474.1, 477.4, 475.2 | 7.1 | 7.1, 7.1, 7.1, 7.1, 7.1 | 320x400 | 88288 |
| 2 | 20260505-DSC06657.jpg | 4672x7008 | Rgb8 | 3 | 800 | 533x800 | 1279200 | 507.7 | 508.1, 507.1, 508.1, 507.7, 507.7 | 15.5 | 15.5, 15.5, 15.5, 15.5, 15.5 | 640x800 | 375352 |
| 2 | 20260505-DSC06657.jpg | 4672x7008 | Rgb8 | 3 | 1024 | 683x1024 | 2098176 | 529.7 | 529.0, 530.1, 529.7, 529.2, 530.8 | 22.9 | 22.9, 22.9, 22.9, 23.0, 23.0 | 820x1025 | 626088 |
| 2 | 20260627-DSC02908.jpg | 6656x9984 | Rgb8 | 3 | 400 | 267x400 | 320400 | 713.2 | 713.0, 713.5, 713.2, 715.6, 712.4 | 7.2 | 7.3, 7.2, 7.1, 7.1, 7.3 | 320x400 | 97384 |
| 2 | 20260627-DSC02908.jpg | 6656x9984 | Rgb8 | 3 | 800 | 533x800 | 1279200 | 745.1 | 744.4, 744.6, 745.1, 745.5, 745.2 | 15.6 | 15.7, 15.6, 15.7, 15.6, 15.6 | 640x800 | 390308 |
| 2 | 20260627-DSC02908.jpg | 6656x9984 | Rgb8 | 3 | 1024 | 683x1024 | 2098176 | 771.3 | 770.9, 774.6, 771.9, 771.3, 770.7 | 23.0 | 23.0, 23.0, 23.1, 23.2, 23.0 | 820x1025 | 636716 |
| 2 | 20261107-DSC06871.jxl | 9984x6656 | Rgb16 | 6 | 400 | 400x267 | 640800 | 4007.0 | 4005.3, 4007.0, 4002.7, 4012.2, 4007.6 | 7.4 | 7.4, 7.4, 7.4, 7.4, 7.4 | 400x500 | 40544 |
| 2 | 20261107-DSC06871.jxl | 9984x6656 | Rgb16 | 6 | 800 | 800x533 | 2558400 | 4024.4 | 4029.6, 4020.1, 4024.5, 4024.4, 4015.2 | 16.4 | 16.3, 16.5, 16.5, 16.4, 16.4 | 800x1000 | 138868 |
| 2 | 20261107-DSC06871.jxl | 9984x6656 | Rgb16 | 6 | 1024 | 1024x683 | 4196352 | 4071.4 | 4048.7, 4067.2, 4071.4, 4079.7, 4099.6 | 24.1 | 24.1, 24.1, 24.1, 24.0, 24.7 | 1024x1280 | 219964 |
| 2 | 20261107-DSC06876.jxl | 6656x9984 | Rgb16 | 6 | 400 | 267x400 | 640800 | 3898.4 | 3925.4, 3898.2, 3898.4, 3892.5, 3939.9 | 6.8 | 6.8, 6.8, 6.8, 6.8, 7.2 | 320x400 | 54112 |
| 2 | 20261107-DSC06876.jxl | 6656x9984 | Rgb16 | 6 | 800 | 533x800 | 2558400 | 3987.4 | 3938.9, 3993.2, 3987.4, 4015.6, 3902.3 | 14.0 | 14.0, 14.1, 14.1, 13.9, 13.8 | 640x800 | 184028 |
| 2 | 20261107-DSC06876.jxl | 6656x9984 | Rgb16 | 6 | 1024 | 683x1024 | 4196352 | 3949.9 | 3954.7, 3935.6, 3958.4, 3949.6, 3949.9 | 20.1 | 20.0, 20.2, 20.8, 20.0, 20.1 | 820x1025 | 283944 |

#### 決めたこと

- **`PREVIEW_MAX_DIMENSION` は 1024。** 2 回目は全写真・全回で 1024 でも 19.6〜24.7 ms で、基準の 150 ms に収まる最大の候補。
  1024 は D-1 の上限（`core` が `clamp(1, 1024)` で丸める）なので、これより上は測っていない
- 初回はデコードが大半を占める。400 → 1024 の増分は中央値で 10〜64 ms（JPEG で約 300〜770 ms、JPEG XL で約 3.9〜4.1 秒のうち）
- 下地の保持は 1024 で Rgb8 が 2,098,176 B、Rgb16（JPEG XL）が 4,196,352 B。キャッシュは直近の 1 枚だけなので、増えるのはこの 1 枚分
- base64 は 1024 で最大 636,716 B（400 では最大 97,384 B）。IPC と data URI の往復の時間は D-2 のとおり測っていない

#### 中央の領域との比較（拡大表示になるか）

既定のウィンドウ 1440×800 で、フレームモードの中央の領域（`[data-frame-stage]`、`container-type: size`）は 812×608 CSS px
（`vite dev` + Playwright（Chromium）・`e2e/stub.ts` のスタブ・`devicePixelRatio` 1 で `getBoundingClientRect()` を実測。
一時的な spec で測り、コミットしていない）。出力は全行で 4:5 の縦長なので、絵は高さで決まり 486.4×608 CSS px に置かれる。
必要な実 px の高さは dpr 1 で 608、dpr 2 で 1216。

| 長辺 | 出力の高さ（横長の写真 / 縦長の写真） | dpr 1（608 実 px） | dpr 2（1216 実 px） |
|---|---|---|---|
| 400 | 500 / 400 | 拡大（×1.22 / ×1.52） | 拡大（×2.43 / ×3.04） |
| 800 | 1000 / 800 | 拡大なし | 拡大（×1.22 / ×1.52） |
| 1024 | 1280 / 1025 | 拡大なし | 横長は拡大なし。縦長は拡大（×1.19） |

dpr 2 の縦長の写真は 1024 でも約 1216 実 px に届かない（1025）。D-1 の上限 1024 を超えるには `core` の変更が要る（本計画の非目標）。

### Task 12: 仕上げ（基準画像・WebKitGTK の目視・文書・完了条件の照合）

#### Step 1: 基準画像の撮り直し（2026-11-28）

`cd gui-frontend && CHOKIDAR_USEPOLLING=true bun run e2e` を全件通して撮り直した（202 件すべて通過・3.1 分）。
`e2e/__screenshots__/` は gitignore されていてコミットしない。撮り直す前の 15 枚を退けてから撮り直した結果、同じ名前の 15 枚が出た。
退けた 15 枚にモーダルの画像は無かったので、消した画像は無い。
15 枚: `convert-{dark,light}` / `metadata-{dark,light}` / `frame-{dark,light}` / `sort-{dark,light}` / `gallery-{dark,light}` /
`gallery-disabled-{dark,light}` / `gallery-tooltip-long` / `grid-header-1100` / `grid-header-1440`。全枚を目で見て、重なり・文字の切れ・
テーマの取り違えは見つからなかった（細かい所見は `task-12-report.md`。ギャラリーの `system` の押下表示と、振り分けの「実行内容」の
スクロール境界の 2 点だけ、UI の欠陥ではないが記録した）。

#### Step 2: WebKitGTK で見る点（利用者の目視待ち）

`make dev`（WebKitGTK）は人の目でしか判定できないので、この Task では起動していない。Chromium の結果では代えない（spec §7-4）。
下の一覧を 1 つにまとめて利用者に渡す。結果の列は、見てもらうまで **未確認（利用者の目視待ち）**。

| # | 見る点 | どうする | OK の見え方 | 結果 |
|---|---|---|---|---|
| W1 | アイコン（spec §3-4・F11） | 4 つのモードのタブ・トップバー右端・各グリッドの絵を見る。`vite dev` で `/gallery.html` を開いた部品ギャラリーの `Icon` の節も見る | 全アイコンが単色の線画で、線の太さが揃い、欠けや太り・にじみが無い。タブのアイコンと文字の縦位置が揃う | OK（利用者が Linux の WebKitGTK で目視。2026-11-30） |
| W2 | ツールチップ（spec §3-5・F12・F13） | テーマボタン・右パネルの開閉・グリッドの向きのボタンに 0.5 秒マウスを置く。Tab でフォーカスを当てる。長いプリセット名の削除ボタン（ギャラリーの `tooltip wraps a long label`）でも | ホバーは約 0.5 秒後、キーボードのフォーカスは即座に出る。OS の `title` の吹き出しが重ならない。位置はボタンの下で、画面の端では内側へ寄る。長い文は箱の中で折り返す。離れる・Esc で消える | OK（利用者が Linux の WebKitGTK で目視。2026-11-30） |
| W3 | 無効状態の色（spec §3-3・F4。`color-mix` を使っている） | 変換で出力先が未選択のまま「N 枚を変換」、情報で未許可の「保存」、ギャラリーの Button の `disabled` の全部（filled / tonal / outlined / text / danger） | 無効のボタンが有効の薄い色に見えず、色相の無い灰色。文字は読める。オンの無効のスイッチ・セグメントも灰色 | OK（利用者が Linux の WebKitGTK で目視。2026-11-30） |
| W4 | ヘッダーの畳み（spec §1-2・§7-2。コンテナクエリ） | 窓を 1100 → 1440 → 1100 と幅だけ変え（高さ 800）、変換と情報でヘッダーを見る。右パネルを畳んだ状態でも。**Task 6 の閾値は右寄せの枠（`.tools`）の幅で切っていて、余裕は 16px。この余裕が WebKitGTK の字形で足りるかは未確認**（Chromium の自然幅は上の Task 6 の表） | 1440: 変換はサイズを畳み検索欄まで 1 段、情報はサイズまで 1 段。1100: 絞り込みが 1 つのアイコンに畳まれる。ヘッダーは 1 段のまま（2 行に折れない）。部品の潰れ・右端のはみ出しが無い。検索欄に打っている途中で畳まれない | OK（利用者が Linux の WebKitGTK で目視。2026-11-30） |
| W5 | 1 枚表示のズームとストリップ（spec §2・§7-4） | グリッドの写真をダブルクリックして 1 枚表示にし、写真の上を矩形でドラッグ → クリックで解除、もう一度ドラッグして Esc。← → を押し続け、ストリップの枠をマウスのホイール・ドラッグでスクロール | 範囲が拡大され、クリックか Esc（1 回目）で解除。Esc の 2 回目で一覧に戻り、さっきの写真が見える位置にある。ストリップの現在位置の枠が追従し、スクロールがなめらか | OK（利用者が Linux の WebKitGTK で目視。2026-11-30） |
| W6 | フレームのプレビュー（spec §5-3・§6・F9） | pad にしてフレームモードへ。窓 1440×800 と、できれば倍率 200% の画面で | プレビューが中央の領域いっぱい（高さか幅が領域の内寸にほぼ一致）に出て、縮んだ小さな絵にならない。倍率 200% の縦長の写真では、生成が長辺 1024px なので少しぼやけて見えるのは仕様（Task 10 の表のとおり約 1216 実 px に届かない） | OK（利用者が Linux の WebKitGTK で目視。2026-11-30） |
| W7 | 振り分けの空の要約（spec §5-4・F15） | 受け箱が空（または未登録）の状態で振り分けモードを開く | 一覧の上の要約の行が崩れず、右端に `読み直す` が出る。要約の文は出ない（または 0 件の形）。表の枠が空のまま残る | OK（利用者が Linux の WebKitGTK で目視。2026-11-30） |
| W8 | ★と注意の色（spec §3-1・F10） | 変換の `未選択`（出力先の見出しの横）・振り分けの `上書き` と要約の上書き件数・フレームの pad の注記の左線・グリッドの★ | 注意の色（オレンジ系）が文字として読め、★は黄色。写真の横に彩度の高い広い面が無い。選択したタイルの面・サイドバーの選択行が暗いテーマで濃い青にならない | OK（利用者が Linux の WebKitGTK で目視。2026-11-30） |
| W9 | 無効になったアンカーのツールチップ（spec §3-5・D-7） | ツールチップが出ている最中に、そのボタンが無効になる操作をする（例: 変換で出力先を消して「N 枚を変換」にマウスを置いたまま条件を変える。ホバー中に押して無効になるボタン） | 無効になったボタンのツールチップが出っぱなしにならない（無効のボタンは `mouseleave` が来ないことがある） | OK（利用者が Linux の WebKitGTK で目視。2026-11-30） |
| W10 | 1100px のヘッダーの畳みのポップオーバーの開閉の感触（spec §1-2） | 窓 1100 で、畳まれた絞り込みのアイコンを押して開閉する。外を押す・Esc で閉じる | 開閉が引っかからず、位置がずれない | OK（利用者が Linux の WebKitGTK で目視。2026-11-30） |
| W11 | 長辺 1024px のフレームのプレビューの反応（spec §5-3・§6） | フレームモードでスライダーなどを素早く操作し、プレビューの更新を見る（base64 は最大で約 637 KB） | 操作に対して更新が遅れて引っかからない | OK（利用者が Linux の WebKitGTK で目視。2026-11-30） |
| W12 | 1 枚表示から Esc で戻ったときのキーボードフォーカス | 一覧で写真を選び Enter → Esc。続けて → を押す | 戻した写真のタイルにフォーカスが戻り、→ で隣へ動く | OK（利用者が Linux の WebKitGTK で目視。2026-11-30） |

#### Step 3: 文書

- 刷新 spec（`2026-08-19-gui-redesign-design.md`）: 暗室リデザイン spec §0 の表の 11 行がかかる節（§1-3・§1-7・§2・§3-1・§3-2・§3-3・§3-4・§4-1・§5-3）の見出しの直下に
  「→ 暗室リデザイン spec が置き換えた」の注記を足した（既存の記述は変えていない。9 か所。§3-1 の注記は 3 行分、§3-2 は 2 行分をまとめている）
- 出力幅の上限指定 spec §6: 「Exif フレームのプレビューは揃えない」の末尾に、長辺を 1024px に上げたことで「プレビューにはフレームが出るのに実出力では出ない」向きの
  ずれが増えることを足した。ずれを近似として許す判断は変えていない
- グリッドの絞り込み spec: 「消えた写真を『次』に復元する仕組みは作らない」に、1 枚表示の ← → の例外（暗室リデザイン spec §0・§2-1）を足した
- `docs/README.md`: 暗室リデザイン spec を「実装済み」に（WebKitGTK の目視は確認待ちと添えた）、本計画を「直近の実装計画」の先頭に足した
- リポジトリ直下の `README.md`: rail をトップバーのタブに、テーマをトップバー右端のボタン（ダーク → ライト → システム追従）に直し、
  右パネルの開閉と 1 枚表示の操作（ダブルクリック・Enter・← →・矩形ドラッグのズーム・Esc・Space）を足した。
  記述は `TopBar.svelte`・`theme.ts`・`Loupe.svelte`・`PhotoGrid.svelte` のコードと突き合わせた

#### Step 4: 完了条件の照合

凡例: テスト名は `gui-frontend/e2e/*.spec.ts` の `test(...)` の名前（逐語）、`bun:` は `gui-frontend/src` の `bun test`。
計測値は上の各 Task の実施メモから逐語で写した。**WebKitGTK でしか確かめられない点と、証拠を見つけられなかった点は、表の下の「未確認」に分けた。**

##### spec §8（F1〜F17）

| ID | 満たしたことを示すもの | 状態 |
|---|---|---|
| F1 | `frame.spec.ts`: `switching preset with edits asks first`（ダイアログ・まだ移っていない・破棄で元に戻る。前提に dirty の印の件数 1）／`save and leave keeps the edit`／`plus also asks first`／`editing preset clicked again does nothing`／`no dialog when moving between modes`／`frame-only dirty reaches set_unsaved_state`／`failed save keeps the dialog and the draft` | 確認済み |
| F2 | `convert.spec.ts`: `reason line follows the blocking condition`。`bun: blockers.test.ts` の `convertBlocker`・`sortBlocker`・`frameBlocker`（優先順を含む）。`sort.spec.ts`: `受け箱かルートが未登録なら実行できない`・`振り分けの実行中は変換を開始できない`・`変換の実行中は振り分けを開始できない` | 確認済み |
| F3 | `metadata.spec.ts`: `grant link sits in the footer at 1440×800`／`non-JPEG shows its reason`。`gridFilter.spec.ts`: `inspector footer is visible without scrolling（${width}）`。Task 6 の計測: 1100・1440 とも主ボタン 748–788（800 以下） | 確認済み |
| F4 | `gallery.spec.ts`: `disabled Button has no hue (${theme})`／`disabled segment has no hue (${theme})`（コミット `b15b78b`・`54adc98` の本文に、opacity 方式へ戻す・danger とオンの無効を外すと落ちる確認あり）。`gallery-disabled-{dark,light}.png` を目視。WebKitGTK の `color-mix` は下の未確認 W3 | 確認済み（Chromium）。WebKitGTK は未確認 |
| F5 | `gridFilter.spec.ts`: `header parts keep their natural width（${width}・${mode}${note ? "・注記あり" : ""}）`／`grid has at least two columns at default widths（${width}・${mode}）`。Task 6 の計測: 1100 の列数 2（変換・情報）、検索欄は 3 段目のアイコンに畳まれ潰れない | 確認済み（Chromium）。WebKitGTK は W4 で未確認 |
| F6 | `gridFilter.spec.ts`: `header is a single row（${width}・${mode}）`。Task 6: ヘッダー高 59px（旧ヘッダーは約 127px）、e2e の上限は 64px。コミット `bc6f24b` の本文に、2 段に折る変異で 111px になり落ちる確認あり | 確認済み（Chromium）。WebKitGTK は W4 で未確認 |
| F7 | `empty.spec.ts`: `startup shows the next step`／`empty folder`／`no match`／`loading folder is not reported as empty`／`refresh during a folder load does not leave the center blank` | 確認済み |
| F8 | `frame.spec.ts`: `pad note follows the convert mode (F8)`（crop で注記が出て `Pad にする` で消える、pad で出ない）。`frame-{dark,light}.png` を目視 | 確認済み |
| F9 | 表示側: `frame.spec.ts` の `preview fills the center at ${viewport.width}x${viewport.height}`（前提に領域幅 > 500）。生成側: Task 10 の計測（長辺 1024 の 2 回目は全写真・全回で 19.6〜24.7 ms、基準 150 ms 内）。dpr 2 の縦長の写真は 1025 実 px で約 1216 に届かない（Task 10 の表）。WebKitGTK は W6 | 確認済み（Chromium・Rust 側）。拡大表示の解消は dpr 1 と dpr 2 の横長まで。dpr 2 の縦長は届かないと記録済み |
| F10 | `bun: contrast.test.ts` の `広い選択面は彩度を落とす（spec §3-1 / F10）`（selection の chroma が primary-container の半分以下。ライト・ダーク）。`convert-dark.png`・`metadata-dark.png`・`frame-dark.png` で選択面が無彩色寄りであることを目視 | 確認済み（Chromium）。WebKitGTK の見た目は W8 で未確認 |
| F11 | `gallery.spec.ts`: `すべての節が描画される`。`gallery-{dark,light}.png` の `Icon` の節で 30 個を目視（欠け・太さの不揃いなし）。WebKitGTK は W1 | 確認済み（Chromium の目視）。WebKitGTK は未確認 |
| F12 | `theme.spec.ts`: `既定はダークで、ボタンで ライト → システム → ダーク と巡る`（ボタンの `aria-label` が `テーマ: ダーク` などで現在値を言う）／`topbar labels are not squashed（テーマの 3 状態それぞれ）`。`bun: theme.test.ts` の `themeHint`。ツールチップ自体は `gallery.spec.ts`: `tooltip appears on hover and keyboard focus`（テーマボタンでのツールチップの表示は e2e で見ていない） | 確認済み（Chromium）。ツールチップの WebKitGTK は W2 で未確認 |
| F13 | `gallery.spec.ts`: `tooltip appears on hover and keyboard focus`／`tooltip is removed with its anchor`／`tooltip wraps a long label inside its box`。アイコンは F11 の目視。WebKitGTK は W2 | 確認済み（Chromium）。WebKitGTK は未確認 |
| F14 | `frame.spec.ts`: `rename via the pencil button (F14)`／`double click still renames` | 確認済み |
| F15 | `sort.spec.ts`: `表示名が同じ写真が 2 枚あっても、一覧と結果に 2 行ずつ出る`／`header summarizes the plan`／`要約が枚数・フォルダー数・上書き数を出す`。`bun: sortLabels.test.ts` の `listSummary`。`sort-{dark,light}.png` を目視 | 確認済み（Chromium）。見た目の WebKitGTK は W7 で未確認 |
| F16 | `empty.spec.ts`: `metadata without a picked photo shows the panel's empty state`／`metadata.spec.ts`: `写真が未選択のときは空の案内だけで、フッターは出ない` | 確認済み |
| F17 | `errors.spec.ts`: `変換と振り分けの進捗の購読の失敗は、別の文のトーストで 1 件ずつ出る` | 確認済み |

##### spec §7-2（レイアウトの合格条件。1100×800 と 1440×800・既定のカラム幅）

| 項目 | 満たしたことを示すもの | 状態 |
|---|---|---|
| 1. 各部品の実幅が自然幅を下回らない | `gridFilter.spec.ts`: `header parts keep their natural width（${width}・${mode}${note ? "・注記あり" : ""}）`。Task 6 の計測（修正 1 の表。例: 1100・2 枚選択・2 枚非表示・1/20 で selected 152/152、count 46.4/46、1440 で sort 132/132・rating 202/202）。1100 / 1440 × 明暗のスクリーンショットを目視（Task 6） | 確認済み（Chromium） |
| 2. グリッドが 2 列以上 | `gridFilter.spec.ts`: `grid has at least two columns at default widths（${width}・${mode}）`。Task 6: 1100 の列数 2、1440 は 5（右を畳んだとき） | 確認済み |
| 3. フッターが 800px で見える | `gridFilter.spec.ts`: `inspector footer is visible without scrolling（${width}）`。Task 6: 1100 の変換・情報（情報の「保存して次の写真へ」は 700–740）、1100・1440 のフレーム・振り分けで主ボタン 748–788 | 確認済み |
| スクリーンショットで目視 | `grid-header-1100.png`・`grid-header-1440.png`（`gridFilter.spec.ts`: `スクリーンショットを残す（px を並べただけでは破綻が見えない）`）と、Task 6 の目視。今回の撮り直しでも見た | 確認済み |

##### spec §7-2b（1 枚表示とストリップの重さ。各 3 回の中央値）

| 項目 | 計測値（コピー） | 状態 |
|---|---|---|
| 3,000 枚・1 枚表示で → を押し続ける（`scroll.spec.ts`: `3,000 枚・1 枚表示で → を押し続けたとき（spec §7-2b）`） | 単体（1 回目）中央値 p95 16.799999999999272 ms・32ms 超 0／全件 e2e の中 中央値 16.799999999999272・0／単体（2 回目）中央値 16.700000000000728・0。単体 1 回目の 2 回目にだけ 359 フレーム中 1 が 32ms 超（0.002785515320334262）。検査は中央値が 0 であることを見る | 確認済み（Chromium。合格条件 0 を満たす） |
| 3,000 枚・フレームで見本ストリップを端から端まで（`scroll.spec.ts`: `3,000 枚・フレームモードで見本ストリップを端から端までスクロールしたとき（spec §7-2b）`） | scroll.spec だけ 中央値 p95 16.799999999999272・0／全件 e2e の中 中央値 16.799999999999272・0。この回の 1 枚表示の再計測は 16.7 / 16.8 / 16.7、0 | 確認済み（Chromium）。仮想化は入れていない |

注: この 2 つは Chromium・`vite dev`・スタブで、通り過ぎる枠は画像なしの枠（DOM の数と配置の負荷）を測っている（Task 9 の注記）。WebKitGTK のスクロールは W5。

##### spec §7-3（追加・書き換える e2e）

| 項目 | テスト | 状態 |
|---|---|---|
| F1（＋でも。前提に編集前の値と dirty の印） | F1 の行のとおり | 確認済み |
| F2・F3（文言とリンクが条件で出る・消えて押せる） | `convert.spec.ts`: `reason line follows the blocking condition`、`metadata.spec.ts`: `grant link sits in the footer at 1440×800`・`non-JPEG shows its reason`・`承認すると保存でき、値がファイルに残る` | 確認済み |
| §2: Enter / ダブルクリックで 1 枚、Esc で戻って末尾近くの写真が可視範囲に入る、← → で送る、情報の ← → で未保存ガード、ズーム中の Esc はズーム解除が先 | `loupe.spec.ts`: `enter and double-click open, Esc returns and reveals the photo`（2994 枚目・前提に「可視範囲の外」）／`zoom first, then exit`／`arrow keys in info go through the unsaved guard`／`Enter, Esc, then an arrow moves the grid focus (focus returns to the tile)`（最終レビューで追加）。`grid.spec.ts`: `Space は選択、Enter は 1 枚表示（spec §2）`／`1 枚表示は ← → で送れ、Esc で一覧へ戻る`／`1 枚表示の矩形ドラッグで拡大し、クリックで解除する` | 確認済み |
| §2-3: ヘッダーの検索欄・`一覧 \| 1 枚`・評価・カラム幅のハンドル・インスペクターのボタンとテキスト入力で ← → Space Esc は写真を動かさない。ガードのダイアログを Esc で閉じても 1 枚表示のまま | `loupe.spec.ts`: `keys outside the loupe body do not move the photo`（検索欄・右パネルの幅・撮影情報のボタン・評価・タイトルの各所で 4 キー、前提に本体で送れること・評価が 5 → 4）／`Space toggles selection only from the loupe body (convert)`／`Esc closes the guard dialog only` | 確認済み |
| §2-1: 「未評価だけ」で絞り込み → ★を付けて保存 → 1 枚表示のまま「絞り込みの外」・フォーカスは本体・→ で次の未評価へ | `loupe.spec.ts`: `rating a filtered-out photo keeps the loupe`／`loupe keeps showing a photo filtered out by search` | 未確認（テスト名による。本文の中身をこの Task で読み直してはいない）→ **未確認（テスト名だけが根拠）** |
| §2-1: 変換で A → 情報で B → 変換で C → 情報で C が出る。`変換モードのクリックは editingPath を動かさない` の置き換え | `metadata.spec.ts`: `entering info follows the last touched photo`（前提に B が出ていること）。旧い検査の名前は `e2e/` に残っていない（`grep` で 0 件） | 確認済み |
| §5-3: 保存して移動が失敗するとダイアログと下書きが残る／フォルダーを変えると見本写真が外れる | `frame.spec.ts`: `failed save keeps the dialog and the draft`／`changing folder drops the sample` | 確認済み |
| F8 | `frame.spec.ts`: `pad note follows the convert mode (F8)` | 確認済み |
| §3-1: 保存値が無ければダーク、保存値があればそれが勝つ | `theme.spec.ts`: `既定はダークで、ボタンで ライト → システム → ダーク と巡る`／`§3-1: 保存値があればそれが勝つ`。`bun: theme.test.ts`: `未保存（null）はダーク（spec §3-1）` | 確認済み |
| 既存の「全画面プレビュー」系の検査を 1 枚表示に読み替え、強さを落とさない | `grid.spec.ts`・`loupe.spec.ts` の 1 枚表示の検査（`1 枚表示を連打で送っても、フル画像は止まった先の写真だけ取りに行く` ほか）が通っている。**検査の強さが落ちていないかを、旧い検査と 1 件ずつ突き合わせることはこの Task でしていない** | 読み替えの存在は確認済み。強さの同等性は未確認 |
| 基準画像を撮り直す（`data-theme` を明示） | 上の Step 1（15 枚・全枚を目視） | 確認済み |
| 消える状態の「出ないこと」は欠陥を戻して落ちることを確かめる | コミット本文に変異の記録があるもの: `271a8d9`（ツールチップ。destroy の hide を外すと落ちる）、`b070d17`（折り返し）、`56d848f`（v2 キー・開閉ボタン・ラベル）、`298bd7d`、`bc6f24b`、`249a4ee`、`b15b78b`、`54adc98`。**上の一覧に無い検査（1 枚表示・フレームの未保存ガード・購読の失敗など）の変異の記録は、この Task で探した範囲では見つからなかった** | 一部確認済み。残りは未確認 |

##### spec §7-4（WebKitGTK）

W1〜W12 のすべてが **未確認（利用者の目視待ち）**（実装時点。2026-11-30 に利用者が Linux の WebKitGTK で目視して全項目 OK。下の「利用者の目視の結果」）。spec §7-4 の 4 項目との対応: アイコン・ツールチップ・無効状態の色 = W1・W2・W3、ヘッダーのコンテナクエリ = W4、
1 枚表示のズームとストリップのスクロール = W5、フレームのプレビュー = W6。W7・W8 は spec §5-4・§3-1 の見た目を足した。

##### 未確認（まとめ）

- **WebKitGTK での目視の全項目**（W1〜W8）。`make dev` を起動していない
- ヘッダーの畳みの閾値の余裕（16px）が WebKitGTK の字形で足りるか（Task 6 の計測は Chromium のみ）
- dpr 2 の縦長の写真でのフレームのプレビューの精細さ（生成は長辺 1024 まで。`core` の変更が要るので本計画では上げない）
- 1 枚表示・フレーム未保存ガードなど、変異（欠陥を戻して落ちること）の記録がコミット本文に見つからなかった検査
- 「全画面プレビュー」系の検査を 1 枚表示に読み替えたときに強さが落ちていないか（旧い検査との突き合わせ）
- `loupe toggle is disabled without a photo` の後半（Task 7 の記録のとおり、UI から状態を作れないため e2e で見ていない）

##### 件数（Step 5）

- F1〜F17: 17 件のうち、WebKitGTK に依存する部分が無く確認済み 8 件（F1・F2・F3・F7・F8・F14・F16・F17）。Chromium・Rust 側は確認済みだが WebKitGTK の見た目が未確認の一部確認が 9 件（F4=W3・F5=W4・F6=W4・F9=W6・F10=W8・F11=W1・F12=W2・F13=W2・F15=W7）。F9 は dpr 2 の縦長の拡大表示が残ると記録
- §7-2: 4 件（3 条件＋目視）すべて Chromium のみの確認（WebKitGTK のヘッダーの畳みは W4 で未確認）
- §7-2b: 2 件とも Chromium のみの確認（WebKitGTK のスクロールは W5 で未確認）
- §7-3: 12 行のうち確認済み 9、一部確認済み 1（変異の記録）、未確認 2（§2-1 未評価絞り込みの行はテスト名だけが根拠。「全画面プレビュー」系の読み替えは強さの同等性が未確認）
- §7-4: 4 項目すべて未確認（W1〜W8）
- `make check`: exit 0（Rust 620 件通過・10 件 ignored、`bun test` 266 件通過・0 件失敗）
- e2e 全件: 202 件通過（3.1 分、`CHOKIDAR_USEPOLLING=true bun run e2e`）。最終レビューの修正後の件数は下の「最終レビューの修正」

##### 利用者の目視の結果（2026-11-30）

利用者が Linux の WebKitGTK（`make dev`）で W1〜W12 を見て、全項目 OK と回答した（上の表の結果の列に記入）。項目ごとの所見は受け取っていない。
これにより、上の「未確認（まとめ）」の 1・2 項目目（WebKitGTK の目視・畳みの閾値の余裕）と、件数の「WebKitGTK は未確認」の部分は、利用者の目視で確認済みになった。
Windows・macOS の WebView2 / WKWebView では見ていない。残りの未確認（dpr 2 の縦長の精細さ・変異の記録・読み替えの強さ・`loupe toggle` の後半）は変わらない。

#### 最終レビューの修正

全体レビューの指摘への修正（コード: `fix(gui-frontend)`）。

1. 1 枚表示から Esc（・本体にフォーカスがある間の `一覧` 切替）で戻るとフォーカスが `body` に落ちていた（旧 PhotoViewer の focusTrap が戻していたものの退行）。
   `PhotoGrid.svelte` の reveal の `tick().then` の中で、reveal の後にもう一度 `tick()` を待ち、`document.activeElement` が `body`（か無し）のときだけ roving tabindex のタイルへ `focus({ preventScroll: true })` する。他の要素が持っているなら奪わない。
   e2e: `loupe.spec.ts` の `Enter, Esc, then an arrow moves the grid focus (focus returns to the tile)`（前提: Esc の前にフォーカスが 1 枚表示の中。戻った後にタイルが `toBeFocused`、→ で隣へ）。修正を外すと落ちることを確認した。
2. フォルダーの読み込みが失敗すると、トーストが消えた後も `このフォルダーには写真がありません` が出続けていた。`App.svelte` に `loadFailed` を足し（次の読み込みの開始で下ろす）、`CenterEmpty` に `フォルダーを開けませんでした` を出す。
   e2e: `errors.spec.ts` の `フォルダーを開けなかったら、0 枚とは言わず開けなかったと出し続ける`（`stub.ts` に `failList` を追加。前提: 失敗のトーストが出ている）。修正を外すと落ちることを確認した。
3. 暗室リデザイン spec の状態の行を「実装済み」に直した（`docs/README.md` と揃えた）。
4. `PresetList.svelte` の未保存の印 `●` の `title` を `use:tooltip` に替えた（D-7）。`aria-label="未保存"` はそのままなので `frame.spec.ts` の `getByRole("img", { name: "未保存" })` の検査は同じ強さで通る。
5. このメモ: W9〜W12 を WebKitGTK の一覧に足し、照合表の数え方を直した（WebKitGTK の部分が未確認の行は一部確認、テスト名だけが根拠の行は未確認として数える）。

修正後: `make check` exit 0（`bun test` 266 件通過）、e2e 全件 204 件通過（202 件 ＋ 追加 2 件、2.9 分）。
