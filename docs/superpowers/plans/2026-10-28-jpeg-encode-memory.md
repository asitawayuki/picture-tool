# JPEG 書き出しのメモリ削減 実装計画

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 書き出す JPEG をバイト単位で変えずに、エンコーダが 1 枚あたりに持つメモリを 1/10 以下にし、pad では 4:5 のキャンバスを画素として作らない。

**Architecture:** `jpeg-encoder` 0.7.1 を名前を変えたワークスペースのクレート `picture-tool-jpeg`（`jpeg/`）として取り込み、
表を最適化する経路だけを「帯ごとに係数を作る → シンボル列に積みながら頻度を数える → 表を作る → シンボル列を書き出す」に替える。
シンボル列が上限 `c × 画素数` を超えたら 2 パス（頻度だけ数える → 成分ごとに作り直して書く）に切り替える。
`core` は出力を固定の大きさの塊で持ち、pad は写真と背景色から行を都度作る `ImageBuffer` をエンコーダへ渡し、見積もりをこれに合わせて直す。

**Tech Stack:** Rust（edition 2024）、`jpeg-encoder` 0.7.1（取り込み元。比較用の dev-dependency としても残す）、`image` 0.25、
valgrind massif、ImageMagick（計測用の入力の生成）、`/usr/bin/time`

**Spec:** [`docs/superpowers/specs/2026-10-28-jpeg-encode-memory-design.md`](../specs/2026-10-28-jpeg-encode-memory-design.md)

## Global Constraints

- **出力はバイト単位で今の main（`ad1455f`）と同じ。** 1 バイトでも変わったら失敗（spec 反目標）。Huffman 表の最適化を外す・品質やサンプリングを変える・`simd` feature を有効にする、はしない
- **見積もりは実際のピーク RSS を上から押さえたまま。** 下回る組み合わせが 1 つでもあれば失敗（spec 反目標）
- **速さ**: 「完了の確かめ方」の 5 件で中央値の悪化 **5% 以内**。2 パスに入ったと確かめた写真は 1 枚の所要時間が main の **+20% 以内**
- **`c`（シンボル列の上限、1 画素あたり）は Task 5 の計測で決める。** シンボル列と出力の 1 画素あたりの合計は **今の `ENCODER_PER_PIXEL` の 12 を超えない**
- **利用者の写真フォルダーの場所を計画・実施メモ・コミットに書かない。** 場所は利用者に聞くか、手元の memory（`user-photo-folder-for-measurement`）を見る。ファイル名は実施メモに書いてよい。フォルダーは読むだけ
- **x66 は `~/.local/share/Trash/files/20261010-DSC05534.jxl`、j33 は `docs/tmp/20260328-DSC05024.jpg`。** 読み取り専用でスクラッチへコピーして使う。x66 が消えていたら作業を止めて利用者に代わりを求める
- **検証は `make check`**（`fmt --check`・`clippy --workspace --all-targets -D warnings`・`cargo test --workspace`・frontend）。各タスクの終わりで exit 0
- 取り込んだコードの lint を黙らせるときは **lint ごとの `#[allow(clippy::xxx)]`** で、クレート全体の `allow` にしない
- **CLI は `cargo build --release -p picture-tool` で作る**（`--example` と混ぜない）。example は別の `cargo build` で作る。計測の前に `strings` で新旧を見分ける（Task 9 Step 1）
- **比較元の main は `git worktree add $SCRATCH/base ad1455f` を `--target-dir $SCRATCH/base-target` でビルドする**（`target/` を共有しない。並行ビルドもしない）。計測後に worktree を消す
- **計測は release。値は全回分を実施メモに貼る**（要約しない。貼った後に件数を数えて照合する）。ピーク RSS と経過秒は `/usr/bin/time -f "%M %e"`
- **テストを書く・直す前に `test-integrity` スキルを起動する。** 出力の同一性の基準は**上流の `jpeg-encoder` 0.7.1 の出力**で、期待値を自分で計算しない
- **否定形の検査（「キャンバスを作らない」「2 回目まで生きない」）には前提条件の assert を添え、欠陥を戻して落ちることを確かめる**
- **この環境の `cargo test` は出力が要約される。** 出力が要るときはテストバイナリを直接実行してスクラッチへリダイレクトする。長いコマンドはフォアグラウンドで走らせる
- `core` も取り込んだクレートも `eprintln!` しない（出力は example 側で行う）
- **コミットは `commit-message` スキルに従う。** `<対応の概要>` は spec のコミット（`c5a7c9c`）から逐語継承して **`JPEG 書き出しのメモリ削減`**。footer は `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`
- **push・PR は利用者の確認を取ってから**
- `$SCRATCH` は実行するセッションのスクラッチパッド

## Review Focus

1. **横長のパノラマの pad**（写真よりキャンバスがずっと大きい）: デコードの区間が小さく、エンコードの区間が最大になる。新しいエンコーダの項が実測を下回ると
   ここで最初に表に出る → Task 8 の計測と `estimates_cover_the_measured_peaks` に pano を足す
2. **`--max-size 1024`**: 採用候補の項を `max_bytes` だけで押さえると、どの画像にも 1GiB が乗る → 候補の項は `min(max_bytes, 出力の最悪)`（Task 8 `max_size_does_not_inflate_the_estimate_beyond_the_worst_output`）
3. **4:2:0 で `ceil(高さ/8)` が奇数**（最後の帯に輝度のブロック行が 1 本しかない）・**幅や高さが 8/16 の倍数でない**・**1×1** → Task 2 の比較の寸法に入れる
4. **2 パスへの切り替えが成分や帯の途中で起きる**・**上限が塊 1 つより小さい**（小さな画像では毎回 2 パスになる）→ Task 3 の上限 0・1・途中の値
5. **pad の入力が既に厳密に 4:5**（余白なし）と、**Exif フレームの描画に失敗した pad へのフォールバック** → Task 7 `padded_is_not_built_for_an_exact_4_5_photo` と、フォールバックが行を都度作る経路を通ることのコードレビュー

## spec を実装者の目で読んで決めたこと

- **D-1 置き場所**: ディレクトリ `jpeg/`、クレート名 `picture-tool-jpeg`（lib 名 `picture_tool_jpeg`）。`avx2` モジュールと `simd`・`benchmark` feature は削る
  （spec が `simd` を有効にしないと決めていて、使わない）。interleaved・プログレッシブ・他の色型・既存の sequential 経路は**手を入れずに残す**
  （上流との差分を小さく保つ。比較の対象からは外れない）。上流の `[profile.dev]` はメンバーでは無視され警告になるので持ち込まない
- **D-2 新しい経路に入る条件**: 表を最適化し、プログレッシブでなく、`image.get_jpeg_color_type() == JpegColorType::Ycbcr`（入力の `ColorType` では `Rgb`・`Rgba`・`Bgr`・`Bgra`・`Ycbcr`）で、リスタート間隔が無いとき。
  それ以外は上流の `encode_image_sequential` をそのまま使う（上流は最適化の頻度をリスタートでの DC のリセット抜きで数えており、
  その挙動まで写すと範囲が広がる。本番はリスタートを使わない）
- **D-3 2 パスへの切り替え**: 上限を超えた時点でシンボル列を捨て、**頻度はそこから数え続けて**画像の終わりまで進む（ここまでの頻度は数え済みなので、
  最初からやり直すのと同じ表になる）。表を作った後、成分ごとに帯を作り直して書く。spec の「統計を取るパス」を、捨てた位置から続けるもの
- **D-4 上限は確保した容量で数える**: シンボル列は固定の大きさの塊で持ち、**塊の容量の合計**が上限を超えないようにする（新しい塊は `min(塊の大きさ, 残り)` で確保し、
  残りが 0 なら切り替える）。上限は `encode_jpeg` で `canvas の画素数 × c` から作る
- **D-5 `c` の表し方**: `core/src/encode/mod.rs` の `pub(crate) const SYMBOL_BYTES_PER_100_PIXELS: u64`（100 画素あたりのバイト数）。見積もりも同じ定数を使う
- **D-6 出力の持ち方**: `core` の `JpegBytes`（1MiB の塊の列、`std::io::Write` を実装）に書く。容量は常に `長さ + 1MiB` 以下。
  ファイルへは塊ごとに書く。サムネイル・プレビューは借用を返した後で `into_vec()` して base64 にする（今も base64 は借用の外）
- **D-7 採用候補の項**: spec は「候補の項を `max_bytes` で押さえる」。候補は出力でもあるので**出力の最悪（`OUTPUT_BYTES_PER_100_PIXELS × 画素数`）でも押さえられる**。
  小さいほうを取る（`--max-size 1024` で見積もりに 1GiB が乗らないように。どちらで押さえても上界である）
- **D-8 `into_rgb8` の一時は式に足さない**: 今は `ENCODER_PER_PIXEL`（12）が「キャンバス → RGB8」の一時（16bit で 9B/画素、フレームの RGBA で 7B/画素）も覆っていた。
  新しい式では、16bit はデコードの区間（`DECODER_PER_PIXEL` 9 ＋ 出力 6 ＝ 15B/画素以上。JPEG XL・AVIF はさらに大きい）が、フレームは
  `canvas × 3 + encoder(canvas)`（出力の最悪だけで 3.6B/画素以上）が覆う。見積もりの値に現れないのでテストも置かない（下の「外したこと」）
- **D-9 計測の入口**: `core` に `#[doc(hidden)] pub fn measure_encode` を足し、`core/examples/encode_probe.rs` から使う。予算は借りない（計測用、1 枚ずつ）

## ファイル構成

### 新規

| ファイル | 責務 |
|---|---|
| `jpeg/`（`Cargo.toml`・`LICENSE-*`・`src/`） | 取り込んだエンコーダ。上流の `src/` から `avx2*` を除いたもの |
| `jpeg/src/optimized.rs` | 新しい経路: 帯ごとの係数 → シンボル列 → 表 → 書き出し、2 パス |
| `jpeg/tests/matches_upstream.rs` | 上流 0.7.1 との出力のバイト比較・上限の検査 |
| `core/src/encode/bytes.rs` | `JpegBytes`（塊で持つ出力） |
| `core/src/encode/padded.rs` | `PaddedRgb`（写真と背景色から行を都度作る） |
| `core/examples/encode_probe.rs` | 1 パス／2 パスとシンボル列の大きさを出す計測用 example |

### 変更

`Cargo.toml`（ワークスペース）、`core/Cargo.toml`、`core/src/encode/mod.rs`、`core/src/lib.rs`、`core/src/output_exif.rs`（テストの型）、
`core/src/budget/estimate.rs`、`README.md`、`docs/README.md`、`docs/superpowers/specs/2026-10-28-memory-budget-design.md`、本 spec

---

## Task 1: `jpeg-encoder` 0.7.1 をそのまま取り込み、core を切り替える

**Files:**
- Create: `jpeg/Cargo.toml`、`jpeg/LICENSE-APACHE`・`LICENSE-IJG`・`LICENSE-MIT`、`jpeg/src/*`（上流から）、`jpeg/tests/matches_upstream.rs`
- Modify: `Cargo.toml`、`core/Cargo.toml`、`core/src/encode/mod.rs`、`core/src/encode/quant.rs`（`use` だけ）

**Interfaces:**
- Produces: クレート `picture_tool_jpeg`。公開 API は上流と同じ（`Encoder`・`ColorType`・`SamplingFactor`・`ChromaSubsamplingMethod`・`QuantizationTableType`・`ImageBuffer`・`JfifWrite`・`rgb_to_ycbcr` など）に加え、
  上流では `benchmark` feature の下だった **`RgbImage`（`pub struct RgbImage<'a>(pub &'a [u8], pub u16, pub u16)`）を常に公開**する
- Produces（テスト用の土台）: `jpeg/tests/matches_upstream.rs` の `fn assert_same(case: &Case)`。`Case` は寸法・内容（`Gradient` / `Noise`）・品質・`SamplingFactor`・
  `ChromaSubsamplingMethod`・量子化テーブル（既定 / `Custom`）・最適化の有無・プログレッシブの有無・リスタート間隔・色型を持ち、
  両方のクレートで同じ設定の `Encoder` に `encode(...)` させて `assert_eq!(ours, upstream, "{case:?}")` する

- [ ] **Step 1: 上流のソースを写す**

`~/.cargo/registry/src/*/jpeg-encoder-0.7.1/` から `src/`（`avx2.rs`・`avx2/` を除く）と `LICENSE-*` を `jpeg/` へ。
`simd`・`benchmark`・`avx2` を参照する**すべての** `cfg`／`cfg_attr` を外す（`lib.rs` と `encoder.rs` を grep する。`lib.rs` の `#![cfg_attr(not(feature = "simd"), forbid(unsafe_code))]` は
無条件の `#![forbid(unsafe_code)]` にする。残すと、feature を削ったことで `unexpected_cfgs` になる）。`lib.rs` の`#[cfg(test)] mod tests`（`jpeg_decoder` を使う）を削る。`encoder.rs` の単体テスト（`get_block_averaged` など）は残す。
`lib.rs` 冒頭に**取り込み元（vstroebel/jpeg-encoder 0.7.1、crates.io）と、上流から変えた点の一覧**を書く（この時点では「`avx2`・`benchmark`・`simd` を削った」「`RgbImage` を公開した」）。

`jpeg/Cargo.toml`: `name = "picture-tool-jpeg"`、`version = "0.1.0"`、`edition = "2024"`、**`license = "(MIT OR Apache-2.0) AND IJG"`（`license.workspace` にしない）**、
features は `default = ["std"]`・`std = []`。`[dev-dependencies] jpeg-encoder = "=0.7.1"`。

ルートの `Cargo.toml`: `members` に `"jpeg"`。`[profile.dev.package.picture-tool-jpeg] opt-level = 3` を、
`[profile.dev.package."*"]` のコメントに「ワークスペースのメンバーには効かないので、取り込んだエンコーダは個別に指定する」を添えて足す。

`core/Cargo.toml`: `picture-tool-jpeg = { path = "../jpeg" }`（コメントは今の `jpeg-encoder` のものを引き継ぎ、取り込んだ理由と spec へのリンクを足す）。
`jpeg-encoder = "=0.7.1"` は `[dev-dependencies]` へ移し、「取り込んだエンコーダの出力と比べるため」と書く。
`core/src/encode/` の `use jpeg_encoder::` を `use picture_tool_jpeg::` に替える。

- [ ] **Step 2: 比較のテストを書く**（`jpeg/tests/matches_upstream.rs`）

内容は決定的に作る（`Gradient`: 位置から作る滑らかな値、`Noise`: 固定の種の LCG）。テスト:

- `optimized_rgb_matches_upstream`: 寸法 `1×1, 7×9, 8×8, 16×16, 17×33, 33×17, 100×75, 64×48` × 内容 2 種 × 品質 `{20, 49, 50, 90, 100}` ×
  `SamplingFactor` の 8 通り（`F_1_1, F_2_1, F_1_2, F_2_2, F_4_1, F_4_2, F_1_4, F_2_4`）× `ChromaSubsamplingMethod` 2 通り、最適化あり、既定のテーブル
- `optimized_rgb_with_custom_tables_matches_upstream`: `Custom` テーブル（任意の固定の 64 要素）で `F_1_1` と `F_2_2`
- `other_rgb_layouts_match_upstream`: 色型 `Rgba`・`Bgr`（新しい経路に入る）で `F_1_1` と `F_2_2`、最適化あり
- `fallback_paths_match_upstream`: 最適化なし（interleaved に入る `F_2_2` と入らない `F_4_2`）、プログレッシブ、リスタート間隔 4、色型 `Luma`・`Cmyk`（どれも最適化あり／なし）
- `app_segments_match_upstream`: `add_icc_profile`（70,000B、分割される）と `add_exif_metadata` を付けたとき

- [ ] **Step 3: 通ることを確かめる** — `cargo test -p picture-tool-jpeg` が全件 PASS（この時点ではコードが上流と同じなので通るのが正しい）。
  前提の確認として、`jpeg/src/encoder.rs` の `optimize_huffman_table` の `dc_freq[256] = 1` を一時的に `0` にして `optimized_rgb_matches_upstream` が **FAIL** することを確かめ、戻す

- [ ] **Step 4: `make check` exit 0**（取り込んだコードの fmt・clippy を直す。直さず `allow` する lint は lint ごとに書く）。
  `cargo test -p picture-tool-core` で既存の出力品質のテスト（`core/tests/output_quality.rs`）が通ること。
  CI の clippy は固定されていない stable なので、`rustup update stable` の後、`cargo +stable clippy --version` を実施メモに貼り、その版でも `cargo +stable clippy --workspace --all-targets --target-dir $SCRATCH/stable-target -- -D warnings` を通す。
  ここで足す lint ごとの `allow` は Task 1 のコミットに入れる

- [ ] **Step 5: Commit** — `feat(jpeg): JPEG 書き出しのメモリ削減: jpeg-encoder 0.7.1 をワークスペースに取り込む`

---

## Task 2: 帯ごとにシンボル列を作る 1 パスの経路

**Files:**
- Create: `jpeg/src/optimized.rs`
- Modify: `jpeg/src/encoder.rs`（`encode_image_internal` の分岐と、報告を返す入口）、`jpeg/src/lib.rs`（公開と冒頭の変更点）、`jpeg/tests/matches_upstream.rs`

**Interfaces:**
- Consumes: Task 1 の `assert_same`
- Produces:
  - `pub struct EncodeReport { pub two_pass: bool, pub symbol_bytes: usize }` — `symbol_bytes` は**シンボル列に確保した容量の合計の最大**（バイト）。新しい経路を通らないときは `two_pass: false, symbol_bytes: 0`
  - `impl<W: JfifWrite> Encoder<W> { pub fn encode_image_with_report<I: ImageBuffer>(self, image: I) -> Result<EncodeReport, EncodingError> }`。
    `encode_image` はこれを呼んで報告を捨てる。`encode` も同じ入口を通す
  - `impl<T: ImageBuffer + ?Sized> ImageBuffer for &T`（core が同じ画像を何度もエンコードするため）

- [ ] **Step 1: 失敗するテストを書く**
  - `optimized_path_reports_its_symbols`: 64×48 の `Noise`・品質 90・`F_1_1` を `encode_image_with_report(RgbImage(..))` で書くと `two_pass == false` かつ `symbol_bytes > 0`
  - `fallback_path_reports_no_symbols`: 同じ画像を最適化なしで書くと `symbol_bytes == 0`（前提: 上の テストが `> 0` を確かめている）
  - `symbol_bytes_track_detail`: 同じ寸法で `Gradient` の `symbol_bytes` < `Noise` の `symbol_bytes`（シンボル列が係数ブロックの丸ごとではなく、内容で増減することの確認）

- [ ] **Step 2: 走らせて FAIL を確かめる** — `cargo test -p picture-tool-jpeg` がコンパイルエラー（`encode_image_with_report` が無い）

- [ ] **Step 3: `optimized.rs` を実装する**

処理の形は spec 設計 1「処理の形」をそのまま実装する。要点だけ:
- 帯の高さは `最大の垂直サンプリング × 8`。帯の行バッファは 3 成分 × MCU の倍数に広げた幅 × 帯の高さ。行の端の複製と、画像の下端での最終行の繰り返しは `encode_blocks` と同じ
- 成分ごとのブロック数は `encode_blocks` の `cols`・`rows`（輝度は `ceil(幅/8) × ceil(高さ/8)`）。**最後の帯では、その成分の `rows` を超えるブロック行を作らない**
- 係数は `get_block` / `get_block_averaged` → `OP::fdct` → `OP::quantize_block`（上流の関数をそのまま呼ぶ）
- シンボルは成分ごとに積む: DC はシンボル `size` と付加ビット、AC は `(zero_run << 4) | size` と付加ビット、ZRL `0xF0`、EOB `0x00`。付加ビットは `writer::get_code` の値
- 頻度の規則は `optimize_huffman_table` の非プログレッシブ部分と同じ（`freq[256] = 1`、表は `component.dc_huffman_table` / `ac_huffman_table` ごと）。表は `HuffmanTable::new_optimized`
- 書き出しは `write_frame_header` の後、成分ごとに `write_scan_header(&[component], None)` → シンボルを `huffman_encode_value(size, symbol, value, table)`（ZRL・EOB は `huffman_encode`）→ `finalize_bit_buffer`
- シンボル列は固定の大きさの塊（実装者が決める。目安 64KiB）で持つ。報告の `symbol_bytes` は確保した塊の容量の合計

`encode_image_internal` の分岐: プログレッシブ → 今のまま／D-2 の条件 → `optimized`／それ以外で最適化あり、または interleaved 非対応 → `encode_image_sequential`／それ以外 → interleaved。

- [ ] **Step 4: 走らせて PASS** — `cargo test -p picture-tool-jpeg` 全件（Task 1 の比較が新しい経路で通ること）

- [ ] **Step 5: `make check` exit 0、Commit** — `feat(jpeg): JPEG 書き出しのメモリ削減: 表を最適化する経路を帯ごとのシンボル列に替える`

---

## Task 3: シンボル列の上限と 2 パス

**Files:**
- Modify: `jpeg/src/optimized.rs`、`jpeg/src/encoder.rs`、`jpeg/src/image_buffer.rs`、`jpeg/src/lib.rs`（冒頭の変更点）、`jpeg/tests/matches_upstream.rs`

**Interfaces:**
- Consumes: Task 2 の `EncodeReport`・`encode_image_with_report`
- Produces:
  - `impl<W> Encoder<W> { pub fn set_symbol_limit(&mut self, bytes: usize) }` — 既定は `usize::MAX`（上限なし）
  - `ImageBuffer` に既定の実装つきのメソッド `fn fill_buffer(&self, y: u16, component: usize, buffer: &mut Vec<u8>)`
    （既定は `fill_buffers` で 4 成分を作って `component` だけを足す）。`RgbImage` では `rgb_to_ycbcr` の該当の成分だけを足すよう上書きする

- [ ] **Step 1: 失敗するテストを書く**
  - `two_pass_matches_upstream`: Task 1 の `optimized_rgb_matches_upstream` と同じ組み合わせを `set_symbol_limit(0)` で書き、上流と同じで、`two_pass == true`
  - `switching_midway_matches_upstream`: 100×75 の `Noise`・品質 90・`F_1_1` と `F_2_2` を、まず上限なしで書いて `symbol_bytes` を得る（前提: `> 0`）。
    上限をその `1/3` と `1` にして書き、上流と同じで、`two_pass == true`
  - `symbol_bytes_never_exceed_the_limit`: 上限 `{0, 1, 1000, 上限なしの値の 1/3, 上限なしの値}` のそれぞれで `report.symbol_bytes <= limit`。上限なしの値ちょうどでは `two_pass == false`
  - `fill_buffer_matches_fill_buffers`: `RgbImage` の 1 行について、成分 0・1・2 の `fill_buffer` が `fill_buffers` の同じ成分と同じ

- [ ] **Step 2: 走らせて FAIL**（`set_symbol_limit` が無い）

- [ ] **Step 3: 実装する** — D-3・D-4 のとおり。書き出すパスは成分ごとに帯を作り直し、その成分の行バッファだけを `fill_buffer` で埋めて、作ったブロックをすぐ書く
  （DC の差分は成分の頭で 0 から）。帯の行バッファは 1 本ぶんだけ持つ

- [ ] **Step 4: 走らせて PASS**

- [ ] **Step 5: 欠陥を戻して落ちることを確かめる** — 書き出すパスで DC の前の値を成分の頭で 0 に戻さないようにすると `two_pass_matches_upstream` が FAIL すること、
  新しい塊を残りに関係なく確保すると `symbol_bytes_never_exceed_the_limit` が FAIL すること。確かめたら戻す

- [ ] **Step 6: `make check` exit 0、Commit** — `feat(jpeg): JPEG 書き出しのメモリ削減: シンボル列に上限を設け、超えたら 2 パスにする`

---

## Task 4: core から上限を渡し、計測の入口を足す

**Files:**
- Modify: `core/src/encode/mod.rs`、`core/src/lib.rs`
- Create: `core/examples/encode_probe.rs`

**Interfaces:**
- Consumes: `set_symbol_limit`・`encode_image_with_report`・`RgbImage`
- Produces:
  - `pub(crate) const SYMBOL_BYTES_PER_100_PIXELS: u64` — **この Task では仮に `150`**。Task 5 で決める（コメントに「Task 5 の計測で決める」）
  - `pub(crate) fn symbol_limit(pixels: u64) -> usize` — `pixels × SYMBOL_BYTES_PER_100_PIXELS / 100`（切り捨て、`usize` に飽和）
  - `pub(crate) fn encode_jpeg_with_report(rgb: &image::RgbImage, quality: u8, embed: &Embed) -> Result<(Vec<u8>, EncodeReport)>`。`encode_jpeg` はこれを呼ぶ
    （出力の型は Task 6 で `JpegBytes` に、画素の型は Task 7 で `Pixels` に替わる）
  - `#[doc(hidden)] pub struct EncodeMeasure { pub width: u32, pub height: u32, pub two_pass: bool, pub symbol_bytes: usize, pub output_bytes: usize }`（寸法はエンコードした画像のもの）
  - `#[doc(hidden)] pub fn measure_encode(path: &Path, mode: ConversionMode, quality: u8, unlimited: bool) -> Result<EncodeMeasure>`。
    doc に「計測用（`core/examples/encode_probe.rs`）。CLI・GUI からは使わない。予算を借りない」。処理は `process_image_unbudgeted` と同じ順
    （`decode::probe` → 開いて向きを適用 → 背景を白として `flatten_alpha` → モードの変換）で、`Embed::NONE` で書く。`unlimited` なら上限なし

- [ ] **Step 1: 失敗するテストを書く**（`core/src/encode/mod.rs` の `tests`。比較の相手は dev-dependency の `jpeg_encoder` で、
  `encode_jpeg` と同じ設定（本番の量子化テーブル・`quant::sampling`・`Average`・最適化あり・ICC・Exif）を組んだテスト内の関数 `upstream(rgb, quality, embed) -> Vec<u8>`）
  - `production_settings_match_upstream`: 寸法 `{1×1, 17×33, 640×427}` × 品質 `{20, 49, 50, 90, 100}`、`Embed::NONE` と ICC＋Exif 付き
  - `large_photo_like_image_stays_in_one_pass`: 640×427 の滑らかな画像・品質 90 で `two_pass == false`（前提）。同じ画像を `symbol_limit(0)` 相当で書くと 2 パスで、出力は上流と同じ
    （テストから上限を変えるため、`encode_jpeg_with_report` の内部を `fn encode_with_limit(.., limit: usize)` に分けてよい）

- [ ] **Step 2: FAIL を確かめ、実装し、PASS を確かめる**

- [ ] **Step 3: `encode_probe` を書く**

```text
encode_probe [--mode crop|quality|pad] [--quality N] [--unlimited] <file>...
```

1 ファイル 1 行: `<path> <w>x<h> file=<bytes> symbols=<bytes> per_pixel=<symbols ÷ (w×h)、小数 3 桁> output=<bytes> passes=<1|2>`。
既定は crop・品質 90・本番の上限。冒頭のコメントに「`c` の計測と、2 パスに入ったかの確認に使う。結果は `docs/superpowers/plans/2026-10-28-jpeg-encode-memory.md` の実施メモ」。

- [ ] **Step 4: 動くことを確かめる** — `cargo build --release -p picture-tool-core --example encode_probe` を j33 で 1 回。`make check` exit 0

- [ ] **Step 5: Commit** — `feat(core): JPEG 書き出しのメモリ削減: 取り込んだエンコーダに上限を渡し、計測用の example を足す`

---

## Task 5: `c` と出力の最悪を決める計測

spec 設計 1「メモリの上限」。**成果物は実施メモの表と、`SYMBOL_BYTES_PER_100_PIXELS`・`OUTPUT_BYTES_PER_100_PIXELS`（Task 8 で使う）の値。**

**Files:**
- Modify: `core/src/encode/mod.rs`（定数の値とコメント）、本計画の実施メモ

- [ ] **Step 1: 入力をそろえる**（`$SCRATCH/inputs/`）
  - j33・x66（Global Constraints のパスからコピー）
  - 写真フォルダーから、ファイル名に `DSC` を含む JPEG を選び、`bytes ÷ (幅 × 高さ)` の大きい順に **10 枚**。寸法は `magick identify -ping -format "%w %h"`。
    実施メモには**ファイル名・寸法・ファイルの大きさ・1 画素あたりのファイルの大きさ**を 10 行書く（フォルダーの場所は書かない）
  - ノイズの画像: `magick -size 2000x2500 xc:gray +noise Random -depth 8 noise.png`（RGB であることを `identify` で確かめる）

- [ ] **Step 2: シンボル列を測る** — `encode_probe --unlimited --quality 90` を `--mode crop` と `--mode quality` で、j33・x66・10 枚に。出力を全行実施メモに貼る（24 行）

- [ ] **Step 3: `c` を決める** — Step 2 の `per_pixel` の最大 × 1.25 を **100 画素あたりのバイトで切り上げ**て `SYMBOL_BYTES_PER_100_PIXELS` にする。計算を実施メモに書く

- [ ] **Step 4: 出力の最悪を測る** — main の CLI（Global Constraints の worktree でビルド）で、ノイズの画像を `-m quality -q 100 --max-size 1024` で書き出した大きさ。
  `出力 ÷ 画素数` × 1.25 を 100 画素あたりで切り上げて `OUTPUT_BYTES_PER_100_PIXELS` とする（spec の実測は約 2.9B/画素）。品質 90 の大きさも記録する

- [ ] **Step 5: 関門** — `SYMBOL_BYTES_PER_100_PIXELS + OUTPUT_BYTES_PER_100_PIXELS <= 1200`（今の `ENCODER_PER_PIXEL` 12）。超えたら作業を止めて利用者に報告する

- [ ] **Step 6: 上限の内側に収まることを確かめる** — 本番の上限（Step 3 の値を入れたビルド）で、Step 2 と同じ 24 件が **すべて `passes=1`** であること

- [ ] **Step 7: 2 パスに入る写真を確かめる** — `encode_probe --mode crop --quality 95` と `--quality 100` を j33・x66・10 枚に（本番の上限）。全行を貼る。`passes=2` の行が Step 8 で比べる対象。
  ノイズの画像も `--quality 90` と `100` で通し、どちらも `passes=2` であることを前提として確かめる（そうでなければ Step 8 で 2 パスの時間として記録しない）

- [ ] **Step 8: 2 パスの速さの関門**（spec 設計 1「メモリの上限」の +20%。`c` が動くならここで動かし、Task 6 以降は確定した `c` で進める）
  - 新の CLI を `cargo build --release -p picture-tool` で作り、Task 9 Step 1 と同じ方法で新旧を見分けてから測る
  - Step 7 で `passes=2` だった写真: 1 枚だけのフォルダーで `-m crop --max-size 1024 -q <95|100>` を新旧交互に 5 回ずつ（慣らし 1 回ずつは記録しない）、中央値が main の **+20% 以内**。
    1 枚ずつの計測で、使うメモリは x66 でも約 2GB なので、他のアプリを閉じてもらう依頼はしない。開始時と終了時の `free -g` を貼る
  - ノイズの画像（品質 90・100）: 同じ方法で測り、記録だけする
  - +20% を外れたら: まず 2 パスを速くする（例: 書き出すパスの帯の作り直しの無駄を減らす。Task 3 のテストが通ったままであること）。それでも外れる写真だけ `c` を上げて 1 パスに収める。
    ただし `SYMBOL_BYTES_PER_100_PIXELS + OUTPUT_BYTES_PER_100_PIXELS <= 1200` まで。超えるなら利用者に判断を仰ぐ。`c` を変えたら Step 6・7 をやり直す

- [ ] **Step 9: Commit** — 2 つに分ける: `feat(core): JPEG 書き出しのメモリ削減: シンボル列の上限を計測から決める`（定数。Step 8 で 2 パスを速くしたらその変更も別のコミットにする）と
  `docs(docs): JPEG 書き出しのメモリ削減: 上限を決めた計測を実施メモに残す`

---

## Task 6: 出力を塊で持ち、品質の探索で同時に生きる出力を 2 本に限る

**Files:**
- Create: `core/src/encode/bytes.rs`
- Modify: `core/src/encode/mod.rs`、`core/src/lib.rs`（`write_new_output_file`・`write_all_and_flush`・サムネイル・プレビュー）、`core/src/output_exif.rs`（テスト）

**Interfaces:**
- Produces:
  - `pub(crate) const OUTPUT_CHUNK: usize = 1 << 20;`
  - `pub(crate) struct JpegBytes` — `impl std::io::Write`、`fn len(&self) -> usize`、`fn capacity(&self) -> usize`（塊の容量の合計）、
    `fn chunks(&self) -> impl Iterator<Item = &[u8]>`、`fn into_vec(self) -> Vec<u8>`。不変条件: **`capacity() <= len() + OUTPUT_CHUNK`**
  - `encode_jpeg(...) -> Result<JpegBytes>`、`encode_jpeg_with_report(...) -> Result<(JpegBytes, EncodeReport)>`、`EncodedJpeg { bytes: JpegBytes, .. }`
  - `pub(crate) fn search_quality<B: ByteLen>(initial, floor, max_bytes, encode: impl FnMut(u8) -> Result<B>) -> Result<EncodedJpeg<B>>`、
    `pub(crate) trait ByteLen { fn byte_len(&self) -> usize; }`（`JpegBytes` と、テストの型に実装）。`EncodedJpeg<B = JpegBytes>`
  - `write_new_output_file(input_path, output_folder, bytes: &JpegBytes)`

- [ ] **Step 1: 失敗するテストを書く**
  - `bytes.rs`: `capacity_stays_within_one_chunk_of_length` — 書き込みの大きさ `{1, 1000, OUTPUT_CHUNK - 1, OUTPUT_CHUNK, OUTPUT_CHUNK + 1, 3 × OUTPUT_CHUNK + 7}` を
    1 回で、また 1 バイトずつ書いて、毎回 `capacity() <= len() + OUTPUT_CHUNK`。`into_vec()` と `chunks()` を連結したものが書いた列と同じ
  - `mod.rs`: `search_never_holds_more_than_the_candidate_while_encoding` — `ByteLen` を実装した、生きている数を `Rc<Cell<usize>>` で数える型を返す偽のエンコーダで探索し、
    **各回のエンコードの開始時点で生きている数が 1 以下**（＝採用候補だけ）。初回が上限を超え、その後に収まる回と超える回が続く大きさにする（前提: 呼ばれた回数が 3 以上で、結果が `within_limit`）
  - 既存の `search_quality` のテスト 7 件は、偽のエンコーダの型を合わせるだけで中身を変えない

- [ ] **Step 2: `search_quality` を `B: ByteLen` に一般化する**（挙動は変えない）。`bytes.rs` のテストは `JpegBytes` を実装して PASS にする

- [ ] **Step 3: 意味のある FAIL を確かめる** — `search_never_holds_more_than_the_candidate_while_encoding` が、コンパイルエラーではなく「生きている数が 2」で落ちること

- [ ] **Step 4: 実装する** — `search_quality` は初回が収まらなければ二分探索の前に初回を手放す。`encode_jpeg` は `JpegBytes` に書く

- [ ] **Step 5: PASS、`make check` exit 0**

- [ ] **Step 6: Commit** — `feat(core): JPEG 書き出しのメモリ削減: 出力を塊で持ち、探索で初回の出力を手放す`

---

## Task 7: pad のキャンバスを画素として作らない

**Files:**
- Create: `core/src/encode/padded.rs`
- Modify: `core/src/encode/mod.rs`、`core/src/lib.rs`（`process_image_unbudgeted`・`convert_aspect_ratio_pad`・`measure_encode`）

**Interfaces:**
- Produces:
  - `pub(crate) struct PaddedRgb`、`fn new(photo: image::RgbImage, width: u32, height: u32, bg: [u8; 3]) -> Self`（写真の位置は今の `convert_aspect_ratio_pad` と同じ中央寄せ）、
    `fn width()`・`fn height()`、`fn into_rgb_image(self) -> image::RgbImage`（今の `convert_aspect_ratio_pad` と同じ画素を作る）
  - `#[derive(Clone, Copy)] pub(crate) enum Pixels<'a> { Rgb(&'a image::RgbImage), Padded(&'a PaddedRgb) }`、`impl<'a> From<&'a image::RgbImage> for Pixels<'a>`
  - `encode_jpeg(pixels: Pixels<'_>, quality, embed)`・`encode_within_size_limit(pixels: Pixels<'_>, ..)`。寸法が `u16` に収まらないときの `Err` は今と同じ文言
  - `lib.rs` の内部: `enum Converted { Image(DynamicImage), Padded(PaddedRgb) }`。`convert_aspect_ratio_pad(img, bg) -> Converted`（厳密な 4:5 なら `Image(img)` のまま）

- [ ] **Step 1: 失敗するテストを書く**（`padded.rs`）
  - `into_rgb_image_matches_the_current_canvas`: 写真 `{37×20, 20×37, 9×9, 1×3}` × 背景 `{白, 黒, (12,200,77)}` で、`fit_to_4_5` の寸法の `PaddedRgb` の `into_rgb_image()` が、
    テスト内で今の方法（`RgbImage::from_pixel` ＋ `imageops::replace`）で作ったキャンバスと同じ
  - `encoding_padded_matches_encoding_the_canvas`: 上の組み合わせと、写真 640×427 の滑らかな画像について、品質 `{20, 90}` で
    `encode_jpeg(Pixels::Padded(&p))` と `encode_jpeg(Pixels::Rgb(&canvas))` が同じバイト列。上限 0（2 パス）でも同じ
  - `lib.rs`: `padded_is_not_built_for_an_exact_4_5_photo` — 400×500 の写真で `convert_aspect_ratio_pad` が `Converted::Image` を返す（前提: 400×499 では `Converted::Padded`）

- [ ] **Step 2: FAIL を確かめ、実装する**

`process_image_unbudgeted` の変換の `match` は `Converted` を返す: crop・quality・Exif フレーム成功は `Image`、pad とフレーム失敗のフォールバックは `convert_aspect_ratio_pad`。
写真は `into_rgb8()` してから `PaddedRgb` に渡す（16bit も今の `into_rgb8` と同じ変換）。最終縮小が効くときは `Padded` を `into_rgb_image()` で `DynamicImage::ImageRgb8` にしてから今と同じく縮める。
エンコードは `Image(img)` なら `img.into_rgb8()` を `Pixels::Rgb`、`Padded(p)` なら `Pixels::Padded`。`PaddedRgb` の `ImageBuffer` は `fill_buffers` と `fill_buffer` の両方を実装し、
色変換は `picture_tool_jpeg::rgb_to_ycbcr` を通す（背景色の YCbCr は 1 回だけ求めてよい）。

- [ ] **Step 3: PASS、`make check` exit 0**

- [ ] **Step 4: Commit** — `feat(core): JPEG 書き出しのメモリ削減: pad のキャンバスを作らず、行を都度作ってエンコーダへ渡す`

---

## Task 8: 見積もりを新しい処理に合わせる

**Files:**
- Modify: `core/src/budget/estimate.rs`、`core/src/lib.rs`（`convert_work`・`estimate_conversion`）、`core/examples/budget_batch.rs`
  （一括変換と `--estimate` の両方に `--max-size <MB>` を足す。既定は今の 8）、本計画の実施メモ

**Interfaces:**
- Consumes: `SYMBOL_BYTES_PER_100_PIXELS`（Task 5）、`OUTPUT_CHUNK`（Task 6）、Task 5 の `OUTPUT_BYTES_PER_100_PIXELS` の値
- Produces: `Work::Convert { mode, max_width, exif_frame, max_bytes: u64 }`（`config.max_size_mb × 1024 × 1024`）

**式**（`ENCODER_PER_PIXEL` を消し、根拠のコメントを今の書き方で書く）:

| 項 | 式 |
|---|---|
| `encoder(canvas)` | `canvas × (SYMBOL_BYTES_PER_100_PIXELS + OUTPUT_BYTES_PER_100_PIXELS) / 100`（切り上げ）＋ `ENCODER_FIXED` |
| `ENCODER_FIXED` | 帯の行バッファの最大（3 成分 × 幅 65,536 × 16 行）＋ `OUTPUT_CHUNK` |
| 採用候補（Convert のみ） | `min(max_bytes, canvas × OUTPUT_BYTES_PER_100_PIXELS / 100 切り上げ)`（D-7） |
| エンコードの区間（pad、フレームなし） | 写真 `p2 × 3` ＋ `encoder(canvas)` ＋ 候補 |
| エンコードの区間（それ以外） | `canvas × 3 + encoder(canvas) + 候補`（`into_rgb8` の複製 ＋ エンコーダ。D-8） |
| pad の「余白を付ける」区間 | `i2 + p2 × 3`（キャンバスを作らない） |
| View のエンコード | `o + vw × vh × (bpp.max(3) + 3) + encoder(vw × vh)` |

- [ ] **Step 1: 新しいビルドでピーク RSS を測る** — `estimates_cover_the_measured_peaks` の **Convert の 16 件**と、**pano の pad**
  （`magick j33.jpg -crop 7008x1752+0+1460 +repage pano.jpg`。キャンバスは j33 の pad と同じ 7008×8760 で、写真は 1/4 強）を、メモリ予算の計画の実施メモ Task 3 と同じ方法
  （CLI 1 枚、品質 90・`--max-size 8`、5 回、全回 exit 0）で測り、全回分を実施メモに貼る。View の 6 件はエンコードを通らない計測なので変えない

- [ ] **Step 2: 失敗するテストを書く・直す**
  - `estimates_cover_the_measured_peaks`: Convert の 16 件の値を Step 1 の **5 回の最大**に差し替え、pano の pad を足す（コメントの出典を本計画の実施メモに替える）
  - `pad_estimate_drops_below_the_current_one`: j33（7008×4672、Rgb8、5,718,119B）の pad の見積もりが、今の値 **920,851,200 より小さい**（spec 成功の条件 4。目安は約 413MB）
  - `jxl_crop_estimate_is_unchanged`: x66（Rgb16、5,330,921B）の crop が **2,531,219,433** のまま（メモリ予算の計画の実施メモ Task 8 Step 1 の値。デコードの区間が最大を決めている。spec 設計 3）
  - `jpeg_crop_estimate_falls_to_the_decode_interval`: j33 の crop が、今の **409,267,200**（縦向き 4672×7008 の crop のキャンバス 4672×5840 × 15B。JPEG は向きを読まないので両方で見積もる）から、
    デコードの区間 **398,614,631**（`12 × 7008 × 4672 + 5,718,119`）に下がる
  - `max_size_does_not_inflate_the_estimate_beyond_the_worst_output`: 8000×2000 の `Other`・`Rgb8`（キャンバス 8000×10000 で、エンコードの区間が最大になる）の pad で、
    前提として `max_bytes` 1MiB より 8MiB の見積もりが大きいことを確かめ、8MiB と 1GiB の差が `8000 × 10000 × OUTPUT_BYTES_PER_100_PIXELS / 100 + 1` 以下
  - `x66_fits_the_budget_of_an_8gb_pc_in_rgb16_and_rgba16` などの既存のテストは `max_bytes: 8 << 20` を足すだけ

- [ ] **Step 3: FAIL を確かめ、式を実装し、PASS を確かめる**

- [ ] **Step 4: 見積もりと実測を並べる**（spec 完了の確かめ方 3） — メモリ予算の計画の Task 8 Step 1 と同じ表を、同じ入力 × モードで作る
  （`budget_batch --estimate` の値と、新しい CLI のピーク RSS の 5 回の中央値）。**加えてノイズの画像を品質 90 と 100**（`-m crop`・`-m pad`、CLI も `--estimate` も `--max-size 1024`）。
  見積もり < RSS が 1 件でもあれば、その項を直して Step 2 からやり直す

- [ ] **Step 5: `make check` exit 0、Commit** — 2 つに分ける: `feat(core): JPEG 書き出しのメモリ削減: 見積もりを新しいエンコーダと pad に合わせる` と
  `docs(docs): JPEG 書き出しのメモリ削減: 見積もりと実測の比較を実施メモに残す`

---

## Task 9: 完了の確かめ方（計測）

spec「完了の確かめ方」1・2・4。**結果はすべて実施メモに全回分を貼る。** 入力は Task 5 と、メモリ予算の計画の実施メモ Task 3 の作り方で作った p33・w33・a33・x33・x66。

- [ ] **Step 1: 比べる 2 つのバイナリを用意する** — 新: `cargo build --release -p picture-tool`、旧: worktree の main。
  `strings <bin> | grep -c 'jpeg-encoder-0.7.1'` が**旧で 1 以上・新で 0** であることを確かめて実施メモに貼る（0 にならなければ別の新旧の目印を探す。目印なしに進まない）

- [ ] **Step 2: 出力が同じ**（spec 完了 1） — 新旧で同じ入力を書き出し、`cmp` で全件一致。組み合わせ:
  - j33・p33・w33・a33・x33・x66 × `-m crop`・`-m pad`・`-m pad -e`・`-m quality`（既定の品質 90・`--max-size 8`）
  - j33 の crop・pad を `--max-size 1`（品質の探索が起きる。新の stderr／結果の品質が 90 未満であることを前提として確かめる）
  - j33 の crop・pad を `--max-width 1080`
  - ノイズの画像を `-q 90`・`-q 100`（`--max-size 1024`、crop。`encode_probe` で `passes=2` を前提として確かめる）
  - Step 4 で 2 パスに入った写真（品質 95・100）
  全件の `cmp` の結果を実施メモに貼る

- [ ] **Step 3: メモリ**（spec 完了 2） — massif 用に、シンボルを残した新の CLI を別に作る:
  `CARGO_PROFILE_RELEASE_STRIP=false CARGO_PROFILE_RELEASE_DEBUG=line-tables-only cargo build --release -p picture-tool --target-dir $SCRATCH/massif-target`
  （出力の比較と RSS・速さは通常のビルドで行う）。これで j33 の pad を `valgrind --tool=massif --threshold=2 --depth=30 --read-inline-info=yes` で測り、ピーク時点の内訳を貼る。
  **`picture_tool_jpeg` の関数と `JpegBytes` の下にある確保の合計が 55MB 以下**で、**184,170,240 B（7008×8760×3）の確保が無い**こと。
  合計は `encode_probe --mode pad` の `symbols`・`output` と突き合わせる。インライン化で関数名が出ないときは、ピーク時点の総量から写真 98,224,128 B（7008×4672×3）と
  名前の出た他の確保を引いた残りを、エンコーダの確保とみなして判定する（どちらで判定したかを実施メモに書く）。CLI のピーク RSS を spec の実測の表と同じ 4 行（crop・pad × 新旧、5 回）で貼る

- [ ] **Step 4: 2 パスに入る写真を確かめ直す** — Task 5 Step 7 と同じ確認を最終ビルドで行い、全行を貼る。`passes=2` の行が Step 2・6 の対象

- [ ] **Step 5: 速さの段取り（利用者に依頼する）** — 「速さの計測のために、空きメモリが 45GB 以上要ります。ブラウザーなど大きなアプリを閉じて、終わったら教えてください（計測は 30〜40 分）」。
  `free -g` の available が 45 以上になってから測り、開始時と終了時の `free -g` を貼る

- [ ] **Step 6: 速さ**（spec 完了 4）
  - 5 件（x33×8 crop・x66×4 crop・j33×20 crop・j33×20 pad・x66×20 crop）を、各条件で新旧 1 回ずつ慣らし（記録しない）の後、**交互に 5 回ずつ**。値は `ピーク RSS (KB)/秒/終了コード`。
    中央値の悪化が **5% 以内**。外れた件は交互に 11 回測り直し、それでも外れたら作業を止めて報告する。x66×20 crop は `budget_batch --log` で同時に借りる最大数が main と同じであること（違ったら見積もりの式を疑う）
  - Step 4 で `passes=2` だった写真とノイズの画像: Task 5 Step 8 と同じ計測を最終ビルドでやり直し、+20% 以内であることを確かめ直す（ノイズは記録だけ）。
    外れたら Task 5 Step 8 の手順で直し、`c` を変えたなら Task 8 の Step 2〜4 もやり直す

- [ ] **Step 7: 後片付けと Commit** — worktree（`$SCRATCH/base`）を消す。`docs(docs): JPEG 書き出しのメモリ削減: 完了の確かめ方の計測を実施メモに残す`

---

## Task 10: ドキュメント

**Files:**
- Modify: `README.md`、`core/Cargo.toml`（コメントの最終確認）、`core/src/encode/mod.rs`（冒頭）、`core/src/budget/estimate.rs`（冒頭）、`jpeg/src/lib.rs`（冒頭の変更点）、
  `docs/superpowers/specs/2026-10-28-memory-budget-design.md`、`docs/superpowers/specs/2026-10-28-jpeg-encode-memory-design.md`、`docs/README.md`

- [ ] **Step 1: 書き換える**
  - `README.md` のライセンス（258 行目付近）: `jpeg-encoder` 0.7.1 を `jpeg/` に取り込んで改変していること、そのライセンス（`(MIT OR Apache-2.0) AND IJG`、`jpeg/LICENSE-*`）と IJG の一文
  - `core/src/encode/mod.rs` 冒頭: 取り込んだエンコーダを使うこと、シンボル列の上限 `c` と 2 パス、出力を塊で持つこと、pad は `PaddedRgb` を渡すこと
  - `estimate.rs` 冒頭: 係数の根拠に本計画の実施メモ「Task 5」「Task 8」を足し、再計測に `core/examples/encode_probe.rs` を足す
  - `jpeg/src/lib.rs` 冒頭の変更点の一覧が、Task 2・3 で足したもの（新しい経路・`EncodeReport`・`set_symbol_limit`・`fill_buffer`・`&T` の `ImageBuffer`）を含むこと。加えて Task 9 Step 6 で上流の `writer.rs` の `write_bits` に足した `#[inline(always)]`（`1948c32`）
  - メモリ予算 spec の「やらないこと」の該当行（725MB の件）から本 spec へのリンク
  - 本 spec 冒頭の「状態」を「実装済み（計画: 本計画へのリンク）」にする
  - `docs/README.md`: 現行仕様の表の先頭に本 spec、直近の実装計画の表の先頭に本計画を、既存の行と同じ粒度で足す

- [ ] **Step 2: `make check` exit 0**

- [ ] **Step 3: Commit** — `docs: JPEG 書き出しのメモリ削減: README と索引を更新する`

---

## セルフレビュー（spec との突き合わせ）

| spec | タスク |
|---|---|
| 成功の条件 1（出力が同じ） | Task 1〜4・7 のバイト比較、Task 9 Step 2 |
| 成功の条件 2（エンコーダ 55MB 以下） | Task 9 Step 3 |
| 成功の条件 3（キャンバスを作らない） | Task 7、Task 9 Step 3 |
| 成功の条件 4（見積もりが上から押さえる） | Task 8 |
| 成功の条件 5（速さ 5%） | Task 9 Step 6 |
| 設計 1 置き場所・ワークスペース・ライセンス・lint | Task 1、Task 10 |
| 設計 1 処理の形 | Task 2 |
| 設計 1 メモリの上限（`c`・2 パス・成分だけ埋める・容量の上限） | Task 3・4・5 |
| 設計 1 2 パスの +20%・外から確かめる | Task 4（`encode_probe`）、Task 5 Step 7・8、Task 9 Step 4・6 |
| 設計 1 出力も上限に数える・探索で 2 本 | Task 6、Task 8 |
| 設計 2 pad（最終縮小・フレーム・フォールバック・16bit） | Task 7 |
| 設計 3 見積もり | Task 8 |
| 更新するドキュメント | Task 1（`Cargo.toml`）、Task 10 |

### spec から意図的に外したこと・テストを置かなかったこと

- **Exif フレームの描画に失敗したときのフォールバック**が `PaddedRgb` を通ることは、失敗を起こす入力を作るのが難しいのでテストを置かず、コードレビューで見る（Review Focus 5）。画素は Task 7 のテストで同じと確かめている
- **View の見積もりのエンコードの項は、View で実測しない。** View の実測は今も「開くだけ」でエンコードを含まない。項は Convert と同じ `encoder(canvas)` で、
  その 1 画素あたりの最悪は、ノイズの画像の crop の比較（Task 8 Step 4）で確かめる。これはキャンバスの大きさによらない。
  エンコードの区間が最大になる形での確認は、pano の pad（Task 8 Step 1）が別に担う
- **`into_rgb8` の一時（D-8）にはテストを置かない。** どの入力でも別の区間が上回り、見積もりの値に現れないため、欠陥を入れても落ちるテストが書けない
- **メモリの上限はエンコーダの自己申告（`EncodeReport`）で検査する**。自己申告が実際の確保と合っているかは、Task 9 Step 3 の massif と Task 8 の RSS で外から確かめる

## 実施メモ

（実施時に Task ごとに書く）

### Task 1

- 上流 `jpeg-encoder` 0.7.1 から `avx2`・`simd`・`benchmark` を除いて `jpeg/` へ取り込み、`RgbImage` を常に公開した。`core` の `use` を切り替えた
- 比較のテスト `jpeg/tests/matches_upstream.rs`（5 件）は上流の出力とバイト一致で通る。前提の確認（比較がバイトの食い違いを検出できること）:
  - `optimize_huffman_table` の `dc_freq[256] = 1` を `0` にすると `optimized_rgb_matches_upstream` は huffman.rs:189 の assert で panic する。
    panic なので、**これはバイトの食い違いを検出できることの裏付けにならない**
  - `jpeg/src/quantization.rs` の `quantize` を一時的に `(abs_value + corrections + 1) * reciprocal` に変えると、`optimized_rgb_matches_upstream` は
    `assert_eq` の不一致で FAIL（ケース 7x9・`Noise`・品質 49・`F_2_1`）し、戻すと PASS。こちらが検出の裏付け
- **上流は「最適化あり＋リスタート間隔」で panic する**（debug ビルドの `debug_assert!(res.0 > 0, "Got zero size code ...")`。上流の 0.7.1 単体で再現を確認した。
  DC の頻度をリセット抜きで数えるため、表にない符号を引く）。したがってリスタート間隔 4 の比較は最適化なしだけにした（D-2 のとおり、新しい経路はリスタートがあれば上流の経路を使う）
- clippy で足した対応: `needless_range_loop`（`quantize_block`）と `chunks_exact_to_as_chunks`（`fill_buffers` の 4 件）は上流のコードを保つため lint ごとに関数単位で `allow`。
  `clone_on_copy`（`fdct.rs` のテスト 2 箇所）は `.clone()` を外した
- CI の clippy は固定されていない stable: `cargo +stable clippy --version` → `clippy 0.1.99 (58cf8f9c35 2026-10-13)`。この版でも `--workspace --all-targets -D warnings` は通った

### Task 2

- 新しい経路は `jpeg/src/optimized.rs`。`Encoder` の非公開のフィールドと関数（`write_frame_header`・`init_rows`・`get_block` など）を使うため、
  `encoder.rs` に `#[path = "optimized.rs"] mod optimized;` で**子モジュール**として置いた（上流のフィールドを `pub(crate)` にして回る変更を避けた）
- 分岐は D-2 のとおり `optimize_huffman_table && jpeg_color_type == Ycbcr && restart_interval.is_none()`（プログレッシブは先に分かれる）。
  `set_restart_interval(0)` は上流で `None` になるので、0 は新しい経路に入る
- シンボルは `[シンボル, 付加ビット下位, 上位]` の 3B。書き出しでは、DC 1 個の後に AC を「EOB で終わるか 63 個を使い切るまで」読んでブロックの区切りを復元する
  （区切りを別に持たない）。ZRL・EOB は上流と同じく `huffman_encode`、他は `huffman_encode_value(symbol & 0x0F, ...)`
- **塊の大きさは 1,365 シンボル（4,095B）にした（目安の 64KiB ではない）**。brief の `symbol_bytes_track_detail`（64×48 で Gradient < Noise）は、
  64KiB の塊だと両方が成分ごとに塊 1 つ（3 × 65,535B）で等しくなり FAIL した。64×48・品質 90・`F_1_1` の実測は Gradient 12,285B・Noise 28,665B。
  塊を小さくすると最後の塊の空きが小さく、確保した容量が実際の量に近い（Task 3 の上限の精度にも効く）。j33 の pad（約 31MB）で塊は約 8 千個
- 塊の継ぎ目の確認: 継ぎ目ごとに 1 シンボル落とす欠陥を入れると 9 件中 8 件が FAIL（比較 5 件と報告 3 件。4KiB では小さな画像も継ぎ目をまたぐ）。最後の帯で `rows` を超える行を作る欠陥を入れると比較 5 件すべてが FAIL（新しい経路を実際に通っていることの裏付けも兼ねる）。
  401×303・Noise・品質 100 の `symbol_bytes` は `F_1_1` で 1,093,365B、`F_2_2` で 552,825B
- 書き出しでは成分のシンボル列を順に消費して手放す（ピークは変わらない。全成分の列が揃ってから表を作るため）

### Task 3

- `Encoder::set_symbol_limit(bytes)`（既定 `usize::MAX`）を足した。D-3 のとおり、シンボルを積めなくなった時点で全成分のシンボル列を捨て（`Symbols::streams` を `None`）、
  頻度はそのまま画像の終わりまで数え続ける。表を作った後は成分ごとに帯を作り直し、`fill_buffer` でその成分の行だけを埋めて、`writer.write_block` ですぐ書く
  （DC の前の値は成分の頭で 0。`encode_image_sequential` と同じ書き方）。帯の行バッファは書き出すパスでは 1 成分ぶんだけ確保する
- 1 パス・統計のパス・書き出すパスで同じブロックを作るよう、帯ごとにブロックを作る処理を `for_each_block`（`only: Option<usize>` で成分を絞る）にまとめた。
  そのため `optimized.rs` は `init_rows` を使わなくなった（行バッファは必要な成分だけ確保する）
- D-4 の容量の数え方: 新しい塊は `min(1,365 シンボル, 残り ÷ 3B)` で確保し、0 なら切り替える。Task 2 のレビュー指摘（塊の一覧 `Vec<Vec<Symbol>>` の容量を数えていない）を受け、
  塊の一覧を伸ばすときは伸ばす量（今の容量か 4 の大きいほう）を自分で決めて `reserve_exact` し、その増分（24B/要素）も残りから引いて数える。
  上限なしの確保の手順と、上限 = 上限なしの確保量のときの手順は同じなので、ちょうどの値では 1 パスに収まる（`symbol_bytes_never_exceed_the_limit` が確かめる）
- `ImageBuffer::fill_buffer` は既定の実装（`fill_buffers` で作って 1 成分を足す）つき。`RgbImage` を作るマクロ `ycbcr_image!` で上書きしたので
  `RgbaImage`・`BgrImage`・`BgraImage` も同じく書く成分だけを足す。`impl ImageBuffer for &T` も `fill_buffer` を転送する（転送しないと既定の実装に落ちる。
  出力は同じなのでテストでは検出できない）
- 入力 `ColorType::Ycbcr` のバイト比較を足すため、`Encoder::encode_with_report`（`encode` と同じ入口で報告を返す。`encode` はこれを呼ぶ）を足した。
  テストのマクロ `encode_with!` は書く関数と追加の設定を受け取り、取り込み版だけに上限を渡す
- 足したテスト: `two_pass_matches_upstream`（1 パスの比較と同じ 1,280 通りを上限 0 で）、`switching_midway_matches_upstream`、`symbol_bytes_never_exceed_the_limit`、
  `ycbcr_input_matches_upstream`（`F_1_1`・`F_2_2` × 上限なし・上限 0）、`fill_buffer_matches_fill_buffers`
- Step 5 の欠陥の戻し（確かめた後に戻した）:
  - 書き出すパスで `prev_dc` を成分のループの外に出す（成分の頭で 0 に戻さない）→ `two_pass_matches_upstream`・`switching_midway_matches_upstream`・
    `symbol_bytes_never_exceed_the_limit`・`ycbcr_input_matches_upstream` の 4 件が FAIL（14 件中）
  - 新しい塊を残りに関係なく 1,365 シンボルで確保する → 同じ 4 件が FAIL。ただしそのままでは `limit - allocated` の減算あふれ（debug の panic）で落ちるので、
    減算を `saturating_sub` にした版でも走らせ、`symbol_bytes_never_exceed_the_limit` が `limit=0 EncodeReport { two_pass: false, symbol_bytes: 74286 }` の assert で FAIL することを確かめた
- テストが検出できないこと: 塊の一覧の容量を数え忘れても、`symbol_bytes` と上限の判定が同じ数え方なので通る（数え方そのものは D-4 とコードの読みで担保）

### Task 4

- `SYMBOL_BYTES_PER_100_PIXELS` は仮の 150（Task 5 の計測で決める。最終値 490 は Task 5 を参照）。`symbol_limit(pixels)` は `pixels × 150 ÷ 100` を `u128` で計算して切り捨て、`usize` に飽和する。
- `encode_jpeg` → `encode_jpeg_with_report` → `encode_with_limit(.., limit)`（テストと計測の `unlimited` が上限を変えるために分けた。`encode_jpeg_with_report_unlimited` は `usize::MAX` を渡す薄い入口）。
- `measure_encode` は `process_image_unbudgeted` と同じ順（probe → 開く → 向き → 白で `flatten_alpha` → モード）。`max_width` の縮小は含めない（原寸のまま測る）。
  向きは `read_exif_info` が失敗したら適用しない（警告は捨てる。計測用）。
- テスト: `production_settings_match_upstream`（寸法 3 × 品質 5 × Embed 2 = 30 通りを dev-dependency の `jpeg_encoder` と比較）、
  `large_photo_like_image_stays_in_one_pass`（前提 `two_pass == false` ＋ 上限 0 で 2 パス・上流と同一）、`symbol_limit_*`。
- 実行（j33 = `20260328-DSC05024.jpg`、`cargo build --release -p picture-tool-core --example encode_probe`、既定: crop・品質 90・本番の上限）:
  `j33.jpg 3738x4672 file=5718119 symbols=10999188 per_pixel=0.630 output=1632594 passes=1`
  （パスのディレクトリはスクラッチの `j33.jpg`。シンボル 0.630B/画素は仮の 1.5B/画素に収まり 1 パス）

### Task 5

実行は `core/examples/encode_probe`（release、`cargo build --release -p picture-tool-core --example encode_probe`）。入力は `$SCRATCH/inputs/`
（j33 = `j33.jpg`、x66 = `x66.jxl`＝ごみ箱の `20261010-DSC05534.jxl` のコピー、写真 10 枚は `photos/`）。出力の `photos/` 以下は写真のファイル名。

#### Step 1: 入力（ファイル名に `DSC` を含む JPEG 727 枚のうち、`bytes ÷ (幅 × 高さ)` の大きい順に 10 枚）

| ファイル名 | 寸法（元） | ファイルの大きさ（B） | B/画素 |
|---|---|---|---|
| 20260505-DSC06657.jpg | 4672x7008 | 29,323,445 | 0.8956 |
| 20250112-DSC05674.jpg | 4672x7008 | 28,619,064 | 0.8741 |
| _DSC1686-Enhanced-NR-1.jpg | 7008x4672 | 26,213,782 | 0.8006 |
| 20250813-DSC09939.jpg | 6849x4566 | 23,272,508 | 0.7442 |
| 20260411-DSC05818.jpg | 7008x4672 | 23,508,670 | 0.7180 |
| 20260112-DSC02710.jpg | 7008x4672 | 23,426,955 | 0.7155 |
| 20260404-DSC05527.jpg | 4672x7008 | 23,175,925 | 0.7078 |
| 20260505-DSC06571.jpg | 4672x7008 | 22,652,599 | 0.6919 |
| 20260207-DSC03232.jpg | 7008x4672 | 22,485,232 | 0.6868 |
| 20251129-DSC01781.jpg | 7008x4672 | 21,644,270 | 0.6611 |

- ノイズの画像: 計画どおりの `magick -size 2000x2500 xc:gray +noise Random -depth 8 noise.png` は **R=G=B のグレー値**になる
  （`identify` は `Grayscale`、先頭画素は `(55, 55, 55)`。`PIL` では `mode=RGB`）。spec の「約 2.9B/画素」は再現せず（下の Step 4: 1.06B/画素）、`encode_probe` でも 2 パスに入らない（Step 7）。
  そこで色成分が独立のノイズ `magick -size 2000x2500 xc: +noise Random -separate -combine -depth 8 PNG24:noise-rgb.png`
  （先頭画素 `(249, 85, 202)`）を作り、**以降の「ノイズの画像」はこちら**（`noise-rgb.png`）。グレーの `noise.png` は参考として併記する

#### Step 2: シンボル列（`--unlimited --quality 90`、`--mode crop` の 12 行、続けて `--mode quality` の 12 行。24 行）

```
j33.jpg 3738x4672 file=5718119 symbols=10999188 per_pixel=0.630 output=1632594 passes=1
x66.jxl 6656x8320 file=5330921 symbols=37600362 per_pixel=0.679 output=4907012 passes=1
photos/20250112-DSC05674.jpg 4672x5840 file=28619064 symbols=106916547 per_pixel=3.919 output=19265593 passes=1
photos/20250813-DSC09939.jpg 3653x4566 file=23272508 symbols=42133527 per_pixel=2.526 output=9569621 passes=1
photos/20251129-DSC01781.jpg 3738x4672 file=21644270 symbols=35053272 per_pixel=2.007 output=7950106 passes=1
photos/20260112-DSC02710.jpg 3738x4672 file=23426955 symbols=42473412 per_pixel=2.432 output=9557930 passes=1
photos/20260207-DSC03232.jpg 3738x4672 file=22485232 symbols=42858366 per_pixel=2.454 output=9918124 passes=1
photos/20260404-DSC05527.jpg 4672x5840 file=23175925 symbols=72088524 per_pixel=2.642 output=16419633 passes=1
photos/20260411-DSC05818.jpg 3738x4672 file=23508670 symbols=37645407 per_pixel=2.156 output=8710200 passes=1
photos/20260505-DSC06571.jpg 4672x5840 file=22652599 symbols=68423499 per_pixel=2.508 output=15295603 passes=1
photos/20260505-DSC06657.jpg 4672x5840 file=29323445 symbols=91011567 per_pixel=3.336 output=19805993 passes=1
photos/_DSC1686-Enhanced-NR-1.jpg 3738x4672 file=26213782 symbols=21678966 per_pixel=1.241 output=3919667 passes=1
j33.jpg 7008x4672 file=5718119 symbols=24733860 per_pixel=0.755 output=3635163 passes=1
x66.jxl 6656x9984 file=5330921 symbols=44135982 per_pixel=0.664 output=5703847 passes=1
photos/20250112-DSC05674.jpg 4672x7008 file=28619064 symbols=124537380 per_pixel=3.804 output=22434010 passes=1
photos/20250813-DSC09939.jpg 6849x4566 file=23272508 symbols=85757658 per_pixel=2.742 output=18740635 passes=1
photos/20251129-DSC01781.jpg 7008x4672 file=21644270 symbols=76801869 per_pixel=2.346 output=17241878 passes=1
photos/20260112-DSC02710.jpg 7008x4672 file=23426955 symbols=85827249 per_pixel=2.621 output=18821374 passes=1
photos/20260207-DSC03232.jpg 7008x4672 file=22485232 symbols=80385042 per_pixel=2.455 output=17934229 passes=1
photos/20260404-DSC05527.jpg 4672x7008 file=23175925 symbols=82280979 per_pixel=2.513 output=18694163 passes=1
photos/20260411-DSC05818.jpg 7008x4672 file=23508670 symbols=82362903 per_pixel=2.516 output=18662659 passes=1
photos/20260505-DSC06571.jpg 4672x7008 file=22652599 symbols=80622528 per_pixel=2.462 output=18034776 passes=1
photos/20260505-DSC06657.jpg 4672x7008 file=29323445 symbols=109672530 per_pixel=3.350 output=23831784 passes=1
photos/_DSC1686-Enhanced-NR-1.jpg 7008x4672 file=26213782 symbols=42846057 per_pixel=1.309 output=7860633 passes=1
```

#### Step 3: `c`

- `per_pixel` の最大は `photos/20250112-DSC05674.jpg`（crop）の **3.919**（quality モードの最大は同じ写真の 3.804）
- 3.919 × 1.25 = 4.89875 B/画素 = 489.875 B/100 画素 → 100 画素あたりで切り上げて **`SYMBOL_BYTES_PER_100_PIXELS` = 490**

#### Step 4: 出力の最悪（main = `ad1455f` の CLI、`-m quality -q <q> --max-size 1024`、2000×2500 = 5,000,000 画素）

| 入力 | 品質 | 出力（B） | B/画素 |
|---|---|---|---|
| noise-rgb.png | 100 | 14,611,713 | 2.9223 |
| noise-rgb.png | 90 | 8,768,274 | 1.7537 |
| noise.png（グレー、参考） | 100 | 5,316,458 | 1.0633 |
| noise.png（グレー、参考） | 90 | 3,616,547 | 0.7233 |

- 2.9223 × 1.25 = 3.6529 B/画素 = 365.29 B/100 画素 → 切り上げて **`OUTPUT_BYTES_PER_100_PIXELS` = 366**（定数は Task 8 が足す。このタスクでは足さない）
- 実際の写真の出力はこれより小さい（Step 7 の品質 100 で最大 `photos/20250112-DSC05674.jpg` の 44,167,651 ÷ (4672×5840) = 1.619B/画素）

#### Step 5: 関門

- 490 + 366 = **856 <= 1200**（`ENCODER_PER_PIXEL` 12）。通過

#### Step 6: 本番の上限（490）で Step 2 と同じ 24 件（`--quality 90`、crop 12 行・quality 12 行）

- 24 行すべて `passes=1`（`grep -c passes=1` = 24）。`symbols` の値は Step 2 の 24 行と同一（上限なしと同じ経路）。全行:

```
j33.jpg 3738x4672 file=5718119 symbols=10999188 per_pixel=0.630 output=1632594 passes=1
x66.jxl 6656x8320 file=5330921 symbols=37600362 per_pixel=0.679 output=4907012 passes=1
photos/20250112-DSC05674.jpg 4672x5840 file=28619064 symbols=106916547 per_pixel=3.919 output=19265593 passes=1
photos/20250813-DSC09939.jpg 3653x4566 file=23272508 symbols=42133527 per_pixel=2.526 output=9569621 passes=1
photos/20251129-DSC01781.jpg 3738x4672 file=21644270 symbols=35053272 per_pixel=2.007 output=7950106 passes=1
photos/20260112-DSC02710.jpg 3738x4672 file=23426955 symbols=42473412 per_pixel=2.432 output=9557930 passes=1
photos/20260207-DSC03232.jpg 3738x4672 file=22485232 symbols=42858366 per_pixel=2.454 output=9918124 passes=1
photos/20260404-DSC05527.jpg 4672x5840 file=23175925 symbols=72088524 per_pixel=2.642 output=16419633 passes=1
photos/20260411-DSC05818.jpg 3738x4672 file=23508670 symbols=37645407 per_pixel=2.156 output=8710200 passes=1
photos/20260505-DSC06571.jpg 4672x5840 file=22652599 symbols=68423499 per_pixel=2.508 output=15295603 passes=1
photos/20260505-DSC06657.jpg 4672x5840 file=29323445 symbols=91011567 per_pixel=3.336 output=19805993 passes=1
photos/_DSC1686-Enhanced-NR-1.jpg 3738x4672 file=26213782 symbols=21678966 per_pixel=1.241 output=3919667 passes=1
j33.jpg 7008x4672 file=5718119 symbols=24733860 per_pixel=0.755 output=3635163 passes=1
x66.jxl 6656x9984 file=5330921 symbols=44135982 per_pixel=0.664 output=5703847 passes=1
photos/20250112-DSC05674.jpg 4672x7008 file=28619064 symbols=124537380 per_pixel=3.804 output=22434010 passes=1
photos/20250813-DSC09939.jpg 6849x4566 file=23272508 symbols=85757658 per_pixel=2.742 output=18740635 passes=1
photos/20251129-DSC01781.jpg 7008x4672 file=21644270 symbols=76801869 per_pixel=2.346 output=17241878 passes=1
photos/20260112-DSC02710.jpg 7008x4672 file=23426955 symbols=85827249 per_pixel=2.621 output=18821374 passes=1
photos/20260207-DSC03232.jpg 7008x4672 file=22485232 symbols=80385042 per_pixel=2.455 output=17934229 passes=1
photos/20260404-DSC05527.jpg 4672x7008 file=23175925 symbols=82280979 per_pixel=2.513 output=18694163 passes=1
photos/20260411-DSC05818.jpg 7008x4672 file=23508670 symbols=82362903 per_pixel=2.516 output=18662659 passes=1
photos/20260505-DSC06571.jpg 4672x7008 file=22652599 symbols=80622528 per_pixel=2.462 output=18034776 passes=1
photos/20260505-DSC06657.jpg 4672x7008 file=29323445 symbols=109672530 per_pixel=3.350 output=23831784 passes=1
photos/_DSC1686-Enhanced-NR-1.jpg 7008x4672 file=26213782 symbols=42846057 per_pixel=1.309 output=7860633 passes=1
```

#### Step 7: 2 パスに入る写真（本番の上限 490、`--mode crop`）

先頭の 12 行が `--quality 95`（すべて `passes=1`）、続く 12 行が `--quality 100`:

```
j33.jpg 3738x4672 file=5718119 symbols=17338266 per_pixel=0.993 output=2986275 passes=1
x66.jxl 6656x8320 file=5330921 symbols=55737165 per_pixel=1.006 output=8822300 passes=1
photos/20250112-DSC05674.jpg 4672x5840 file=28619064 symbols=124946880 per_pixel=4.579 output=24697788 passes=1
photos/20250813-DSC09939.jpg 3653x4566 file=23272508 symbols=50544669 per_pixel=3.030 output=12367422 passes=1
photos/20251129-DSC01781.jpg 3738x4672 file=21644270 symbols=43873926 per_pixel=2.512 output=10640668 passes=1
photos/20260112-DSC02710.jpg 3738x4672 file=23426955 symbols=50708505 per_pixel=2.904 output=12342402 passes=1
photos/20260207-DSC03232.jpg 3738x4672 file=22485232 symbols=52641321 per_pixel=3.014 output=12956571 passes=1
photos/20260404-DSC05527.jpg 4672x5840 file=23175925 symbols=80651169 per_pixel=2.956 output=20147422 passes=1
photos/20260411-DSC05818.jpg 3738x4672 file=23508670 symbols=47166306 per_pixel=2.701 output=11639692 passes=1
photos/20260505-DSC06571.jpg 4672x5840 file=22652599 symbols=78120483 per_pixel=2.863 output=19139140 passes=1
photos/20260505-DSC06657.jpg 4672x5840 file=29323445 symbols=101502957 per_pixel=3.720 output=24224121 passes=1
photos/_DSC1686-Enhanced-NR-1.jpg 3738x4672 file=26213782 symbols=32940252 per_pixel=1.886 output=6445900 passes=1
j33.jpg 3738x4672 file=5718119 symbols=36613467 per_pixel=2.097 output=6998872 passes=1
x66.jxl 6656x8320 file=5330921 symbols=146904318 per_pixel=2.653 output=26646806 passes=1
photos/20250112-DSC05674.jpg 4672x5840 file=28619064 symbols=133693950 per_pixel=4.900 output=44167651 passes=2
photos/20250813-DSC09939.jpg 3653x4566 file=23272508 symbols=81730029 per_pixel=4.900 output=23850672 passes=2
photos/20251129-DSC01781.jpg 3738x4672 file=21644270 symbols=85573284 per_pixel=4.900 output=21877765 passes=2
photos/20260112-DSC02710.jpg 3738x4672 file=23426955 symbols=85573284 per_pixel=4.900 output=23562689 passes=2
photos/20260207-DSC03232.jpg 3738x4672 file=22485232 symbols=85573284 per_pixel=4.900 output=26024825 passes=2
photos/20260404-DSC05527.jpg 4672x5840 file=23175925 symbols=104934567 per_pixel=3.846 output=31410537 passes=1
photos/20260411-DSC05818.jpg 3738x4672 file=23508670 symbols=85573284 per_pixel=4.900 output=24274204 passes=2
photos/20260505-DSC06571.jpg 4672x5840 file=22652599 symbols=100552917 per_pixel=3.685 output=30414478 passes=1
photos/20260505-DSC06657.jpg 4672x5840 file=29323445 symbols=126204093 per_pixel=4.625 output=38659776 passes=1
photos/_DSC1686-Enhanced-NR-1.jpg 3738x4672 file=26213782 symbols=85573284 per_pixel=4.900 output=19755393 passes=2
```

`passes=2` は **品質 100 の 7 枚**: `20250112-DSC05674.jpg`・`20250813-DSC09939.jpg`・`20251129-DSC01781.jpg`・`20260112-DSC02710.jpg`・`20260207-DSC03232.jpg`・`20260411-DSC05818.jpg`・`_DSC1686-Enhanced-NR-1.jpg`。
品質 95 は 12 枚とも 1 パス。j33・x66 は品質 100 でも 1 パス。上限は 2000×2500 の画像で 24,500,000B（4.900 B/画素）、`symbols=24499998` は上限に達して切り替えた印。

ノイズの画像（`--mode crop`。品質 90 の 2 行、続けて品質 100 の 2 行。各 `noise.png`＝グレー、`noise-rgb.png`）:

```
noise.png 2000x2500 file=12777276 symbols=15366513 per_pixel=3.073 output=3615917 passes=1
noise-rgb.png 2000x2500 file=15019733 symbols=24499998 per_pixel=4.900 output=8767644 passes=2
noise.png 2000x2500 file=12777276 symbols=16005333 per_pixel=3.201 output=5315828 passes=1
noise-rgb.png 2000x2500 file=15019733 symbols=24499998 per_pixel=4.900 output=14611083 passes=2
```

- `noise-rgb.png` は品質 90・100 のどちらも `passes=2`（前提を満たす）。グレーの `noise.png` はどちらも `passes=1` で、2 パスの時間の記録には使えない

#### Step 8: 2 パスの速さ（新 = `cargo build --release -p picture-tool`、旧 = main `ad1455f`）

- 新旧の見分け（Task 9 Step 1 の方法）: `strings <bin> | grep -c 'jpeg-encoder-0.7.1'` は **旧 = 4、新 = 0**
- 1 枚だけのフォルダーで `-m crop --max-size 1024 -q 100`（ノイズは `-q 90`・`-q 100`）。旧→新を交互に、慣らし 1 回ずつ（記録しない）の後 5 回ずつ。`/usr/bin/time -f "%M %e"`（RSS は KB、経過は秒）
- 開始時（最初の測定の直前）と終了時（最後の測定の直後）の `free -g`（終了時のほうは測定全体の後）:

```
               total        used        free      shared  buff/cache   available
Mem:              62          15          25           5          26          46
Swap:              7           6           1
               total        used        free      shared  buff/cache   available
Mem:              62          15          25           5          26          46
Swap:              7           6           1
```

- 中央値（経過は秒、5 回の中央値）:

| 写真 | 品質 | 旧 経過 | 新 経過 | 新 / 旧 | 旧 RSS(KB) | 新 RSS(KB) |
|---|---|---|---|---|---|---|
| 20250112-DSC05674.jpg | 100 | 1.72 | 1.80 | +4.7% | 341908 | 217092 |
| 20250813-DSC09939.jpg | 100 | 1.04 | 1.10 | +5.8% | 201536 | 169436 |
| 20251129-DSC01781.jpg | 100 | 1.01 | 1.11 | +9.9% | 210704 | 174616 |
| 20260112-DSC02710.jpg | 100 | 1.07 | 1.15 | +7.5% | 210740 | 176232 |
| 20260207-DSC03232.jpg | 100 | 1.08 | 1.14 | +5.6% | 210728 | 175396 |
| 20260411-DSC05818.jpg | 100 | 1.11 | 1.18 | +6.3% | 210796 | 176516 |
| _DSC1686-Enhanced-NR-1.jpg | 100 | 1.11 | 1.21 | +9.0% | 210796 | 178992 |
| noise-rgb.png | 90 | 0.27 | 0.27 | +0.0% | 64296 | 44384 |
| noise-rgb.png | 100 | 0.30 | 0.26 | -13.3% | 66664 | 44408 |

- 全回分（`<ファイル> q<品質> <old|new> <ピーク RSS KB> <経過 秒>` の 90 行。写真 7 枚 × 10 ＋ ノイズ 2 品質 × 10）:

```
20250112-DSC05674.jpg q100 old 341776 1.73
20250112-DSC05674.jpg q100 new 217252 1.80
20250112-DSC05674.jpg q100 old 341908 1.72
20250112-DSC05674.jpg q100 new 217200 1.79
20250112-DSC05674.jpg q100 old 342116 1.72
20250112-DSC05674.jpg q100 new 216928 1.79
20250112-DSC05674.jpg q100 old 341876 1.72
20250112-DSC05674.jpg q100 new 217092 1.80
20250112-DSC05674.jpg q100 old 342464 1.72
20250112-DSC05674.jpg q100 new 217088 1.80
20250813-DSC09939.jpg q100 old 201536 1.03
20250813-DSC09939.jpg q100 new 169576 1.10
20250813-DSC09939.jpg q100 old 201420 1.04
20250813-DSC09939.jpg q100 new 169436 1.10
20250813-DSC09939.jpg q100 old 201512 1.04
20250813-DSC09939.jpg q100 new 169104 1.10
20250813-DSC09939.jpg q100 old 201972 1.04
20250813-DSC09939.jpg q100 new 169200 1.10
20250813-DSC09939.jpg q100 old 201544 1.03
20250813-DSC09939.jpg q100 new 169500 1.10
20251129-DSC01781.jpg q100 old 210264 1.01
20251129-DSC01781.jpg q100 new 174820 1.11
20251129-DSC01781.jpg q100 old 210704 1.02
20251129-DSC01781.jpg q100 new 174700 1.11
20251129-DSC01781.jpg q100 old 210848 1.01
20251129-DSC01781.jpg q100 new 174616 1.11
20251129-DSC01781.jpg q100 old 210784 1.01
20251129-DSC01781.jpg q100 new 174316 1.11
20251129-DSC01781.jpg q100 old 210596 1.02
20251129-DSC01781.jpg q100 new 174544 1.11
20260112-DSC02710.jpg q100 old 210740 1.07
20260112-DSC02710.jpg q100 new 176428 1.15
20260112-DSC02710.jpg q100 old 210792 1.08
20260112-DSC02710.jpg q100 new 175912 1.15
20260112-DSC02710.jpg q100 old 210540 1.07
20260112-DSC02710.jpg q100 new 175844 1.15
20260112-DSC02710.jpg q100 old 210620 1.07
20260112-DSC02710.jpg q100 new 176232 1.15
20260112-DSC02710.jpg q100 old 211168 1.07
20260112-DSC02710.jpg q100 new 176336 1.14
20260207-DSC03232.jpg q100 old 210708 1.08
20260207-DSC03232.jpg q100 new 175248 1.14
20260207-DSC03232.jpg q100 old 210560 1.08
20260207-DSC03232.jpg q100 new 175588 1.14
20260207-DSC03232.jpg q100 old 210892 1.09
20260207-DSC03232.jpg q100 new 175396 1.14
20260207-DSC03232.jpg q100 old 210728 1.08
20260207-DSC03232.jpg q100 new 175356 1.14
20260207-DSC03232.jpg q100 old 210768 1.08
20260207-DSC03232.jpg q100 new 175548 1.14
20260411-DSC05818.jpg q100 old 210788 1.11
20260411-DSC05818.jpg q100 new 176516 1.18
20260411-DSC05818.jpg q100 old 210720 1.11
20260411-DSC05818.jpg q100 new 176380 1.18
20260411-DSC05818.jpg q100 old 211000 1.11
20260411-DSC05818.jpg q100 new 176708 1.18
20260411-DSC05818.jpg q100 old 210796 1.12
20260411-DSC05818.jpg q100 new 176952 1.18
20260411-DSC05818.jpg q100 old 210952 1.11
20260411-DSC05818.jpg q100 new 176352 1.18
_DSC1686-Enhanced-NR-1.jpg q100 old 211320 1.11
_DSC1686-Enhanced-NR-1.jpg q100 new 178780 1.21
_DSC1686-Enhanced-NR-1.jpg q100 old 210568 1.11
_DSC1686-Enhanced-NR-1.jpg q100 new 179060 1.21
_DSC1686-Enhanced-NR-1.jpg q100 old 210928 1.11
_DSC1686-Enhanced-NR-1.jpg q100 new 178992 1.21
_DSC1686-Enhanced-NR-1.jpg q100 old 210796 1.11
_DSC1686-Enhanced-NR-1.jpg q100 new 179260 1.21
_DSC1686-Enhanced-NR-1.jpg q100 old 210592 1.12
_DSC1686-Enhanced-NR-1.jpg q100 new 178560 1.21
noise-rgb.png q90 old 64668 0.27
noise-rgb.png q90 new 44384 0.27
noise-rgb.png q90 old 64492 0.27
noise-rgb.png q90 new 44544 0.27
noise-rgb.png q90 old 63968 0.27
noise-rgb.png q90 new 44164 0.27
noise-rgb.png q90 old 64296 0.27
noise-rgb.png q90 new 44448 0.27
noise-rgb.png q90 old 64268 0.27
noise-rgb.png q90 new 44292 0.26
noise-rgb.png q100 old 66664 0.30
noise-rgb.png q100 new 44416 0.26
noise-rgb.png q100 old 66432 0.30
noise-rgb.png q100 new 44456 0.25
noise-rgb.png q100 old 66948 0.30
noise-rgb.png q100 new 44408 0.25
noise-rgb.png q100 old 66820 0.30
noise-rgb.png q100 new 44300 0.26
noise-rgb.png q100 old 66648 0.30
noise-rgb.png q100 new 44404 0.26
```

- 新旧の出力の差（各組 1 回ずつ書き出して `cmp -l`）。差は 1 バイトのみ（先頭から 74 バイト目、`5`↔`6`）。旧どうしでも同じ 1 バイトが変わる（書き出し時刻とみられる）。ノイズは 0:

```
20250112-DSC05674.jpg q100 differing_bytes_old_vs_new=1 size_old=44169220 size_new=44169220
20250813-DSC09939.jpg q100 differing_bytes_old_vs_new=1 size_old=23852234 size_new=23852234
20251129-DSC01781.jpg q100 differing_bytes_old_vs_new=1 size_old=21879329 size_new=21879329
20260112-DSC02710.jpg q100 differing_bytes_old_vs_new=1 size_old=23564256 size_new=23564256
20260207-DSC03232.jpg q100 differing_bytes_old_vs_new=1 size_old=26026389 size_new=26026389
20260411-DSC05818.jpg q100 differing_bytes_old_vs_new=1 size_old=24275768 size_new=24275768
_DSC1686-Enhanced-NR-1.jpg q100 differing_bytes_old_vs_new=1 size_old=19756931 size_new=19756931
noise-rgb.png q90 differing_bytes_old_vs_new=0 size_old=8768274 size_new=8768274
noise-rgb.png q100 differing_bytes_old_vs_new=0 size_old=14611713 size_new=14611713
```

- 2 パスと確かめた全 7 枚が +20% 以内（最大は `20251129-DSC01781.jpg` の +9.9% と `_DSC1686-Enhanced-NR-1.jpg` の +9.0%）。`c` は動かさない
- ノイズ（`noise-rgb.png`）は記録のみ: 品質 90 は 0.27s 対 0.27s、品質 100 は 0.30s 対 0.26s（経過秒の分解能は 0.01s、実行は 0.3s 未満）

### Task 6

- `core/src/encode/bytes.rs` に `JpegBytes`（1MiB の塊の列、`std::io::Write`）を足した。塊は書き始めるときに `OUTPUT_CHUNK` で確保し、満たしたら次を足す。容量は `長さ + OUTPUT_CHUNK` 以下
- `capacity()` は不変条件の検査（テスト）にしか使わないので `#[cfg(test)]`。本番に置くと dead_code で `make check` が落ちる
- `search_quality` は `B: ByteLen` に一般化し、初回が収まらなければ二分探索の前に `drop` する。下限の出力は `Option<B>` で持ち、`Default` を要求しない（取り出せないときは `Err`。下限は必ず試されるので到達しない）
- TDD の RED（修正前）: `search_never_holds_more_than_the_candidate_while_encoding` が `品質 72 の開始時に生きている数が 2: [(90, 0), (54, 1), (72, 2), (81, 2), (76, 2), (74, 2), (73, 2)]` で落ちた（コンパイルエラーではない）。修正後は PASS
- `into_vec()` は塊の分を一時的に二重に持つ（サムネイル・プレビューは小さい。base64 の前にだけ使う）
- ファイルへは `write_all_and_flush` が塊ごとに `BufWriter` へ書く。`make check` exit 0

### Task 7

- `core/src/encode/padded.rs` に `PaddedRgb`（写真 RGB8・位置・背景色）を足した。`ImageBuffer` の `fill_buffers` / `fill_buffer` は、余白の行は背景色の YCbCr（`new` で 1 回だけ `rgb_to_ycbcr`）を幅ぶん並べ、写真の行は左右の余白の間で写真を取り込んだエンコーダの `RgbImage(写真, w, h)` に任せる。色変換が `RgbImage` を直接渡すときと同じ関数（16 画素ずつの塊も同じ）を通るので、出力は同じ
- `encode_jpeg` / `encode_jpeg_with_report(_unlimited)` / `encode_with_limit` / `encode_within_size_limit` は `Pixels<'_>`（`Rgb` / `Padded`）を取る。寸法の `u16` 検査は両方に共通で、文言は今と同じ。`Rgb` は今と同じ `encode_with_report(raw, .., ColorType::Rgb)`、`Padded` は `encode_image_with_report(&PaddedRgb)`（`&T` の転送を通る）
- `lib.rs` の `Converted { Image, Padded }`。`convert_aspect_ratio_pad` は厳密な 4:5 なら `Image(img)` のまま、余白があれば `img.into_rgb8()` を `PaddedRgb` に渡す。最終縮小が効くときは `into_image()`（`Padded` は `into_rgb_image()` で今と同じキャンバスを作る）で縮める。エンコードは `with_pixels`（`Image` は `into_rgb8()` して `Pixels::Rgb`）。`measure_encode` も同じ経路
- Exif フレームの描画に失敗したフォールバックは `convert_aspect_ratio_pad` をそのまま呼ぶので、余白があれば `Converted::Padded` になる（`core/src/lib.rs` の `Err(e) =>` の腕）。フレーム成功は `Converted::Image(framed.image)` で今と同じ
- テスト: `into_rgb_image_matches_the_current_canvas`、`encoding_padded_matches_encoding_the_canvas`（比較の基準は今の方法で作ったキャンバスを `Pixels::Rgb` で書いたもの。これは Task 1〜4 のテストで上流に結び付いている。上限 0 では `two_pass` を前提として assert）、`too_large_canvas_is_rejected_with_the_same_message`、`padded_is_not_built_for_an_exact_4_5_photo`
- 前の review の残り: `jpeg/tests/matches_upstream.rs` の `two_pass_reaches_fill_buffer_through_a_reference`（`&T` で渡した 2 パスの書き出すパスが `T` の `fill_buffer` に届く。`fill_buffer` の転送を消すと `fill_buffer_calls > 0` で落ちるのを確かめて戻した）
- 欠陥を戻して落ちることを確かめた: 厳密な 4:5 の早道を消す → `padded_is_not_built_for_an_exact_4_5_photo` が 2 つ目の assert で落ちる（前提の 400×499 → `Padded` は通る）／`fill_buffer` の背景色を Y 成分に固定 → `encoding_padded_matches_encoding_the_canvas` が落ちる（エンコーダ内の Huffman 表の検査で panic）／写真を左寄せ（x = 0）→ `into_rgb_image_*` と `encoding_padded_*` が落ちる
- 見積もり（`estimate.rs`）は変えていない（spec §3 は別タスク）。`make check` exit 0

### Task 8

- 入力は `$SCRATCH/inputs/`。j33・x66（ごみ箱の `20261010-DSC05534.jxl` のコピー）と `noise-rgb.png` は Task 5 のもの。他はメモリ予算の計画の Task 3 の作り方（同じ実施メモの直しどおり、j33o6 は `exiv2`、p33x16 は `PNG48:`）で作り直した。
  ファイルの大きさはメモリ予算の計画の値と一致（j33p 4,230,175、p33a 23,411,725、p33x16 26,451,251、w33a 594,764、x33 1,310,264、a33 96,842、x66a 2,209,654、bomb 39,670 B）。
  pano は `magick j33.jpg -crop 7008x1752+0+1460 +repage pano.jpg`（7008×1752、2,822,676 B。pad のキャンバスは j33 と同じ 7008×8760）
- CLI は `cargo build --release -p picture-tool` で作り、`strings target/release/picture-tool | grep -c 'jpeg-encoder-0.7.1'` が 0（新）であることを確かめてから測った。
  Step 1 は `9d37b82`（Task 7 の後、見積もりは変更前）、Step 4 は見積もりを変えた後のビルド。`budget_batch` は別の `cargo build --release -p picture-tool-core --example budget_batch`
- 計測は 1 枚だけを入れたフォルダーで CLI を 1 回ずつ（`/usr/bin/time -f "%M %e"`）。品質 90・`--max-size 8`（ノイズは下記）。**全回 exit 0**

#### Step 1: 新しいビルドのピーク RSS（`estimates_cover_the_measured_peaks` の Convert 16 件 ＋ pano の pad、5 回）

17 件 × 5 回 = 85 回（貼った行を数えて照合した）。2 列目の「5 回の最大」をテストの値にした。

| 入力・モード | 5 回の最大 (KB) | 5 回分（KB / 秒） |
|---|---|---|
| j33 crop | 159,148 | 158,780, 158,816, 159,148, 159,104, 158,960 / 0.42, 0.40, 0.40, 0.40, 0.40 |
| j33 pad | 135,316 | 134,792, 135,316, 135,136, 134,820, 135,212 / 0.83, 0.82, 0.83, 0.83, 0.82 |
| j33 pad-e | 441,180 | 441,180, 440,848, 440,900, 440,668, 440,300 / 1.19, 1.20, 1.21, 1.19, 1.19 |
| j33p pad | 298,212 | 298,016, 298,024, 298,212, 297,820, 297,868 / 1.07, 1.07, 1.07, 1.08, 1.08 |
| p33a crop | 230,064 | 229,936, 229,520, 229,504, 230,064, 229,432 / 0.59, 0.58, 0.58, 0.58, 0.58 |
| p33a pad | 230,120 | 229,564, 230,120, 229,728, 229,456, 229,728 / 0.99, 0.98, 0.99, 0.98, 0.98 |
| p33x16 crop | 300,000 | 300,000, 299,796, 299,980, 299,792, 299,884 / 0.60, 0.59, 0.59, 0.59, 0.60 |
| w33a crop | 341,972 | 341,672, 341,788, 341,812, 341,972, 341,748 / 0.93, 0.92, 0.94, 0.91, 0.92 |
| x33 pad | 882,116 | 881,980, 881,972, 881,940, 881,364, 882,116 / 2.42, 2.43, 2.43, 2.44, 2.43 |
| a33 pad | 151,064 | 150,496, 151,064, 150,676, 150,544, 150,604 / 0.79, 0.79, 0.78, 0.79, 0.79 |
| j33 pad --max-width 6000 | 616,484 | 615,864, 616,484, 616,160, 616,096, 615,956 / 2.03, 2.02, 2.03, 2.03, 2.02 |
| j33 crop --max-width 3000 | 315,488 | 315,356, 315,412, 315,176, 315,456, 315,488 / 0.99, 0.98, 0.99, 0.98, 0.98 |
| pano pad | 66,664 | 66,664, 66,416, 66,408, 66,212, 66,104 / 0.67, 0.66, 0.66, 0.67, 0.66 |
| x66 pad-e | 1,979,640 | 1,979,224, 1,979,524, 1,979,640, 1,978,972, 1,979,392 / 5.35, 5.36, 5.36, 5.38, 5.40 |
| x66a pad-e | 2,632,264 | 2,631,868, 2,632,156, 2,632,264, 2,632,204, 2,631,976 / 6.22, 6.20, 6.19, 6.20, 6.20 |
| bomb crop | 4,485,764 | 4,484,916, 4,485,764, 4,485,116, 4,484,960, 4,485,268 / 9.80, 9.75, 9.79, 9.86, 9.75 |
| bomb pad | 4,485,596 | 4,485,596, 4,485,244, 4,485,384, 4,485,120, 4,484,892 / 9.70, 9.72, 9.74, 9.77, 9.73 |

- j33 の pad は 725,564 → 135,316KB（キャンバスと全体の係数ブロックが無くなった）。pad＋`-e` は 740,252 → 441,180KB（フレームのキャンバスは残る。エンコーダの改善だけが効く。spec 設計 2）
- `--max-width 6000` の pad（610,460 → 616,484KB）と crop 3000（309,208 → 315,488KB）は少し増えた。どちらも最大は前段縮小・最終縮小の中間バッファ（`Rgba32FImage`）の区間で、エンコードの区間ではない。
  見積もりはその区間の式（変えていない）で押さえている（テストが通る）

#### Step 2・3: テスト（TDD）

- 式を変える前（`Work::Convert` に `max_bytes` を足しただけ）の RED: `pad_estimate_drops_below_the_current_one`（`920851200`）、
  `jpeg_crop_estimate_falls_to_the_decode_interval`（`left: 409267200 right: 398614631`）、
  `max_size_does_not_inflate_the_estimate_beyond_the_worst_output`（前提の `at(8 << 20) > at(1 << 20)` で落ちる）の 3 件が FAIL。
  `jxl_crop_estimate_is_unchanged` と、値を差し替えた `estimates_cover_the_measured_peaks` は変更前から PASS（どちらも「変わらない」「下回らない」の検査）
- 式を変えた後は 11 件 PASS
- 欠陥を戻して落ちることを確かめた: 採用候補を `min` を取らずに `max_bytes` のままにする → `max_size_does_not_inflate_...` が 2 つ目の assert で落ちる
- j33 の pad の見積もりは **636,306,125**（写真 98,224,128 ＋ エンコーダ 529,693,389 ＋ 候補 8,388,608）。spec の目安の約 413MB より大きいのは、
  spec の目安が `c` ≈ 1.2 で、Task 5 で決まった `c` が 4.90B/画素だから

#### Step 4: 見積もりと新しいビルドのピーク RSS（5 回、全回 exit 0）

見積もりは `budget_batch --estimate`（バイト）、RSS は CLI 1 枚の変換の中央値（KB。括弧内は 5 回分）。比は「見積もり ÷ RSS の中央値（バイト）」。
入力 × モードはメモリ予算の計画の実施メモ Task 8 Step 1 と同じ 29 件。

| 入力 | モード | 見積もり | ピーク RSS (KB) | 比 |
|---|---|---|---|---|
| j33 | crop | 398,614,631 | 158,992 (158,552, 158,940, 159,256, 158,992, 159,264) | 2.45 |
| j33 | pad | 636,306,125 | 135,264 (135,004, 135,272, 135,480, 134,908, 135,264) | 4.59 |
| j33o6 | crop | 398,611,069 | 203,920 (203,548, 203,964, 204,156, 203,920, 203,312) | 1.91 |
| j33o6 | pad | 636,306,125 | 203,540 (203,496, 203,932, 203,540, 203,748, 203,432) | 3.05 |
| j33p | crop | 397,126,687 | 297,904 (297,880, 297,916, 297,904, 298,164, 297,896) | 1.30 |
| j33p | pad | 636,306,125 | 298,140 (298,248, 298,140, 297,972, 298,060, 298,144) | 2.08 |
| p33 | crop | 414,068,756 | 152,840 (152,976, 152,760, 152,936, 152,840, 152,828) | 2.65 |
| p33 | pad | 636,306,125 | 134,696 (134,624, 134,696, 134,600, 134,900, 134,948) | 4.61 |
| p33a | crop | 449,049,613 | 229,468 (229,468, 229,716, 229,424, 229,956, 229,452) | 1.91 |
| p33a | pad | 636,306,125 | 229,644 (229,644, 229,960, 229,912, 229,484, 229,620) | 2.71 |
| p33x16 | crop | 517,571,891 | 299,816 (299,780, 299,816, 299,736, 300,148, 300,144) | 1.69 |
| p33x16 | pad | 636,306,125 | 293,560 (293,508, 293,692, 293,560, 293,872, 293,212) | 2.12 |
| w33 | crop | 393,490,112 | 153,436 (153,436, 152,904, 153,472, 153,200, 153,640) | 2.50 |
| w33 | pad | 636,306,125 | 150,384 (150,412, 150,404, 150,384, 150,272, 150,128) | 4.13 |
| w33a | crop | 426,232,652 | 341,876 (341,836, 341,908, 341,876, 342,216, 341,828) | 1.22 |
| w33a | pad | 636,306,125 | 341,888 (341,676, 342,016, 341,844, 341,888, 341,976) | 1.82 |
| x33 | crop | 1,181,625,912 | 881,936 (882,252, 881,936, 882,120, 881,884, 881,844) | 1.31 |
| x33 | pad | 1,181,625,912 | 882,144 (881,800, 882,392, 882,032, 882,144, 882,452) | 1.31 |
| a33 | crop | 1,178,883,220 | 153,680 (154,036, 153,320, 153,280, 153,680, 153,772) | 7.49 |
| a33 | pad | 1,178,883,220 | 150,596 (150,464, 150,828, 150,992, 150,596, 150,584) | 7.64 |
| x66 | crop | 2,531,219,433 | 1,979,224 (1,979,408, 1,979,092, 1,979,204, 1,979,372, 1,979,224) | 1.25 |
| x66 | pad | 2,531,219,433 | 1,979,116 (1,979,116, 1,978,712, 1,979,552, 1,979,160, 1,978,780) | 1.25 |
| x66a | crop | 3,325,540,214 | 2,631,716 (2,631,988, 2,631,600, 2,631,716, 2,632,100, 2,631,472) | 1.23 |
| x66a | pad | 3,325,540,214 | 2,631,724 (2,631,724, 2,632,080, 2,631,580, 2,632,088, 2,631,432) | 1.23 |
| bomb | crop | 5,779,148,534 | 4,485,412 (4,485,412, 4,485,396, 4,485,472, 4,485,288, 4,485,608) | 1.26 |
| bomb | pad | 5,779,148,534 | 4,485,284 (4,485,144, 4,485,284, 4,484,992, 4,485,444, 4,485,612) | 1.26 |
| j33 | pad＋`-e` | 722,252,237 | 440,740 (440,844, 440,380, 440,556, 440,740, 441,064) | 1.60 |
| x66 | pad＋`-e` | 2,531,219,433 | 1,979,492 (1,979,532, 1,979,244, 1,979,712, 1,979,212, 1,979,492) | 1.25 |
| x66a | pad＋`-e` | 3,325,540,214 | 2,631,680 (2,631,488, 2,632,052, 2,631,680, 2,632,056, 2,631,624) | 1.23 |

ノイズの画像（`noise-rgb.png`、2000×2500、RGB8。Task 5 で品質 90・100 とも `passes=2`）。CLI は `-q 90`/`-q 100`・`--max-size 1024`、見積もりは `budget_batch --estimate --max-size 1024`
（見積もりは品質によらない。pad は縦横両方の向きで見積もるので、横向き 2500×2000 のキャンバス 2500×3125 で決まり crop より大きい）。

| 入力 | モード | 見積もり | ピーク RSS (KB) | 比 |
|---|---|---|---|---|
| noise-rgb | crop -q 90 | 80,294,304 | 44,492 (44,492, 44,536, 44,560, 44,336, 44,228) | 1.76 |
| noise-rgb | pad -q 90 | 114,663,054 | 44,496 (44,544, 44,496, 44,732, 44,368, 44,312) | 2.52 |
| noise-rgb | crop -q 100 | 80,294,304 | 44,372 (44,484, 44,340, 44,540, 44,324, 44,372) | 1.77 |
| noise-rgb | pad -q 100 | 114,663,054 | 44,408 (44,408, 44,340, 44,492, 44,512, 44,296) | 2.52 |

- 29 ＋ 4 = **33 件、165 回**（貼った行を数えて照合した）。**33 件すべてで見積もり ≥ RSS**（最小 1.22、w33a crop。5 回の最大 342,216KB でも 1.22）。直した項は無い
- `budget_batch --estimate` の値: crop は j33・x66 などデコードの区間で決まるものは変わらず（x66 2,531,219,433、x66a 3,325,540,214、bomb 5,779,148,534、x33・a33・p33・p33a・p33x16・w33a もメモリ予算の表と同じ値）。
  j33・j33o6・j33p・w33 の crop は縦向きのエンコードの区間で決まっていたぶん下がった（409,267,200 → 398,614,631 / 398,611,069 / 397,126,687 / 393,490,112）。
  JPEG / PNG / WebP の pad は 920,851,200 → 636,306,125、j33 の pad＋`-e` は 920,851,200 → 722,252,237
- `budget_batch --estimate` の素の出力。最後の 2 行は確かめのため: `--max-size 8` を明示した j33 の pad が既定（上の pad の 636,306,125）と同じ値になること、noise の pad を既定の 8 で見積もると `--max-size 1024` より小さいこと:

```text
# crop --max-size 8
398614631 j33.jpg
398611069 j33o6.jpg
397126687 j33p.jpg
414068756 p33.png
449049613 p33a.png
517571891 p33x16.png
393490112 w33.webp
426232652 w33a.webp
1181625912 x33.jxl
1178883220 a33.avif
2531219433 x66.jxl
3325540214 x66a.jxl
5779148534 bomb.jxl
# pad --max-size 8
636306125 j33.jpg
636306125 j33o6.jpg
636306125 j33p.jpg
636306125 p33.png
636306125 p33a.png
636306125 p33x16.png
636306125 w33.webp
636306125 w33a.webp
1181625912 x33.jxl
1178883220 a33.avif
2531219433 x66.jxl
3325540214 x66a.jxl
5779148534 bomb.jxl
# pad -e --max-size 8
722252237 j33.jpg
2531219433 x66.jxl
3325540214 x66a.jxl
# crop --max-size 1024
80294304 noise-rgb.png
# pad --max-size 1024
114663054 noise-rgb.png
# check default=8 vs explicit
636306125 j33.jpg
94457912 noise-rgb.png
```

### Task 9

Step 1〜4（出力・メモリ・2 パスの確かめ直し）と Step 5〜7（速さ・後片付け）。Step 6 で 2 パスの遅れを直したので、最後に最終ビルド（`1948c32`）で Step 2〜4・6 をやり直した。入力は `$SCRATCH/inputs/`（j33 = `j33.jpg`、p33 = `p33.png`、w33 = `w33.webp`、a33 = `a33.avif`、x33 = `x33.jxl`、x66 = `x66.jxl`、ノイズ = `noise-rgb.png`、写真 10 枚 = `photos/`）。
新 = HEAD（`72758e6`）の `cargo build --release -p picture-tool`、旧 = main `ad1455f` の worktree（`--target-dir` は別）。

#### Step 1: 新旧の見分け

`strings <bin> | grep -c 'jpeg-encoder-0.7.1'`:

```
旧（main ad1455f） 4
新（HEAD 72758e6） 0
```

#### Step 2: 出力が同じ（全 44 件）

**新旧で 1 バイト違って見える原因（Task 5 から持ち越した疑問の答え）**

- 違うのは常に `cmp -l` の 74 バイト目（0 始まりで 73）。まれに 72 バイト目も加わる。**入力・モード・新旧に関係なく、旧どうしでも変わる**
- そこは **APP2（ICC_PROFILE）の中の ICC ヘッダの「作成日時」欄**: ファイルは SOI（0〜1）・APP0 JFIF（2〜19）に続いて `FF E2`（オフセット 20）・長さ 0x0274・`ICC_PROFILE\0`（24〜35）・順番 1/1（36〜37）に続いてプロファイルが 38 から始まる。
  ICC の dateTimeNumber（年・月・日・時・分・秒、各 2B、プロファイルの 24〜35）がファイルの 62〜73（0 始まり）にあたり、73 は**秒の下位バイト**、71 は分の下位バイト（72 バイト目＝1 始まりの 72 は分の下位バイトで、秒が 59→0 に繰り上がる跨ぎで変わる）。
  実際に同じ ICC のオフセット 36〜39 は `acsp` で、od の出力でも `acsp` の直前の 1 バイトが `/`・`1`・`3` と実行ごとに変わっていた
- 書いている場所: `core/src/color.rs` の `srgb_icc()`（`ColorProfile::new_srgb().encode()` の結果を `OnceLock` に 1 度だけ作る）。**旧にも同じ関数がある**（main の `core/src/color.rs`）。
  moxcms 0.8.1 の `writer.rs:877` が `creation_date_time: ColorDateTime::now()` を入れ、`dat.rs:102` の `now()` が `SystemTime::now()` から年月日時分秒を作る。プロセスごとに 1 度の現在時刻で、エンコーダ（旧 `jpeg-encoder`・新 `picture_tool_jpeg`）には関係しない
- 比較の方法: 1 組ごとに 旧 → 新 → 旧 の順に走らせ（間は 1.1 秒空けて秒を変える）、(a) 生のまま `cmp -l`（差の位置を全部記録）、(b) 3 つの出力の**ファイルの 62〜73（0 始まり、ICC の作成日時 12B）を 0 に固定**してから `cmp`。
  (b) で 旧 vs 旧 が 0 になること（前提）と 旧 vs 新が 0 になることを確かめる。(a) の差の位置が 63〜74（1 始まり）の外に出たら止める（出なかった）

各行: `<名前> exit=<旧/新/旧> size_old size_new raw_old_vs_new=<差のバイト数>[<1 始まりの位置>] raw_old_vs_old=<同>[<位置>] pinned_old_vs_new=<0 = 一致> pinned_old_vs_old=<0 = 一致>`

6 入力 × crop・pad・pad＋`-e`・quality（既定の品質 90・`--max-size 8`）24 行:

```
j33-crop exit=0/0/0 size_old=1634152 size_new=1634152 raw_old_vs_new=1[74 ] raw_old_vs_old=1[74 ] pinned_old_vs_new=0 pinned_old_vs_old=0
j33-pad exit=0/0/0 size_old=3699350 size_new=3699350 raw_old_vs_new=1[74 ] raw_old_vs_old=1[74 ] pinned_old_vs_new=0 pinned_old_vs_old=0
j33-pad-e exit=0/0/0 size_old=4168328 size_new=4168328 raw_old_vs_new=1[74 ] raw_old_vs_old=2[72 74 ] pinned_old_vs_new=0 pinned_old_vs_old=0
j33-quality exit=0/0/0 size_old=3636721 size_new=3636721 raw_old_vs_new=1[74 ] raw_old_vs_old=1[74 ] pinned_old_vs_new=0 pinned_old_vs_old=0
p33-crop exit=0/0/0 size_old=1634288 size_new=1634288 raw_old_vs_new=1[74 ] raw_old_vs_old=1[74 ] pinned_old_vs_new=0 pinned_old_vs_old=0
p33-pad exit=0/0/0 size_old=3699504 size_new=3699504 raw_old_vs_new=1[74 ] raw_old_vs_old=1[74 ] pinned_old_vs_new=0 pinned_old_vs_old=0
p33-pad-e exit=0/0/0 size_old=4169717 size_new=4169717 raw_old_vs_new=1[74 ] raw_old_vs_old=1[74 ] pinned_old_vs_new=0 pinned_old_vs_old=0
p33-quality exit=0/0/0 size_old=3638353 size_new=3638353 raw_old_vs_new=1[74 ] raw_old_vs_old=1[74 ] pinned_old_vs_new=0 pinned_old_vs_old=0
w33-crop exit=0/0/0 size_old=1143113 size_new=1143113 raw_old_vs_new=1[74 ] raw_old_vs_old=1[74 ] pinned_old_vs_new=0 pinned_old_vs_old=0
w33-pad exit=0/0/0 size_old=2520958 size_new=2520958 raw_old_vs_new=1[74 ] raw_old_vs_old=1[74 ] pinned_old_vs_new=0 pinned_old_vs_old=0
w33-pad-e exit=0/0/0 size_old=2418911 size_new=2418911 raw_old_vs_new=1[74 ] raw_old_vs_old=1[74 ] pinned_old_vs_new=0 pinned_old_vs_old=0
w33-quality exit=0/0/0 size_old=1981612 size_new=1981612 raw_old_vs_new=1[74 ] raw_old_vs_old=1[74 ] pinned_old_vs_new=0 pinned_old_vs_old=0
a33-crop exit=0/0/0 size_old=881273 size_new=881273 raw_old_vs_new=1[74 ] raw_old_vs_old=1[74 ] pinned_old_vs_new=0 pinned_old_vs_old=0
a33-pad exit=0/0/0 size_old=1935691 size_new=1935691 raw_old_vs_new=1[74 ] raw_old_vs_old=1[74 ] pinned_old_vs_new=0 pinned_old_vs_old=0
a33-pad-e exit=0/0/0 size_old=1873956 size_new=1873956 raw_old_vs_new=2[72 74 ] raw_old_vs_old=2[72 74 ] pinned_old_vs_new=0 pinned_old_vs_old=0
a33-quality exit=0/0/0 size_old=1515667 size_new=1515667 raw_old_vs_new=1[74 ] raw_old_vs_old=1[74 ] pinned_old_vs_new=0 pinned_old_vs_old=0
x33-crop exit=0/0/0 size_old=1316674 size_new=1316674 raw_old_vs_new=1[74 ] raw_old_vs_old=1[74 ] pinned_old_vs_new=0 pinned_old_vs_old=0
x33-pad exit=0/0/0 size_old=3076627 size_new=3076627 raw_old_vs_new=1[74 ] raw_old_vs_old=1[74 ] pinned_old_vs_new=0 pinned_old_vs_old=0
x33-pad-e exit=0/0/0 size_old=3080845 size_new=3080845 raw_old_vs_new=1[74 ] raw_old_vs_old=1[74 ] pinned_old_vs_new=0 pinned_old_vs_old=0
x33-quality exit=0/0/0 size_old=2607496 size_new=2607496 raw_old_vs_new=1[74 ] raw_old_vs_old=1[74 ] pinned_old_vs_new=0 pinned_old_vs_old=0
x66-crop exit=0/0/0 size_old=4908527 size_new=4908527 raw_old_vs_new=1[74 ] raw_old_vs_old=2[72 74 ] pinned_old_vs_new=0 pinned_old_vs_old=0
x66-pad exit=0/0/0 size_old=5960445 size_new=5960445 raw_old_vs_new=1[74 ] raw_old_vs_old=1[74 ] pinned_old_vs_new=0 pinned_old_vs_old=0
x66-pad-e exit=0/0/0 size_old=6054277 size_new=6054277 raw_old_vs_new=1[74 ] raw_old_vs_old=1[74 ] pinned_old_vs_new=0 pinned_old_vs_old=0
x66-quality exit=0/0/0 size_old=5705362 size_new=5705362 raw_old_vs_new=1[74 ] raw_old_vs_old=1[74 ] pinned_old_vs_new=0 pinned_old_vs_old=0
```

j33 の `--max-size 1`（crop・pad。品質の探索が起きた前提: 新の CLI の出力が `quality: 67%`（crop）と `quality: 41%`（pad）で 90 未満）と、`--max-width 1080`（crop・pad）4 行:

```
[1/1] j33.jpg → j33_processed.jpg (1.0 MB, quality: 67%) ✓    # crop --max-size 1（新の stderr）
[1/1] j33.jpg → j33_processed.jpg (1.0 MB, quality: 41%) ✓    # pad  --max-size 1（新の stderr）
j33-crop-max1 exit=0/0/0 size_old=1041033 size_new=1041033 raw_old_vs_new=1[74 ] raw_old_vs_old=1[74 ] pinned_old_vs_new=0 pinned_old_vs_old=0
j33-pad-max1 exit=0/0/0 size_old=1046683 size_new=1046683 raw_old_vs_new=1[74 ] raw_old_vs_old=1[74 ] pinned_old_vs_new=0 pinned_old_vs_old=0
j33-crop-w1080 exit=0/0/0 size_old=164496 size_new=164496 raw_old_vs_new=1[74 ] raw_old_vs_old=1[74 ] pinned_old_vs_new=0 pinned_old_vs_old=0
j33-pad-w1080 exit=0/0/0 size_old=132929 size_new=132929 raw_old_vs_new=1[74 ] raw_old_vs_old=1[74 ] pinned_old_vs_new=0 pinned_old_vs_old=0
```

ノイズ（`noise-rgb.png`、`-m crop --max-size 1024`、`-q 90`・`-q 100`。Step 4 の `encode_probe` で両方 `passes=2`）2 行と、Step 4 で 2 パスに入った 7 枚の写真（`-m crop --max-size 1024`、`-q 95`・`-q 100`）14 行:

```
noise-rgb-q90 exit=0/0/0 size_old=8768274 size_new=8768274 raw_old_vs_new=1[74 ] raw_old_vs_old=1[74 ] pinned_old_vs_new=0 pinned_old_vs_old=0
noise-rgb-q100 exit=0/0/0 size_old=14611713 size_new=14611713 raw_old_vs_new=1[74 ] raw_old_vs_old=1[74 ] pinned_old_vs_new=0 pinned_old_vs_old=0
20250112-DSC05674-q95 exit=0/0/0 size_old=24699357 size_new=24699357 raw_old_vs_new=1[74 ] raw_old_vs_old=1[74 ] pinned_old_vs_new=0 pinned_old_vs_old=0
20250112-DSC05674-q100 exit=0/0/0 size_old=44169220 size_new=44169220 raw_old_vs_new=1[74 ] raw_old_vs_old=1[74 ] pinned_old_vs_new=0 pinned_old_vs_old=0
20250813-DSC09939-q95 exit=0/0/0 size_old=12368984 size_new=12368984 raw_old_vs_new=1[74 ] raw_old_vs_old=1[74 ] pinned_old_vs_new=0 pinned_old_vs_old=0
20250813-DSC09939-q100 exit=0/0/0 size_old=23852234 size_new=23852234 raw_old_vs_new=1[74 ] raw_old_vs_old=1[74 ] pinned_old_vs_new=0 pinned_old_vs_old=0
20251129-DSC01781-q95 exit=0/0/0 size_old=10642232 size_new=10642232 raw_old_vs_new=1[74 ] raw_old_vs_old=1[74 ] pinned_old_vs_new=0 pinned_old_vs_old=0
20251129-DSC01781-q100 exit=0/0/0 size_old=21879329 size_new=21879329 raw_old_vs_new=1[74 ] raw_old_vs_old=1[74 ] pinned_old_vs_new=0 pinned_old_vs_old=0
20260112-DSC02710-q95 exit=0/0/0 size_old=12343969 size_new=12343969 raw_old_vs_new=1[74 ] raw_old_vs_old=1[74 ] pinned_old_vs_new=0 pinned_old_vs_old=0
20260112-DSC02710-q100 exit=0/0/0 size_old=23564256 size_new=23564256 raw_old_vs_new=1[74 ] raw_old_vs_old=1[74 ] pinned_old_vs_new=0 pinned_old_vs_old=0
20260207-DSC03232-q95 exit=0/0/0 size_old=12958135 size_new=12958135 raw_old_vs_new=1[74 ] raw_old_vs_old=1[74 ] pinned_old_vs_new=0 pinned_old_vs_old=0
20260207-DSC03232-q100 exit=0/0/0 size_old=26026389 size_new=26026389 raw_old_vs_new=1[74 ] raw_old_vs_old=1[74 ] pinned_old_vs_new=0 pinned_old_vs_old=0
20260411-DSC05818-q95 exit=0/0/0 size_old=11641256 size_new=11641256 raw_old_vs_new=1[74 ] raw_old_vs_old=2[72 74 ] pinned_old_vs_new=0 pinned_old_vs_old=0
20260411-DSC05818-q100 exit=0/0/0 size_old=24275768 size_new=24275768 raw_old_vs_new=1[74 ] raw_old_vs_old=1[74 ] pinned_old_vs_new=0 pinned_old_vs_old=0
_DSC1686-Enhanced-NR-1-q95 exit=0/0/0 size_old=6447438 size_new=6447438 raw_old_vs_new=1[74 ] raw_old_vs_old=1[74 ] pinned_old_vs_new=0 pinned_old_vs_old=0
_DSC1686-Enhanced-NR-1-q100 exit=0/0/0 size_old=19756931 size_new=19756931 raw_old_vs_new=1[74 ] raw_old_vs_old=1[74 ] pinned_old_vs_new=0 pinned_old_vs_old=0
```

- 件数: 24 + 4 + 2 + 14 = **44 行**。44 行すべてで `pinned_old_vs_new=0`・`pinned_old_vs_old=0`、終了コードは 0/0/0。
  生の差は 44 行すべてで新旧 1〜2 バイト（位置は 72 か 74 のみ）、旧 vs 旧も同じ範囲。サイズは 44 行すべて新旧で一致し、Task 5 Step 8 の `size_old=size_new`（例: `20250112-DSC05674` q100 の 44,169,220、noise-rgb q90 の 8,768,274・q100 の 14,611,713）とも同じ
- 2 パスの 7 枚のうち q95 は 1 パス・q100 が 2 パス（Step 4）。つまり 2 パスの経路（q100 の 7 行とノイズの 2 行）も 1 パスの経路も、時刻欄を除いてバイト単位で一致した

#### Step 3: メモリ（j33 の pad、massif）

- シンボル付きの新の CLI: `CARGO_PROFILE_RELEASE_STRIP=false CARGO_PROFILE_RELEASE_DEBUG=line-tables-only cargo build --release -p picture-tool --target-dir $SCRATCH/massif-target`（通常ビルドとは別。出力の比較・RSS は通常ビルド）
- 測定 1: `valgrind --tool=massif --threshold=2 --depth=30 --read-inline-info=yes picture-tool -i <j33 だけのフォルダー> -o out -m pad --max-size 1024`（ピークは **129,722,528 B**、スナップショット 47。useful-heap 129,647,636、extra-heap 74,892）
- 測定 2（内訳を見るために閾値を下げた再実行。`--max-size` は既定の 8。`--threshold=0.05`、`ms_print --threshold=0.01`）: ピークは同じスナップショット 47、**129,722,288 B**（useful-heap 129,647,636、extra-heap 74,652）。出力 3.5MB で探索は起きない（測定 1 と同じ）

測定 1 のピーク時点（`--threshold=2`）の最上位（ms_print の出力から先頭の行だけ。呼び出し元の行は省略せず `picture_tool_*` 名で追えた）:

```
99.94% (129,647,636B) (heap allocation functions) malloc/new/new[], --alloc-fns, etc.
->75.72% (98,224,128B) 0x48D6D13: alloc_zeroed          ← image::io::free_functions::decoder_to_vec::<u8, ...> ← picture_tool_core::decode::open_with_warnings (mod.rs:255) ← process_image_unbudgeted (lib.rs:493)
->22.88% (29,684,655B) 0x49658D8: alloc                 ← picture_tool_jpeg::encoder::optimized::SymbolStream::push (optimized.rs:73) ← new_chunk (optimized.rs:104)
   ->09.56% (12,403,755B) Symbols::push_block (optimized.rs:184) ← for_each_block ← collect_symbols ← Encoder::encode_image_optimized ← encode_image_with_report (encoder.rs:542) ← picture_tool_core::encode::encode_with_limit (mod.rs:143) ← encode_jpeg ← search_quality ← encode_within_size_limit
   ->06.73% (8,726,445B)  Symbols::push_block (optimized.rs:190)  同じ呼び出し元
   ->06.57% (8,525,790B)  Symbols::push_block (optimized.rs:168)  同じ呼び出し元
   ->00.02% (28,665B) in 1+ places, all below ms_print's threshold (01.00%)
->01.34% (1,738,853B) in 176 places, all below massif's threshold (2.00%)
```

測定 2 でそのしきい値以下の 1,738,853 B を分けた（ピーク時点）:

```
->00.81% (1,048,576B) 0x48AFCDA: alloc   ← <picture_tool_core::encode::bytes::JpegBytes as Write>::write (bytes.rs:54) ← write_marker (writer.rs:205) ← encode_image_internal ← encode_with_limit (mod.rs:143)
->00.25% (329,846B) in 173 places, all below massif's threshold (0.05%)
->00.23% (294,912B) 0x4964DE7: realloc   ← RawVecInner::finish_grow ← reserve_exact ← SymbolStream::push → new_chunk (optimized.rs:101)  （push_block (optimized.rs:168) 経由 245,760B ほか）
->00.05% (65,519B)  0x48AD3F3: alloc     ← with_capacity<u8> ← add_icc_profile<&mut JpegBytes> (encoder.rs:455) ← encode_with_limit (mod.rs:132)
```

判定（**関数名で判定した**。インライン化で名前が消えた確保は無く、`picture_tool_jpeg` と `JpegBytes` の確保はすべて名前で追えた。残りの方法でも照合した）:

| 確保 | 大きさ (B) |
|---|---|
| `picture_tool_jpeg` の `SymbolStream`（シンボル列の塊）: 29,684,655 + 294,912 | 29,979,567 |
| `picture_tool_core::encode::bytes::JpegBytes` の塊（1MiB × 1。出力の先頭） | 1,048,576 |
| `picture_tool_jpeg` の `add_icc_profile` の `Vec` | 65,519 |
| **エンコーダの確保（名前による合計）** | **31,093,662**（≈ 31.1MB ≦ 55MB） |
| 写真（`decoder_to_vec`、7008×4672×3） | 98,224,128 |
| 名前の付かなかった残り（スレッド・ICC・小さな確保など。測定 2 の 173 か所） | 329,846 |
| 合計（useful-heap） | 129,647,636 |

- 残りによる確認（ピーク 129,647,636 − 写真 98,224,128 = **31,423,508 B**。名前の出たエンコーダ以外の確保も全部含む上界）も 55MB 以下
- `encode_probe --mode pad`（j33）の出力: `j33.jpg 7008x8760 file=5718119 symbols=29979567 per_pixel=0.488 output=3697792 passes=1`。**`symbols` = 29,979,567 は上の `SymbolStream` の合計と 1 バイトの違いも無く一致**。`output` = 3,697,792 のうちピーク時点で確保済みなのは先頭の 1MiB の塊 1 つ
  （シンボル列が最大になる時点がピークで、出力の塊は後から増える。ピークの後は総量が下がっている）
- **184,170,240 B（7008×8760×3）の確保は無い**: `ms_print` の出力 3 つ（測定 1・2・`--threshold=0.01`）に `184,170,240` の行は 0 件。さらに全体のピークが 129.7MB（< 184.2MB）なので、生きている確保として存在しえない
- 変更前のピークは 736,923,024 B（spec の実測）で、その内訳の 184,170,240（キャンバス）・122,780,160（係数ブロック）は新に無い。新は 129,722,528 B（−607,200,496 B）

CLI のピーク RSS（j33、既定の品質 90・`--max-size 8`、`/usr/bin/time -f "%M %e"`、旧 → 新 → 旧 … を交互に 5 回ずつ。値は `<ピーク RSS KB> <秒>`）:

```
crop old 1 216624 0.50
crop new 1 158688 0.40
crop old 2 216648 0.49
crop new 2 158900 0.40
crop old 3 216788 0.48
crop new 3 158880 0.41
crop old 4 216372 0.48
crop new 4 158932 0.40
crop old 5 216708 0.48
crop new 5 158944 0.41
pad old 1 731432 1.25
pad new 1 135400 0.82
pad old 2 731348 1.26
pad new 2 135112 0.85
pad old 3 731284 1.25
pad new 3 135092 0.83
pad old 4 731332 1.24
pad new 4 135064 0.84
pad old 5 731348 1.24
pad new 5 135140 0.83
```

（20 行を数えて照合。計測の前の `free -g` の available は 44。この表の秒は参考で、速さの判定は Step 6 で行う）

spec の実測の表と同じ 4 行（5 回の中央値。範囲は最小〜最大）:

| モード | 変更前 RSS (KB) | 変更前 秒 | 変更後 RSS (KB) | 変更後 秒 |
|---|---|---|---|---|
| crop | 216,624（216,372〜216,788） | 0.49 | 158,900（158,688〜158,944） | 0.40 |
| pad | 731,348（731,284〜731,432） | 1.25 | 135,112（135,064〜135,400） | 0.83 |

（spec の変更前の値は crop 216,608・0.49、pad 731,512・1.24 で、今回の旧と一致する）

#### Step 4: 2 パスに入る写真（最終ビルド、`encode_probe --mode crop`、Task 5 Step 7 と同じ入力順・本番の上限）

先頭の 12 行が `--quality 95`、続く 12 行が `--quality 100`（24 行）:

```
j33.jpg 3738x4672 file=5718119 symbols=17338266 per_pixel=0.993 output=2986275 passes=1
x66.jxl 6656x8320 file=5330921 symbols=55737165 per_pixel=1.006 output=8822300 passes=1
photos/20250112-DSC05674.jpg 4672x5840 file=28619064 symbols=124946880 per_pixel=4.579 output=24697788 passes=1
photos/20250813-DSC09939.jpg 3653x4566 file=23272508 symbols=50544669 per_pixel=3.030 output=12367422 passes=1
photos/20251129-DSC01781.jpg 3738x4672 file=21644270 symbols=43873926 per_pixel=2.512 output=10640668 passes=1
photos/20260112-DSC02710.jpg 3738x4672 file=23426955 symbols=50708505 per_pixel=2.904 output=12342402 passes=1
photos/20260207-DSC03232.jpg 3738x4672 file=22485232 symbols=52641321 per_pixel=3.014 output=12956571 passes=1
photos/20260404-DSC05527.jpg 4672x5840 file=23175925 symbols=80651169 per_pixel=2.956 output=20147422 passes=1
photos/20260411-DSC05818.jpg 3738x4672 file=23508670 symbols=47166306 per_pixel=2.701 output=11639692 passes=1
photos/20260505-DSC06571.jpg 4672x5840 file=22652599 symbols=78120483 per_pixel=2.863 output=19139140 passes=1
photos/20260505-DSC06657.jpg 4672x5840 file=29323445 symbols=101502957 per_pixel=3.720 output=24224121 passes=1
photos/_DSC1686-Enhanced-NR-1.jpg 3738x4672 file=26213782 symbols=32940252 per_pixel=1.886 output=6445900 passes=1
j33.jpg 3738x4672 file=5718119 symbols=36613467 per_pixel=2.097 output=6998872 passes=1
x66.jxl 6656x8320 file=5330921 symbols=146904318 per_pixel=2.653 output=26646806 passes=1
photos/20250112-DSC05674.jpg 4672x5840 file=28619064 symbols=133693950 per_pixel=4.900 output=44167651 passes=2
photos/20250813-DSC09939.jpg 3653x4566 file=23272508 symbols=81730029 per_pixel=4.900 output=23850672 passes=2
photos/20251129-DSC01781.jpg 3738x4672 file=21644270 symbols=85573284 per_pixel=4.900 output=21877765 passes=2
photos/20260112-DSC02710.jpg 3738x4672 file=23426955 symbols=85573284 per_pixel=4.900 output=23562689 passes=2
photos/20260207-DSC03232.jpg 3738x4672 file=22485232 symbols=85573284 per_pixel=4.900 output=26024825 passes=2
photos/20260404-DSC05527.jpg 4672x5840 file=23175925 symbols=104934567 per_pixel=3.846 output=31410537 passes=1
photos/20260411-DSC05818.jpg 3738x4672 file=23508670 symbols=85573284 per_pixel=4.900 output=24274204 passes=2
photos/20260505-DSC06571.jpg 4672x5840 file=22652599 symbols=100552917 per_pixel=3.685 output=30414478 passes=1
photos/20260505-DSC06657.jpg 4672x5840 file=29323445 symbols=126204093 per_pixel=4.625 output=38659776 passes=1
photos/_DSC1686-Enhanced-NR-1.jpg 3738x4672 file=26213782 symbols=85573284 per_pixel=4.900 output=19755393 passes=2
```

ノイズ（`noise.png`＝グレー、`noise-rgb.png`。品質 90 の 2 行、続けて 100 の 2 行）:

```
noise.png 2000x2500 file=12777276 symbols=15366513 per_pixel=3.073 output=3615917 passes=1
noise-rgb.png 2000x2500 file=15019733 symbols=24499998 per_pixel=4.900 output=8767644 passes=2
noise.png 2000x2500 file=12777276 symbols=16005333 per_pixel=3.201 output=5315828 passes=1
noise-rgb.png 2000x2500 file=15019733 symbols=24499998 per_pixel=4.900 output=14611083 passes=2
```

- `passes=2` は **品質 100 の 7 枚**（Task 5 Step 7 と同じ顔ぶれ・同じ値）: `20250112-DSC05674.jpg`・`20250813-DSC09939.jpg`・`20251129-DSC01781.jpg`・`20260112-DSC02710.jpg`・`20260207-DSC03232.jpg`・`20260411-DSC05818.jpg`・`_DSC1686-Enhanced-NR-1.jpg`。
  品質 95 は 12 枚とも 1 パス。j33・x66・`20260404-DSC05527.jpg`・`20260505-DSC06571.jpg`・`20260505-DSC06657.jpg` は品質 100 でも 1 パス。ノイズは `noise-rgb.png` が品質 90・100 とも 2 パス（グレーは 1 パスで使わない）
- 24 + 4 行を数えて照合。Task 5 Step 7 の貼り付けと全行が同一

#### Step 5・6: 速さ（1 回目。修正前の HEAD `72758e6`）

- 開始時の `free -g` の available は 50（45 以上なので利用者への依頼はしていない）。スクリプトは各条件で旧・新を 1 回ずつ慣らし（記録しない）、その後 旧 → 新 を交互に 5 回。値は `<件> <old|new> <ピーク RSS KB> <秒> <終了コード>`
- 5 件の中央値（すべて 5% 以内）:

| 件 | 旧 秒 | 新 秒 | 新 / 旧 | 旧 RSS (KB) | 新 RSS (KB) |
|---|---|---|---|---|---|
| x33x8-crop | 3.47 | 3.34 | -3.7% | 6,687,520 | 6,722,640 |
| x66x4-crop | 5.52 | 5.20 | -5.8% | 7,794,668 | 7,742,500 |
| j33x20-crop | 1.27 | 1.07 | -15.7% | 3,607,744 | 2,126,212 |
| j33x20-pad | 3.21 | 2.12 | -34.0% | 13,164,760 | 2,479,556 |
| x66x20-crop | 17.72 | 17.96 | +1.4% | 21,628,956 | 22,220,088 |

- 2 パスの写真（`-m crop --max-size 1024 -q 100`）とノイズ。**`20251129-DSC01781.jpg` が +20.0% でちょうど境界**、ほかも Task 5 Step 8（+4.7〜9.9%）より悪い:

| 件 | 旧 秒 | 新 秒 | 新 / 旧 | 旧 RSS (KB) | 新 RSS (KB) |
|---|---|---|---|---|---|
| 20250112-DSC05674.jpg-q100 | 1.36 | 1.58 | +16.2% | 342,132 | 219,948 |
| 20250813-DSC09939.jpg-q100 | 0.77 | 0.91 | +18.2% | 201,540 | 171,656 |
| 20251129-DSC01781.jpg-q100 | 0.75 | 0.90 | +20.0% | 210,752 | 176,568 |
| 20260112-DSC02710.jpg-q100 | 0.81 | 0.90 | +11.1% | 210,708 | 178,308 |
| 20260207-DSC03232.jpg-q100 | 0.82 | 0.93 | +13.4% | 210,876 | 177,412 |
| 20260411-DSC05818.jpg-q100 | 0.85 | 0.97 | +14.1% | 210,952 | 178,448 |
| _DSC1686-Enhanced-NR-1.jpg-q100 | 0.84 | 0.97 | +15.5% | 210,848 | 181,200 |
| noise-rgb.png-q90 | 0.21 | 0.23 | +9.5% | 64,584 | 46,084 |
| noise-rgb.png-q100 | 0.23 | 0.22 | -4.3% | 66,632 | 45,976 |

5 件の全回分（50 行と `free -g` の前後）:

```
               total        used        free      shared  buff/cache   available
Mem:              62          12          37           3          16          50
Swap:              7           0           7
x33x8-crop old 6787536 2.86 0
x33x8-crop new 6629976 3.54 0
x33x8-crop old 6645636 3.74 0
x33x8-crop new 6754680 3.27 0
x33x8-crop old 6745636 3.40 0
x33x8-crop new 6722640 3.25 0
x33x8-crop old 6622272 3.47 0
x33x8-crop new 6630932 3.43 0
x33x8-crop old 6687520 3.48 0
x33x8-crop new 6742700 3.34 0
x66x4-crop old 7674828 5.52 0
x66x4-crop new 7742500 5.20 0
x66x4-crop old 7652464 5.37 0
x66x4-crop new 7694152 5.37 0
x66x4-crop old 7795452 5.61 0
x66x4-crop new 7875872 5.11 0
x66x4-crop old 7835692 5.50 0
x66x4-crop new 7814972 5.18 0
x66x4-crop old 7794668 5.59 0
x66x4-crop new 7735272 5.48 0
j33x20-crop old 3750868 1.36 0
j33x20-crop new 2062600 1.07 0
j33x20-crop old 3656704 1.27 0
j33x20-crop new 2150012 1.05 0
j33x20-crop old 3588908 1.24 0
j33x20-crop new 1996092 1.11 0
j33x20-crop old 3530188 1.23 0
j33x20-crop new 2230100 1.07 0
j33x20-crop old 3607744 1.28 0
j33x20-crop new 2126212 1.08 0
j33x20-pad old 13164760 3.17 0
j33x20-pad new 2471928 2.08 0
j33x20-pad old 13746928 3.15 0
j33x20-pad new 2454356 2.12 0
j33x20-pad old 12955272 3.36 0
j33x20-pad new 2479556 2.09 0
j33x20-pad old 12942652 3.21 0
j33x20-pad new 2505996 2.13 0
j33x20-pad old 13284868 3.23 0
j33x20-pad new 2512944 2.17 0
x66x20-crop old 21628956 20.33 0
x66x20-crop new 21847344 18.83 0
x66x20-crop old 21177184 18.78 0
x66x20-crop new 22220088 23.24 0
x66x20-crop old 21687860 17.15 0
x66x20-crop new 22627540 16.81 0
x66x20-crop old 21330296 17.72 0
x66x20-crop new 22513568 16.40 0
x66x20-crop old 22086024 17.51 0
x66x20-crop new 21535432 17.96 0
               total        used        free      shared  buff/cache   available
Mem:              62          13          35           3          17          48
Swap:              7           0           7
```

2 パスの写真とノイズの全回分（90 行と `free -g` の前後）:

```
               total        used        free      shared  buff/cache   available
Mem:              62          13          35           3          17          48
Swap:              7           0           7
20250112-DSC05674.jpg-q100 old 342288 1.41 0
20250112-DSC05674.jpg-q100 new 219948 1.58 0
20250112-DSC05674.jpg-q100 old 342132 1.36 0
20250112-DSC05674.jpg-q100 new 219916 1.58 0
20250112-DSC05674.jpg-q100 old 341868 1.36 0
20250112-DSC05674.jpg-q100 new 220060 1.48 0
20250112-DSC05674.jpg-q100 old 342044 1.35 0
20250112-DSC05674.jpg-q100 new 219544 1.58 0
20250112-DSC05674.jpg-q100 old 342168 1.35 0
20250112-DSC05674.jpg-q100 new 220048 1.48 0
20250813-DSC09939.jpg-q100 old 201196 0.80 0
20250813-DSC09939.jpg-q100 new 171656 0.92 0
20250813-DSC09939.jpg-q100 old 201540 0.82 0
20250813-DSC09939.jpg-q100 new 171932 0.95 0
20250813-DSC09939.jpg-q100 old 201556 0.77 0
20250813-DSC09939.jpg-q100 new 171416 0.91 0
20250813-DSC09939.jpg-q100 old 201364 0.77 0
20250813-DSC09939.jpg-q100 new 171772 0.91 0
20250813-DSC09939.jpg-q100 old 202008 0.77 0
20250813-DSC09939.jpg-q100 new 171224 0.87 0
20251129-DSC01781.jpg-q100 old 210752 0.78 0
20251129-DSC01781.jpg-q100 new 176664 0.90 0
20251129-DSC01781.jpg-q100 old 210740 0.78 0
20251129-DSC01781.jpg-q100 new 176436 0.87 0
20251129-DSC01781.jpg-q100 old 210844 0.75 0
20251129-DSC01781.jpg-q100 new 176568 0.91 0
20251129-DSC01781.jpg-q100 old 210860 0.75 0
20251129-DSC01781.jpg-q100 new 176284 0.87 0
20251129-DSC01781.jpg-q100 old 210732 0.75 0
20251129-DSC01781.jpg-q100 new 176572 0.91 0
20260112-DSC02710.jpg-q100 old 210232 0.81 0
20260112-DSC02710.jpg-q100 new 178492 0.90 0
20260112-DSC02710.jpg-q100 old 211052 0.81 0
20260112-DSC02710.jpg-q100 new 178832 0.90 0
20260112-DSC02710.jpg-q100 old 210708 0.81 0
20260112-DSC02710.jpg-q100 new 178308 0.89 0
20260112-DSC02710.jpg-q100 old 210508 0.81 0
20260112-DSC02710.jpg-q100 new 177760 0.89 0
20260112-DSC02710.jpg-q100 old 210884 0.78 0
20260112-DSC02710.jpg-q100 new 178100 0.90 0
20260207-DSC03232.jpg-q100 old 210800 0.82 0
20260207-DSC03232.jpg-q100 new 177352 0.93 0
20260207-DSC03232.jpg-q100 old 210640 0.82 0
20260207-DSC03232.jpg-q100 new 177280 0.93 0
20260207-DSC03232.jpg-q100 old 211180 0.81 0
20260207-DSC03232.jpg-q100 new 177412 0.89 0
20260207-DSC03232.jpg-q100 old 210876 0.82 0
20260207-DSC03232.jpg-q100 new 177420 0.93 0
20260207-DSC03232.jpg-q100 old 210904 0.83 0
20260207-DSC03232.jpg-q100 new 177564 0.94 0
20260411-DSC05818.jpg-q100 old 210996 0.85 0
20260411-DSC05818.jpg-q100 new 178332 0.97 0
20260411-DSC05818.jpg-q100 old 210620 0.85 0
20260411-DSC05818.jpg-q100 new 178552 0.97 0
20260411-DSC05818.jpg-q100 old 210748 0.85 0
20260411-DSC05818.jpg-q100 new 178716 0.96 0
20260411-DSC05818.jpg-q100 old 211032 0.85 0
20260411-DSC05818.jpg-q100 new 178448 0.97 0
20260411-DSC05818.jpg-q100 old 210952 0.85 0
20260411-DSC05818.jpg-q100 new 178216 0.97 0
_DSC1686-Enhanced-NR-1.jpg-q100 old 210892 0.86 0
_DSC1686-Enhanced-NR-1.jpg-q100 new 181100 1.05 0
_DSC1686-Enhanced-NR-1.jpg-q100 old 210572 1.23 0
_DSC1686-Enhanced-NR-1.jpg-q100 new 181240 1.07 0
_DSC1686-Enhanced-NR-1.jpg-q100 old 210772 0.84 0
_DSC1686-Enhanced-NR-1.jpg-q100 new 181212 0.97 0
_DSC1686-Enhanced-NR-1.jpg-q100 old 210848 0.84 0
_DSC1686-Enhanced-NR-1.jpg-q100 new 181092 0.97 0
_DSC1686-Enhanced-NR-1.jpg-q100 old 211032 0.84 0
_DSC1686-Enhanced-NR-1.jpg-q100 new 181200 0.97 0
noise-rgb.png-q90 old 64616 0.21 0
noise-rgb.png-q90 new 45848 0.23 0
noise-rgb.png-q90 old 64584 0.21 0
noise-rgb.png-q90 new 46780 0.23 0
noise-rgb.png-q90 old 64312 0.21 0
noise-rgb.png-q90 new 46076 0.23 0
noise-rgb.png-q90 old 64504 0.21 0
noise-rgb.png-q90 new 46324 0.23 0
noise-rgb.png-q90 old 64620 0.21 0
noise-rgb.png-q90 new 46084 0.22 0
noise-rgb.png-q100 old 66900 0.23 0
noise-rgb.png-q100 new 45544 0.22 0
noise-rgb.png-q100 old 66364 0.24 0
noise-rgb.png-q100 new 46080 0.22 0
noise-rgb.png-q100 old 66632 0.24 0
noise-rgb.png-q100 new 45976 0.22 0
noise-rgb.png-q100 old 66424 0.23 0
noise-rgb.png-q100 new 45980 0.22 0
noise-rgb.png-q100 old 66632 0.23 0
noise-rgb.png-q100 new 45932 0.23 0
               total        used        free      shared  buff/cache   available
Mem:              62          11          37           3          17          50
Swap:              7           0           7
```

#### Step 6 の切り分け: Task 6〜8 で 2 パスが遅くなっていた

- 境界に乗ったので、Task 5 の時点のコミット `fe545b4`（以下 t5。`strings` の目印は 0）も別の worktree・`--target-dir` で作り、**旧 → t5 → 新**を交互に 11 回（慣らし 1 回ずつ）。時間は `date +%s%N` の差（ミリ秒）。値は `<写真> <old|t5|new> <ms> <終了コード>`
- 中央値。**`_DSC1686-Enhanced-NR-1.jpg` が +20.1% で関門を外れた**。t5 は +5.6〜12.0% で、Task 6〜8 で 5〜8% 上乗せされている:

| 写真 | 旧 ms | t5 ms | 新 ms | t5 / 旧 | 新 / 旧 |
|---|---|---|---|---|---|
| 20250112-DSC05674.jpg | 1325 | 1399 | 1504 | +5.6% | +13.5% |
| 20250813-DSC09939.jpg | 800 | 866 | 908 | +8.3% | +13.5% |
| 20251129-DSC01781.jpg | 829 | 911 | 984 | +9.9% | +18.7% |
| 20260112-DSC02710.jpg | 820 | 880 | 926 | +7.3% | +12.9% |
| 20260207-DSC03232.jpg | 801 | 877 | 907 | +9.5% | +13.2% |
| 20260411-DSC05818.jpg | 823 | 900 | 954 | +9.4% | +15.9% |
| _DSC1686-Enhanced-NR-1.jpg | 822 | 921 | 987 | +12.0% | +20.1% |

- callgrind（シンボル付きのビルド、`20251129-DSC01781.jpg` q100）で命令数を比べた: 全体 t5 14,124,613,176 → 新 14,894,263,796（+5.4%）。差のほぼ全部がエンコーダ（`encode_image_optimized` の包含 11.01G → 11.76G）にある
- 原因: 書き込み先が `&mut Vec<u8>` から `&mut JpegBytes`（Task 6）に変わってから、**`JfifWriter::write_bits`（28,309,686 回）と `Symbols::push_block`（819,936 回）がインライン化されなくなった**（t5 ではどちらも呼び出し元に溶けていて関数として出てこない）。出力やアルゴリズムの違いではない
- 直し方と命令数（同じ写真）:

| 版 | 命令数 |
|---|---|
| t5 | 14,124,613,176 |
| 修正前の新 | 14,894,263,796 |
| `JpegBytes::write` の速い経路だけを `#[inline]` にし、塊を足す処理を `#[cold]` の別関数に出す | 14,565,474,258 |
| `write_bits`・`push_block` に `#[inline(always)]`（`JpegBytes` は修正前のまま） | 13,745,046,912 |
| 両方 | **13,524,483,506** |

  両方を採り、`1948c32`（`perf(core): … 2 パスの写真で外れたインライン化を戻す`）にした。`make check` exit 0
- 修正後に同じ 3 者・11 回で測り直した中央値（全写真で新が t5 より速く、新 / 旧は +2.2〜7.0%）:

| 写真 | 旧 ms | t5 ms | 新 ms | t5 / 旧 | 新 / 旧 |
|---|---|---|---|---|---|
| 20250112-DSC05674.jpg | 1281 | 1359 | 1312 | +6.1% | +2.4% |
| 20250813-DSC09939.jpg | 771 | 806 | 804 | +4.5% | +4.3% |
| 20251129-DSC01781.jpg | 749 | 821 | 791 | +9.6% | +5.6% |
| 20260112-DSC02710.jpg | 788 | 830 | 805 | +5.3% | +2.2% |
| 20260207-DSC03232.jpg | 805 | 853 | 828 | +6.0% | +2.9% |
| 20260411-DSC05818.jpg | 829 | 873 | 863 | +5.3% | +4.1% |
| _DSC1686-Enhanced-NR-1.jpg | 830 | 913 | 888 | +10.0% | +7.0% |
| noise-rgb.png | 233 | 205 | 196 | -12.0% | -15.9% |

修正前の 3 者の全回分（231 行と `free -g` の前後）:

```
               total        used        free      shared  buff/cache   available
Mem:              62          10          38           3          17          51
Swap:              7           0           7
20250112-DSC05674.jpg old 1327 0
20250112-DSC05674.jpg t5 1396 0
20250112-DSC05674.jpg new 1506 0
20250112-DSC05674.jpg old 1332 0
20250112-DSC05674.jpg t5 1420 0
20250112-DSC05674.jpg new 1511 0
20250112-DSC05674.jpg old 1329 0
20250112-DSC05674.jpg t5 1400 0
20250112-DSC05674.jpg new 1509 0
20250112-DSC05674.jpg old 1326 0
20250112-DSC05674.jpg t5 1424 0
20250112-DSC05674.jpg new 1501 0
20250112-DSC05674.jpg old 1325 0
20250112-DSC05674.jpg t5 1402 0
20250112-DSC05674.jpg new 1504 0
20250112-DSC05674.jpg old 1320 0
20250112-DSC05674.jpg t5 1399 0
20250112-DSC05674.jpg new 1501 0
20250112-DSC05674.jpg old 1321 0
20250112-DSC05674.jpg t5 1398 0
20250112-DSC05674.jpg new 1499 0
20250112-DSC05674.jpg old 1328 0
20250112-DSC05674.jpg t5 1399 0
20250112-DSC05674.jpg new 1501 0
20250112-DSC05674.jpg old 1325 0
20250112-DSC05674.jpg t5 1393 0
20250112-DSC05674.jpg new 1505 0
20250112-DSC05674.jpg old 1322 0
20250112-DSC05674.jpg t5 1393 0
20250112-DSC05674.jpg new 1511 0
20250112-DSC05674.jpg old 1322 0
20250112-DSC05674.jpg t5 1403 0
20250112-DSC05674.jpg new 1504 0
20250813-DSC09939.jpg old 800 0
20250813-DSC09939.jpg t5 866 0
20250813-DSC09939.jpg new 913 0
20250813-DSC09939.jpg old 804 0
20250813-DSC09939.jpg t5 861 0
20250813-DSC09939.jpg new 908 0
20250813-DSC09939.jpg old 799 0
20250813-DSC09939.jpg t5 857 0
20250813-DSC09939.jpg new 909 0
20250813-DSC09939.jpg old 802 0
20250813-DSC09939.jpg t5 874 0
20250813-DSC09939.jpg new 938 0
20250813-DSC09939.jpg old 827 0
20250813-DSC09939.jpg t5 878 0
20250813-DSC09939.jpg new 921 0
20250813-DSC09939.jpg old 828 0
20250813-DSC09939.jpg t5 879 0
20250813-DSC09939.jpg new 892 0
20250813-DSC09939.jpg old 785 0
20250813-DSC09939.jpg t5 837 0
20250813-DSC09939.jpg new 889 0
20250813-DSC09939.jpg old 786 0
20250813-DSC09939.jpg t5 837 0
20250813-DSC09939.jpg new 889 0
20250813-DSC09939.jpg old 788 0
20250813-DSC09939.jpg t5 871 0
20250813-DSC09939.jpg new 915 0
20250813-DSC09939.jpg old 806 0
20250813-DSC09939.jpg t5 873 0
20250813-DSC09939.jpg new 886 0
20250813-DSC09939.jpg old 793 0
20250813-DSC09939.jpg t5 843 0
20250813-DSC09939.jpg new 896 0
20251129-DSC01781.jpg old 807 0
20251129-DSC01781.jpg t5 903 0
20251129-DSC01781.jpg new 1022 0
20251129-DSC01781.jpg old 870 0
20251129-DSC01781.jpg t5 972 0
20251129-DSC01781.jpg new 990 0
20251129-DSC01781.jpg old 862 0
20251129-DSC01781.jpg t5 941 0
20251129-DSC01781.jpg new 1008 0
20251129-DSC01781.jpg old 829 0
20251129-DSC01781.jpg t5 840 0
20251129-DSC01781.jpg new 894 0
20251129-DSC01781.jpg old 772 0
20251129-DSC01781.jpg t5 843 0
20251129-DSC01781.jpg new 890 0
20251129-DSC01781.jpg old 776 0
20251129-DSC01781.jpg t5 842 0
20251129-DSC01781.jpg new 918 0
20251129-DSC01781.jpg old 821 0
20251129-DSC01781.jpg t5 911 0
20251129-DSC01781.jpg new 984 0
20251129-DSC01781.jpg old 902 0
20251129-DSC01781.jpg t5 979 0
20251129-DSC01781.jpg new 1003 0
20251129-DSC01781.jpg old 863 0
20251129-DSC01781.jpg t5 967 0
20251129-DSC01781.jpg new 998 0
20251129-DSC01781.jpg old 853 0
20251129-DSC01781.jpg t5 949 0
20251129-DSC01781.jpg new 974 0
20251129-DSC01781.jpg old 786 0
20251129-DSC01781.jpg t5 872 0
20251129-DSC01781.jpg new 917 0
20260112-DSC02710.jpg old 822 0
20260112-DSC02710.jpg t5 893 0
20260112-DSC02710.jpg new 948 0
20260112-DSC02710.jpg old 825 0
20260112-DSC02710.jpg t5 1113 0
20260112-DSC02710.jpg new 1957 0
20260112-DSC02710.jpg old 1843 0
20260112-DSC02710.jpg t5 2111 0
20260112-DSC02710.jpg new 926 0
20260112-DSC02710.jpg old 852 0
20260112-DSC02710.jpg t5 874 0
20260112-DSC02710.jpg new 921 0
20260112-DSC02710.jpg old 812 0
20260112-DSC02710.jpg t5 872 0
20260112-DSC02710.jpg new 924 0
20260112-DSC02710.jpg old 812 0
20260112-DSC02710.jpg t5 879 0
20260112-DSC02710.jpg new 921 0
20260112-DSC02710.jpg old 814 0
20260112-DSC02710.jpg t5 872 0
20260112-DSC02710.jpg new 928 0
20260112-DSC02710.jpg old 804 0
20260112-DSC02710.jpg t5 902 0
20260112-DSC02710.jpg new 963 0
20260112-DSC02710.jpg old 796 0
20260112-DSC02710.jpg t5 904 0
20260112-DSC02710.jpg new 921 0
20260112-DSC02710.jpg old 821 0
20260112-DSC02710.jpg t5 858 0
20260112-DSC02710.jpg new 931 0
20260112-DSC02710.jpg old 820 0
20260112-DSC02710.jpg t5 880 0
20260112-DSC02710.jpg new 914 0
20260207-DSC03232.jpg old 802 0
20260207-DSC03232.jpg t5 898 0
20260207-DSC03232.jpg new 911 0
20260207-DSC03232.jpg old 802 0
20260207-DSC03232.jpg t5 880 0
20260207-DSC03232.jpg new 941 0
20260207-DSC03232.jpg old 797 0
20260207-DSC03232.jpg t5 881 0
20260207-DSC03232.jpg new 907 0
20260207-DSC03232.jpg old 831 0
20260207-DSC03232.jpg t5 881 0
20260207-DSC03232.jpg new 901 0
20260207-DSC03232.jpg old 799 0
20260207-DSC03232.jpg t5 847 0
20260207-DSC03232.jpg new 899 0
20260207-DSC03232.jpg old 799 0
20260207-DSC03232.jpg t5 877 0
20260207-DSC03232.jpg new 928 0
20260207-DSC03232.jpg old 819 0
20260207-DSC03232.jpg t5 872 0
20260207-DSC03232.jpg new 886 0
20260207-DSC03232.jpg old 801 0
20260207-DSC03232.jpg t5 848 0
20260207-DSC03232.jpg new 894 0
20260207-DSC03232.jpg old 798 0
20260207-DSC03232.jpg t5 877 0
20260207-DSC03232.jpg new 933 0
20260207-DSC03232.jpg old 816 0
20260207-DSC03232.jpg t5 834 0
20260207-DSC03232.jpg new 887 0
20260207-DSC03232.jpg old 791 0
20260207-DSC03232.jpg t5 869 0
20260207-DSC03232.jpg new 921 0
20260411-DSC05818.jpg old 820 0
20260411-DSC05818.jpg t5 903 0
20260411-DSC05818.jpg new 919 0
20260411-DSC05818.jpg old 815 0
20260411-DSC05818.jpg t5 905 0
20260411-DSC05818.jpg new 912 0
20260411-DSC05818.jpg old 833 0
20260411-DSC05818.jpg t5 909 0
20260411-DSC05818.jpg new 954 0
20260411-DSC05818.jpg old 823 0
20260411-DSC05818.jpg t5 906 0
20260411-DSC05818.jpg new 964 0
20260411-DSC05818.jpg old 843 0
20260411-DSC05818.jpg t5 864 0
20260411-DSC05818.jpg new 960 0
20260411-DSC05818.jpg old 819 0
20260411-DSC05818.jpg t5 880 0
20260411-DSC05818.jpg new 927 0
20260411-DSC05818.jpg old 817 0
20260411-DSC05818.jpg t5 894 0
20260411-DSC05818.jpg new 928 0
20260411-DSC05818.jpg old 819 0
20260411-DSC05818.jpg t5 868 0
20260411-DSC05818.jpg new 915 0
20260411-DSC05818.jpg old 837 0
20260411-DSC05818.jpg t5 900 0
20260411-DSC05818.jpg new 963 0
20260411-DSC05818.jpg old 874 0
20260411-DSC05818.jpg t5 915 0
20260411-DSC05818.jpg new 961 0
20260411-DSC05818.jpg old 857 0
20260411-DSC05818.jpg t5 899 0
20260411-DSC05818.jpg new 958 0
_DSC1686-Enhanced-NR-1.jpg old 849 0
_DSC1686-Enhanced-NR-1.jpg t5 942 0
_DSC1686-Enhanced-NR-1.jpg new 1615 0
_DSC1686-Enhanced-NR-1.jpg old 1904 0
_DSC1686-Enhanced-NR-1.jpg t5 1912 0
_DSC1686-Enhanced-NR-1.jpg new 1016 0
_DSC1686-Enhanced-NR-1.jpg old 861 0
_DSC1686-Enhanced-NR-1.jpg t5 910 0
_DSC1686-Enhanced-NR-1.jpg new 959 0
_DSC1686-Enhanced-NR-1.jpg old 851 0
_DSC1686-Enhanced-NR-1.jpg t5 905 0
_DSC1686-Enhanced-NR-1.jpg new 987 0
_DSC1686-Enhanced-NR-1.jpg old 845 0
_DSC1686-Enhanced-NR-1.jpg t5 910 0
_DSC1686-Enhanced-NR-1.jpg new 957 0
_DSC1686-Enhanced-NR-1.jpg old 822 0
_DSC1686-Enhanced-NR-1.jpg t5 942 0
_DSC1686-Enhanced-NR-1.jpg new 961 0
_DSC1686-Enhanced-NR-1.jpg old 819 0
_DSC1686-Enhanced-NR-1.jpg t5 912 0
_DSC1686-Enhanced-NR-1.jpg new 991 0
_DSC1686-Enhanced-NR-1.jpg old 822 0
_DSC1686-Enhanced-NR-1.jpg t5 934 0
_DSC1686-Enhanced-NR-1.jpg new 995 0
_DSC1686-Enhanced-NR-1.jpg old 815 0
_DSC1686-Enhanced-NR-1.jpg t5 931 0
_DSC1686-Enhanced-NR-1.jpg new 987 0
_DSC1686-Enhanced-NR-1.jpg old 815 0
_DSC1686-Enhanced-NR-1.jpg t5 890 0
_DSC1686-Enhanced-NR-1.jpg new 946 0
_DSC1686-Enhanced-NR-1.jpg old 816 0
_DSC1686-Enhanced-NR-1.jpg t5 921 0
_DSC1686-Enhanced-NR-1.jpg new 944 0
               total        used        free      shared  buff/cache   available
Mem:              62          11          37           3          17          50
Swap:              7           0           7
```

修正後の 3 者の全回分（264 行と `free -g` の前後。ノイズは品質 100）:

```
               total        used        free      shared  buff/cache   available
Mem:              62          13          27           5          27          48
Swap:              7           0           7
20250112-DSC05674.jpg old 1288 0
20250112-DSC05674.jpg t5 1359 0
20250112-DSC05674.jpg new 1263 0
20250112-DSC05674.jpg old 1256 0
20250112-DSC05674.jpg t5 1315 0
20250112-DSC05674.jpg new 1310 0
20250112-DSC05674.jpg old 1284 0
20250112-DSC05674.jpg t5 1301 0
20250112-DSC05674.jpg new 1312 0
20250112-DSC05674.jpg old 1247 0
20250112-DSC05674.jpg t5 1349 0
20250112-DSC05674.jpg new 1308 0
20250112-DSC05674.jpg old 1281 0
20250112-DSC05674.jpg t5 1299 0
20250112-DSC05674.jpg new 1264 0
20250112-DSC05674.jpg old 1250 0
20250112-DSC05674.jpg t5 1311 0
20250112-DSC05674.jpg new 1330 0
20250112-DSC05674.jpg old 1315 0
20250112-DSC05674.jpg t5 1409 0
20250112-DSC05674.jpg new 1350 0
20250112-DSC05674.jpg old 1324 0
20250112-DSC05674.jpg t5 1387 0
20250112-DSC05674.jpg new 1347 0
20250112-DSC05674.jpg old 2054 0
20250112-DSC05674.jpg t5 2916 0
20250112-DSC05674.jpg new 1377 0
20250112-DSC05674.jpg old 1276 0
20250112-DSC05674.jpg t5 1371 0
20250112-DSC05674.jpg new 1301 0
20250112-DSC05674.jpg old 1261 0
20250112-DSC05674.jpg t5 1360 0
20250112-DSC05674.jpg new 1314 0
20250813-DSC09939.jpg old 773 0
20250813-DSC09939.jpg t5 838 0
20250813-DSC09939.jpg new 817 0
20250813-DSC09939.jpg old 763 0
20250813-DSC09939.jpg t5 806 0
20250813-DSC09939.jpg new 806 0
20250813-DSC09939.jpg old 749 0
20250813-DSC09939.jpg t5 804 0
20250813-DSC09939.jpg new 804 0
20250813-DSC09939.jpg old 776 0
20250813-DSC09939.jpg t5 838 0
20250813-DSC09939.jpg new 773 0
20250813-DSC09939.jpg old 755 0
20250813-DSC09939.jpg t5 805 0
20250813-DSC09939.jpg new 776 0
20250813-DSC09939.jpg old 753 0
20250813-DSC09939.jpg t5 829 0
20250813-DSC09939.jpg new 802 0
20250813-DSC09939.jpg old 807 0
20250813-DSC09939.jpg t5 809 0
20250813-DSC09939.jpg new 778 0
20250813-DSC09939.jpg old 758 0
20250813-DSC09939.jpg t5 806 0
20250813-DSC09939.jpg new 806 0
20250813-DSC09939.jpg old 774 0
20250813-DSC09939.jpg t5 801 0
20250813-DSC09939.jpg new 779 0
20250813-DSC09939.jpg old 771 0
20250813-DSC09939.jpg t5 804 0
20250813-DSC09939.jpg new 822 0
20250813-DSC09939.jpg old 775 0
20250813-DSC09939.jpg t5 810 0
20250813-DSC09939.jpg new 806 0
20251129-DSC01781.jpg old 757 0
20251129-DSC01781.jpg t5 839 0
20251129-DSC01781.jpg new 809 0
20251129-DSC01781.jpg old 754 0
20251129-DSC01781.jpg t5 835 0
20251129-DSC01781.jpg new 802 0
20251129-DSC01781.jpg old 756 0
20251129-DSC01781.jpg t5 808 0
20251129-DSC01781.jpg new 782 0
20251129-DSC01781.jpg old 758 0
20251129-DSC01781.jpg t5 808 0
20251129-DSC01781.jpg new 779 0
20251129-DSC01781.jpg old 738 0
20251129-DSC01781.jpg t5 847 0
20251129-DSC01781.jpg new 791 0
20251129-DSC01781.jpg old 739 0
20251129-DSC01781.jpg t5 810 0
20251129-DSC01781.jpg new 781 0
20251129-DSC01781.jpg old 737 0
20251129-DSC01781.jpg t5 804 0
20251129-DSC01781.jpg new 783 0
20251129-DSC01781.jpg old 749 0
20251129-DSC01781.jpg t5 821 0
20251129-DSC01781.jpg new 780 0
20251129-DSC01781.jpg old 738 0
20251129-DSC01781.jpg t5 832 0
20251129-DSC01781.jpg new 809 0
20251129-DSC01781.jpg old 755 0
20251129-DSC01781.jpg t5 809 0
20251129-DSC01781.jpg new 808 0
20251129-DSC01781.jpg old 749 0
20251129-DSC01781.jpg t5 834 0
20251129-DSC01781.jpg new 814 0
20260112-DSC02710.jpg old 799 0
20260112-DSC02710.jpg t5 823 0
20260112-DSC02710.jpg new 831 0
20260112-DSC02710.jpg old 788 0
20260112-DSC02710.jpg t5 826 0
20260112-DSC02710.jpg new 805 0
20260112-DSC02710.jpg old 771 0
20260112-DSC02710.jpg t5 860 0
20260112-DSC02710.jpg new 801 0
20260112-DSC02710.jpg old 790 0
20260112-DSC02710.jpg t5 827 0
20260112-DSC02710.jpg new 805 0
20260112-DSC02710.jpg old 776 0
20260112-DSC02710.jpg t5 829 0
20260112-DSC02710.jpg new 805 0
20260112-DSC02710.jpg old 788 0
20260112-DSC02710.jpg t5 840 0
20260112-DSC02710.jpg new 801 0
20260112-DSC02710.jpg old 792 0
20260112-DSC02710.jpg t5 873 0
20260112-DSC02710.jpg new 803 0
20260112-DSC02710.jpg old 796 0
20260112-DSC02710.jpg t5 829 0
20260112-DSC02710.jpg new 836 0
20260112-DSC02710.jpg old 775 0
20260112-DSC02710.jpg t5 864 0
20260112-DSC02710.jpg new 833 0
20260112-DSC02710.jpg old 771 0
20260112-DSC02710.jpg t5 834 0
20260112-DSC02710.jpg new 830 0
20260112-DSC02710.jpg old 792 0
20260112-DSC02710.jpg t5 830 0
20260112-DSC02710.jpg new 827 0
20260207-DSC03232.jpg old 780 0
20260207-DSC03232.jpg t5 845 0
20260207-DSC03232.jpg new 820 0
20260207-DSC03232.jpg old 833 0
20260207-DSC03232.jpg t5 887 0
20260207-DSC03232.jpg new 850 0
20260207-DSC03232.jpg old 833 0
20260207-DSC03232.jpg t5 865 0
20260207-DSC03232.jpg new 828 0
20260207-DSC03232.jpg old 823 0
20260207-DSC03232.jpg t5 855 0
20260207-DSC03232.jpg new 824 0
20260207-DSC03232.jpg old 805 0
20260207-DSC03232.jpg t5 853 0
20260207-DSC03232.jpg new 855 0
20260207-DSC03232.jpg old 1282 0
20260207-DSC03232.jpg t5 1799 0
20260207-DSC03232.jpg new 1960 0
20260207-DSC03232.jpg old 835 0
20260207-DSC03232.jpg t5 853 0
20260207-DSC03232.jpg new 851 0
20260207-DSC03232.jpg old 800 0
20260207-DSC03232.jpg t5 839 0
20260207-DSC03232.jpg new 808 0
20260207-DSC03232.jpg old 800 0
20260207-DSC03232.jpg t5 854 0
20260207-DSC03232.jpg new 807 0
20260207-DSC03232.jpg old 791 0
20260207-DSC03232.jpg t5 835 0
20260207-DSC03232.jpg new 811 0
20260207-DSC03232.jpg old 794 0
20260207-DSC03232.jpg t5 835 0
20260207-DSC03232.jpg new 831 0
20260411-DSC05818.jpg old 807 0
20260411-DSC05818.jpg t5 888 0
20260411-DSC05818.jpg new 866 0
20260411-DSC05818.jpg old 829 0
20260411-DSC05818.jpg t5 855 0
20260411-DSC05818.jpg new 831 0
20260411-DSC05818.jpg old 829 0
20260411-DSC05818.jpg t5 870 0
20260411-DSC05818.jpg new 864 0
20260411-DSC05818.jpg old 807 0
20260411-DSC05818.jpg t5 855 0
20260411-DSC05818.jpg new 839 0
20260411-DSC05818.jpg old 808 0
20260411-DSC05818.jpg t5 873 0
20260411-DSC05818.jpg new 870 0
20260411-DSC05818.jpg old 829 0
20260411-DSC05818.jpg t5 892 0
20260411-DSC05818.jpg new 831 0
20260411-DSC05818.jpg old 832 0
20260411-DSC05818.jpg t5 855 0
20260411-DSC05818.jpg new 862 0
20260411-DSC05818.jpg old 826 0
20260411-DSC05818.jpg t5 866 0
20260411-DSC05818.jpg new 1528 0
20260411-DSC05818.jpg old 1866 0
20260411-DSC05818.jpg t5 1730 0
20260411-DSC05818.jpg new 882 0
20260411-DSC05818.jpg old 829 0
20260411-DSC05818.jpg t5 878 0
20260411-DSC05818.jpg new 863 0
20260411-DSC05818.jpg old 817 0
20260411-DSC05818.jpg t5 873 0
20260411-DSC05818.jpg new 854 0
_DSC1686-Enhanced-NR-1.jpg old 838 0
_DSC1686-Enhanced-NR-1.jpg t5 890 0
_DSC1686-Enhanced-NR-1.jpg new 891 0
_DSC1686-Enhanced-NR-1.jpg old 813 0
_DSC1686-Enhanced-NR-1.jpg t5 884 0
_DSC1686-Enhanced-NR-1.jpg new 879 0
_DSC1686-Enhanced-NR-1.jpg old 829 0
_DSC1686-Enhanced-NR-1.jpg t5 919 0
_DSC1686-Enhanced-NR-1.jpg new 862 0
_DSC1686-Enhanced-NR-1.jpg old 812 0
_DSC1686-Enhanced-NR-1.jpg t5 913 0
_DSC1686-Enhanced-NR-1.jpg new 891 0
_DSC1686-Enhanced-NR-1.jpg old 832 0
_DSC1686-Enhanced-NR-1.jpg t5 885 0
_DSC1686-Enhanced-NR-1.jpg new 857 0
_DSC1686-Enhanced-NR-1.jpg old 830 0
_DSC1686-Enhanced-NR-1.jpg t5 881 0
_DSC1686-Enhanced-NR-1.jpg new 860 0
_DSC1686-Enhanced-NR-1.jpg old 815 0
_DSC1686-Enhanced-NR-1.jpg t5 886 0
_DSC1686-Enhanced-NR-1.jpg new 858 0
_DSC1686-Enhanced-NR-1.jpg old 835 0
_DSC1686-Enhanced-NR-1.jpg t5 915 0
_DSC1686-Enhanced-NR-1.jpg new 888 0
_DSC1686-Enhanced-NR-1.jpg old 809 0
_DSC1686-Enhanced-NR-1.jpg t5 919 0
_DSC1686-Enhanced-NR-1.jpg new 939 0
_DSC1686-Enhanced-NR-1.jpg old 870 0
_DSC1686-Enhanced-NR-1.jpg t5 956 0
_DSC1686-Enhanced-NR-1.jpg new 930 0
_DSC1686-Enhanced-NR-1.jpg old 858 0
_DSC1686-Enhanced-NR-1.jpg t5 940 0
_DSC1686-Enhanced-NR-1.jpg new 920 0
noise-rgb.png old 231 0
noise-rgb.png t5 204 0
noise-rgb.png new 192 0
noise-rgb.png old 232 0
noise-rgb.png t5 203 0
noise-rgb.png new 196 0
noise-rgb.png old 229 0
noise-rgb.png t5 205 0
noise-rgb.png new 194 0
noise-rgb.png old 230 0
noise-rgb.png t5 200 0
noise-rgb.png new 344 0
noise-rgb.png old 423 0
noise-rgb.png t5 353 0
noise-rgb.png new 249 0
noise-rgb.png old 393 0
noise-rgb.png t5 434 0
noise-rgb.png new 465 0
noise-rgb.png old 466 0
noise-rgb.png t5 403 0
noise-rgb.png new 383 0
noise-rgb.png old 432 0
noise-rgb.png t5 346 0
noise-rgb.png new 217 0
noise-rgb.png old 233 0
noise-rgb.png t5 205 0
noise-rgb.png new 195 0
noise-rgb.png old 225 0
noise-rgb.png t5 205 0
noise-rgb.png new 192 0
noise-rgb.png old 234 0
noise-rgb.png t5 217 0
noise-rgb.png new 190 0
               total        used        free      shared  buff/cache   available
Mem:              62          14          26           5          27          48
Swap:              7           0           7
```

#### 最終ビルド（`1948c32`）での確かめ直し

ノイズの画像は前のスクラッチが消えていたので同じコマンドで作り直した（画素は別物。ファイルは 15,019,730 B）。j33・x66・写真 10 枚・p33・w33・a33・x33 も同じ手順で作り直した。

- **出力（Step 2）**: 同じ 44 件。44 件すべてで `pinned_old_vs_new=0`・`pinned_old_vs_old=0`、終了コード 0/0/0、サイズも一致（ノイズ以外の 42 件のサイズは前回と同じ）。生の差の位置は 72・74 だけ。`--max-size 1` の新の stderr は `quality: 67%`（crop）と `quality: 41%`（pad）

```
j33-crop exit=0/0/0 size_old=1634152 size_new=1634152 raw_old_vs_new=1[74 ] raw_old_vs_old=1[74 ] pinned_old_vs_new=0 pinned_old_vs_old=0
j33-pad exit=0/0/0 size_old=3699350 size_new=3699350 raw_old_vs_new=1[74 ] raw_old_vs_old=2[72 74 ] pinned_old_vs_new=0 pinned_old_vs_old=0
j33-pad-e exit=0/0/0 size_old=4168328 size_new=4168328 raw_old_vs_new=1[74 ] raw_old_vs_old=1[74 ] pinned_old_vs_new=0 pinned_old_vs_old=0
j33-quality exit=0/0/0 size_old=3636721 size_new=3636721 raw_old_vs_new=1[74 ] raw_old_vs_old=1[74 ] pinned_old_vs_new=0 pinned_old_vs_old=0
p33-crop exit=0/0/0 size_old=1634288 size_new=1634288 raw_old_vs_new=1[74 ] raw_old_vs_old=1[74 ] pinned_old_vs_new=0 pinned_old_vs_old=0
p33-pad exit=0/0/0 size_old=3699504 size_new=3699504 raw_old_vs_new=1[74 ] raw_old_vs_old=1[74 ] pinned_old_vs_new=0 pinned_old_vs_old=0
p33-pad-e exit=0/0/0 size_old=4169717 size_new=4169717 raw_old_vs_new=1[74 ] raw_old_vs_old=1[74 ] pinned_old_vs_new=0 pinned_old_vs_old=0
p33-quality exit=0/0/0 size_old=3638353 size_new=3638353 raw_old_vs_new=1[74 ] raw_old_vs_old=1[74 ] pinned_old_vs_new=0 pinned_old_vs_old=0
w33-crop exit=0/0/0 size_old=1143113 size_new=1143113 raw_old_vs_new=1[74 ] raw_old_vs_old=1[74 ] pinned_old_vs_new=0 pinned_old_vs_old=0
w33-pad exit=0/0/0 size_old=2520958 size_new=2520958 raw_old_vs_new=1[74 ] raw_old_vs_old=1[74 ] pinned_old_vs_new=0 pinned_old_vs_old=0
w33-pad-e exit=0/0/0 size_old=2418911 size_new=2418911 raw_old_vs_new=1[74 ] raw_old_vs_old=1[74 ] pinned_old_vs_new=0 pinned_old_vs_old=0
w33-quality exit=0/0/0 size_old=1981612 size_new=1981612 raw_old_vs_new=1[74 ] raw_old_vs_old=1[74 ] pinned_old_vs_new=0 pinned_old_vs_old=0
a33-crop exit=0/0/0 size_old=881273 size_new=881273 raw_old_vs_new=1[74 ] raw_old_vs_old=1[74 ] pinned_old_vs_new=0 pinned_old_vs_old=0
a33-pad exit=0/0/0 size_old=1935691 size_new=1935691 raw_old_vs_new=1[74 ] raw_old_vs_old=1[74 ] pinned_old_vs_new=0 pinned_old_vs_old=0
a33-pad-e exit=0/0/0 size_old=1873956 size_new=1873956 raw_old_vs_new=1[74 ] raw_old_vs_old=1[74 ] pinned_old_vs_new=0 pinned_old_vs_old=0
a33-quality exit=0/0/0 size_old=1515667 size_new=1515667 raw_old_vs_new=1[74 ] raw_old_vs_old=1[74 ] pinned_old_vs_new=0 pinned_old_vs_old=0
x33-crop exit=0/0/0 size_old=1316674 size_new=1316674 raw_old_vs_new=1[74 ] raw_old_vs_old=1[74 ] pinned_old_vs_new=0 pinned_old_vs_old=0
x33-pad exit=0/0/0 size_old=3076627 size_new=3076627 raw_old_vs_new=1[74 ] raw_old_vs_old=1[74 ] pinned_old_vs_new=0 pinned_old_vs_old=0
x33-pad-e exit=0/0/0 size_old=3080845 size_new=3080845 raw_old_vs_new=1[74 ] raw_old_vs_old=2[72 74 ] pinned_old_vs_new=0 pinned_old_vs_old=0
x33-quality exit=0/0/0 size_old=2607496 size_new=2607496 raw_old_vs_new=1[74 ] raw_old_vs_old=1[74 ] pinned_old_vs_new=0 pinned_old_vs_old=0
x66-crop exit=0/0/0 size_old=4908527 size_new=4908527 raw_old_vs_new=1[74 ] raw_old_vs_old=1[74 ] pinned_old_vs_new=0 pinned_old_vs_old=0
x66-pad exit=0/0/0 size_old=5960445 size_new=5960445 raw_old_vs_new=1[74 ] raw_old_vs_old=1[74 ] pinned_old_vs_new=0 pinned_old_vs_old=0
x66-pad-e exit=0/0/0 size_old=6054277 size_new=6054277 raw_old_vs_new=2[72 74 ] raw_old_vs_old=2[72 74 ] pinned_old_vs_new=0 pinned_old_vs_old=0
x66-quality exit=0/0/0 size_old=5705362 size_new=5705362 raw_old_vs_new=1[74 ] raw_old_vs_old=1[74 ] pinned_old_vs_new=0 pinned_old_vs_old=0
j33-crop-max1 exit=0/0/0 size_old=1041033 size_new=1041033 raw_old_vs_new=1[74 ] raw_old_vs_old=1[74 ] pinned_old_vs_new=0 pinned_old_vs_old=0
[1/1] j33.jpg → j33_processed.jpg (1.0 MB, quality: 67%) ✓
j33-pad-max1 exit=0/0/0 size_old=1046683 size_new=1046683 raw_old_vs_new=1[74 ] raw_old_vs_old=1[74 ] pinned_old_vs_new=0 pinned_old_vs_old=0
[1/1] j33.jpg → j33_processed.jpg (1.0 MB, quality: 41%) ✓
j33-crop-w1080 exit=0/0/0 size_old=164496 size_new=164496 raw_old_vs_new=1[74 ] raw_old_vs_old=1[74 ] pinned_old_vs_new=0 pinned_old_vs_old=0
j33-pad-w1080 exit=0/0/0 size_old=132929 size_new=132929 raw_old_vs_new=1[74 ] raw_old_vs_old=1[74 ] pinned_old_vs_new=0 pinned_old_vs_old=0
noise-rgb-q90 exit=0/0/0 size_old=8769047 size_new=8769047 raw_old_vs_new=1[74 ] raw_old_vs_old=1[74 ] pinned_old_vs_new=0 pinned_old_vs_old=0
noise-rgb-q100 exit=0/0/0 size_old=14611179 size_new=14611179 raw_old_vs_new=1[74 ] raw_old_vs_old=1[74 ] pinned_old_vs_new=0 pinned_old_vs_old=0
20250112-DSC05674-q95 exit=0/0/0 size_old=24699357 size_new=24699357 raw_old_vs_new=1[74 ] raw_old_vs_old=1[74 ] pinned_old_vs_new=0 pinned_old_vs_old=0
20250112-DSC05674-q100 exit=0/0/0 size_old=44169220 size_new=44169220 raw_old_vs_new=1[74 ] raw_old_vs_old=1[74 ] pinned_old_vs_new=0 pinned_old_vs_old=0
20250813-DSC09939-q95 exit=0/0/0 size_old=12368984 size_new=12368984 raw_old_vs_new=1[74 ] raw_old_vs_old=1[74 ] pinned_old_vs_new=0 pinned_old_vs_old=0
20250813-DSC09939-q100 exit=0/0/0 size_old=23852234 size_new=23852234 raw_old_vs_new=1[74 ] raw_old_vs_old=1[74 ] pinned_old_vs_new=0 pinned_old_vs_old=0
20251129-DSC01781-q95 exit=0/0/0 size_old=10642232 size_new=10642232 raw_old_vs_new=1[74 ] raw_old_vs_old=1[74 ] pinned_old_vs_new=0 pinned_old_vs_old=0
20251129-DSC01781-q100 exit=0/0/0 size_old=21879329 size_new=21879329 raw_old_vs_new=1[74 ] raw_old_vs_old=1[74 ] pinned_old_vs_new=0 pinned_old_vs_old=0
20260112-DSC02710-q95 exit=0/0/0 size_old=12343969 size_new=12343969 raw_old_vs_new=1[74 ] raw_old_vs_old=2[72 74 ] pinned_old_vs_new=0 pinned_old_vs_old=0
20260112-DSC02710-q100 exit=0/0/0 size_old=23564256 size_new=23564256 raw_old_vs_new=1[74 ] raw_old_vs_old=1[74 ] pinned_old_vs_new=0 pinned_old_vs_old=0
20260207-DSC03232-q95 exit=0/0/0 size_old=12958135 size_new=12958135 raw_old_vs_new=1[74 ] raw_old_vs_old=1[74 ] pinned_old_vs_new=0 pinned_old_vs_old=0
20260207-DSC03232-q100 exit=0/0/0 size_old=26026389 size_new=26026389 raw_old_vs_new=1[74 ] raw_old_vs_old=1[74 ] pinned_old_vs_new=0 pinned_old_vs_old=0
20260411-DSC05818-q95 exit=0/0/0 size_old=11641256 size_new=11641256 raw_old_vs_new=1[74 ] raw_old_vs_old=1[74 ] pinned_old_vs_new=0 pinned_old_vs_old=0
20260411-DSC05818-q100 exit=0/0/0 size_old=24275768 size_new=24275768 raw_old_vs_new=1[74 ] raw_old_vs_old=1[74 ] pinned_old_vs_new=0 pinned_old_vs_old=0
_DSC1686-Enhanced-NR-1-q95 exit=0/0/0 size_old=6447438 size_new=6447438 raw_old_vs_new=1[74 ] raw_old_vs_old=1[74 ] pinned_old_vs_new=0 pinned_old_vs_old=0
_DSC1686-Enhanced-NR-1-q100 exit=0/0/0 size_old=19756931 size_new=19756931 raw_old_vs_new=1[74 ] raw_old_vs_old=1[74 ] pinned_old_vs_new=0 pinned_old_vs_old=0
```

- **2 パスに入る写真（Step 4）**: 写真の 24 行と j33 の pad の 1 行は前回と同じ。ノイズは作り直したので `file`・`output` だけが変わり、品質 90・100 とも `passes=2`

```
j33.jpg 3738x4672 file=5718119 symbols=17338266 per_pixel=0.993 output=2986275 passes=1
x66.jxl 6656x8320 file=5330921 symbols=55737165 per_pixel=1.006 output=8822300 passes=1
photos/20250112-DSC05674.jpg 4672x5840 file=28619064 symbols=124946880 per_pixel=4.579 output=24697788 passes=1
photos/20250813-DSC09939.jpg 3653x4566 file=23272508 symbols=50544669 per_pixel=3.030 output=12367422 passes=1
photos/20251129-DSC01781.jpg 3738x4672 file=21644270 symbols=43873926 per_pixel=2.512 output=10640668 passes=1
photos/20260112-DSC02710.jpg 3738x4672 file=23426955 symbols=50708505 per_pixel=2.904 output=12342402 passes=1
photos/20260207-DSC03232.jpg 3738x4672 file=22485232 symbols=52641321 per_pixel=3.014 output=12956571 passes=1
photos/20260404-DSC05527.jpg 4672x5840 file=23175925 symbols=80651169 per_pixel=2.956 output=20147422 passes=1
photos/20260411-DSC05818.jpg 3738x4672 file=23508670 symbols=47166306 per_pixel=2.701 output=11639692 passes=1
photos/20260505-DSC06571.jpg 4672x5840 file=22652599 symbols=78120483 per_pixel=2.863 output=19139140 passes=1
photos/20260505-DSC06657.jpg 4672x5840 file=29323445 symbols=101502957 per_pixel=3.720 output=24224121 passes=1
photos/_DSC1686-Enhanced-NR-1.jpg 3738x4672 file=26213782 symbols=32940252 per_pixel=1.886 output=6445900 passes=1
j33.jpg 3738x4672 file=5718119 symbols=36613467 per_pixel=2.097 output=6998872 passes=1
x66.jxl 6656x8320 file=5330921 symbols=146904318 per_pixel=2.653 output=26646806 passes=1
photos/20250112-DSC05674.jpg 4672x5840 file=28619064 symbols=133693950 per_pixel=4.900 output=44167651 passes=2
photos/20250813-DSC09939.jpg 3653x4566 file=23272508 symbols=81730029 per_pixel=4.900 output=23850672 passes=2
photos/20251129-DSC01781.jpg 3738x4672 file=21644270 symbols=85573284 per_pixel=4.900 output=21877765 passes=2
photos/20260112-DSC02710.jpg 3738x4672 file=23426955 symbols=85573284 per_pixel=4.900 output=23562689 passes=2
photos/20260207-DSC03232.jpg 3738x4672 file=22485232 symbols=85573284 per_pixel=4.900 output=26024825 passes=2
photos/20260404-DSC05527.jpg 4672x5840 file=23175925 symbols=104934567 per_pixel=3.846 output=31410537 passes=1
photos/20260411-DSC05818.jpg 3738x4672 file=23508670 symbols=85573284 per_pixel=4.900 output=24274204 passes=2
photos/20260505-DSC06571.jpg 4672x5840 file=22652599 symbols=100552917 per_pixel=3.685 output=30414478 passes=1
photos/20260505-DSC06657.jpg 4672x5840 file=29323445 symbols=126204093 per_pixel=4.625 output=38659776 passes=1
photos/_DSC1686-Enhanced-NR-1.jpg 3738x4672 file=26213782 symbols=85573284 per_pixel=4.900 output=19755393 passes=2
noise-rgb.png 2000x2500 file=15019730 symbols=24499998 per_pixel=4.900 output=8768417 passes=2
noise-rgb.png 2000x2500 file=15019730 symbols=24499998 per_pixel=4.900 output=14610549 passes=2
j33.jpg 7008x8760 file=5718119 symbols=29979567 per_pixel=0.488 output=3697792 passes=1
```

- **メモリ（Step 3）**: 確保の大きさは変えていないので massif はやり直していない。CLI のピーク RSS（j33、5 回の中央値）は crop 158,736 KB・pad 134,980 KB で、前回（158,900・135,112）と同じ水準（全回分は下の速さの 1 ブロック目）
- **`budget_batch --log`（x66×20 crop、予算は CLI と同じ物理メモリの 1/2 = 33,525,633,024 B）**: Acquire 20 回、同時に借りる最大数は **旧 13・新 13**、`max_in_use=32905852629 files=20 failed=0` も新旧同じ
- **速さ（Step 6）**: 利用者によると、**この計測の間マシンは PowerSave モード**で、どれも 1 回目の 2〜3 倍の時間がかかった。旧と新は同じ条件で交互に測っているので、比で判定する。
  開始時と終了時の `free -g` の available は 49・51。5 件はすべて 5% 以内（5 件とも新のほうが速い）、2 パスの写真は +6.0% 以内（関門は +20%）。ノイズは記録だけ:

| 件 | 旧 秒 | 新 秒 | 新 / 旧 | 旧 RSS (KB) | 新 RSS (KB) |
|---|---|---|---|---|---|
| j33-crop | 0.47 | 0.39 | -17.0% | 216,732 | 158,736 |
| j33-pad | 1.81 | 2.02 | +11.6% | 731,028 | 134,980 |
| x33x8-crop | 9.90 | 9.34 | -5.7% | 6,789,584 | 6,808,856 |
| x66x4-crop | 15.61 | 15.58 | -0.2% | 7,878,584 | 7,833,316 |
| j33x20-crop | 3.06 | 2.71 | -11.4% | 3,800,692 | 2,399,080 |
| j33x20-pad | 8.29 | 5.67 | -31.6% | 13,413,256 | 2,483,812 |
| x66x20-crop | 47.47 | 46.31 | -2.4% | 22,002,248 | 22,214,640 |
| 20250112-DSC05674.jpg-q100 | 4.15 | 4.02 | -3.1% | 342,220 | 217,816 |
| 20250813-DSC09939.jpg-q100 | 1.97 | 1.87 | -5.1% | 201,548 | 169,452 |
| 20251129-DSC01781.jpg-q100 | 2.40 | 2.52 | +5.0% | 210,712 | 174,456 |
| 20260112-DSC02710.jpg-q100 | 2.43 | 2.53 | +4.1% | 210,968 | 176,404 |
| 20260207-DSC03232.jpg-q100 | 1.80 | 1.87 | +3.9% | 210,864 | 175,176 |
| 20260411-DSC05818.jpg-q100 | 1.87 | 1.91 | +2.1% | 210,800 | 176,288 |
| _DSC1686-Enhanced-NR-1.jpg-q100 | 1.84 | 1.95 | +6.0% | 210,972 | 178,972 |
| noise-rgb.png-q90 | 0.45 | 0.43 | -4.4% | 64,508 | 44,524 |
| noise-rgb.png-q100 | 0.50 | 0.41 | -18.0% | 66,836 | 44,256 |

  j33 の 1 枚の pad（+11.6%）は判定する 5 件に入っていない（j33×20 の pad は −31.6%）。PowerSave で測り直すことは利用者と相談のうえでしなかった

```
               total        used        free      shared  buff/cache   available
Mem:              62          12          27           5          28          49
Swap:              7           0           7
               total        used        free      shared  buff/cache   available
Mem:              62          12          27           5          28          49
Swap:              7           0           7
               total        used        free      shared  buff/cache   available
Mem:              62          12          27           5          28          49
Swap:              7           0           7
j33-crop old 216732 0.49 0
j33-crop new 159220 0.39 0
j33-crop old 216764 0.47 0
j33-crop new 159168 0.38 0
j33-crop old 216308 0.47 0
j33-crop new 158736 0.39 0
j33-crop old 216772 0.47 0
j33-crop new 158708 0.39 0
j33-crop old 216568 0.49 0
j33-crop new 158648 0.39 0
j33-pad old 730836 1.23 0
j33-pad new 134740 0.81 0
j33-pad old 731028 1.25 0
j33-pad new 135172 0.81 0
j33-pad old 730688 1.81 0
j33-pad new 134852 2.02 0
j33-pad old 731492 2.95 0
j33-pad new 135088 2.03 0
j33-pad old 731264 3.25 0
j33-pad new 134980 2.17 0
               total        used        free      shared  buff/cache   available
Mem:              62          12          27           5          27          49
Swap:              7           0           7
x33x8-crop old 6786152 10.70 0
x33x8-crop new 6842568 10.07 0
x33x8-crop old 6878472 9.90 0
x33x8-crop new 6808856 9.34 0
x33x8-crop old 6789584 10.10 0
x33x8-crop new 6816732 9.12 0
x33x8-crop old 6781624 9.53 0
x33x8-crop new 6775764 8.92 0
x33x8-crop old 6809564 9.63 0
x33x8-crop new 6767536 9.56 0
x66x4-crop old 7889912 17.10 0
x66x4-crop new 7879876 15.83 0
x66x4-crop old 7887372 18.27 0
x66x4-crop new 7803856 16.21 0
x66x4-crop old 7878584 15.55 0
x66x4-crop new 7804116 15.58 0
x66x4-crop old 7860720 15.61 0
x66x4-crop new 7833316 14.97 0
x66x4-crop old 7871936 14.27 0
x66x4-crop new 7835732 14.66 0
j33x20-crop old 3758140 3.06 0
j33x20-crop new 2550532 2.62 0
j33x20-crop old 3811248 3.16 0
j33x20-crop new 2399080 2.96 0
j33x20-crop old 3885344 3.12 0
j33x20-crop new 2416892 2.71 0
j33x20-crop old 3800692 3.06 0
j33x20-crop new 2342684 2.74 0
j33x20-crop old 3774068 3.03 0
j33x20-crop new 2224660 2.65 0
j33x20-pad old 13408852 7.54 0
j33x20-pad new 2518592 5.18 0
j33x20-pad old 13484196 8.38 0
j33x20-pad new 2505916 5.69 0
j33x20-pad old 13413256 8.29 0
j33x20-pad new 2482520 5.67 0
j33x20-pad old 13370912 8.35 0
j33x20-pad new 2483812 5.61 0
j33x20-pad old 13515604 8.19 0
j33x20-pad new 2470132 5.71 0
x66x20-crop old 22531828 45.97 0
x66x20-crop new 21873444 44.09 0
x66x20-crop old 22015896 47.64 0
x66x20-crop new 21925444 46.31 0
x66x20-crop old 22002248 47.47 0
x66x20-crop new 23385744 63.10 0
x66x20-crop old 21317460 50.51 0
x66x20-crop new 22214640 44.39 0
x66x20-crop old 21287976 47.07 0
x66x20-crop new 22274724 46.53 0
               total        used        free      shared  buff/cache   available
Mem:              62          13          23           5          30          48
Swap:              7           0           7
               total        used        free      shared  buff/cache   available
Mem:              62          13          23           5          30          48
Swap:              7           0           7
20250112-DSC05674.jpg-q100 old 342424 3.47 0
20250112-DSC05674.jpg-q100 new 218312 3.19 0
20250112-DSC05674.jpg-q100 old 342088 2.93 0
20250112-DSC05674.jpg-q100 new 217816 3.92 0
20250112-DSC05674.jpg-q100 old 342220 8.01 0
20250112-DSC05674.jpg-q100 new 218084 9.42 0
20250112-DSC05674.jpg-q100 old 342220 4.33 0
20250112-DSC05674.jpg-q100 new 217732 4.10 0
20250112-DSC05674.jpg-q100 old 342324 4.15 0
20250112-DSC05674.jpg-q100 new 217768 4.02 0
20250813-DSC09939.jpg-q100 old 201452 2.39 0
20250813-DSC09939.jpg-q100 new 169828 2.40 0
20250813-DSC09939.jpg-q100 old 201564 2.38 0
20250813-DSC09939.jpg-q100 new 169132 2.49 0
20250813-DSC09939.jpg-q100 old 201520 1.97 0
20250813-DSC09939.jpg-q100 new 169696 1.77 0
20250813-DSC09939.jpg-q100 old 201548 1.76 0
20250813-DSC09939.jpg-q100 new 169224 1.79 0
20250813-DSC09939.jpg-q100 old 201676 1.77 0
20250813-DSC09939.jpg-q100 new 169452 1.87 0
20251129-DSC01781.jpg-q100 old 210812 1.68 0
20251129-DSC01781.jpg-q100 new 174092 1.81 0
20251129-DSC01781.jpg-q100 old 210712 1.79 0
20251129-DSC01781.jpg-q100 new 174456 5.05 0
20251129-DSC01781.jpg-q100 old 210852 5.17 0
20251129-DSC01781.jpg-q100 new 174640 6.11 0
20251129-DSC01781.jpg-q100 old 210200 3.68 0
20251129-DSC01781.jpg-q100 new 174480 2.52 0
20251129-DSC01781.jpg-q100 old 210644 2.40 0
20251129-DSC01781.jpg-q100 new 174328 2.48 0
20260112-DSC02710.jpg-q100 old 211160 2.48 0
20260112-DSC02710.jpg-q100 new 176048 2.66 0
20260112-DSC02710.jpg-q100 old 210976 2.45 0
20260112-DSC02710.jpg-q100 new 176448 2.53 0
20260112-DSC02710.jpg-q100 old 210968 2.42 0
20260112-DSC02710.jpg-q100 new 176404 2.58 0
20260112-DSC02710.jpg-q100 old 210820 2.43 0
20260112-DSC02710.jpg-q100 new 176404 2.06 0
20260112-DSC02710.jpg-q100 old 210604 1.81 0
20260112-DSC02710.jpg-q100 new 176032 1.86 0
20260207-DSC03232.jpg-q100 old 210712 1.80 0
20260207-DSC03232.jpg-q100 new 175176 1.84 0
20260207-DSC03232.jpg-q100 old 210948 1.80 0
20260207-DSC03232.jpg-q100 new 175172 1.95 0
20260207-DSC03232.jpg-q100 old 210724 1.79 0
20260207-DSC03232.jpg-q100 new 175668 1.84 0
20260207-DSC03232.jpg-q100 old 210936 1.92 0
20260207-DSC03232.jpg-q100 new 175592 1.87 0
20260207-DSC03232.jpg-q100 old 210864 1.80 0
20260207-DSC03232.jpg-q100 new 175136 1.97 0
20260411-DSC05818.jpg-q100 old 211128 1.87 0
20260411-DSC05818.jpg-q100 new 176080 2.06 0
20260411-DSC05818.jpg-q100 old 210672 1.86 0
20260411-DSC05818.jpg-q100 new 176288 1.91 0
20260411-DSC05818.jpg-q100 old 210952 1.87 0
20260411-DSC05818.jpg-q100 new 176344 1.91 0
20260411-DSC05818.jpg-q100 old 210660 1.88 0
20260411-DSC05818.jpg-q100 new 176568 1.92 0
20260411-DSC05818.jpg-q100 old 210800 1.85 0
20260411-DSC05818.jpg-q100 new 176028 1.91 0
_DSC1686-Enhanced-NR-1.jpg-q100 old 211008 1.93 0
_DSC1686-Enhanced-NR-1.jpg-q100 new 178644 1.95 0
_DSC1686-Enhanced-NR-1.jpg-q100 old 210512 1.84 0
_DSC1686-Enhanced-NR-1.jpg-q100 new 179076 1.95 0
_DSC1686-Enhanced-NR-1.jpg-q100 old 210728 1.88 0
_DSC1686-Enhanced-NR-1.jpg-q100 new 179156 1.95 0
_DSC1686-Enhanced-NR-1.jpg-q100 old 211180 1.84 0
_DSC1686-Enhanced-NR-1.jpg-q100 new 178972 1.96 0
_DSC1686-Enhanced-NR-1.jpg-q100 old 210972 1.84 0
_DSC1686-Enhanced-NR-1.jpg-q100 new 178768 1.95 0
noise-rgb.png-q90 old 64540 0.46 0
noise-rgb.png-q90 new 44676 0.43 0
noise-rgb.png-q90 old 64388 0.46 0
noise-rgb.png-q90 new 44584 0.43 0
noise-rgb.png-q90 old 64508 0.45 0
noise-rgb.png-q90 new 44372 0.42 0
noise-rgb.png-q90 old 64452 0.45 0
noise-rgb.png-q90 new 44208 0.43 0
noise-rgb.png-q90 old 64724 0.44 0
noise-rgb.png-q90 new 44524 0.42 0
noise-rgb.png-q100 old 66852 0.50 0
noise-rgb.png-q100 new 44528 0.41 0
noise-rgb.png-q100 old 66672 0.50 0
noise-rgb.png-q100 new 44500 0.41 0
noise-rgb.png-q100 old 66836 0.49 0
noise-rgb.png-q100 new 44256 0.41 0
noise-rgb.png-q100 old 66496 0.51 0
noise-rgb.png-q100 new 44192 0.41 0
noise-rgb.png-q100 old 66896 0.49 0
noise-rgb.png-q100 new 43788 0.40 0
               total        used        free      shared  buff/cache   available
Mem:              62          10          26           5          30          51
Swap:              7           0           7
               total        used        free      shared  buff/cache   available
Mem:              62          10          26           5          30          51
Swap:              7           0           7
```

#### Step 7: 後片付け

worktree の `$SCRATCH/base`（main `ad1455f`）と `$SCRATCH/t5`（`fe545b4`）を消した。

