<script lang="ts">
  import Icon from "./Icon.svelte";
  import type { IconName } from "./icons";
  import { tooltip } from "./tooltip";

  interface Props {
    variant?: "standard" | "filled";
    /** トグルとして使う。true のとき aria-pressed を出す */
    toggle?: boolean;
    pressed?: boolean;
    /** アイコンしか出ないので必須。aria-label とツールチップに使う（title は付けない） */
    label: string;
    icon: IconName;
    /** アイコンを塗りつぶす（お気に入り登録済みの★など） */
    filled?: boolean;
    disabled?: boolean;
    onclick?: (event: MouseEvent) => void;
  }

  let {
    variant = "standard",
    toggle = false,
    pressed = false,
    label,
    icon,
    filled = false,
    disabled = false,
    onclick,
  }: Props = $props();
</script>

<button
  class="icon-btn state-layer {variant}"
  class:on={toggle && pressed}
  aria-label={label}
  aria-pressed={toggle ? pressed : undefined}
  use:tooltip={label}
  {disabled}
  {onclick}
>
  <Icon name={icon} {filled} />
</button>

<style>
  .icon-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 40px;
    height: 40px;
    flex-shrink: 0;
    border: none;
    border-radius: var(--shape-control);
    cursor: pointer;
  }

  /* 無効は opacity ではなく on-surface の灰色（Button と同じ値）。 */
  /* 詳細度を (0,3,0) にして、後ろの .filled.on など (0,2,0) に記述順で負けないようにする */
  .icon-btn.state-layer:disabled {
    cursor: default;
    color: color-mix(in srgb, var(--md-sys-color-on-surface) 38%, transparent);
  }

  .icon-btn.filled:disabled {
    background: color-mix(in srgb, var(--md-sys-color-on-surface) 12%, transparent);
  }

  .standard {
    background: transparent;
    color: var(--md-sys-color-on-surface-variant);
  }

  .standard.on {
    color: var(--md-sys-color-primary);
  }

  .filled {
    background: var(--md-sys-color-surface-container-high);
    color: var(--md-sys-color-on-surface-variant);
  }

  .filled.on {
    background: var(--md-sys-color-primary);
    color: var(--md-sys-color-on-primary);
  }
</style>
