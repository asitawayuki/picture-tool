<script lang="ts">
  import type { Snippet } from "svelte";
  import { readStorage, writeStorage } from "../shell/storage";
  import Icon from "./Icon.svelte";
  import {
    SECTION_DEFAULT_OPEN,
    parseSectionOpen,
    sectionStorageKey,
    type SectionId,
  } from "./sectionState";

  interface Props {
    id: SectionId;
    title: string;
    /** 見出しの右に出す小さな注記（「未選択」など） */
    aside?: Snippet;
    children: Snippet;
  }

  let { id, title, aside, children }: Props = $props();

  // id は部品の生存中に変わらない前提。保存値は初期化の 1 回だけ読む
  // svelte-ignore state_referenced_locally
  let open = $state(parseSectionOpen(readStorage(sectionStorageKey(id)), SECTION_DEFAULT_OPEN[id]));
  const bodyId = $props.id();

  function toggle() {
    open = !open;
    writeStorage(sectionStorageKey(id), String(open));
  }
</script>

<section class="section">
  <div class="head">
    <h3>
      <button
        type="button"
        class="toggle state-layer"
        aria-expanded={open}
        aria-controls={bodyId}
        onclick={toggle}
      >
        <Icon name={open ? "chevron-down" : "chevron-right"} size={16} />
        <span>{title}</span>
      </button>
    </h3>
    {#if aside}<span class="aside">{@render aside()}</span>{/if}
  </div>
  {#if open}
    <div class="body" id={bodyId}>
      {@render children()}
    </div>
  {/if}
</section>

<style>
  .head {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    border-bottom: 1px solid var(--md-sys-color-outline-variant);
  }

  h3 {
    flex: 1;
    min-width: 0;
    margin: 0;
    font: var(--md-sys-typescale-title-sm);
  }

  .toggle {
    display: flex;
    align-items: center;
    gap: var(--space-1);
    width: 100%;
    min-height: 36px;
    padding: 0 var(--space-1);
    border: none;
    border-radius: var(--shape-control);
    background: none;
    color: var(--md-sys-color-on-surface);
    font: inherit;
    text-align: left;
    cursor: pointer;
  }

  .aside {
    flex-shrink: 0;
    font: var(--md-sys-typescale-body-sm);
    color: var(--md-sys-color-on-surface-variant);
  }

  .body {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    padding: var(--space-3) 0;
  }
</style>
