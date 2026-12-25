/**
 * spec §4-1「密度と操作」/ §4-2「仮想スクロール」。
 *
 * 列数の決定を JS の単一のソースに寄せる、というのが設計の要点。
 * auto-fill に任せると仮想スクロールの行位置と 1px でもずれてスクロールが飛ぶ。
 * ここはその「単一のソース」を、UI を起動せずに検査する。
 *
 * 数値は spec §3-1 の実測表から取っている。
 */
import { describe, expect, test } from "bun:test";
import {
  GRID_GAP,
  GRID_PADDING,
  MAX_THUMB_SIZE,
  MIN_THUMB_SIZE,
  OVERSCAN_ROWS,
  computeGridMetrics,
  computeVisibleRange,
  rovingTileIndex,
  scrollTopKeepingAnchor,
  scrollTopToReveal,
  tileLabel,
  tilePosition,
  type GridMetrics,
} from "./gridMetrics";

describe("computeGridMetrics", () => {
  // spec §3-1 の「打ち消し後の実測値」の表と一致すること。
  // ここが合わないなら spec の列数の議論ごと成り立たない。
  // タイル幅も表に載っている（「約 253px」等）ので併せて固定値で見る ──
  // 式を書き写すと、式そのものを間違えていても一致してしまう
  const CASES: [width: number, target: number, columns: number, tileWidth: number][] = [
    [800, 200, 3, 253.33], // 新既定 1440・変換（右 320）
    [760, 200, 3, 240], // 新既定 1440・メタデータ（右 360）
    [1120, 200, 5, 212.8], // 新既定 1440・右パネル折りたたみ
    [460, 200, 2, 214], // minWidth 1100・変換（右 320）
    [560, 200, 2, 264], // 打ち消し前の 1200
  ];
  for (const [width, target, columns, tileWidth] of CASES) {
    test(`幅 ${width} / N=${target} で ${columns} 列・タイル幅 ${tileWidth}px`, () => {
      const m = computeGridMetrics(width, target, 200);
      expect(m.columns).toBe(columns);
      expect(m.tileWidth).toBeCloseTo(tileWidth, 1);
    });
  }

  test("列数は cols = floor((内側 + gap) / (N + gap))", () => {
    const inner = 800 - GRID_PADDING * 2;
    const expected = Math.floor((inner + GRID_GAP) / (200 + GRID_GAP));
    expect(computeGridMetrics(800, 200, 200).columns).toBe(expected);
  });

  test("タイル幅は gap を差し引いた等分", () => {
    const m = computeGridMetrics(800, 200, 200);
    const inner = 800 - GRID_PADDING * 2;
    expect(m.tileWidth).toBeCloseTo((inner - GRID_GAP * (m.columns - 1)) / m.columns, 5);
  });

  test("極端に狭くても 1 列を下回らない", () => {
    expect(computeGridMetrics(50, 200, 10).columns).toBe(1);
    expect(computeGridMetrics(0, 200, 10).columns).toBe(1);
  });

  test("要求解像度は 64px 刻みに丸め、96〜512 に収める", () => {
    // 生の列幅をそのままキャッシュキーにすると 1px の差で別エントリになる
    const m = computeGridMetrics(800, 200, 200);
    expect(m.thumbnailSize % 64).toBe(0);
    expect(m.thumbnailSize).toBeGreaterThanOrEqual(MIN_THUMB_SIZE);
    expect(m.thumbnailSize).toBeLessThanOrEqual(MAX_THUMB_SIZE);
    expect(computeGridMetrics(50, 200, 10).thumbnailSize).toBe(MIN_THUMB_SIZE);
    expect(computeGridMetrics(4000, 2000, 10).thumbnailSize).toBe(MAX_THUMB_SIZE);
  });

  test("要求解像度はタイル幅を下回らない（切り上げであって四捨五入ではない）", () => {
    // 切り捨て／四捨五入だと、タイル幅 253px に対して 192px を要求して
    // 引き伸ばされた絵が出る。上へ丸めることが仕様
    const m = computeGridMetrics(800, 200, 200);
    expect(m.thumbnailSize).toBeGreaterThanOrEqual(m.tileWidth);
  });

  test("行数は列数から出る", () => {
    const m = computeGridMetrics(800, 200, 10); // 3 列
    expect(m.columns).toBe(3);
    expect(m.totalRows).toBe(4);
    expect(computeGridMetrics(800, 200, 0).totalRows).toBe(0);
  });

  test("行の送りは、4:5 の写真 ＋ ファイル名と★の 2 行 ＋ 枠 ＋ 行間", () => {
    // 幅 800 / N=200 → 3 列・タイル幅 253.33px。枠の内側 241.33px に 4:5 の写真 301.67px、
    // 枠と内側の余白 12px、ファイル名と★の行 (4+16)×2 = 40px でタイル 353.67px、
    // 行間 8px を足して 361.67px（手計算した値。式を書き写すと式ごと間違えても一致する）
    const m = computeGridMetrics(800, 200, 200);
    expect(m.tileHeight).toBeCloseTo(353.67, 1);
    expect(m.rowHeight).toBeCloseTo(361.67, 1);
  });
});

describe("タイルの位置と一覧の高さ", () => {
  // 幅 800 / N=200 → 3 列・タイル幅 253.33px・行の送り 361.67px（上のテストの手計算）
  const metrics = computeGridMetrics(800, 200, 10);

  test("左上から列の順に並び、行が変わると左端へ戻る", () => {
    const at = (index: number) => tilePosition(metrics, index);
    expect(at(0)).toEqual({ top: 12, left: 12 });
    expect(at(1).top).toBe(12);
    expect(at(1).left).toBeCloseTo(273.33, 1);
    expect(at(3).top).toBeCloseTo(373.67, 1);
    expect(at(3).left).toBe(12);
    expect(at(4).left).toBeCloseTo(273.33, 1);
  });

  test("右端の列は、右の余白 12px を残して収まる", () => {
    expect(tilePosition(metrics, 2).left + metrics.tileWidth).toBeCloseTo(788, 5);
  });

  test("一覧の高さは、最後の行の下に余白 12px を足した位置で終わる", () => {
    // 10 枚は 4 行。12 + 361.67×3 + 353.67 + 12 = 1462.67
    expect(metrics.contentHeight).toBeCloseTo(1462.67, 1);
    expect(tilePosition(metrics, 9).top + metrics.tileHeight + 12).toBeCloseTo(
      metrics.contentHeight,
      5,
    );
  });

  test("0 件なら上下の余白だけになる", () => {
    expect(computeGridMetrics(800, 200, 0).contentHeight).toBe(24);
  });
});

describe("computeVisibleRange", () => {
  const metrics = computeGridMetrics(800, 200, 3000); // 3 列

  test("先頭では最初の 1 枚から描く", () => {
    const r = computeVisibleRange(metrics, 0, 800, 3000);
    expect(r.firstRow).toBe(0);
    expect(r.startIndex).toBe(0);
  });

  test("前後 OVERSCAN_ROWS 行分を余分に描く", () => {
    const r = computeVisibleRange(metrics, metrics.rowHeight * 10, 800, 3000);
    expect(r.firstRow).toBe(10 - OVERSCAN_ROWS);
  });

  test("描く範囲は必ず可視部分を覆う", () => {
    // overscan の符号を間違えると、見えている行を描かない
    for (const scrollTop of [0, 500, 5000, 50_000]) {
      const r = computeVisibleRange(metrics, scrollTop, 800, 3000);
      const visibleTop = Math.min(scrollTop, (metrics.totalRows - 1) * metrics.rowHeight);
      expect(r.firstRow * metrics.rowHeight).toBeLessThanOrEqual(visibleTop);
      expect((r.lastRow + 1) * metrics.rowHeight).toBeGreaterThanOrEqual(
        Math.min(visibleTop + 800, metrics.totalRows * metrics.rowHeight),
      );
    }
  });

  test("最終行を超えてスクロールしても範囲が要素数を超えない", () => {
    const r = computeVisibleRange(metrics, 10_000_000, 800, 3000);
    expect(r.lastRow).toBe(metrics.totalRows - 1);
    expect(r.endIndex).toBe(2999);
  });

  test("末尾を超えた位置でも空の範囲にならない", () => {
    // 列数を増やすと総高が縮む。要素側が clamp されるまでの 1 フレーム、
    // 古い scrollTop で描くことになる。ここで抑えないと 1 枚も描かれない
    const r = computeVisibleRange(metrics, 10_000_000, 800, 3000);
    expect(r.firstRow).toBeLessThanOrEqual(r.lastRow);
  });

  test("要素が 0 件なら空の範囲を返す", () => {
    const empty = computeGridMetrics(800, 200, 0);
    const r = computeVisibleRange(empty, 0, 800, 0);
    expect(r.startIndex).toBe(0);
    expect(r.endIndex).toBe(-1);
  });

  test("幅も高さも 0 の初回描画でも、要素の範囲内の空でない範囲を返す", () => {
    // 初回描画で clientWidth / clientHeight がまだ 0 の瞬間。
    // NaN や範囲外の index を返すと、描画側が 1 枚も描かないか存在しない要素を引く
    const zero = computeGridMetrics(0, 0, 100);
    const r = computeVisibleRange(zero, 0, 0, 100);
    expect(r.startIndex).toBe(0);
    expect(r.endIndex).toBeGreaterThanOrEqual(r.startIndex);
    expect(r.endIndex).toBeLessThanOrEqual(99);
  });
});

describe("指定の1枚を可視範囲に入れる", () => {
  // 幅 800 / タイル 200 → 3 列、行高は (tileWidth*5/4 + 18 + 8)
  const metrics = computeGridMetrics(800, 200, 60);

  test("すでに見えているなら動かさない", () => {
    expect(scrollTopToReveal(metrics, 0, 0, 600)).toBe(0);
  });

  test("下に隠れているぶんだけ下げる", () => {
    const row = 8;
    const index = row * metrics.columns;
    const scrolled = scrollTopToReveal(metrics, index, 0, 600);
    expect(scrolled).toBeCloseTo((row + 1) * metrics.rowHeight - 600);
  });

  test("上に隠れているなら行の先頭まで戻す", () => {
    expect(scrollTopToReveal(metrics, 0, 2000, 600)).toBe(0);
  });

  // 末尾を超えた位置はブラウザーがクランプするので、state と DOM が食い違う。
  // ここは bottom 分岐（bottom = totalRows*rowHeight を超えない）を通るので、
  // 戻り値は max と厳密に一致するはず ── toBeLessThanOrEqual だと
  // クランプが無くても数学的に成立してしまう恒真式になる（下のテストで実測済み）
  test("末尾より下へは行かない", () => {
    const max = metrics.totalRows * metrics.rowHeight - 600;
    expect(scrollTopToReveal(metrics, 59, 0, 600)).toBeCloseTo(max);
  });

  // 上の「末尾より下へは行かない」は bottom 分岐（bottom は totalRows*rowHeight を
  // 超えないので、実は max クランプが無くても数学的に通ってしまう）。
  // クランプが効くのは「大きくスクロールし過ぎた状態から末尾付近の行へ戻す」
  // top 分岐の方 ── ここを検査しないと欠陥注入で 1 本も落ちない
  test("末尾付近の行へ、スクロールし過ぎた状態から戻しても末尾を超えない", () => {
    const row = metrics.totalRows - 1;
    const index = row * metrics.columns;
    const overScrolled = metrics.totalRows * metrics.rowHeight + 10_000;
    const max = metrics.totalRows * metrics.rowHeight - 600;
    expect(scrollTopToReveal(metrics, index, overScrolled, 600)).toBeLessThanOrEqual(max);
  });
});

// ★と未保存マークはどちらも `aria-hidden` の飾りなので、読み上げ名に
// 出さないと支援技術からは「どれが未保存でどれが★付きか」が一切分からない
describe("tileLabel", () => {
  test("何も無ければファイル名だけ", () => {
    expect(tileLabel("a.jpg", undefined, false)).toBe("a.jpg");
    // 未取得（undefined）と「読んだが未評価」（null）を区別せず、どちらも出さない
    expect(tileLabel("a.jpg", null, false)).toBe("a.jpg");
  });

  test("★と未保存を名前に足す", () => {
    expect(tileLabel("a.jpg", 3, false)).toBe("a.jpg ★3");
    expect(tileLabel("a.jpg", null, true)).toBe("a.jpg 未保存");
    expect(tileLabel("a.jpg", 5, true)).toBe("a.jpg ★5 未保存");
  });
});

describe("scrollTopKeepingAnchor", () => {
  const grid = (columns: number, rowHeight: number): GridMetrics => ({
    columns,
    rowHeight,
    tileWidth: 0,
    tileHeight: 0,
    totalRows: 1000,
    contentHeight: 0,
    thumbnailSize: 256,
  });

  test("列が減ったら、先頭の行の最初の 1 枚がある行へ移す", () => {
    // 4 列・行 300px で 10 行目の先頭 = 40 枚目。2 列・行 400px では 20 行目 = 8000px
    expect(scrollTopKeepingAnchor(grid(4, 300), grid(2, 400), 3000)).toBe(8000);
  });

  test("列が増えたら、手前の位置へ戻す", () => {
    // 2 列・行 400px で 20 行目 = 40 枚目。4 列・行 300px では 10 行目 = 3000px
    expect(scrollTopKeepingAnchor(grid(2, 400), grid(4, 300), 8000)).toBe(3000);
  });

  test("行の途中まで見えていた割合も引き継ぐ", () => {
    // 10.5 行目（半分スクロール済み）→ 20.5 行目 = 8200px
    expect(scrollTopKeepingAnchor(grid(4, 300), grid(2, 400), 3150)).toBe(8200);
  });

  test("基準の 1 枚が新しい列数で行の途中に来るなら、その 1 枚を含む行へ", () => {
    // 3 列で 5 行目の先頭 = 15 枚目。2 列では 7 行目（14・15 枚目）= 700px
    expect(scrollTopKeepingAnchor(grid(3, 100), grid(2, 100), 500)).toBe(700);
  });

  test("先頭にいるなら先頭のまま", () => {
    expect(scrollTopKeepingAnchor(grid(4, 300), grid(2, 400), 0)).toBe(0);
  });

  test("行の高さが未確定（0）なら動かさない", () => {
    expect(scrollTopKeepingAnchor(grid(1, 0), grid(4, 300), 500)).toBe(500);
  });
});

describe("rovingTileIndex", () => {
  // 4 列・行の送り 308px（タイル 300px）・先頭の余白 12px。r 行目の上端は 12 + 308r
  const grid: GridMetrics = {
    columns: 4,
    rowHeight: 308,
    tileWidth: 0,
    tileHeight: 300,
    totalRows: 50,
    contentHeight: 0,
    thumbnailSize: 256,
  };

  test("触った写真が見えていれば、その写真", () => {
    expect(rovingTileIndex(grid, 5, 0, 700)).toBe(5);
    // 2 行目は 320〜620px。下端が 1px でも見えていれば残す
    expect(rovingTileIndex(grid, 5, 619, 700)).toBe(5);
  });

  test("画面の外へ出たら、全体が見えている最初の行の先頭", () => {
    // 620px から見ると 2 行目は消え、3 行目の上端は 628px
    expect(rovingTileIndex(grid, 5, 620, 700)).toBe(8);
    // 下へ外れたとき。3 行目（628px〜）は 0〜628px の画面に入らない
    expect(rovingTileIndex(grid, 9, 0, 628)).toBe(0);
    // まだどれにも触っていない。3 行目は上端が欠けているので 4 行目（936px〜）
    expect(rovingTileIndex(grid, -1, 700, 700)).toBe(12);
  });

  test("全体の見える行が無ければ、上端にかかっている行", () => {
    expect(rovingTileIndex(grid, -1, 700, 200)).toBe(8);
  });

  test("末尾を超えた位置でも、最後の行に収まる", () => {
    expect(rovingTileIndex(grid, -1, 99_999, 700)).toBe(49 * 4);
  });
});
