<!-- value をジェネリックにしないと bind:value={config.mode}
     （"crop"|"pad"|"quality"）が svelte-check で落ちる -->
<script lang="ts" generics="T extends string">
  import Icon from "./Icon.svelte";
  import type { IconName } from "./icons";

  interface Props {
    value: T;
    /** グループのラベル。可視ラベルは親側が置く前提で aria-label に使う */
    label: string;
    /** `disabled` は選択肢ごとの無効（`一覧 | 1 枚` の `1 枚` など）。グループ全体は下の `disabled` */
    options: { value: T; label: string; icon?: IconName; disabled?: boolean }[];
    disabled?: boolean;
  }

  let { value = $bindable(), label, options, disabled = false }: Props = $props();

  /**
   * ネイティブの radio を隠して重ねる。
   * button + aria-pressed で組むと、矢印キーでの移動とグループの
   * 意味論を自前で作り直すことになる（ブラウザが radio に対して既にやっている）。
   */
  const groupName = $props.id();
</script>

<div class="segmented" role="radiogroup" aria-label={label}>
  {#each options as option (option.value)}
    <label class="segment state-layer" class:selected={value === option.value}>
      <input
        type="radio"
        name={groupName}
        value={option.value}
        bind:group={value}
        disabled={disabled || option.disabled === true}
      />
      {#if option.icon}<span class="icon"><Icon name={option.icon} size={16} /></span>{/if}
      <span class="text">{option.label}</span>
    </label>
  {/each}
</div>

<style>
  .segmented {
    display: flex;
    gap: 2px;
    padding: 2px;
    border: 1px solid var(--md-sys-color-outline);
    border-radius: var(--shape-control);
  }

  .segment {
    flex: 1;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: var(--space-1);
    min-height: 36px;
    padding: 0 var(--space-3);
    border-radius: var(--shape-segment-inner);
    cursor: pointer;
    font: var(--md-sys-typescale-label-lg);
    letter-spacing: var(--md-sys-typescale-label-lg-tracking);
    color: var(--md-sys-color-on-surface);
    white-space: nowrap;
  }

  .segment.selected {
    background: var(--md-sys-color-selection);
    color: var(--md-sys-color-on-selection);
  }

  input {
    position: absolute;
    opacity: 0;
    pointer-events: none;
  }

  .icon {
    display: inline-flex;
  }

  input:focus-visible ~ .text,
  input:focus-visible ~ .icon {
    outline: var(--md-sys-state-focus-ring);
    outline-offset: var(--md-sys-state-focus-ring-offset);
  }

  /* 無効は opacity ではなく on-surface の灰色（Button と同じ値）。選択面も灰色に落とす。
     外枠を灰色にするのは全部の選択肢が無効のときだけ（1 つだけ無効なら、その選択肢だけ灰色） */
  .segmented:not(:has(input:enabled)) {
    border-color: color-mix(in srgb, var(--md-sys-color-on-surface) 12%, transparent);
  }

  .segment:has(input:disabled) {
    cursor: default;
    color: color-mix(in srgb, var(--md-sys-color-on-surface) 38%, transparent);
  }

  .segment.selected:has(input:disabled) {
    background: color-mix(in srgb, var(--md-sys-color-on-surface) 12%, transparent);
  }
</style>
