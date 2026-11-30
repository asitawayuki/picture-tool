<script lang="ts">
  import { ICONS, type IconName } from "./icons";

  interface Props {
    name: IconName;
    /** 一辺の px。既定 18 */
    size?: number;
    /** 輪郭だけでなく中も塗る（お気に入り登録済みの★など） */
    filled?: boolean;
  }

  let { name, size = 18, filled = false }: Props = $props();
</script>

<svg
  class="icon"
  width={size}
  height={size}
  viewBox="0 0 24 24"
  fill={filled ? "currentColor" : "none"}
  stroke="currentColor"
  stroke-width="1.75"
  stroke-linecap="round"
  stroke-linejoin="round"
  aria-hidden="true"
>
  <!-- 静的な線の並び。並べ替えも状態も無いので鍵が要らない -->
  <!-- eslint-disable-next-line svelte/require-each-key -->
  {#each ICONS[name] as d}
    <path {d} />
  {/each}
</svg>

<style>
  .icon {
    flex-shrink: 0;
    display: block;
  }
</style>
