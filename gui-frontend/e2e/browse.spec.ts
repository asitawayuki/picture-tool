import { expect, test, type Page } from "@playwright/test";
import { clearStorageOnce, installTauriStub, type StubOptions } from "./stub";

/** 写真を探す・見る操作のうち、選択・読み直し・キーボードだけの移動 */

const gridOf = (page: Page) => page.getByRole("listbox", { name: "写真" });
const tile = (page: Page, index: number) => page.locator(`.tile[data-index="${index}"]`);
const header = (page: Page) => page.getByTestId("grid-header");
const treeRow = (page: Page, path: string) =>
  page.locator(`[data-region="left"] button[title="${path}"]`).last();
const callsOf = (page: Page, cmd: string) =>
  page.evaluate((c) => (window as any).__stubCalls.filter((x: any) => x.cmd === c), cmd);
const openInfo = (page: Page) =>
  page.getByRole("navigation", { name: "モード" }).getByRole("button", { name: "情報" }).click();
const selectVisible = (page: Page) => page.getByRole("button", { name: /^表示中の \d+ 枚を選ぶ$/ });
/** 選択中のタイルの番号（描画されている分だけ） */
const selected = (page: Page) =>
  gridOf(page)
    .locator('[aria-selected="true"]')
    .evaluateAll((els) => els.map((el) => Number((el as HTMLElement).dataset.index)));

async function open(page: Page, options: StubOptions = {}) {
  await installTauriStub(page, options);
  await clearStorageOnce(page);
  await page.goto("/");
  await treeRow(page, "/photos").click();
  await expect(tile(page, 0)).toBeVisible();
}

test.describe("まとめて選ぶ", () => {
  test("Shift+クリックは、最後に触った写真からそこまでを選ぶ。逆向きと Space でも同じ", async ({
    page,
  }) => {
    await open(page);
    await tile(page, 4).click();
    await tile(page, 7).click({ modifiers: ["Shift"] });
    expect(await selected(page)).toEqual([4, 5, 6, 7]);
    await tile(page, 2).click({ modifiers: ["Shift"] });
    expect(await selected(page)).toEqual([2, 3, 4, 5, 6, 7]);

    await page.keyboard.press("ArrowLeft");
    await page.keyboard.press("ArrowLeft");
    await page.keyboard.press("Shift+Space");
    expect(await selected(page)).toEqual([0, 2, 3, 4, 5, 6, 7]);
  });

  test("「表示中の N 枚を選ぶ」と Ctrl+A は、絞り込みで見えている写真だけを選ぶ", async ({
    page,
  }) => {
    await open(page, { imageCount: 24 });
    await page.getByRole("textbox", { name: "検索" }).fill("photo-001");
    await expect(header(page).locator('[data-part="count"]')).toHaveText("10 / 24 枚");

    // 検索欄の中の Ctrl+A は、文字の全選択のまま
    await page.keyboard.press("Control+a");
    await expect(header(page)).not.toContainText("枚選択中");

    await expect(selectVisible(page)).toHaveText("表示中の 10 枚を選ぶ");
    await selectVisible(page).click();
    await expect(header(page)).toContainText("10 枚選択中");
    // 選ぶものが残っていなければ出さない
    await expect(selectVisible(page)).toHaveCount(0);

    await header(page).getByRole("button", { name: "全解除" }).click();
    await tile(page, 0).focus();
    await page.keyboard.press("Control+a");
    await expect(header(page)).toContainText("10 枚選択中");
    // 画面の文字は選ばれない（検索欄の中で選んだ文字は残っていてよい）
    expect(await page.evaluate(() => getSelection()?.toString())).not.toContain("枚選択中");
  });

  test("情報モードには、まとめて選ぶ操作が無い", async ({ page }) => {
    await open(page);
    await openInfo(page);
    await tile(page, 1).click();
    await expect(selectVisible(page)).toHaveCount(0);
    await page.keyboard.press("Control+a");
    expect(await selected(page)).toEqual([1]);
  });
});

test("選択を外した写真の枠は、選択中の枠と違う色になる", async ({ page }) => {
  await open(page);
  const color = (index: number) =>
    tile(page, index).evaluate((el) => getComputedStyle(el).borderTopColor);
  await tile(page, 0).click();
  await tile(page, 1).click();
  // 前提条件: どちらも選択の色
  expect(await color(1)).toBe(await color(0));

  await tile(page, 1).click();
  expect(await selected(page)).toEqual([0]);
  expect(await color(1)).not.toBe(await color(0));
  // 触っていない写真とも違う（どこまで進んだかの印は残る）
  expect(await color(1)).not.toBe(await color(2));
});

test.describe("フォルダーごとの選択", () => {
  test("別のフォルダーへ移ると 0 枚になり、戻ると復元する", async ({ page }) => {
    await open(page);
    await tile(page, 1).click();
    await tile(page, 3).click();

    await treeRow(page, "/archive").click();
    await expect(tile(page, 0)).toBeVisible();
    expect(await selected(page)).toEqual([]);
    await tile(page, 5).click();
    await expect(header(page)).toContainText("1 枚選択中");

    await treeRow(page, "/photos").click();
    await expect(header(page)).toContainText("2 枚選択中");
    expect(await selected(page)).toEqual([1, 3]);
  });

  test("一覧が届く前にまた離れても、覚えた選択は消えない", async ({ page }) => {
    await open(page);
    await tile(page, 1).click();
    await treeRow(page, "/archive").click();
    await expect(tile(page, 0)).toBeVisible();

    // /photos の応答だけを 1 回止める
    await page.evaluate(() => {
      const internals = (window as any).__TAURI_INTERNALS__;
      const original = internals.invoke.bind(internals);
      let held = false;
      internals.invoke = async (cmd: string, args: any) => {
        if (cmd === "list_images" && args.path === "/photos" && !held) {
          held = true;
          await new Promise((resolve) => ((window as any).__release = resolve));
        }
        return original(cmd, args);
      };
    });
    await treeRow(page, "/photos").click();
    await expect(gridOf(page)).toHaveCount(0);
    await treeRow(page, "/archive").click();
    await expect(tile(page, 0)).toBeVisible();
    await page.evaluate(() => (window as any).__release());

    await treeRow(page, "/photos").click();
    await expect(header(page)).toContainText("1 枚選択中");
  });
});

test.describe("窓に戻ったときの読み直し", () => {
  const focusWindow = (page: Page) => page.evaluate(() => window.dispatchEvent(new Event("focus")));

  test("外で変わった★が出る。選択とスクロール位置は保つ", async ({ page }) => {
    await open(page, { imageCount: 200 });
    await tile(page, 0).click();
    await page.locator(".scroller").evaluate((el) => (el.scrollTop = 1500));
    const shown = page.locator('.tile[aria-label^="photo-0030.jpg"]');
    await expect(shown).toHaveAttribute("aria-label", "photo-0030.jpg");

    await page.evaluate(() => (window as any).__editOutside("/photos/30.jpg", { rating: 4 }));
    await focusWindow(page);

    await expect(shown).toHaveAttribute("aria-label", "photo-0030.jpg ★4");
    await expect(header(page)).toContainText("1 枚選択中");
    expect(await page.locator(".scroller").evaluate((el) => el.scrollTop)).toBe(1500);
  });

  test("変換の間は読み直さない", async ({ page }) => {
    await open(page, { holdProcess: true });
    await tile(page, 0).click();
    await page.getByRole("button", { name: "出力先を選択" }).first().click();
    await page.getByRole("button", { name: "1 枚を変換" }).click();
    await expect.poll(async () => (await callsOf(page, "process_images")).length).toBe(1);

    const before = (await callsOf(page, "list_images")).length;
    await focusWindow(page);
    await page.evaluate(() => (window as any).__releaseHeld());
    // 終わって結果を閉じたときに、1 回だけ読み直す
    await page.getByRole("dialog").getByRole("button", { name: "閉じる" }).last().click();
    await expect.poll(async () => (await callsOf(page, "list_images")).length).toBe(before + 1);
  });

  test("入力中の写真が外で消えても、入力は残る", async ({ page }) => {
    await open(page, { imageCount: 3 });
    await openInfo(page);
    await tile(page, 2).click();
    await page.getByRole("button", { name: "許可する…" }).click();
    const title = page.getByLabel("タイトル");
    await title.fill("入力の途中");

    await page.evaluate(() => {
      const internals = (window as any).__TAURI_INTERNALS__;
      const original = internals.invoke.bind(internals);
      internals.invoke = async (cmd: string, args: any) => {
        const result = await original(cmd, args);
        return cmd === "list_images" ? result.slice(0, 2) : result;
      };
    });
    await focusWindow(page);
    await expect(page.getByText("photo-0002.jpg はフォルダーからなくなりました")).toBeVisible();
    await expect(title).toHaveValue("入力の途中");
  });
});

test.describe("キーボードだけの移動", () => {
  /** フォーカスのあるタイルの番号と、全体が画面に入っているか */
  const focused = (page: Page) =>
    page.evaluate(() => {
      const el = document.activeElement as HTMLElement;
      const box = el.getBoundingClientRect();
      const view = document.querySelector(".scroller")!.getBoundingClientRect();
      return {
        index: Number(el.dataset.index),
        visible: box.top >= view.top - 1 && box.top < view.bottom && box.bottom > view.top,
      };
    });

  test("PageDown の後の Space は、画面に見えている写真を選ぶ", async ({ page }) => {
    await open(page, { imageCount: 300 });
    await tile(page, 0).focus();
    for (let i = 0; i < 5; i++) await page.keyboard.press("PageDown");
    const at = await focused(page);
    expect(at.index).toBeGreaterThan(20);
    expect(at.visible).toBe(true);
    await page.keyboard.press("Space");
    expect(await selected(page)).toEqual([at.index]);

    for (let i = 0; i < 5; i++) await page.keyboard.press("PageUp");
    expect((await focused(page)).index).toBe(0);
  });

  test("ホイールで離れた後の Space と矢印は、見えている写真から始まる", async ({ page }) => {
    await open(page, { imageCount: 300 });
    await tile(page, 0).click();
    await tile(page, 0).click();
    await page.locator(".scroller").evaluate((el) => (el.scrollTop = 4000));
    await expect.poll(async () => (await focused(page)).index).toBeGreaterThan(20);
    const at = await focused(page);
    expect(at.visible).toBe(true);
    await page.keyboard.press("ArrowRight");
    expect((await focused(page)).index).toBe(at.index + 1);
  });

  test("ツリーは ↑ ↓ で動き、行と星の 2 回の Tab で抜ける", async ({ page }) => {
    await open(page);
    const left = page.locator('[data-region="left"]');
    expect(await left.locator(".tree-item").count()).toBeGreaterThan(3);
    await expect(left.locator('.tree-item[tabindex="0"]')).toHaveCount(1);

    await left.locator(".tree-item").first().focus();
    await page.keyboard.press("ArrowDown");
    await expect(left.locator(".tree-item").nth(1)).toBeFocused();
    await page.keyboard.press("End");
    await expect(left.locator(".tree-item").last()).toBeFocused();
    await page.keyboard.press("ArrowDown");
    await expect(left.locator(".tree-item").last()).toBeFocused();

    await page.keyboard.press("Tab");
    await expect(left.locator(".fav-toggle").last()).toBeFocused();
    await page.keyboard.press("Tab");
    expect(
      await page.evaluate(() => document.activeElement!.closest(".folder-tree") === null),
    ).toBe(true);
  });
});

test("拡大すると、見えている範囲を原寸から取り直して同じ位置に重ねる", async ({ page }) => {
  await open(page);
  await tile(page, 0).dblclick();
  const viewer = page.getByRole("region", { name: "1 枚表示" });
  const image = viewer.locator("img.preview-image");
  await expect(image).toBeVisible();
  const box = (await image.boundingBox())!;
  // 左上の角にかかる範囲。枠の縦横比に合わせて広がる分が、写真の外へはみ出す
  await page.mouse.move(box.x + 2, box.y + 2);
  await page.mouse.down();
  await page.mouse.move(box.x + box.width / 2, box.y + box.height / 4, { steps: 4 });
  await page.mouse.up();

  const detail = viewer.locator("img.detail");
  await expect(detail).toBeVisible();
  const [call] = await callsOf(page, "get_image_region");
  const { region, path, maxWidth, maxHeight } = call.args;
  expect(path).toBe("/photos/0.jpg");
  // 引き伸ばした絵の中での範囲の位置と、重ねた絵の位置が一致する
  const stretched = (await image.boundingBox())!;
  const placed = (await detail.boundingBox())!;
  expect(placed.x).toBeCloseTo(stretched.x + region.x * stretched.width, 0);
  expect(placed.y).toBeCloseTo(stretched.y + region.y * stretched.height, 0);
  expect(placed.width).toBeCloseTo(region.width * stretched.width, 0);
  expect(placed.height).toBeCloseTo(region.height * stretched.height, 0);
  // 選んだ範囲（左半分・上 1/4）を含み、画面の画素数だけ求める
  expect(region.x).toBeLessThan(0.01);
  // 上へはみ出した分は求めない
  expect(region.y).toBe(0);
  expect(region.x + region.width).toBeGreaterThan(0.49);
  expect(region.y + region.height).toBeGreaterThan(0.24);
  expect([maxWidth, maxHeight]).toEqual([Math.ceil(placed.width), Math.ceil(placed.height)]);

  // 送ると消え、次の写真に前の写真の拡大は残らない
  await page.keyboard.press("ArrowRight");
  await expect(image).toHaveAttribute("alt", "photo-0001.jpg");
  await expect(detail).toHaveCount(0);
});
