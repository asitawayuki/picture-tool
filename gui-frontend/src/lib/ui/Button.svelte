<script lang="ts">
  import type { Snippet } from "svelte";
  import Icon from "./Icon.svelte";
  import type { IconName } from "./icons";

  interface Props {
    variant?: "filled" | "tonal" | "outlined" | "text";
    /** 破壊的操作。primary ロールを error ロールに振り替える */
    danger?: boolean;
    disabled?: boolean;
    /** ラベルの左に置く記号。装飾なので aria-hidden にする */
    icon?: IconName;
    /** 幅を親いっぱいにする（パネル最下部の主ボタンなど） */
    full?: boolean;
    type?: "button" | "submit";
    onclick?: (event: MouseEvent) => void;
    children: Snippet;
  }

  let {
    variant = "filled",
    danger = false,
    disabled = false,
    icon,
    full = false,
    type = "button",
    onclick,
    children,
  }: Props = $props();
</script>

<button
  class="btn state-layer {variant}"
  class:danger
  class:full
  {type}
  {disabled}
  {onclick}
>
  {#if icon}<Icon name={icon} size={16} />{/if}
  {@render children()}
</button>

<style>
  /* hover / focus / pressed は .state-layer（tokens.css）が ::after で供給する。
     ここで background を書き換えないこと。 */
  .btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: var(--space-2);
    min-height: 40px;
    padding: 0 var(--space-5);
    border: none;
    border-radius: var(--shape-control);
    font: var(--md-sys-typescale-label-lg);
    letter-spacing: var(--md-sys-typescale-label-lg-tracking);
    cursor: pointer;
    white-space: nowrap;
  }

  .btn.full {
    width: 100%;
  }

  /* 無効は要素全体の opacity ではなく、on-surface の灰色で塗り直す。
     opacity だと primary の色相が残り「薄い有効ボタン」に見える（F4）。
     text / outlined は塗りを持たないので、文字と枠だけが灰色になる。 */
  /* 詳細度を (0,3,0) にして、後ろの .filled.danger など (0,2,0) に記述順で負けないようにする */
  .btn.state-layer:disabled {
    cursor: default;
    color: color-mix(in srgb, var(--md-sys-color-on-surface) 38%, transparent);
  }

  .btn.filled:disabled,
  .btn.tonal:disabled {
    background: color-mix(in srgb, var(--md-sys-color-on-surface) 12%, transparent);
  }

  .btn.outlined:disabled {
    border-color: color-mix(in srgb, var(--md-sys-color-on-surface) 12%, transparent);
  }

  .filled {
    background: var(--md-sys-color-primary);
    color: var(--md-sys-color-on-primary);
  }

  .filled.danger {
    background: var(--md-sys-color-error);
    color: var(--md-sys-color-on-error);
  }

  .tonal {
    background: var(--md-sys-color-primary-container);
    color: var(--md-sys-color-on-primary-container);
  }

  .tonal.danger {
    background: var(--md-sys-color-error-container);
    color: var(--md-sys-color-on-error-container);
  }

  .outlined {
    background: transparent;
    color: var(--md-sys-color-primary);
    border: 1px solid var(--md-sys-color-outline);
  }

  .outlined.danger {
    color: var(--md-sys-color-error);
  }

  .text {
    background: transparent;
    color: var(--md-sys-color-primary);
    padding: 0 var(--space-3);
  }

  .text.danger {
    color: var(--md-sys-color-error);
  }
</style>
