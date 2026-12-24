import { expect, test, type Page } from "@playwright/test";
import { clearStorageOnce, installTauriStub } from "./stub";

/**
 * 写真グリッドの**見た目の安定**（仮想スクロールの行位置）。
 *
 * 仮想スクロールは「行の高さ」を JS で計算してタイルを置く。実際に描かれたタイルの
 * 高さがその計算と 1px でも違うと、描画範囲が 1 行入れ替わるたびに中身が差の分だけ跳ね、
 * スクロール中にちらつく。ここでは計算式ではなく、**利用者に見える結果**を測る:
 * タイルの高さが揃っていること、スクロールした分だけ動くこと、
 * 幅を変えても見ていた写真が画面に残ること、解像度の切り替えで絵が消えないこと。
 *
 * スクロールする箱は `role="listbox"` ではなく外側の `.scroller`（grid.spec.ts 冒頭）。
 */
const scrollerOf = (page: Page) => page.locator(".scroller");
const gridOf = (page: Page) => page.getByRole("listbox", { name: "写真" });

async function openPhotos(page: Page, options: Parameters<typeof installTauriStub>[1] = {}) {
  await installTauriStub(page, { imageCount: 3000, ...options });
  await clearStorageOnce(page);
  await page.goto("/");
  await page.getByRole("button", { name: "photos", exact: false }).first().click();
  await expect(gridOf(page).getByRole("option").first()).toBeVisible();
}

/** 描画中のタイルの index（DOM 順） */
const renderedIndexes = (page: Page) =>
  gridOf(page).evaluate((el) =>
    Array.from(el.querySelectorAll<HTMLElement>('[role="option"]')).map((t) =>
      Number(t.dataset.index),
    ),
  );

const columnsOf = (page: Page) =>
  gridOf(page).evaluate((el) => {
    const lefts = Array.from(el.querySelectorAll('[role="option"]')).map(
      (t) => t.getBoundingClientRect().left,
    );
    return new Set(lefts).size;
  });

/** スクローラーの表示域に一部でも入っている最初のタイルの index */
const firstVisibleIndex = (page: Page) =>
  scrollerOf(page).evaluate((sc) => {
    const view = sc.getBoundingClientRect();
    const tile = Array.from(sc.querySelectorAll<HTMLElement>('[role="option"]')).find((t) => {
      const r = t.getBoundingClientRect();
      return r.bottom > view.top && r.top < view.bottom;
    });
    return tile ? Number(tile.dataset.index) : -1;
  });

/** index のタイルがスクローラーの表示域に一部でも入っているか */
const isOnScreen = (page: Page, index: number) =>
  scrollerOf(page).evaluate((sc, i) => {
    const tile = sc.querySelector<HTMLElement>(`[data-index="${i}"]`);
    if (!tile) return false;
    const view = sc.getBoundingClientRect();
    const r = tile.getBoundingClientRect();
    return r.bottom > view.top && r.top < view.bottom;
  }, index);

test.describe("写真グリッドの行位置", () => {
  test("★の有無でタイルの高さが変わらない", async ({ page }) => {
    await openPhotos(page);
    // 1 列にする。複数列だと行の中に★付きが 1 枚でもあれば行全体が伸びて揃って見え、
    // ★の無い行だけが縮む欠陥を見逃す
    await page.getByRole("slider", { name: "サイズ" }).fill("512");
    await expect.poll(() => columnsOf(page)).toBe(1);

    const tiles = await gridOf(page).evaluate((el) =>
      Array.from(el.querySelectorAll<HTMLElement>('[role="option"]')).map((t) => ({
        starred: (t.getAttribute("aria-label") ?? "").includes("★"),
        height: t.getBoundingClientRect().height,
      })),
    );
    // 前提条件: ★付きと★なしの両方が描かれていること
    expect(tiles.some((t) => t.starred)).toBe(true);
    expect(tiles.some((t) => !t.starred)).toBe(true);

    expect(new Set(tiles.map((t) => t.height)).size).toBe(1);
  });

  test("描画範囲が入れ替わっても、写真はスクロールした分だけ動く", async ({ page }) => {
    await openPhotos(page);
    const scroller = scrollerOf(page);
    await scroller.evaluate((el) => (el.scrollTop = 2000));
    await expect.poll(async () => (await renderedIndexes(page))[0]).toBeGreaterThan(0);

    const before = await renderedIndexes(page);
    const target = await firstVisibleIndex(page);
    const topOf = (i: number) =>
      scroller.evaluate(
        (sc, index) =>
          sc.querySelector<HTMLElement>(`[data-index="${index}"]`)!.getBoundingClientRect().top,
        i,
      );
    const top0 = await topOf(target);
    const height0 = await scroller.evaluate((el) => el.scrollHeight);

    const DELTA = 700;
    await scroller.evaluate((el, d) => (el.scrollTop += d), DELTA);
    // 前提条件: 描画範囲の先頭が入れ替わっていること（入れ替わらなければ跳ねようがない）。
    // 狙いの写真はまだ描画範囲に残っていること
    await expect.poll(async () => (await renderedIndexes(page))[0]).toBeGreaterThan(before[0]);
    expect(await renderedIndexes(page)).toContain(target);

    expect(await topOf(target)).toBeCloseTo(top0 - DELTA, 0);
    expect(await scroller.evaluate((el) => el.scrollHeight)).toBe(height0);
  });

  for (const [from, to] of [
    [1440, 1100],
    [1100, 1440],
  ] as const) {
    test(`ウィンドウ幅を ${from} から ${to} へ変えても、見ていた写真が画面に残る`, async ({
      page,
    }) => {
      await page.setViewportSize({ width: from, height: 800 });
      await openPhotos(page);
      await scrollerOf(page).evaluate((el) => (el.scrollTop = 20_000));
      await expect.poll(async () => (await renderedIndexes(page))[0]).toBeGreaterThan(0);
      const columns = await columnsOf(page);
      const seen = await firstVisibleIndex(page);
      // 前提条件: 先頭ではない位置にいること（先頭なら位置を保つまでもない）
      expect(seen).toBeGreaterThan(0);

      await page.setViewportSize({ width: to, height: 800 });
      // 前提条件: 列数が実際に変わったこと
      await expect.poll(() => columnsOf(page)).not.toBe(columns);

      await expect.poll(() => isOnScreen(page, seen)).toBe(true);
    });
  }

  test("サイズを変えても、新しい解像度が届くまで表示済みの絵を消さない", async ({ page }) => {
    // 最大サイズの解像度（512）だけ止めておき、届く前の画面を見る
    await openPhotos(page, { holdThumbnailSizes: [512] });
    const withImage = () =>
      gridOf(page).evaluate((el) =>
        Array.from(el.querySelectorAll<HTMLElement>('[role="option"]'))
          .filter((t) => t.querySelector("img"))
          .map((t) => Number(t.dataset.index)),
      );
    await expect.poll(async () => (await withImage()).includes(0)).toBe(true);
    const shown = await withImage();

    await page.getByRole("slider", { name: "サイズ" }).fill("512");
    // 前提条件: 新しい解像度を要求したこと（＝キャッシュの鍵が変わったこと）
    await expect
      .poll(() =>
        page.evaluate(() =>
          ((window as any).__thumbnailRequests as { maxDimension: number }[]).some(
            (r) => r.maxDimension === 512,
          ),
        ),
      )
      .toBe(true);

    const stillRendered = (await renderedIndexes(page)).filter((i) => shown.includes(i));
    // 前提条件: 前から表示していた写真がまだ描かれていること
    expect(stillRendered.length).toBeGreaterThan(0);
    const nowWithImage = await withImage();
    expect(stillRendered.filter((i) => !nowWithImage.includes(i))).toEqual([]);
  });
});
