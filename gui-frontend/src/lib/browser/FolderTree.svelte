<script lang="ts">
  import Icon from "../ui/Icon.svelte";
  import { onMount } from "svelte";
  import type { createFolderTree, TreeNode } from "./folderTree.svelte";

  interface Props {
    /** 開閉とお気に入り（App が持つ） */
    tree: ReturnType<typeof createFolderTree>;
    /**
     * いま実際に開いているフォルダー。ハイライトはここから導く（`$derived`）。
     * クリック直後にローカルの `$state` へ書くと、`onSelectFolder` がガードに
     * 阻まれてキャンセルされたときも、ツリーのハイライトだけ新しいフォルダーへ
     * 移ったままになる（グリッドと `currentFolder` は元のまま ── Task 15 裁定 T2）
     */
    currentFolder: string;
    onSelectFolder: (path: string) => void;
  }

  let { tree, currentFolder, onSelectFolder }: Props = $props();

  function selectFolder(node: TreeNode) {
    // ハイライトは自分の state ではなく currentFolder（親から渡る、guarded 済みの
    // 実際の選択結果）から導く。ここで先に自分の state を動かすと、
    // onSelectFolder がガードでキャンセルされてもハイライトだけ移ってしまう
    onSelectFolder(node.entry.path);
    tree.open(node);
  }

  /** 開閉の矢印を押したときは、フォルダーを選ばずに開閉だけする */
  function handleClick(event: MouseEvent, node: TreeNode) {
    if ((event.target as Element).closest(".twisty")) tree.toggle(node);
    else selectFolder(node);
  }

  /** 矢印はマウス用なので、キーボードでは → で開き ← で閉じる */
  function handleKeydown(event: KeyboardEvent, node: TreeNode) {
    if (event.key === "ArrowRight") tree.open(node);
    else if (event.key === "ArrowLeft") tree.close(node);
    else return;
    event.preventDefault();
  }

  onMount(() => tree.init());
</script>

<div class="folder-tree">
  {#if tree.favoriteNodes.length > 0}
    <div class="section-header"><Icon name="star" size={14} />お気に入り</div>
    <div class="favorites">
      <!-- 一覧は読み直しで丸ごと差し替わるので、鍵で行を使い回す必要が無い -->
      <!-- eslint-disable-next-line svelte/require-each-key -->
      {#each tree.favoriteNodes as node}
        {@render treeNode(node, 0)}
      {/each}
    </div>
  {/if}

  <div class="section-header"><Icon name="save" size={14} />ドライブ</div>
  <div class="tree-content">
    <!-- eslint-disable-next-line svelte/require-each-key -->
    {#each tree.roots as node}
      {@render treeNode(node, 0)}
    {/each}
  </div>
</div>

{#snippet treeNode(node: TreeNode, depth: number)}
  {@const isFavorite = tree.isFavorite(node.entry.path)}
  <div class="tree-row state-layer" class:selected={currentFolder === node.entry.path}>
    <button
      class="tree-item"
      style="padding-left: {4 + depth * 16}px"
      aria-expanded={node.expanded}
      title={node.entry.path}
      onclick={(e) => handleClick(e, node)}
      onkeydown={(e) => handleKeydown(e, node)}
    >
      <span class="twisty" aria-hidden="true">
        <Icon name={node.expanded ? "chevron-down" : "chevron-right"} size={14} />
      </span>
      <span class="icon" aria-hidden="true">
        {#if node.loading}
          <Icon name="loading" size={14} />
        {:else if node.error}
          <Icon name="warning" size={14} />
        {:else if node.expanded}
          <Icon name="folder-open" size={14} />
        {:else}
          <Icon name="folder" size={14} />
        {/if}
      </span>
      <span class="name">{node.entry.name}</span>
    </button>
    <!-- 右クリックだけだとキーボードから到達できないため、常設のトグルにする -->
    <button
      class="fav-toggle"
      class:active={isFavorite}
      aria-pressed={isFavorite}
      aria-label="{node.entry.name} を{isFavorite ? 'お気に入りから削除' : 'お気に入りに追加'}"
      onclick={() => tree.toggleFavorite(node.entry.path)}
    >
      <Icon name="star" size={14} filled={isFavorite} />
    </button>
  </div>

  {#if node.error}
    <p class="tree-error" style="padding-left: {12 + depth * 16 + 20}px">{node.error}</p>
  {/if}

  {#if node.expanded && node.children}
    {#each node.children as child (child.entry.path)}
      {@render treeNode(child, depth + 1)}
    {/each}
  {/if}
{/snippet}

<style>
  .folder-tree {
    height: 100%;
    display: flex;
    flex-direction: column;
    background: var(--md-sys-color-surface-container-low);
    overflow: hidden;
  }

  .section-header {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    padding: var(--space-2) var(--space-3);
    color: var(--md-sys-color-on-surface-variant);
    font: var(--md-sys-typescale-body-sm);
    text-transform: uppercase;
    letter-spacing: 0.5px;
    border-bottom: 1px solid var(--md-sys-color-outline-variant);
  }

  .favorites {
    border-bottom: 1px solid var(--md-sys-color-outline-variant);
    max-height: 40vh;
    overflow-y: auto;
  }

  .tree-content {
    flex: 1;
    overflow-y: auto;
    padding: var(--space-1) 0;
  }

  /* hover / pressed は .state-layer（tokens.css）が ::after で供給する。
     ::after は border-radius: inherit なので、状態レイヤーは選択中の pill と
     同じ形になる必要がある。したがって .tree-item ではなく行そのものに付ける。 */
  .tree-row {
    position: relative;
    display: flex;
    align-items: center;
    border-radius: var(--shape-control);
  }

  .tree-row.selected {
    background: var(--md-sys-color-selection);
    color: var(--md-sys-color-on-selection);
  }

  .tree-row.selected .tree-item {
    color: var(--md-sys-color-on-selection);
  }

  .tree-item {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    flex: 1;
    min-width: 0;
    padding: 0 var(--space-3) 0 0;
    border: none;
    background: none;
    color: var(--md-sys-color-on-surface);
    font: var(--md-sys-typescale-body-md);
    cursor: pointer;
    text-align: left;
  }

  /* 名前の右端に重ねる。幅を取らせると、初期の幅で名前が「202…」まで縮んで見分けられない。
     下の名前が透けないよう、行と同じ色で塗る */
  .fav-toggle {
    position: absolute;
    right: 0;
    top: 0;
    bottom: 0;
    align-items: center;
    border-radius: var(--shape-control);
    background: var(--md-sys-color-surface-container-low);
    border: none;
    color: var(--md-sys-color-on-surface-variant);
    display: flex;
    line-height: 1;
    padding: var(--space-1) var(--space-2);
    cursor: pointer;
    /* 常時表示だと視覚的に騒がしいので、ホバー・フォーカス・登録済みのみ見せる */
    opacity: 0;
  }

  .tree-row.selected .fav-toggle {
    background: var(--md-sys-color-selection);
  }

  .tree-row:hover .fav-toggle,
  .fav-toggle:focus-visible,
  .fav-toggle.active {
    opacity: 1;
  }

  /* spec §1-1 は warning ロールを定義しないので、登録済みの★は primary で示す */
  .fav-toggle.active {
    color: var(--md-sys-color-primary);
  }

  .tree-error {
    margin: 0 var(--space-3) var(--space-1);
    font: var(--md-sys-typescale-body-sm);
    color: var(--md-sys-color-error);
    overflow-wrap: anywhere;
  }

  /* 押せる範囲を行の高さいっぱいに広げる。名前との間を詰めるため、gap は打ち消す */
  .twisty {
    flex-shrink: 0;
    display: flex;
    padding: var(--space-1) var(--space-1);
    margin-right: calc(-1 * var(--space-1));
    color: var(--md-sys-color-on-surface-variant);
  }

  .icon {
    flex-shrink: 0;
    display: flex;
  }

  .name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
</style>
