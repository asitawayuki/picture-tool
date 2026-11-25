<script lang="ts">
  import Button from "../ui/Button.svelte";
  import Card from "../ui/Card.svelte";
  import Select from "../ui/Select.svelte";
  import Slider from "../ui/Slider.svelte";
  import type { SortFolder, SortPlan, SortSettings } from "../types";
  import { summarize } from "./sortLabels";

  interface Props {
    /** 未読込のあいだは null */
    settings: SortSettings | null;
    plan: SortPlan | null;
    registered: boolean;
    canRun: boolean;
    /** 区切り時刻か品質が変わった。保存して一覧を読み直す */
    onOptionsChange: () => void;
    onPickFolder: (target: SortFolder) => void;
    onRun: () => void;
  }

  let { settings, plan, registered, canRun, onOptionsChange, onPickFolder, onRun }: Props =
    $props();

  const HOURS = Array.from({ length: 24 }, (_, h) => ({ value: String(h), label: `${h} 時` }));

  let summary = $derived(plan === null ? null : summarize(plan));

  /** Select は文字列で値を持つので、数値の設定とここで橋渡しする */
  let cutoff = $derived(String(settings?.cutoff_hour ?? 0));
  function setCutoff(value: string) {
    if (settings) settings.cutoff_hour = Number(value);
    onOptionsChange();
  }
</script>

<div class="panel">
  <div class="scroll">
    <Card level={1} title="受け箱">
      <p class="path" title={settings?.inbox ?? undefined}>{settings?.inbox ?? "未登録"}</p>
      <Button variant="outlined" onclick={() => onPickFolder("inbox")}>受け箱を選択...</Button>
    </Card>

    <Card level={1} title="ルート">
      <p class="path" title={settings?.root ?? undefined}>{settings?.root ?? "未登録"}</p>
      <Button variant="outlined" onclick={() => onPickFolder("root")}>ルートを選択...</Button>
    </Card>

    {#if settings}
      <Card level={1} title="設定">
        <Select label="区切り時刻" options={HOURS} bind:value={() => cutoff, setCutoff} />
        <p class="hint">この時刻より前の撮影は、前日のフォルダーへ入れます。</p>
        <div class="sub">
          <!-- スライダーの change は離したときだけ発火する。ドラッグ中は保存しない -->
          <Slider
            bind:value={settings.quality}
            label="JPEG 品質"
            min={1}
            max={100}
            suffix="%"
            onchange={onOptionsChange}
          />
        </div>
      </Card>
    {/if}

    {#if summary}
      <Card level={1} title="実行内容">
        <p class="headline">{summary.photos} 枚 → {summary.folders} フォルダー</p>
        <p class="line" class:warn={summary.overwrites > 0}>うち上書き {summary.overwrites} 枚</p>
        <p class="line">受け箱に残る {summary.kept} 枚</p>
      </Card>
    {/if}
  </div>

  <div class="action">
    {#if !registered}
      <p class="hint">受け箱とルートを登録すると実行できます。</p>
    {:else if summary && summary.photos === 0}
      <p class="hint">振り分けられる写真がありません。</p>
    {/if}
    <Button variant="filled" full disabled={!canRun} onclick={onRun}>振り分けを実行</Button>
  </div>
</div>

<style>
  .panel {
    display: flex;
    flex-direction: column;
    height: 100%;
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

  .path {
    margin: 0 0 var(--space-3);
    font: var(--md-sys-typescale-body-sm);
    color: var(--md-sys-color-on-surface-variant);
    overflow-wrap: anywhere;
  }

  .hint {
    margin: var(--space-2) 0 0;
    font: var(--md-sys-typescale-body-sm);
    color: var(--md-sys-color-on-surface-variant);
  }

  .headline {
    margin: 0;
    font: var(--md-sys-typescale-title-md);
    font-variant-numeric: tabular-nums;
  }

  .line {
    margin: var(--space-1) 0 0;
    font: var(--md-sys-typescale-body-md);
    color: var(--md-sys-color-on-surface-variant);
    font-variant-numeric: tabular-nums;
  }

  .line.warn {
    color: var(--md-sys-color-error);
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

  .action .hint {
    margin: 0;
  }
</style>
