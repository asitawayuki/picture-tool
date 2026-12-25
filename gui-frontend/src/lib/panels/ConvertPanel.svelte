<script lang="ts">
  import { untrack } from "svelte";
  import Button from "../ui/Button.svelte";
  import Section from "../ui/Section.svelte";
  import BlockerLine from "./BlockerLine.svelte";
  import type { Blocker, BlockerAction } from "./blockers";
  import Select from "../ui/Select.svelte";
  import SegmentedButton from "../ui/SegmentedButton.svelte";
  import Slider from "../ui/Slider.svelte";
  import Switch from "../ui/Switch.svelte";
  import TextField from "../ui/TextField.svelte";
  import type { ProcessingConfig } from "../types";

  interface Props {
    config: ProcessingConfig;
    outputFolder: string;
    selectedCount: number;
    /** 「表示中の N 枚を選ぶ」の N（絞り込み後の、変換済みを除いた枚数）。選ぶものが残っていなければ 0 */
    selectableCount: number;
    /** 表示中のうち、変換の出力の名前なのでまとめて選ばない枚数 */
    convertedCount: number;
    /** 選んだ写真のうち、拡張子だけが違うもの（JPEG XL と JPEG など）の組の数 */
    sameNameCount: number;
    /** 出力先が、開いているフォルダー（元の写真の場所）と同じ */
    outputIsSource: boolean;
    onSelectVisible: () => void;
    /** 押せない理由。null なら押せる（App の `convertBlocker`） */
    blocker: Blocker | null;
    exifFrameEnabled: boolean;
    presetNames: string[];
    /** 選んでいるプリセットがフレームモードで未保存の編集中（変換には保存済みの内容が使われる） */
    frameUnsaved: boolean;
    selectedPresetName: string;
    onPickOutputFolder: () => void;
    onBlockerAction: (action: BlockerAction) => void;
    onProcess: () => void;
    /** フレームモードへ切り替える。プリセットの編集はそちらで行う（spec §5-3） */
    onEditFrame: () => void;
  }

  let {
    config = $bindable(),
    outputFolder,
    selectedCount,
    selectableCount,
    convertedCount,
    sameNameCount,
    outputIsSource,
    onSelectVisible,
    blocker,
    exifFrameEnabled = $bindable(),
    presetNames,
    frameUnsaved,
    selectedPresetName = $bindable(),
    onPickOutputFolder,
    onBlockerAction,
    onProcess,
    onEditFrame,
  }: Props = $props();

  const MAX_WIDTH_MIN = 4;
  const MAX_WIDTH_MAX = 20000;

  /** トグルを on にしたときに入れる値。off にしても直前の値を覚えておく */
  let lastMaxWidth = $state(untrack(() => config.max_width) ?? 1080);

  let maxWidthEnabled = $derived(config.max_width !== null);

  let maxWidthLabel = $derived(
    config.max_width === null ? "" : `${config.max_width}×${(config.max_width * 5) / 4}`,
  );

  /**
   * 4 の倍数へ切り捨てる（Rust 側 `target_canvas` と同じ丸め方向）。
   * 切り上げると指定値を超えてしまい、「上限」という機能の目的を果たさない。
   * TextField の normalize に渡すので、DOM への書き戻しは TextField が行う。
   *
   * 空欄は「無制限」ではない ── それを表すのは上のトグルなので、直前の値へ戻す。
   */
  function normalizeMaxWidth(value: number | null): number {
    if (value === null) return config.max_width ?? lastMaxWidth;
    const clamped = Math.min(Math.max(value, MAX_WIDTH_MIN), MAX_WIDTH_MAX);
    return Math.floor(clamped / 4) * 4;
  }

  /**
   * 最大サイズに「無指定」は無い（Rust 側は必須の数値）。空欄は直前の値へ戻す。
   * normalize 実行時点では config はまだ更新されていないので、
   * `config.max_size_mb` が直前の確定値になる。
   */
  function normalizeMaxSize(value: number | null): number {
    if (value === null) return config.max_size_mb;
    return Math.min(1024, Math.max(1, Math.round(value)));
  }

  function toggleMaxWidth(enabled: boolean) {
    if (config.max_width !== null) lastMaxWidth = config.max_width;
    config.max_width = enabled ? lastMaxWidth : null;
  }
</script>

<div class="panel">
  <div class="scroll">
    <Section id="convert.mode" title="変換モード">
      <SegmentedButton
        bind:value={config.mode}
        label="変換モード"
        options={[
          { value: "crop", label: "Crop" },
          { value: "pad", label: "Pad" },
          { value: "quality", label: "Quality" },
        ]}
      />
      <div class="sub">
        <SegmentedButton
          bind:value={config.bg_color}
          label="背景色"
          options={[
            { value: "white", label: "白" },
            { value: "black", label: "黒" },
          ]}
        />
        {#if config.mode !== "pad"}
          <p class="hint">透過部分をこの色で塗ります</p>
        {/if}
      </div>
    </Section>

    <Section id="convert.output" title="出力">
      <Slider bind:value={config.quality} label="品質" min={1} max={100} suffix="%" />
      <div class="sub">
        <TextField
          bind:value={config.max_size_mb}
          label="最大サイズ"
          type="number"
          suffix="MB"
          min={1}
          max={1024}
          normalize={normalizeMaxSize}
        />
      </div>
      <div class="sub">
        <Switch
          checked={maxWidthEnabled}
          label="出力幅を制限する"
          disabled={config.mode === "quality"}
          onchange={() => toggleMaxWidth(!maxWidthEnabled)}
        />
        {#if config.mode === "quality"}
          <p class="hint">Quality モードは 4:5 に変換しないため、出力幅の上限は適用されません。</p>
        {:else if config.max_width !== null}
          <div class="sub">
            <TextField
              bind:value={config.max_width}
              label="出力幅の上限"
              type="number"
              suffix="px"
              min={MAX_WIDTH_MIN}
              max={MAX_WIDTH_MAX}
              normalize={normalizeMaxWidth}
              hint={maxWidthLabel ? `→ ${maxWidthLabel}` : null}
            />
          </div>
        {/if}
      </div>
    </Section>

    {#if config.mode === "pad"}
      <Section id="convert.frame" title="Exif フレーム">
        <Switch bind:checked={exifFrameEnabled} label="Exif フレームを付ける" />
        {#if exifFrameEnabled}
          <div class="sub">
            <Select
              bind:value={selectedPresetName}
              label="プリセット"
              options={presetNames.map((name) => ({ value: name, label: name }))}
            />
          </div>
          {#if frameUnsaved}
            <p class="frame-unsaved">
              <span class="caution" role="img" aria-label="未保存">●</span>
              フレームで未保存の変更があります（変換には保存済みの内容が使われます）
            </p>
          {/if}
          <div class="sub">
            <Button variant="text" onclick={onEditFrame}>プリセットを編集...</Button>
          </div>
        {/if}
      </Section>
    {/if}

    <Section id="convert.destination" title="出力先">
      {#snippet aside()}
        {#if !outputFolder}<span class="caution">未選択</span>{/if}
      {/snippet}
      <p class="path" title={outputFolder || undefined}>
        {outputFolder || "未選択"}
      </p>
      {#if outputIsSource}
        <p class="warning" role="status">
          <span class="caution" aria-hidden="true">●</span>
          元の写真と同じフォルダーです。変換した写真が、元の写真と混ざって並びます
        </p>
      {/if}
      <Button variant="outlined" onclick={onPickOutputFolder}>フォルダーを選択...</Button>
    </Section>

    <Section id="convert.originals" title="元ファイル">
      <Switch bind:checked={config.delete_originals} label="元ファイルを削除" danger />
      {#if config.delete_originals}
        <p class="hint danger">変換実行時に確認します。削除したファイルは元に戻せません。</p>
      {/if}
    </Section>
  </div>

  <!-- 主ボタンはパネル最下部に固定（spec §5-1） -->
  <div class="action">
    <!-- 選択の操作だが、一覧のヘッダーには置かない。初期の窓幅でも空きが無く、
         サイズのスライダーと絞り込みが畳まれる -->
    {#if selectableCount > 0}
      <Button variant="text" full onclick={onSelectVisible}>
        表示中の {selectableCount} 枚を選ぶ{convertedCount > 0
          ? `（変換済み ${convertedCount} 枚を除く）`
          : ""}
      </Button>
    {/if}
    {#if sameNameCount > 0}
      <p class="same-name" role="status">
        <span class="caution" aria-hidden="true">●</span>
        同じ名前で形式の違う写真が {sameNameCount} 組あります。それぞれ変換され、出力は番号で分かれます
      </p>
    {/if}
    <BlockerLine {blocker} onAction={onBlockerAction} />
    <Button variant="filled" full disabled={blocker !== null} onclick={onProcess}>
      {selectedCount} 枚を変換
    </Button>
  </div>
</div>

<style>
  .panel {
    display: flex;
    flex-direction: column;
    height: 100%;
    /* モードの切替は 150ms のフェードのみ（spec §3-3） */
    animation: fade-in var(--md-sys-motion-duration-short) var(--md-sys-motion-easing-standard);
  }

  @keyframes fade-in {
    from {
      opacity: 0;
    }
    to {
      opacity: 1;
    }
  }

  .scroll {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    padding: var(--space-3);
  }

  .sub {
    margin-top: var(--space-3);
  }

  .hint {
    margin: var(--space-2) 0 0;
    font: var(--md-sys-typescale-body-sm);
    color: var(--md-sys-color-on-surface-variant);
  }

  .hint.danger {
    color: var(--md-sys-color-error);
  }

  .path {
    margin: 0 0 var(--space-3);
    font: var(--md-sys-typescale-body-sm);
    color: var(--md-sys-color-on-surface-variant);
    overflow-wrap: anywhere;
  }

  .warning {
    margin: 0 0 var(--space-3);
    font: var(--md-sys-typescale-body-sm);
  }

  .same-name {
    margin: 0;
    font: var(--md-sys-typescale-body-sm);
  }

  .frame-unsaved {
    margin: var(--space-2) 0 0;
    font: var(--md-sys-typescale-body-sm);
    color: var(--md-sys-color-on-surface-variant);
  }

  .caution {
    color: var(--md-sys-color-caution);
  }

  .action {
    flex-shrink: 0;
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    padding: var(--space-3);
    border-top: 1px solid var(--md-sys-color-outline-variant);
    background: var(--md-sys-color-surface-container);
  }
</style>
