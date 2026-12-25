/**
 * 写真グリッドの寸法計算。
 *
 * 列数の決定を JS の単一のソースに寄せる（spec §4-1）。
 * `auto-fill minmax(N, 1fr)` を CSS に任せる案は退けた ── 仮想スクロールの
 * 行高計算には列数が必須で、CSS 側が決めた折り返しを JS で再現すると
 * 1px のずれで行位置がずれてスクロールが飛ぶ。
 *
 * ここの px はレイアウトの構造的な寸法であり、トークン化の対象ではない。
 *
 * タイルの位置も `tilePosition` がここで決める。CSS の grid には並べさせない
 * （理由は `PhotoGrid.svelte` の listbox のコメント）。
 */
export const GRID_GAP = 8;
export const GRID_PADDING = 12;
/**
 * **タイルの中身の寸法。`PhotoGrid.svelte` の CSS と同じ値であること。** 片方だけ変えないこと。
 *
 * - `TILE_INSET`: 枠 2px ＋ `padding: var(--space-1)`（4px）。片側の量
 * - `TILE_INNER_GAP`: 写真・ファイル名・★の行の間（`gap: var(--space-1)`）
 * - `LABEL_LINE`: ファイル名の行と★の行の高さ（`--md-sys-typescale-body-sm` の行高）
 *
 * ★の行は★が無くても場所を取る。★の有無でタイルの高さが変わると、
 * 行ごとに高さが違って計算した行位置とずれる
 */
export const TILE_INSET = 6;
export const TILE_INNER_GAP = 4;
export const LABEL_LINE = 16;
/** 可視行の前後に余分に描く行数 */
export const OVERSCAN_ROWS = 2;
/** サムネイル要求サイズの丸め幅。1px の差で別キーにしないため */
export const SIZE_STEP = 64;
export const MIN_THUMB_SIZE = 96;
export const MAX_THUMB_SIZE = 512;

export interface GridMetrics {
  columns: number;
  tileWidth: number;
  /**
   * タイル 1 枚の高さ。**描く高さはこの値で固定する** ──
   * 中身の高さに任せると、フォントや★の有無で 1px でもずれた瞬間に行位置が狂う
   */
  tileHeight: number;
  /** 行の送り（タイルの高さ ＋ 行間） */
  rowHeight: number;
  totalRows: number;
  /** 一覧全体の高さ（上下の余白を含む）。描いている範囲によらず一定 */
  contentHeight: number;
  /** getThumbnail に渡す maxDimension */
  thumbnailSize: number;
}

export function computeGridMetrics(
  containerWidth: number,
  targetTileWidth: number,
  itemCount: number,
): GridMetrics {
  const inner = Math.max(0, containerWidth - GRID_PADDING * 2);
  const target = Math.max(1, targetTileWidth);
  const columns = Math.max(1, Math.floor((inner + GRID_GAP) / (target + GRID_GAP)));
  const tileWidth = Math.max(0, (inner - GRID_GAP * (columns - 1)) / columns);
  // 写真は枠の内側の幅で 4:5。その下にファイル名と★の 2 行
  const photoHeight = (Math.max(0, tileWidth - TILE_INSET * 2) * 5) / 4;
  const tileHeight = TILE_INSET * 2 + photoHeight + (TILE_INNER_GAP + LABEL_LINE) * 2;
  const rowHeight = tileHeight + GRID_GAP;
  const totalRows = Math.ceil(itemCount / columns);
  const contentHeight = GRID_PADDING * 2 + Math.max(0, totalRows * rowHeight - GRID_GAP);
  const thumbnailSize = Math.min(
    MAX_THUMB_SIZE,
    Math.max(MIN_THUMB_SIZE, Math.ceil(tileWidth / SIZE_STEP) * SIZE_STEP),
  );
  return { columns, tileWidth, tileHeight, rowHeight, totalRows, contentHeight, thumbnailSize };
}

/**
 * `index` のタイルを置く位置（一覧の左上から）。
 * **描画範囲を受け取らない** ── 範囲が入れ替わっても、同じ写真の位置は変わらない
 */
export function tilePosition(metrics: GridMetrics, index: number): { top: number; left: number } {
  const { columns, tileWidth, rowHeight } = metrics;
  return {
    top: GRID_PADDING + Math.floor(index / columns) * rowHeight,
    left: GRID_PADDING + (index % columns) * (tileWidth + GRID_GAP),
  };
}

export interface VisibleRange {
  firstRow: number;
  lastRow: number;
  startIndex: number;
  /** 最後に描く要素の index。要素が 0 件なら -1 */
  endIndex: number;
}

export function computeVisibleRange(
  metrics: GridMetrics,
  scrollTop: number,
  viewportHeight: number,
  itemCount: number,
): VisibleRange {
  const { columns, rowHeight, totalRows } = metrics;

  if (itemCount === 0 || totalRows === 0) {
    return {
      firstRow: 0,
      lastRow: -1,
      startIndex: 0,
      endIndex: -1,
    };
  }

  // 末尾を超えた scrollTop でも firstRow が最終行を追い越さないよう抑える。
  // 列数を増やすと総高が縮み、要素側が clamp されるまでの 1 フレームだけ
  // 古い scrollTop が残る。抑えないと 1 枚も描かれない
  const firstRow = Math.min(
    totalRows - 1,
    Math.max(0, Math.floor(scrollTop / rowHeight) - OVERSCAN_ROWS),
  );
  const lastRow = Math.min(
    totalRows - 1,
    Math.floor((scrollTop + viewportHeight) / rowHeight) + OVERSCAN_ROWS,
  );

  return {
    firstRow,
    lastRow,
    startIndex: firstRow * columns,
    endIndex: Math.min(itemCount - 1, (lastRow + 1) * columns - 1),
  };
}

/**
 * `index` の 1 枚が見えるのに必要な `scrollTop`。すでに見えているなら現在値のまま。
 *
 * 「保存して次の写真へ」で送り続けたときに、編集対象が可視範囲の外へ出ないようにする。
 * 計算をここに置くのは、`PhotoGrid` の runes を通さずに検査できるようにするため。
 */
export function scrollTopToReveal(
  metrics: GridMetrics,
  index: number,
  scrollTop: number,
  viewportHeight: number,
): number {
  const { columns, rowHeight, totalRows } = metrics;
  if (index < 0 || columns <= 0 || !Number.isFinite(rowHeight) || rowHeight <= 0) {
    return scrollTop;
  }
  const top = Math.floor(index / columns) * rowHeight;
  const bottom = top + rowHeight;
  const max = Math.max(0, totalRows * rowHeight - viewportHeight);
  if (top < scrollTop) return Math.min(top, max);
  if (bottom > scrollTop + viewportHeight) return Math.min(bottom - viewportHeight, max);
  return scrollTop;
}

/**
 * キーボードの枠（tabindex="0"）を置く写真。触った写真が画面に見えていればそれ、
 * 見えていなければ、全体が見えている最初の行の先頭。
 *
 * **描画範囲（`computeVisibleRange`）では決めない。** 前後に余分に描いた行を含むので、
 * 画面の外の写真に枠が残り、Space で見えていない写真を選んでしまう
 */
export function rovingTileIndex(
  metrics: GridMetrics,
  focusedIndex: number,
  scrollTop: number,
  viewportHeight: number,
): number {
  const { columns, rowHeight, tileHeight, totalRows } = metrics;
  if (rowHeight <= 0) return Math.max(0, focusedIndex);
  const topOf = (row: number) => GRID_PADDING + row * rowHeight;
  const bottom = scrollTop + viewportHeight;

  const focusedTop = topOf(Math.floor(focusedIndex / columns));
  if (focusedIndex >= 0 && focusedTop < bottom && focusedTop + tileHeight > scrollTop) {
    return focusedIndex;
  }
  const lastRow = Math.max(0, totalRows - 1);
  const clamp = (row: number) => Math.min(lastRow, Math.max(0, row));
  const whole = clamp(Math.ceil((scrollTop - GRID_PADDING) / rowHeight));
  if (topOf(whole) + tileHeight <= bottom) return whole * columns;
  // 行が画面より高いなどで全体の見える行が無ければ、上端にかかっている行
  return clamp(Math.floor((scrollTop - GRID_PADDING) / rowHeight)) * columns;
}

/**
 * 列数や行の高さが変わったあと、**先頭に見えていた写真を先頭に保つ** `scrollTop`。
 *
 * `scrollTop` は px なので、そのままでは列数が変わると別の写真が先頭に来る
 * （4 列で 30 行目にいたのが 2 列になると 15 行目分しか進んでいない位置になる）。
 * 先頭の行の最初の 1 枚を基準にし、その行のどこまで見えていたか（割合）も引き継ぐ。
 * 末尾を超えた値はブラウザーがクランプする
 */
export function scrollTopKeepingAnchor(
  previous: GridMetrics,
  next: GridMetrics,
  scrollTop: number,
): number {
  if (previous.rowHeight <= 0 || next.rowHeight <= 0 || scrollTop <= 0) return scrollTop;
  const row = Math.floor(scrollTop / previous.rowHeight);
  const within = scrollTop / previous.rowHeight - row;
  const anchorIndex = row * previous.columns;
  return (Math.floor(anchorIndex / next.columns) + within) * next.rowHeight;
}

/**
 * タイルの読み上げ名。**★と未保存マークは視覚だけの表現**（どちらも
 * `aria-hidden`）なので、支援技術にはここで文字として渡す。
 *
 * 計算をここに置くのは `scrollTopToReveal` と同じ理由 ── `PhotoGrid` の runes を
 * 通さずに検査できるようにするため。
 */
export function tileLabel(
  name: string,
  stars: number | null | undefined,
  unsaved: boolean,
): string {
  const parts = [name];
  if (stars) parts.push(`★${stars}`);
  if (unsaved) parts.push("未保存");
  return parts.join(" ");
}
