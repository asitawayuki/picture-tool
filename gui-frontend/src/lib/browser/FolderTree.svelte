<script lang="ts">
  import Icon from "../ui/Icon.svelte";
  import { onMount } from "svelte";
  import { listDirectory, listDrives, loadFavorites, saveFavorites } from "../api";
  import { toast, describeError } from "../toasts.svelte";
  import type { FolderEntry } from "../types";

  interface Props {
    /**
     * いま実際に開いているフォルダー。ハイライトはここから導く（`$derived`）。
     * クリック直後にローカルの `$state` へ書くと、`onSelectFolder` がガードに
     * 阻まれてキャンセルされたときも、ツリーのハイライトだけ新しいフォルダーへ
     * 移ったままになる（グリッドと `currentFolder` は元のまま ── Task 15 裁定 T2）
     */
    currentFolder: string;
    onSelectFolder: (path: string) => void;
  }

  let { currentFolder, onSelectFolder }: Props = $props();

  interface TreeNode {
    entry: FolderEntry;
    children: TreeNode[] | null;
    expanded: boolean;
    loading: boolean;
    /** 読み込みに失敗した理由。null なら失敗していない。 */
    error: string | null;
  }

  function makeNode(entry: FolderEntry): TreeNode {
    return { entry, children: null, expanded: false, loading: false, error: null };
  }

  let roots = $state<TreeNode[]>([]);
  let favorites = $state<string[]>([]);

  let favoriteNodes = $state<TreeNode[]>([]);

  function buildFavoriteNodes(paths: string[]): TreeNode[] {
    // 既にある行は使い回す。作り直すと、1 件の足し引きで開いていた階層が全部閉じる
    return paths.map(
      (path) =>
        favoriteNodes.find((node) => node.entry.path === path) ??
        makeNode({ name: getFolderName(path), path }),
    );
  }

  async function initFavorites() {
    const saved = await loadFavorites();
    favorites = saved;
    favoriteNodes = buildFavoriteNodes(saved);
  }

  async function toggleFavorite(path: string) {
    const wasFavorite = favorites.includes(path);
    const previous = favorites;
    favorites = wasFavorite ? favorites.filter((f) => f !== path) : [...favorites, path];
    favoriteNodes = buildFavoriteNodes(favorites);
    try {
      await saveFavorites(favorites);
    } catch (e) {
      // 保存できなかったら画面上の状態も戻す（次回起動で消える方が分かりにくい）
      favorites = previous;
      favoriteNodes = buildFavoriteNodes(favorites);
      toast.error(`お気に入りを保存できませんでした: ${describeError(e)}`);
    }
  }

  async function loadRoots() {
    try {
      const drives = await listDrives();
      roots = drives.map((drive) => makeNode({ name: drive, path: drive }));
      if (roots.length > 0) {
        await expandNode(roots[0]);
      }
    } catch (e) {
      toast.error(`ドライブ一覧を取得できませんでした: ${describeError(e)}`);
    }
  }

  async function expandNode(node: TreeNode) {
    if (node.children === null) {
      node.loading = true;
      node.error = null;
      try {
        const entries = await listDirectory(node.entry.path);
        node.children = entries.map(makeNode);
      } catch (e) {
        // 「空のフォルダー」と見分けが付かなくなるため、失敗はノードに残して表示する
        node.children = [];
        node.error = describeError(e);
        toast.error(`${node.entry.name} を開けませんでした: ${node.error}`);
      } finally {
        node.loading = false;
      }
    }

    node.expanded = true;
  }

  function selectFolder(node: TreeNode) {
    // ハイライトは自分の state ではなく currentFolder（親から渡る、guarded 済みの
    // 実際の選択結果）から導く。ここで先に自分の state を動かすと、
    // onSelectFolder がガードでキャンセルされてもハイライトだけ移ってしまう
    onSelectFolder(node.entry.path);
    // 前回失敗したノードは、もう一度押したときにやり直す。失敗しても
    // expanded は立つので、expanded だけを見ると二度と読み直せない
    if (node.error !== null) node.children = null;
    if (!node.expanded || node.children === null) expandNode(node);
  }

  function getFolderName(path: string): string {
    const parts = path.replace(/[/\\]+$/, "").split(/[/\\]/);
    return parts[parts.length - 1] || path;
  }

  onMount(() => {
    loadRoots();
    initFavorites().catch((e) => {
      toast.error(`お気に入りの読み込みに失敗しました: ${describeError(e)}`);
    });
  });
</script>

<div class="folder-tree">
  {#if favorites.length > 0}
    <div class="section-header"><Icon name="star" size={14} />お気に入り</div>
    <div class="favorites">
      <!-- 一覧は読み直しで丸ごと差し替わるので、鍵で行を使い回す必要が無い -->
      <!-- eslint-disable-next-line svelte/require-each-key -->
      {#each favoriteNodes as node}
        {@render treeNode(node, 0)}
      {/each}
    </div>
  {/if}

  <div class="section-header"><Icon name="save" size={14} />ドライブ</div>
  <div class="tree-content">
    <!-- eslint-disable-next-line svelte/require-each-key -->
    {#each roots as node}
      {@render treeNode(node, 0)}
    {/each}
  </div>
</div>

{#snippet treeNode(node: TreeNode, depth: number)}
  {@const isFavorite = favorites.includes(node.entry.path)}
  <div class="tree-row state-layer" class:selected={currentFolder === node.entry.path}>
    <button
      class="tree-item"
      style="padding-left: {12 + depth * 16}px"
      aria-expanded={node.expanded}
      title={node.entry.path}
      onclick={() => selectFolder(node)}
    >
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
      onclick={() => toggleFavorite(node.entry.path)}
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
    padding: var(--space-1) var(--space-3);
    border: none;
    background: none;
    color: var(--md-sys-color-on-surface);
    font: var(--md-sys-typescale-body-md);
    cursor: pointer;
    text-align: left;
  }

  .fav-toggle {
    flex-shrink: 0;
    background: none;
    border: none;
    color: var(--md-sys-color-on-surface-variant);
    display: flex;
    line-height: 1;
    padding: var(--space-1) var(--space-2);
    cursor: pointer;
    /* 常時表示だと視覚的に騒がしいので、ホバー・フォーカス・登録済みのみ見せる */
    opacity: 0;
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
