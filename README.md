# Picture Tool

Instagram投稿用の画像一括変換ツール。写真を4:5アスペクト比に変換し、ファイルサイズを制限します。CLI/GUIの2つのインターフェースを提供。

## 機能

- **4:5アスペクト比変換** — クロップ / パディング / サイズのみの3モード
- **ファイルサイズ制限** — 品質を自動調整して指定サイズ以下に圧縮
- **Exifフレーム** — 余白にカメラ・レンズ・撮影パラメータとメーカーロゴを描画（**padモード限定**）
- **並列処理** — rayonによる高速バッチ処理
- **GUIアプリ** — フォルダー参照 → 写真選択 → プレビュー → 変換の一連のフロー
- **メタデータ編集** — JPEG と JPEG XL のタイトル・コメント・★を GUI から読み書き（元ファイルへ保存）。器（コンテナ）を持たない JPEG XL や JPEG から可逆変換した JPEG XL など、書き込めない形もある
- **検索・並び替え** — グリッドをファイル名で絞り込み、名前 / 更新日 / 作成日で並べ替え
- **元ファイル削除オプション** — 変換完了後に元ファイルを自動削除可能
- **色とメタデータを保つ書き出し** — 出力は sRGB の ICC プロファイルと Exif（位置情報・シリアル番号・所有者名・作者名は除く）を持つ
- **対応フォーマット** — JPEG, PNG, WebP, JPEG XL, AVIF（出力は常にJPEG。メタデータ編集は JPEG と JPEG XL のみ）

## セットアップ

### 前提条件

- [Rust](https://rustup.rs/) 1.90以降（AVIF のコンテナ解析クレート `avif-parse` の要件）
- [libdav1d](https://code.videolan.org/videolan/dav1d) 1.3以降（AVIF の AV1 デコーダ。C 製）。入手方法は OS で異なる
  - Linux: システムの libdav1d の開発パッケージを動的リンクする。Fedora は `sudo dnf install libdav1d-devel`、
    Ubuntu は 24.04 以降で `sudo apt install libdav1d-dev`（Debian 12 の dav1d は 1.0 で要件を満たさない）
  - Windows: dav1d を git clone して meson / ninja で静的ビルドする（下の「Windows での AVIF デコーダのビルド」）
  - macOS: `brew install dav1d`（動的リンク。**未検証**）
- [NASM](https://nasm.us/)（**Windows のみ**。libdav1d を内部ビルドするときにアセンブリのビルドで使う。Linux / macOS はシステムの libdav1d を動的リンクするので不要）
  - Windows: `winget install NASM.NASM`（インストーラは PATH を通さないので、`nasm.exe` のあるフォルダーを PATH に追加する）
- [Bun](https://bun.sh/)（フロントエンドビルド用）
- Tauri v2の[システム依存](https://v2.tauri.app/start/prerequisites/)（GUI使用時）

#### Windows での AVIF デコーダのビルド

Windows では、`dav1d-sys` クレートが libdav1d を内部でビルドします。dav1d を git clone し、meson と ninja で静的ライブラリにします。
この手順は Windows 11 の実機で確かめました（2026-11-07。`make release` と `jxl_avif_input` が通ることを確認）。
Developer Command Prompt で開く必要はありません。meson が MSVC を自分で見つけます。
ビルドには次が要ります。

- meson、ninja、git、NASM（上記）、C コンパイラ（MSVC）
  - meson と ninja の導入例: `uv tool install meson` と `uv tool install ninja`（`pip install meson ninja` でもよい）
- **pkg-config の実行ファイル**。内部ビルドの最後で pkg-config を呼ぶためです。Windows の標準環境には無いので、別途導入します
  - 例: `winget install bloodrock.pkg-config-lite`。PATH は新しいシェルから有効になります
- **ビルド時のネットワーク接続**（`code.videolan.org` から dav1d を取得する）

内部ビルドには環境変数 `SYSTEM_DEPS_DAV1D_BUILD_INTERNAL=always` が要ります。
`make`（`make release` など）は Windows ではこれを自動で設定します。
`cargo` を直接実行するときは、**ビルドのたびに**ビルドするシェルで設定します。
PowerShell の例:

```powershell
$env:SYSTEM_DEPS_DAV1D_BUILD_INTERNAL = "always"
cargo build --release
```

`.cargo/config.toml` の `[env]` には置きません。`[env]` は OS で分岐できず、Linux の動的リンクと両立しないためです。

`dav1d-sys` の build.rs が panic して `The pkg-config command could not be found` と出たときは、まず次の 2 つを確かめてください。
環境変数が設定されていない（この場合はシステムの dav1d を探しに行く）か、pkg-config が PATH に無いかのどちらかです。

CI（`windows-2022`）で分かった注意点（2026-11-30）:
- **Visual Studio 2026（MSVC 14.52）では dav1d 1.5.4 がビルドできない**（`include/compat/msvc/stdatomic.h` が
  `'__has_include_next' is not defined` で止まる）。Visual Studio 2022 の MSVC を使う
- PATH に MinGW の gcc があると meson がそれを選び、Rust（MSVC）とのリンクで `___chkstk_ms` などが未解決になる。
  そのときは MSVC の開発者環境で `CC=cl` を設定してビルドする（CI はこの形）

ビルドが「pkg-config が dav1d を見つけない」という趣旨のエラーで止まったときは、その表示を信用せず、
**ビルドログを遡って git や meson の失敗を探してください**。`dav1d-sys` のビルドスクリプトは外部コマンドの
終了コードを見ないため、git clone や meson が失敗しても先へ進み、最後にこの見当違いのエラーで止まります。

### インストール

```bash
make install   # フロントエンド依存のインストール
make build     # CLI + GUI ビルド
```

## 使い方

### CLI

```bash
# 基本（4:5にクロップ）
cargo run -p picture-tool -- -i ./photos -o ./output

# パディングモード（黒背景）
cargo run -p picture-tool -- -i ./photos -o ./output -m pad -b black

# サイズ制限のみ（アスペクト比変更なし）
cargo run -p picture-tool -- -i ./photos -o ./output -m quality

# 変換後に元ファイルを削除
cargo run -p picture-tool -- -i ./photos -o ./output --delete-originals

# 品質とサイズ上限を指定
cargo run -p picture-tool -- -i ./photos -o ./output -q 95 --max-size 10

# 出力の画素数を抑える（4:5 キャンバスの幅を 1080px 以下に。crop / pad のみ）
cargo run -p picture-tool -- -i ./photos -o ./output -m pad --max-width 1080

# Exifフレームを付ける（pad モード限定。他モードでは警告を出して無視される）
cargo run -p picture-tool -- -i ./photos -o ./output -m pad -e

# プリセットを指定して Exifフレーム（`~/.config/picture-tool/presets/` に保存した名前）
cargo run -p picture-tool -- -i ./photos -o ./output -m pad -e -p 散歩用

# 表示項目や配置を細かく指定する（後述）
cargo run -p picture-tool -- -i ./photos -o ./output -m pad -e --preset-file ./my-frame.json
```

#### 撮影日での振り分け（`sort`）

受け箱の JPEG XL を、撮影日の `yymmdd` フォルダー（ルートの下）へ移します。JPEG XL と同名の JPEG があればそれを使い、
無ければ配布用の JPEG（フル解像度）を作って `jpeg/` に置きます。撮影日が読めない写真などは受け箱に残します。

```bash
# 計画だけを表示する（何も書かない）
picture-tool sort --inbox ./inbox --root ./photos --dry-run

# 実行する（行き先に同名があれば残す）
picture-tool sort --inbox ./inbox --root ./photos

# 同名があれば上書きする（古い版は OS のゴミ箱へ送る）。5 時前の撮影は前日に入れる
picture-tool sort --inbox ./inbox --root ./photos --overwrite --cutoff-hour 5
```

| オプション | デフォルト | 説明 |
|-----------|-----------|------|
| `--inbox` | (必須) | 受け箱 |
| `--root` | (必須) | 振り分け先のルート |
| `--cutoff-hour` | `4` | この時刻（時, 0-23）より前の撮影は前日のフォルダーへ入れる |
| `--quality` | `90` | 配布用 JPEG の品質 (1-100) |
| `--overwrite` | `false` | 同名があれば上書きする。なしなら、上書きになる写真は受け箱に残す |
| `--dry-run` | `false` | 計画（タブ区切り: 名前・撮影日時・行き先・`move` か `generate`・状態）を stdout に出して終わる |

移った写真は stdout、受け箱に残った写真と理由・警告は stderr に出ます。

計画の「状態」に出るもの（2 つ以上なら `, ` 区切り）: `overwrite`、`drops rating/title/comment`（行き先の古い版にだけ
★・タイトル・コメントが付いていて、上書きすると外れる）、`older paired jpeg`（対の JPEG の書き出しが JPEG XL より 1 時間を超えて前。
前の書き出しの残りかもしれない。写真の中の書き出しの日時で比べ、どちらかに無ければ出さない）、または受け箱に残す理由。

- 受け箱から消すのは、行き先へのコピーを確かめて書き込みを済ませた後だけです。失敗したときは受け箱か行き先のどちらかに写真が残ります
- 振り分けの間にほかのアプリ（LrC など）が受け箱の写真を書き直したら、新しいほうは消さずに受け箱に残します
- 途中で切れた JPEG XL は、対の JPEG があっても受け箱に残します
- 対になる JPEG XL の無い JPEG は動かさず、名前を stderr に出します（終了コードには数えません）
- 行き先に同名があって上書きするとき、古い JPEG XL と JPEG は OS のゴミ箱へ送ります。ゴミ箱へ送れない場所（ネットワークドライブなど）では上書きせず、受け箱に残します
- 対の JPEG は、拡張子を除いた名前が同じものです。あればそのまま `jpeg/` へ移し、ツールは JPEG を作りません。候補が 2 つ以上あれば受け箱に残します
- HDR（PQ / HLG）の JPEG XL は、対の JPEG が無ければ変換せず受け箱に残します（理由を表示します）。対の JPEG があれば移します
- 元の JPEG XL の Exif（位置情報・シリアル番号を含む）と XMP は、作った JPEG に写します。**共有する前に、位置情報を残してよいか確かめてください**
- Linux では、ファイルがホームと別のボリューム（`/tmp` など）にあると、ゴミ箱はそのボリュームの `.Trash-<uid>` になります

### GUI

```bash
make dev
```

デスクトップアプリが起動します。上部のトップバーのタブで4つのモードを切り替えます：

| モード | 左 | 中央 | 右 |
|---|---|---|---|
| **変換** | フォルダーツリー | 写真グリッド | 変換設定・実行 |
| **情報** | フォルダーツリー | 写真グリッド | メタデータ（タイトル・コメント・★） |
| **フレーム** | プリセット一覧 | フレームのプレビュー | フレーム設定 |
| **振り分け** | 受け箱の JPEG XL の一覧（撮影日時・行き先・状態） | | 受け箱・ルート・区切り時刻・JPEG 品質、実行 |

- **テーマ** — トップバー右端のボタンを押すたびに ダーク → ライト → システム追従 の順で切り替わります
  （初回はダーク）。システム追従は、アプリを起動したまま OS のテーマを変えても追従します
- **右パネルの開閉** — 変換・情報モードでは、トップバー右端のボタンで右パネルを畳めます。
  フレーム・振り分けでは畳めません
- **1 枚表示** — 変換・情報モードで、グリッドの写真をダブルクリックするか、グリッドで写真にフォーカスして Enter を押すと、
  同じ場所に 1 枚で表示されます（ヘッダーの `一覧 | 1 枚` でも切り替えられます）。
  ← → で前後の写真へ送り、写真の上をドラッグするとその範囲を拡大します（クリックか Esc で拡大を解除）。
  Esc（拡大中でなければ）で一覧へ戻ります。下のフィルムストリップからも写真を選べます。
  変換モードでは Space で選択を切り替えます。拡大した範囲は、原寸の写真から取り直して表示します
- **まとめて選ぶ** — 変換モードでは、Shift を押しながらクリック（か Space）すると、最後に触った写真から
  そこまでを選びます。Ctrl+A か、右パネルの「表示中の N 枚を選ぶ」で、絞り込みで見えている写真をすべて選びます
  （前に変換した `_processed.jpg`・`_processed_N.jpg` は除きます）。
  選択はフォルダーごとに覚え、戻ると復元します（アプリを閉じるまで。変換されるのは開いているフォルダーの分だけ）
- **変換の結果** — 結果には出力先と、消した元ファイルの枚数が出ます。「出力先を開く」で OS のファイルマネージャーを開きます。
  同じ名前があって別名（`_processed_1.jpg` など）にした写真と、色がずれた写真の対の JPEG も出ます。同じ警告は 1 行にまとまります。
  閉じると、済んだ写真は選択から外れ、失敗と未処理だけが残ります（もう一度押すと、残りだけを変換します）
- **変換の設定** — 変換モード・背景色・品質・最大サイズ・出力幅・フレームの有無とプリセット・出力先は、次の起動でも使います。
  「元ファイルを削除」だけは、起動のたびにオフへ戻ります
- **一覧の読み直し** — ほかのアプリで書き出してからこのアプリの窓に戻ると、開いているフォルダーを自動で読み直します
- **キーボード** — グリッドは矢印・PageUp / PageDown・Home / End で動きます。フォルダーツリーは ↑ ↓ で動き、
  → で開き ← で閉じます
- **検索と並び替え** — グリッド上部の検索欄でファイル名を絞り込み（大文字小文字は区別しません）、
  並び順は 名前 / 更新日 / 作成日 を昇順・降順で選べます。
  名前順では、続いた数字を 1 つの数として比べます（IMG_2 は IMG_10 より前）。
  `.` で始まる名前のファイル（Mac が外付けに作る `._…` など）は、写真として扱いません（CLI も同じ）。
  **絞り込んでも選択は解除されません** ── 隠れた選択は「N 枚選択中（M 枚は非表示）」として
  枚数が出ます。変換されるのは隠れている分も含めた N 枚です。
  作成日は取得できないファイルシステムがあり、その写真は並び順の末尾に置かれます
- **メタデータ編集** — 情報モードで書き込むと**元の写真ファイルを更新します**。
  フォルダーごとに1度だけ OS のダイアログで許可を求めます（許可はアプリを閉じると消えます）。
  画素は再エンコードされず、メタデータの領域だけが差し替わります

### CLIオプション一覧

| オプション | 短縮 | デフォルト | 説明 |
|-----------|------|-----------|------|
| `--input` | `-i` | (必須) | 入力フォルダーパス。変換するのは直下の写真だけ |
| `--recursive` | `-r` | `false` | サブフォルダーの写真も変換する（`--delete-originals` の削除も及ぶ）。**以前のバージョンは指定しなくてもサブフォルダーまで変換していた** |
| `--output` | `-o` | `./` | 出力フォルダー（自動作成） |
| `--mode` | `-m` | `crop` | `crop`, `pad`, `quality` |
| `--bg-color` | `-b` | `white` | `white`, `black`。pad の余白と、透過部分の塗りに使う |
| `--quality` | `-q` | `90` | 初期JPEG品質 (1-100)。目盛りは Lightroom Classic の書き出し品質に近く、品質 20 が LrC の 20% と同じ量子化テーブルになる。**以前のバージョンで保存した設定値は数値のまま引き継がれ、同じ数値でも画質とサイズが変わる** |
| `--max-size` | | `8` | 最大ファイルサイズ (MB, 1-1024) |
| `--max-width` | | (無制限) | 出力4:5キャンバスの幅の上限 (px, 4-20000)。`crop` / `pad` 限定 |
| `--delete-originals` | | `false` | 変換後に元ファイルを削除。頼んだとおりに作れなかった写真の元は残す（下の「出力」） |
| `--exif-frame` | `-e` | `false` | Exifフレームを付加（`--mode pad` 限定） |
| `--preset` | `-p` | `default` | 使用するプリセット名。無い名前なら、変換を始めずに使える名前を並べて終わる |
| `--preset-file` | | | プリセットJSONを直接指定（`--preset` より優先） |
| `--custom-text` | | | プリセットのカスタムテキストを上書き |

### Exifフレーム

写真の余白（pad モードで付く帯）に、カメラ・レンズ・撮影パラメータとメーカーロゴを描画します。

- **`--mode pad` でのみ有効**。crop / quality と組み合わせた場合は警告を出して無視します
  （余白が無い＝描画する場所が無いため）
- 帯の位置は写真の向きから自動で決まります（横構図→下、縦構図→右。縦の場合は帯ごと90度回転）
- 表示は2段: 1段目がメーカーロゴ・カメラ型番・レンズ型番、2段目が焦点距離 / F値 / SS / ISO
- **CLI から項目や位置を個別に指定するオプションはありません。** 細かく制御したい場合は
  プリセットJSONを書いて `--preset-file` で渡すか、GUI の Exifフレーム設定で作ったプリセットを
  `--preset` で名前指定してください。プリセットは
  `~/.config/picture-tool/presets/{名前}.json`（OS 別の場所は後述）に保存されます

## 開発コマンド

```bash
make build          # CLI + GUI ビルド
make build-cli      # CLIのみ
make build-gui      # GUIのみ（フロントエンド含む）
make dev            # GUI開発サーバー
make release        # リリースビルド + Tauri のバンドル/インストーラ生成
make clean          # クリーンアップ
make fmt            # 整形（cargo fmt + Prettier）

make check          # CI と同等の検証を一括実行（下の7つ）
make lint           # cargo fmt --check + clippy -D warnings
make lint-css       # 生の色が src/styles/ の外に無いか（stylelint）
make lint-frontend  # フロントエンドの ESLint + Prettier の書式検査
make deny           # 依存の脆弱性・ライセンス・取得元（cargo-deny。`cargo install --locked cargo-deny`）
make test           # cargo test --workspace
make typecheck      # フロントエンドの型検査（svelte-check）
make test-frontend  # フロントエンドの単体テスト（bun test）
```

Rust の版は `rust-toolchain.toml` で固定している（CI と同じ版の clippy を使うため）。

## プロジェクト構成

```
picture-tool-rust/
├── core/           # 画像処理ライブラリ（CLI/GUI共有）
├── cli/            # CLIバイナリ
├── jpeg/           # 取り込んだ jpeg-encoder 0.7.1（改変版）
├── gui/            # Tauri v2 バックエンド
├── gui-frontend/   # Svelte 5 フロントエンド
└── Makefile
```

## 技術スタック

- **Rust** — image, rayon, clap, anyhow, serde
- **Tauri v2** — デスクトップGUIフレームワーク
- **Svelte 5** — フロントエンドUI（runes構文）
- **Bun + Vite** — フロントエンドビルド

## 動作仕様

### 変換モード

| モード | 動作 |
|--------|------|
| **crop** | 中央を基準に4:5にクロップ |
| **pad** | 余白を追加して4:5に（背景色指定可） |
| **quality** | アスペクト比変更なし、サイズ制限のみ |

透過のある画像は、どのモードでも背景色（`--bg-color`）で塗ってから書き出す。

### サイズ圧縮

1. 初期品質で保存を試行し、`--max-size` に収まればそれを使う
2. 収まらなければ、初期品質と下限（品質 28）の間で、収まる最も高い品質を二分探索で探す
3. 下限（品質 28）でも超過する場合はそのまま保存し、警告を出す

### 出力

- 入力の ICC プロファイルを見て、JPEG / PNG / WebP は sRGB に変換する。出力には sRGB の ICC プロファイルを埋め込む
- ファイル名: `{元のファイル名}_processed.jpg`（重複時は連番を付け、別名にした写真を知らせる。同じ回に同じ名前の写真があれば、番号は入力の順）
- 元の画像ファイルは上書きしない（`--delete-originals`で明示的に削除。途中で切れたJPEG・JPEG XLは変換に失敗し、元は残る）
- CLI は、出力先が入力フォルダーと同じなら `_processed.jpg`・`_processed_N.jpg` で終わる名前を、入力フォルダーの中（`--recursive` のとき）ならその下の全部を、前回の出力とみなして変換しない（枚数と名前を表示する）
- 同じ名前の写真が JPEG XL と JPEG の両方であれば、変換の前に知らせ（CLI は `X.jxl` と `jpeg/X.jpg` も対とみなす）、別々に変換する
- 元ファイルの削除がオンでも、変換の間にほかのアプリが書き直した写真の元は残す
- 元ファイルの削除がオンでも、次の写真は変換だけして元を残し、警告を出す: Exif フレームを付けられなかった（写真が小さすぎる・フォントが読めない）、sRGB と確かめられない JPEG XL / AVIF（HDR（PQ / HLG）・広色域など。色がずれる）、ICC プロファイルを読めず sRGB に変換できなかった、Exif を出力に載せられなかった、サイズ上限に収まらなかった
- 読み込み失敗した画像はスキップして継続
- JPEG XL / AVIF の向きは画像本体の情報（JPEG XL はコードストリーム、AVIF は `irot` / `imir`）に従い、Exif の Orientation は使わない
- 既知の制限: AVIF の切り抜き（`clap`）・グリッド分割された画像・アニメーション（`avis`）には対応しない。HDR・広色域の JPEG XL / AVIF は色管理せず 8bit に落とすため、色がずれることがある
- 既知の制限（振り分け）: HDR（PQ / HLG）の JPEG XL は、対の JPEG が無ければ受け箱に残し、理由を表示する（SDR への変換は作っていない）。
  HDR・広色域の JPEG XL が色管理されないこと自体は、上の項のとおり変わらない
- 既知の制限（振り分け）: macOS では、振り分けの上書き（古い版をゴミ箱へ送る・ゴミ箱の無い場所で拒否する）を確かめていない。
  Windows でも実機では未確認（CI の Windows ジョブで単体テストは通るが、本物のごみ箱とネイティブのダイアログは確かめていない）
- 既知の制限: ICC プロファイルを持つ JPEG XL / AVIF は sRGB へ変換しない（上の HDR・広色域の項と同じ）。
  原色が sRGB で階調曲線だけがリニアな ICC は、sRGB として扱い変換しない
- 既知の制限: 品質 50 未満の JPEG は 4:2:0 のクロマサブサンプリングで書き出す。
  このツールが使う画像デコーダ（`image` クレートの zune-jpeg 0.5.15）はこの形式を全面緑に読むため、
  品質 50 未満（サイズ制限で品質が下がった出力を含む）の出力を再びこのツールの入力にすると緑に見える。
  他のビューアー・ブラウザー・Instagram は正しく表示する。zune-jpeg 0.5.16 の安定版が出たら更新して直す
- 既知の制限: 画像を開く処理（変換・サムネイル・ビューアー）は、物理メモリの半分（**予算**）を分け合う。1 枚ごとに
  使うメモリの見積もりを予算から借り、足りないときは順番を待つ（待っている間も表示は出ない。GUI ではサムネイルや
  ビューアーが止まって見えることがある）。1 枚で予算を超える画像は、ほかを止めて単独で処理する（その間 PC が重くなりうる）。
  物理メモリの 3/4（**上限**）を超える 1 枚は `Image needs about ... GB, over the memory limit of ... GB` の失敗になり、
  処理は続く。スワップ（スワップ領域・zram・ページファイル）の無い PC では、単独処理の最中に OS がプロセスを終了させることがある
- AVIF についての既知の制限（デコーダを libdav1d に替えたことによるもの）
  - 壊れた AVIF を読むと、libdav1d のログや内部エラーのメッセージが stderr に出ることがある（読み込みは 1 枚の失敗として扱われ、処理は続く）
  - ★（評価）の読み書きは JPEG と JPEG XL のみ。AVIF は常に「未評価」になる
  - 主ブランド（`ftyp` の major brand）が `avif` 以外の AVIF は開けない（互換ブランドだけに `avif` があるものを含む）
  - 仕様に反する次のファイルは開けない: 行列係数が予約値 3 の AVIF、1 つの AV1 データにシーケンスヘッダが 2 個以上ある AVIF、
    アルファの寸法が主画像と違う AVIF
  - Linux の配布物（`make release` の deb / rpm / AppImage）は、実行時にシステムの libdav1d（1.3 以上）が要る。
    パッケージの依存としては宣言していないので、入っていない環境では起動時にライブラリが見つからないと言われる

### 終了コード（CLI）

| コード | 条件 |
|---|---|
| `0` | 全部変換できた（画像が1枚も見つからなかった場合も `0`） |
| `1` | **1枚でも変換できなかった**、または起動時に失敗した（入力フォルダーが無い等） |
| `2` | 引数の指定が誤っている（必須の引数が無い、値が範囲外など。`sort` も同じ） |

`--max-size` に収まらなかった枚数は失敗に数えません（変換自体はできています）。
警告として stderr に出るだけで、終了コードは `0` のままです。

`sort` の終了コード:

| コード | 条件 |
|---|---|
| `0` | 受け箱に残った写真が無い（対象が 0 枚の場合も `0`）。警告だけなら `0`、`--dry-run` も `0` |
| `1` | **1枚でも受け箱に残った**（撮影日なし・上書きの未承認・失敗など）、または起動時・計画に失敗した（フォルダーが無い、受け箱とルートが入れ子など） |

## ライセンス

本ソフトウェアは [MIT License](./LICENSE) で提供されます。

### 同梱アセット

| アセット | 権利者 | ライセンス |
|---------|--------|-----------|
| `core/assets/fonts/NotoSansJP-Regular.otf` | Adobe | [SIL Open Font License 1.1](./core/assets/fonts/OFL.txt) |
| `core/assets/logos/*` | 各商標権者 | 下記「商標について」を参照 |

### 使用しているライブラリ

JPEG の書き出しに `jpeg-encoder` 0.7.1 を `jpeg/` に取り込み、メモリ使用量を減らすために改変して使っています
（出力は上流と同じバイト列）。ライセンスは `(MIT OR Apache-2.0) AND IJG` で、全文は `jpeg/LICENSE-MIT`・`jpeg/LICENSE-APACHE`・`jpeg/LICENSE-IJG` にあります。
This software is based in part on the work of the Independent JPEG Group.

### 商標について

`core/assets/logos/` に同梱しているメーカーロゴおよびレンズブランドロゴ
（SONY、G Master、FUJIFILM）は、それぞれソニーグループ株式会社および
富士フイルムホールディングス株式会社の**登録商標**であり、権利は各社に帰属します。

- 本ツールは各社とは**一切関係がなく**、提携・後援・承認を受けたものではありません
- ロゴは、生成される画像において**撮影機材を識別する目的でのみ**使用しています
- ロゴの著作権・商標権は各社に留保されており、本ソフトウェアの MIT License は
  これらのロゴには適用されません
- 商用利用など、各社のブランドガイドラインに抵触しうる用途では、
  利用者自身の責任で権利者に確認してください

### ロゴを差し替える / 追加する

同梱ロゴを使わず、自分で用意したロゴだけを使うこともできます。
以下のディレクトリに置いたファイルは**同梱ロゴより優先**されます。

| OS | 配置先 |
|----|--------|
| Linux | `~/.config/picture-tool/assets/logos/` |
| macOS | `~/Library/Application Support/picture-tool/assets/logos/` |
| Windows | `%APPDATA%\picture-tool\assets\logos\` |

同じ階層の `assets/fonts/` に置いた `.ttf` / `.otf` は、Exifフレームのフォントとして
選べるようになります（GUI のフォント選択、またはプリセットJSONの `font.font_path`）。
**GUI が読み込むのはこのディレクトリ配下のフォントだけです。** 任意のパスを指定しても
拒否されます（webview から任意ファイルを読ませないため）。プリセットは1つ上の
`presets/` に保存されます。

ファイル名は `{名前}.svg` / `{名前}.png`、暗い背景用のバリアントは
`{名前}_light.svg` / `{名前}_light.png`（SVG 優先）。
どのメーカー名（Exif の Make タグ）でどのファイルを使うかは、
`assets/` の1つ上（例: `~/.config/picture-tool/model_map_custom.json`）に置いた
JSON で上書きできます。`logo_match` と `lens_brand_match` は、どちらか片方だけでも構いません。
`match_type` は `contains`（レンズ名のどこかに含まれる）か `word`（前後に英字が続かない。`GM` を `SIGMA` に当てない）です。

```json
{
  "logo_match": {
    "NIKON CORPORATION": { "maker": "nikon.svg" }
  },
  "lens_brand_match": [
    { "pattern": "NIKKOR Z", "match_type": "contains", "logo": "nikkor_z.svg" }
  ]
}
```
