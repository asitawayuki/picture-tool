import { expect, test } from "@playwright/test";
import baseline from "./scroll-baseline.json" with { type: "json" };
import { installTauriStub } from "./stub";
import { measureKeyHold, measureScroll, median } from "./scrollPerf";
// 純粋モジュール側から引く。runes を持つ .svelte.ts を e2e から import すると
// Node 側で $state が解決できずに落ちる
import { CACHE_BYTE_LIMIT } from "../src/lib/browser/thumbnailCache";

/**
 * spec §7-2「スクロール検査」。
 *
 * 指標は rAF 間隔の p95 と 32ms 超のフレーム割合。各条件 3 回の中央値で比べる。
 * 平均は詰まりを均し、最大は 1 回の外れ値で決まるので使わない。
 *
 * **スクロールする箱は `role="listbox"` の要素ではない**（PhotoGrid.svelte の
 * コメント。仮想化の余白は listbox 側の padding にある）。`.scroller` を測る。
 */
test.setTimeout(180_000);

const RUNS = 3;
/** 仮想スクロールの実体。listbox ではないので role では引けない */
const SCROLLER = ".scroller";

/**
 * 比較の有効桁。`rAF` 間隔は 60Hz なら 16.7ms 付近に張り付き、
 * 実装差ではなく浮動小数の末尾（16.700000000000728）で大小が決まってしまう。
 * 0.1ms 未満の差はこの測り方では意味を持たない。
 */
const round1 = (v: number) => Math.round(v * 10) / 10;

/**
 * 許容する悪化。**vsync 1 tick 分**。
 *
 * 60Hz の `rAF` 間隔は 16.667ms なので、0.1ms へ量子化された Chromium の
 * タイムスタンプでは 16.7 と 16.8 が交互に返る。p95 がどちらの tick に落ちるかは
 * **同じ実装でも走らせるたびに変わる**（実測: 変更前のコミットで 3 回中 2 回が
 * 16.8、1 回が 16.7）。この 1 tick は実装差ではないので「同じ」とみなす。
 *
 * 本物の悪化はフレーム落ちとして出る ── 1 枚落ちれば間隔は 33ms 台、
 * つまり tick 2 つ分ずれるので、この許容では隠せない。jankRatio の比較も
 * そのまま残してあり、落ちたフレームが 1 枚でも増えればそちらが落ちる。
 */
const VSYNC_TICK = 0.1;

async function sampleThrice(page: import("@playwright/test").Page) {
  const p95: number[] = [];
  const jank: number[] = [];
  for (let i = 0; i < RUNS; i++) {
    const s = await measureScroll(page, SCROLLER);
    p95.push(s.p95);
    jank.push(s.jankRatio);
  }
  return { p95: median(p95), jankRatio: median(jank) };
}

async function openPhotos(page: import("@playwright/test").Page, imageCount: number) {
  await installTauriStub(page, { imageCount });
  await page.goto("/");
  await page.getByRole("button", { name: "photos", exact: false }).first().click();
  await expect(
    page.getByRole("listbox", { name: "写真" }).getByRole("option").first(),
  ).toBeVisible();
}

test.describe("スクロール性能（spec §7-2）", () => {
  test("新実装 / 50 枚 はベースラインを上回らない", async ({ page }) => {
    await openPhotos(page, 50);

    const result = await sampleThrice(page);

    // 前提条件: そもそもスクロールできる高さがあること。
    // 1 画面に収まっていたら「悪化しなかった」は自明に成立する
    const scrollable = await page
      .locator(SCROLLER)
      .evaluate((el) => el.scrollHeight - el.clientHeight);
    expect(scrollable).toBeGreaterThan(100);

    console.log(JSON.stringify({ scale: 50, ...result }, null, 2));
    expect(round1(result.p95 - VSYNC_TICK)).toBeLessThanOrEqual(baseline.p95);
    expect(result.jankRatio).toBeLessThanOrEqual(baseline.jankRatio);
  });

  test("新実装 / 3,000 枚 の絶対値とキャッシュ実サイズを記録する", async ({ page }) => {
    await openPhotos(page, 3000);

    const result = await sampleThrice(page);
    const stats = await page.evaluate(() =>
      (
        window as unknown as {
          __thumbnailStats: () => { bytes: number; entries: number };
        }
      ).__thumbnailStats(),
    );

    // 判定はしない。値を出力して spec に転記する（spec §7-2 / §8）
    console.log(
      JSON.stringify(
        {
          scale: 3000,
          p95: result.p95,
          jankRatio: result.jankRatio,
          cacheBytes: stats.bytes,
          cacheEntries: stats.entries,
          bytesPerThumbnail: stats.entries > 0 ? stats.bytes / stats.entries : 0,
        },
        null,
        2,
      ),
    );
    expect(stats.entries).toBeGreaterThan(0);
  });

  test("3,000 枚・1 枚表示で → を押し続けたとき（spec §7-2b）", async ({ page }) => {
    // 送るたびにストリップの現在位置の付け替えと `scrollIntoView` が起きる。ストリップは
    // 仮想化していない。合格条件（32ms 超のフレームが 0）を満たさなくなったら仮想化を入れる
    // （spec §7-2b。値は計画の実施メモ Task 7）
    await openPhotos(page, 3000);
    await page.getByRole("listbox", { name: "写真" }).getByRole("option").first().dblclick();
    const loupe = page.getByRole("region", { name: "1 枚表示" });
    await expect(loupe.getByText("1 / 3000")).toBeVisible();
    // 前提条件: 枚数分の枠が実際に DOM に出ていること（仮想化していない状態を測っている）
    expect(await loupe.getByRole("button", { name: /枚目/ }).count()).toBe(3000);

    const runs = [];
    for (let i = 0; i < RUNS; i++) {
      runs.push(await measureKeyHold(page, '[role="region"][aria-label="1 枚表示"]', "ArrowRight"));
    }
    // 前提条件: 実際に送られている（キーが本体に届かず、何も起きないまま測っていないこと）
    await expect(loupe.getByText("1 / 3000")).toHaveCount(0);
    const result = {
      p95: median(runs.map((r) => r.p95)),
      jankRatio: median(runs.map((r) => r.jankRatio)),
    };
    console.log(JSON.stringify({ scale: "3000+loupe-hold-right", runs, ...result }, null, 2));
    // 合格条件: 32ms 超のフレームの割合が 0（3 回の中央値）。「1 tick の差」は p95 の量子化の話で
    // （上の VSYNC_TICK）、落ちたフレームは tick の差ではないので、ここは許容を持たせない
    expect(result.jankRatio).toBe(0);
  });

  test("3,000 枚・フレームモードで見本ストリップを端から端までスクロールしたとき（spec §7-2b）", async ({
    page,
  }) => {
    // ストリップは仮想化していない。合格条件（32ms 超のフレームが 0）を満たさなくなったら仮想化を入れる
    // （値は計画の実施メモ Task 9）
    await openPhotos(page, 3000);
    await page.getByRole("listbox", { name: "写真" }).getByRole("option").first().click();
    await page
      .getByRole("navigation", { name: "モード" })
      .getByRole("button", { name: "フレーム" })
      .click();
    const strip = page.getByLabel("見本の写真");
    await expect(strip).toBeVisible();
    // 前提条件: 枚数分の枠が DOM にあり（仮想化していない状態を測る）、横に長く溢れている
    expect(await strip.getByRole("button", { name: /枚目/ }).count()).toBe(3000);
    const overflow = await strip.evaluate((el) => el.scrollWidth - el.clientWidth);
    expect(overflow).toBeGreaterThan(10_000);

    const runs = [];
    for (let i = 0; i < RUNS; i++) {
      runs.push(await measureScroll(page, '[aria-label="見本の写真"]', 6000, "x"));
    }
    // 前提条件: 実際に端まで動いた
    expect(await strip.evaluate((el) => el.scrollLeft)).toBeGreaterThan(overflow * 0.9);
    const result = {
      p95: median(runs.map((r) => r.p95)),
      jankRatio: median(runs.map((r) => r.jankRatio)),
    };
    console.log(JSON.stringify({ scale: "3000+frame-strip-scroll", runs, ...result }, null, 2));
    expect(result.jankRatio).toBe(0);
  });

  test("解像度を変えて往復してもキャッシュが上限を超えない（spec §4-2）", async ({ page }) => {
    await openPhotos(page, 3000);
    const stats = () =>
      page.evaluate(() =>
        (
          window as unknown as {
            __thumbnailStats: () => { bytes: number; entries: number };
          }
        ).__thumbnailStats(),
      );

    // 1 解像度で通しにスクロールして溜める
    await measureScroll(page, SCROLLER, 4000);
    const single = await stats();
    // 前提条件: 台帳に載っていること。0 件なら以降の比較は何も言っていない
    expect(single.entries).toBeGreaterThan(0);

    // サイズを変えると要求解像度が変わる。キーは path:maxDimension なので
    // 別エントリとして積み上がる（path だけをキーにすると増えない）。
    // スライダーは情報モードで触る（1440 の変換では D-15 の 1 段目で畳まれる。thumbnails.spec と同じ）
    await page
      .getByRole("navigation", { name: "モード" })
      .getByRole("button", { name: "情報" })
      .click();
    for (const size of ["512", "96"]) {
      await page.getByLabel("サイズ", { exact: true }).fill(size);
      await measureScroll(page, SCROLLER, 4000);
    }
    const multi = await stats();

    console.log(JSON.stringify({ single, multi }, null, 2));
    expect(multi.entries).toBeGreaterThan(single.entries);
    // 1 件だけ上限を超える項目は保持する仕様なので、わずかな超過は許す
    expect(multi.bytes).toBeLessThanOrEqual(CACHE_BYTE_LIMIT * 1.05);
  });
});
