# 全体レビュー 修正記録（2026-11-11）

対象: `cf70c98`（main。JPEG 書き出しのメモリ削減のマージ後）をリポジトリ全体で点検した結果。
作業ブランチは `fix/repo-review-findings`。行番号は `cf70c98` 時点の目安なので、着手前に該当箇所を確かめること。

点検はコードを読んで確かめたもので、実行で再現したものではない。点検時点で `make check` は通り、
`CLAUDE.md` の不変条件の違反は見つからなかった。

## 直したもの

| 指摘 | 直し方 | コミット |
|---|---|---|
| カスタム model map が壊れていると半分だけ適用される | 全件を検証してから反映する | `1a2dacc` |
| AVIF の `irot` / `imir` の個数に上限がない | 各 1 個を超えるファイルを読まない | `1a2dacc` |
| 識別子が未知で読めない UserComment が保存で消える | コメント欄が空の保存では残す | `1a2dacc` |
| `max_size_mb` のバイト換算が溢れる | `max_bytes()` に一本化 | `1a2dacc` |
| ファイルを触る同期コマンド 4 つがメインスレッドで I/O | `#[tauri::command(async)]` | `1a2dacc` |
| 読み込みに失敗したフォルダーを再試行できない | もう一度押すと読み直す。`toggleNode` は削除 | `1a2dacc` |
| 変換後に一覧が更新されない | 結果を閉じたら読み直し、消えた写真を選択から外す | `1a2dacc` |
| フォルダー切替中に旧一覧が残る | 応答を待たずに一覧を空にする | `1a2dacc` |
| 変換完了後に届いた進捗イベントで進捗ダイアログが残りうる | 変換中だけ進捗を受ける | `1a2dacc` |
| フレームプレビューに古い応答が入りうる | 最新の依頼の応答だけを入れる | `1a2dacc` |
| 他アプリの除外（`xmp:Rating="-1"`）が★なしの保存で消える | ★なしの保存では残す（規則はメタデータ編集 spec の「レーティングの値変換」） | `6cd165e` |

あわせて、食い違っていたコメント 4 か所と、検査になっていなかったテスト 3 件を直した（`1a2dacc` の本文）。

## 残っているもの（未着手）

どれも仕様か見た目の判断が要るため、直していない。

### 判断が要るバグ

- **壊れたプリセットが黙って消える** — `core/src/exif_frame/preset.rs:23-27`。
  `ExifFrameConfig` は全フィールド必須で、読み込み失敗は握りつぶされる。手編集で 1 項目欠けると一覧から消え、
  CLI は「Preset not found, using default」と誤った原因を出す。実害は原因が分からないことだけ。
  直すと `list_presets` の返り値に警告が要り、DTO 契約と GUI の表示が変わる
- **フォルダーツリーを折りたためない** — `gui-frontend/src/lib/browser/FolderTree.svelte`。
  再試行だけ直した。折りたたむ操作を「選択中のフォルダーの再クリック」にするか「開閉用の矢印を別に置く」にするかで操作が変わる
- **Exif バーの縦位置** — `core/src/exif_frame/mod.rs:492-494`。1 段目か 2 段目が空でも 2 行ぶんの高さで中央寄せするため、
  残った 1 行が上下にずれる。出力の見た目が変わる
- **プリセット名の衝突** — `preset.rs:70-80`。`"my preset"` と `"my_preset"` は同じファイル名になり、後から保存したほうが黙って上書きする
- **カスタムフォントの再読み込み** — `core/src/exif_frame/text.rs:19-22`。`font_path` 指定時は画像 1 枚ごとに読み直してパースする（同梱フォントだけキャッシュされる）
- **fill byte 付き JPEG の誤拒否** — `core/src/metadata/atomic.rs:39-48,81`。SOS の前に `FF` が並ぶ JPEG は
  「画素データが変化した」という誤った理由で保存を拒否される。元ファイルは無傷
- **理由のない握りつぶし** — `atomic.rs:109` の `set_permissions` の失敗

### 消せるコード（挙動は変わらない）

- 到達しない分岐: `core/src/exif_frame/layout.rs:188-200` の `MAX_SHRINK_RATIO` 判定（コメント自身が到達しないと書いている）、
  `gui-frontend/src/lib/browser/gridMetrics.ts:82-93` の「行高 ≤ 0」（行高は常に 26 以上。`gridMetrics.test.ts:160-167` もこの分岐を通っていない）
- 呼び出し元がないもの: `MemoryBudget::limit()`、`theme.svelte.ts` の `resolved`、`grants.svelte.ts` の `roots`、
  `frameDraft.svelte.ts` の `renamedFrom`、`PhotoGrid.svelte` の `GRID_GAP` の import、
  CSS トークン 2 個（`surface-container-lowest`、`easing-emphasized-decelerate`）
- 1 行の包み: `decode::jxl_raw_exif`（呼び出しは 1 箇所）
- 同じ事実の二重定義: JXL コンテナ署名（`decode/mod.rs:86` と `jxl.rs:15`）、フォント拡張子の判定（`gui/src/commands.rs:697` と `security.rs:152`）、
  JPEG 拡張子の判定（`core/src/metadata/mod.rs:269` と `gui/src/security.rs:191`）、プリセット名 `"default"`（`presets.svelte.ts:11,18` と `frameDraft.svelte.ts:5`）

jpeg crate の未使用機能（progressive、他の色型など）は、JPEG 書き出しのメモリ削減の計画 D-1 で残すと決めたので候補にしない。

## 未確認

- 進捗イベントとプレビューの競合の修正は到着順に依存するため、再現も検査もしていない
- 同期コマンドの変更は、応答しないドライブでの実機確認をしていない
- UserComment の修正は単体テストだけで、JIS コメントを持つ実写真での保存は試していない
- 除外の修正は、Lightroom で除外した実写真での保存と、保存後に Lightroom で除外のままかを試していない
- 点検でサブエージェントが挙げたが、コードで確かめていない指摘:
  64KB 超の Exif で little_exif が長さを切り詰める、MPF 付き JPEG でオフセットがずれる、XMP の CDATA が読めない、
  保存中に他アプリが同じファイルを書き換えた場合の上書き、`list_images` が symlink 先のヘッダーを読む、
  読み込み失敗後の空フォームから保存できる、プレビュー送りと未保存ガードの食い違い
- 点検の範囲外: Windows 固有の挙動（パス形式、`list_drives`）、各コンポーネントの CSS 本体、`Gallery.svelte`、e2e の一部、`core/tests/` の大半
