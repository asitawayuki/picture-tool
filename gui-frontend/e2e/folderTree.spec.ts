import { expect, test } from "@playwright/test";
import { clearStorageOnce, installTauriStub } from "./stub";

test.describe("フォルダーツリー", () => {
  /**
   * 読み込みに失敗したフォルダーは、もう一度押せば読み直す。
   * 失敗の原因は一時的なもの（外付けドライブの接続待ちなど）がありうるので、
   * 一度失敗したら再起動するまで開けない、では困る。
   */
  test("読み込みに失敗したフォルダーは、もう一度押すと読み直す", async ({ page }) => {
    await installTauriStub(page, { imageCount: 4 });
    // /archive の 1 回目の読み込みだけ失敗させ、/archive を読みに来た回数を数える
    await page.addInitScript(() => {
      const internals = (window as any).__TAURI_INTERNALS__;
      const original = internals.invoke.bind(internals);
      (window as any).__archiveReads = 0;
      internals.invoke = async (cmd: string, args: any) => {
        if (cmd === "list_directory" && args?.path === "/archive") {
          const reads = ++(window as any).__archiveReads;
          if (reads === 1) throw new Error("drive is not ready");
        }
        return original(cmd, args);
      };
    });
    await clearStorageOnce(page);
    await page.goto("/");

    // スタブはどのフォルダーにも photos と archive を返すので、/archive は
    // ツリーに複数出うる。開く前の個数を基準にする
    const archive = page.locator('[data-region="left"] button[title="/archive"]');
    await expect(archive.first()).toBeVisible();
    const before = await archive.count();

    await archive.first().click();
    // 前提条件: 1 回目は実際に失敗し、利用者に知らされている
    await expect(
      page.getByRole("region", { name: "通知" }).getByText("drive is not ready"),
    ).toBeVisible();
    expect(await page.evaluate(() => (window as any).__archiveReads)).toBe(1);

    await archive.first().click();
    // 読み直して、今度は中身（スタブは photos と archive を返す）が出る
    await expect(archive).toHaveCount(before + 1);
    expect(await page.evaluate(() => (window as any).__archiveReads)).toBe(2);
  });
});

test("初期の幅で、月別フォルダーの名前が最後まで読める", async ({ page }) => {
  await installTauriStub(page, { imageCount: 4 });
  await page.addInitScript(() => {
    const children: Record<string, string[]> = {
      "/": ["home"],
      "/home": ["photo"],
      "/home/photo": ["Pictures"],
      "/home/photo/Pictures": ["2026-08", "2026-09"],
    };
    const internals = (window as any).__TAURI_INTERNALS__;
    const original = internals.invoke.bind(internals);
    internals.invoke = async (cmd: string, args: any) => {
      if (cmd !== "list_directory") return original(cmd, args);
      const [folder] = await original(cmd, args);
      const parent = args.path === "/" ? "" : args.path;
      return (children[args.path] ?? []).map((name) => ({
        ...folder,
        name,
        path: `${parent}/${name}`,
      }));
    };
  });
  await clearStorageOnce(page);
  await page.goto("/");
  const row = (path: string) => page.locator(`[data-region="left"] button[title="${path}"]`);
  for (const path of ["/", "/home", "/home/photo", "/home/photo/Pictures"]) {
    await expect(row(path)).toBeVisible();
    if ((await row(path).getAttribute("aria-expanded")) === "false") await row(path).click();
  }

  const name = row("/home/photo/Pictures/2026-08").locator(".name");
  await expect(name).toHaveText("2026-08");
  const [shown, natural] = await name.evaluate((el) => [el.clientWidth, el.scrollWidth]);
  expect(natural).toBeGreaterThan(0);
  expect(shown).toBeGreaterThanOrEqual(natural);

  // 登録しても、載せても、星が名前に重ならない
  const item = row("/home/photo/Pictures/2026-08");
  const star = item.locator("xpath=..").locator(".fav-toggle").last();
  await item.hover();
  await star.click();
  await expect(star).toHaveAttribute("aria-pressed", "true");
  await expect(item.last().locator(".fav-mark")).toBeVisible();
  const nameEnd = await name.last().evaluate((el) => {
    const range = document.createRange();
    range.selectNodeContents(el);
    return range.getBoundingClientRect().right;
  });
  // お気に入りに 1 行増えて行がずれるので、載せ直す
  await item.last().hover();
  await expect(star).toHaveCSS("opacity", "1");
  expect((await star.boundingBox())!.x).toBeGreaterThanOrEqual(nameEnd);
  await page.mouse.move(800, 400);
  await expect(star).toHaveCSS("opacity", "0");
});

test.describe("フォルダーの切り替え", () => {
  /**
   * 選択と編集対象は常に現在のフォルダーに閉じる（spec §3-2）。次のフォルダーの
   * 一覧を待っている間に前のフォルダーの写真が押せると、その選択が
   * 新しいフォルダーへ持ち越される。
   */
  test("次のフォルダーの一覧を待つ間、前のフォルダーの写真は出さない", async ({ page }) => {
    await installTauriStub(page, { imageCount: 4 });
    // /archive の一覧だけ、テストが合図するまで返さない
    await page.addInitScript(() => {
      const internals = (window as any).__TAURI_INTERNALS__;
      const original = internals.invoke.bind(internals);
      const gate = new Promise<void>((resolve) => {
        (window as any).__releaseArchive = resolve;
      });
      internals.invoke = async (cmd: string, args: any) => {
        if (cmd === "list_images" && args?.path === "/archive") await gate;
        return original(cmd, args);
      };
    });
    await clearStorageOnce(page);
    await page.goto("/");

    const tree = page.locator('[data-region="left"]');
    const options = page.getByRole("listbox", { name: "写真" }).getByRole("option");
    await tree.locator('button[title="/photos"]').first().click();
    // 前提条件: 前のフォルダーの写真が出ている
    await expect(options).toHaveCount(4);

    await tree.locator('button[title="/archive"]').first().click();
    await expect(options).toHaveCount(0);

    // 待たせていた一覧が届けば、新しいフォルダーの写真が出る
    await page.evaluate(() => (window as any).__releaseArchive());
    await expect(options).toHaveCount(4);
  });
});
