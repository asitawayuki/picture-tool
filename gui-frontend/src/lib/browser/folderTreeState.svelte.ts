import { listDirectory, listDrives, loadFavorites, saveFavorites } from "../api";
import { describeError, toast } from "../toasts.svelte";
import { sameFolder } from "../panels/grants";
import type { FolderEntry } from "../types";

export interface TreeNode {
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

function getFolderName(path: string): string {
  const parts = path.replace(/[/\\]+$/, "").split(/[/\\]/);
  return parts[parts.length - 1] || path;
}

/**
 * フォルダーツリーの開閉とお気に入り。
 *
 * **App が持つ。** ツリーの部品はフレーム・振り分けの間は画面から消えるので、
 * 部品の中に置くと、戻るたびに開いていた階層が閉じて最初からになる。
 */
export function createFolderTree() {
  let roots = $state<TreeNode[]>([]);
  let favorites = $state<string[]>([]);
  let favoriteNodes = $state<TreeNode[]>([]);
  let favoritesLoaded = false;

  function buildFavoriteNodes(paths: string[]): TreeNode[] {
    // 既にある行は使い回す。作り直すと、1 件の足し引きで開いていた階層が全部閉じる
    return paths.map(
      (path) =>
        favoriteNodes.find((node) => node.entry.path === path) ??
        makeNode({ name: getFolderName(path), path }),
    );
  }

  async function initFavorites() {
    if (favoritesLoaded) return;
    try {
      favorites = await loadFavorites();
      favoriteNodes = buildFavoriteNodes(favorites);
      favoritesLoaded = true;
    } catch (e) {
      toast.error(`お気に入りの読み込みに失敗しました: ${describeError(e)}`);
    }
  }

  async function loadRoots() {
    if (roots.length > 0) return;
    try {
      const drives = await listDrives();
      roots = drives.map((drive) => makeNode({ name: drive, path: drive }));
      if (roots.length > 0) await expand(roots[0]);
    } catch (e) {
      toast.error(`ドライブ一覧を取得できませんでした: ${describeError(e)}`);
    }
  }

  /**
   * 開く。**開くたびに読み直す** ── 外で作ったフォルダーを出す手段はこれだけ。
   * 残っている子は使い回すので、その下の開閉は保たれる
   */
  async function expand(node: TreeNode) {
    if (node.loading) return;
    node.expanded = true;
    node.loading = true;
    node.error = null;
    const known = node.children ?? [];
    try {
      const entries = await listDirectory(node.entry.path);
      node.children = entries.map(
        (entry) => known.find((child) => child.entry.path === entry.path) ?? makeNode(entry),
      );
    } catch (e) {
      // 「空のフォルダー」と見分けが付かなくなるため、失敗はノードに残して表示する
      node.children = [];
      node.error = describeError(e);
      toast.error(`${node.entry.name} を開けませんでした: ${node.error}`);
    } finally {
      node.loading = false;
    }
  }

  return {
    get roots() {
      return roots;
    },
    get favoriteNodes() {
      return favoriteNodes;
    },
    isFavorite: (path: string) => favorites.includes(path),

    /** ツリーが画面に出るたびに呼ぶ。読めているものは読み直さない */
    init() {
      void loadRoots();
      void initFavorites();
    },

    /** 閉じていれば開く。前回読めなかったものは、もう一度やり直す */
    open(node: TreeNode) {
      if (!node.expanded || node.error !== null) void expand(node);
    },

    toggle(node: TreeNode) {
      if (node.expanded) node.expanded = false;
      else void expand(node);
    },

    close(node: TreeNode) {
      node.expanded = false;
    },

    /** `path` の中が増えたときに、開いている行だけを読み直す。閉じている行は開くときに読む */
    reload(path: string) {
      const visit = (nodes: TreeNode[]) => {
        for (const node of nodes) {
          if (!node.expanded) continue;
          if (sameFolder(node.entry.path, path)) void expand(node);
          else visit(node.children ?? []);
        }
      };
      visit(roots);
      visit(favoriteNodes);
    },

    async toggleFavorite(path: string) {
      const previous = favorites;
      favorites = previous.includes(path)
        ? previous.filter((f) => f !== path)
        : [...previous, path];
      favoriteNodes = buildFavoriteNodes(favorites);
      try {
        await saveFavorites(favorites);
      } catch (e) {
        // 保存できなかったら画面上の状態も戻す（次回起動で消える方が分かりにくい）
        favorites = previous;
        favoriteNodes = buildFavoriteNodes(favorites);
        toast.error(`お気に入りを保存できませんでした: ${describeError(e)}`);
      }
    },
  };
}
