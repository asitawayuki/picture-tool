<!--
  フィルムストリップ（D-10）。1 枚表示の下端と、フレームの見本選び（spec §5-3）で共有する。

  - 仮想化しない（spec §2-2。重さは §7-2b で実測。計画の実施メモ Task 7）
  - 現在位置の前後 `STRIP_WINDOW` 枚だけを `pinned` で要求する
  - クリックは**移動**（`onPick`）。選択は変えない
-->
<script lang="ts">
  import type { RequestKind } from "./requestQueue";
  import type { ImageEntry } from "../types";

  interface Props {
    images: ImageEntry[];
    /** 今の写真。`images` に無い（絞り込みの外・未選択）ときはどの枠も現在位置にしない */
    currentPath: string | null;
    /** 選択の印を出す写真（変換モード）。渡さなければ印を出さない */
    selectedPaths?: Set<string>;
    thumbnailFor: (path: string, size: number) => string | undefined;
    onRequestThumbnail: (
      path: string,
      size: number,
      kind: RequestKind,
      index: number
    ) => void;
    onPick: (path: string) => void;
    /** ストリップの領域の名前（`aria-label`） */
    label: string;
  }

  let {
    images,
    currentPath,
    selectedPaths,
    thumbnailFor,
    onRequestThumbnail,
    onPick,
    label,
  }: Props = $props();

  /** フィルムストリップの高さ。4:5 なので幅はこの 0.8 倍 */
  const STRIP_THUMB = 96;
  /** 現在位置の前後どれだけを要求するか。全部要求すると 3,000 枚分の IPC が走る */
  const STRIP_WINDOW = 20;

  let stripElement: HTMLDivElement | undefined = $state();

  let currentIndex = $derived(
    currentPath === null ? -1 : images.findIndex((img) => img.path === currentPath)
  );

  // 現在位置の前後だけを pinned で要求する。グリッドの可視範囲に入らないので
  // discardable にすると捨てられて埋まらない（spec §4-2）。
  // 現在位置がストリップに無いときは先頭から要求する
  $effect(() => {
    const center = Math.max(0, currentIndex);
    const from = Math.max(0, center - STRIP_WINDOW);
    const to = Math.min(images.length - 1, center + STRIP_WINDOW);
    for (let i = from; i <= to; i++) {
      onRequestThumbnail(images[i].path, STRIP_THUMB, "pinned", -1);
    }
  });

  // 送るたびに現在位置をストリップの中央へ寄せる。
  // ストリップ内にフォーカスがあるときは、フォーカスも一緒に運ぶ
  // （roving tabindex。PhotoGrid と同じ理由。tabindex の出し分けだけでは
  //  DOM のフォーカスが前の枠に取り残される）
  $effect(() => {
    void currentPath;
    const current = stripElement?.querySelector<HTMLElement>('[aria-current="true"]');
    if (!current) return;
    current.scrollIntoView({ block: "nearest", inline: "center" });
    const active = document.activeElement;
    if (
      active instanceof HTMLElement &&
      stripElement?.contains(active) &&
      active !== current
    ) {
      current.focus({ preventScroll: true });
    }
  });
</script>

<!-- role="list" は付けない。付けると子に role="listitem" が要り、
     それは button ロールを上書きしてしまう（「押せるもの」として
     支援技術に伝わらなくなる）。枚数と位置は各ボタンの aria-label が持つ -->
<div class="strip" aria-label={label} bind:this={stripElement}>
  {#each images as item, index (item.path)}
    {@const thumb = thumbnailFor(item.path, STRIP_THUMB)}
    {@const current = index === currentIndex}
    <button
      class="frame state-layer"
      class:current
      class:selected={selectedPaths?.has(item.path) ?? false}
      type="button"
      aria-current={current}
      aria-label="{index + 1} 枚目 {item.name}"
      tabindex={current || (currentIndex < 0 && index === 0) ? 0 : -1}
      onclick={() => onPick(item.path)}
    >
      {#if thumb}
        <img src="data:image/jpeg;base64,{thumb}" alt="" />
      {/if}
    </button>
  {/each}
</div>

<style>
  .strip {
    display: flex;
    gap: var(--space-1);
    overflow-x: auto;
    padding: 0 var(--space-3) var(--space-2);
  }

  .frame {
    flex-shrink: 0;
    width: 77px; /* 96 * 4/5 */
    height: 96px;
    padding: 0;
    border: 2px solid transparent;
    border-radius: var(--md-sys-shape-corner-xs);
    background: var(--md-sys-color-surface-container-high);
    cursor: pointer;
    overflow: hidden;
  }

  .frame.selected {
    border-color: var(--md-sys-color-primary-container);
  }

  .frame.current {
    border-color: var(--md-sys-color-primary);
  }

  .frame img {
    width: 100%;
    height: 100%;
    object-fit: cover;
  }
</style>
