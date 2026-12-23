<script lang="ts">
  import { tooltip } from "../ui/tooltip";
  import IconButton from "../ui/IconButton.svelte";
  import type { ExifFrameConfig } from "../types";
  import { BUNDLED_PRESET_NAME } from "./frameDraft.svelte";

  interface Props {
    presets: ExifFrameConfig[];
    editingName: string;
    /** 未保存の変更があるプリセット名。印を出す。なければ null */
    unsavedName: string | null;
    onSelect: (name: string) => void;
    /**
     * 改名の前に、そのプリセットを編集中にする。`onRename` は編集中の下書きの名前を変えるので、
     * 選ばずに始めると別のプリセットの名前が変わる。選べたら（未保存の確認で断られなければ）`start` を呼ぶ
     */
    onBeforeRename: (name: string, start: () => void) => void;
    /** ダブルクリックと ✎ での改名。名前を変えるだけで、旧名の削除は保存時 */
    onRename: (name: string) => void;
    onCreate: () => void;
    onDelete: (name: string) => void;
  }

  let {
    presets,
    editingName,
    unsavedName,
    onSelect,
    onBeforeRename,
    onRename,
    onCreate,
    onDelete,
  }: Props = $props();

  let renaming = $state<string | null>(null);
  let renameValue = $state("");

  function startRename(name: string) {
    if (name === BUNDLED_PRESET_NAME) return; // 組み込みは改名できない
    onBeforeRename(name, () => {
      renaming = name;
      renameValue = name;
    });
  }

  /**
   * 確定は Enter と blur の両方から来る。Enter で確定した直後に入力欄が消えると
   * ブラウザによっては blur も飛ぶので、二重確定と「Escape で消した直後の
   * blur が確定してしまう」経路を `renaming` の状態で塞ぐ。
   */
  function commitRename() {
    if (renaming === null) return;
    const next = renameValue.trim();
    renaming = null;
    if (next.length > 0) onRename(next);
  }
</script>

<div class="preset-list">
  <div class="head">
    <span>プリセット</span>
    <IconButton label="新規プリセット" icon="add" onclick={onCreate} />
  </div>

  <ul>
    {#each presets as preset (preset.name)}
      <li>
        {#if renaming === preset.name}
          <!-- svelte-ignore a11y_autofocus -->
          <input
            class="rename"
            autofocus
            aria-label="プリセット名"
            bind:value={renameValue}
            onblur={commitRename}
            onkeydown={(e) => {
              if (e.key === "Enter") commitRename();
              if (e.key === "Escape") renaming = null;
            }}
          />
        {:else}
          <button
            class="item state-layer"
            class:active={preset.name === editingName}
            type="button"
            aria-current={preset.name === editingName}
            onclick={() => onSelect(preset.name)}
            ondblclick={() => startRename(preset.name)}
          >
            {preset.name}
          </button>
          {#if preset.name === unsavedName}
            <span
              class="unsaved-mark"
              role="img"
              aria-label="未保存"
              use:tooltip={"未保存の変更があります"}
            >
              ●
            </span>
          {/if}
          {#if preset.name !== BUNDLED_PRESET_NAME}
            <IconButton
              label="{preset.name} の名前を変更"
              icon="edit"
              onclick={() => startRename(preset.name)}
            />
            <IconButton
              label="{preset.name} を削除"
              icon="delete"
              onclick={() => onDelete(preset.name)}
            />
          {/if}
        {/if}
      </li>
    {/each}
  </ul>
</div>

<style>
  .preset-list {
    display: flex;
    flex-direction: column;
    height: 100%;
    padding: var(--space-3);
    gap: var(--space-2);
  }

  .head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    font: var(--md-sys-typescale-title-sm);
    color: var(--md-sys-color-on-surface-variant);
  }

  ul {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  li {
    display: flex;
    align-items: center;
    gap: var(--space-1);
  }

  .item {
    flex: 1;
    min-width: 0;
    text-align: left;
    padding: var(--space-2) var(--space-3);
    border: none;
    border-radius: var(--shape-control);
    background: none;
    color: var(--md-sys-color-on-surface);
    font: var(--md-sys-typescale-body-md);
    cursor: pointer;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .item.active {
    background: var(--md-sys-color-selection);
    color: var(--md-sys-color-on-selection);
  }

  .unsaved-mark {
    color: var(--md-sys-color-caution);
  }

  .rename {
    flex: 1;
    min-width: 0;
    padding: var(--space-2) var(--space-3);
    border: 1px solid var(--md-sys-color-primary);
    border-radius: var(--md-sys-shape-corner-sm);
    background: var(--md-sys-color-surface-container-highest);
    color: var(--md-sys-color-on-surface);
    font: var(--md-sys-typescale-body-md);
  }
</style>
