import { expect, test } from "@playwright/test";
import { clearStorageOnce, installTauriStub } from "./stub";

/**
 * スタブ無しで開く。Tauri の外では `window.__TAURI_INTERNALS__` が無く、
 * `invoke` が全部 reject するので、エラー経路が一度に全部出る（spec §7-3）。
 *
 *  - 画面が真っ白にならない
 *  - 握りつぶさずトーストで知らせる
 *  - 例外がコンソールへ漏れない
 */
test.describe("エラー経路（スタブ無し）", () => {
  test("IPC が全部失敗しても画面は立ち上がり、トーストで知らせる", async ({ page }) => {
    const pageErrors: string[] = [];
    page.on("pageerror", (e) => pageErrors.push(String(e)));

    await page.goto("/");

    // シェルは出る
    await expect(page.getByRole("navigation", { name: "モード" })).toBeVisible();
    // 中央も描かれている。フォルダー未選択なのでグリッドではなく空の状態（spec §4-2）と、
    // その上のヘッダー
    const center = page.locator('[data-region="center"]');
    await expect(center.getByText("フォルダーを開いてください", { exact: true })).toBeVisible();
    await expect(center.getByTestId("grid-header")).toBeVisible();

    // 握りつぶさずに知らせている（ドライブ一覧・お気に入り・プリセットの取得失敗）
    const alert = page.getByRole("region", { name: "通知" }).getByRole("alert").first();
    await expect(alert).toBeVisible();
    // 中身のある文言であること。describeError が undefined を返しても
    // 「トーストは出た」だけなら通ってしまう
    await expect(alert).toContainText("失敗");

    // 捕まえ損ねた例外が無い。どこかで .catch を付け忘れると
    // unhandled rejection としてここに出る
    expect(pageErrors).toEqual([]);
  });

  test("3 モードすべてが IPC 失敗下でも描画される", async ({ page }) => {
    const pageErrors: string[] = [];
    page.on("pageerror", (e) => pageErrors.push(String(e)));

    await page.goto("/");
    const modes = page.getByRole("navigation", { name: "モード" });
    for (const label of ["情報", "フレーム", "変換"]) {
      await modes.getByRole("button", { name: label }).click();
      await expect(modes.getByRole("button", { name: label })).toHaveAttribute(
        "aria-current",
        "page",
      );
    }
    expect(pageErrors).toEqual([]);
  });

  test("変換と振り分けの進捗の購読の失敗は、別の文のトーストで 1 件ずつ出る", async ({ page }) => {
    await page.goto("/");
    const toasts = page.getByRole("region", { name: "通知" });
    await expect(
      toasts.getByRole("alert").filter({ hasText: "変換の進捗の購読に失敗しました" }),
    ).toHaveCount(1);
    await expect(
      toasts.getByRole("alert").filter({ hasText: "振り分けの進捗の購読に失敗しました" }),
    ).toHaveCount(1);
  });

  test("フォルダーを開けなかったら、0 枚とは言わず開けなかったと出し続ける", async ({ page }) => {
    await installTauriStub(page, { imageCount: 12, failList: true });
    await clearStorageOnce(page);
    await page.goto("/");
    await page.getByRole("button", { name: "photos", exact: false }).first().click();

    const center = page.locator('[data-region="center"]');
    // 前提条件: 読み込みは試みられて失敗した（トーストが出ている）
    const toasts = page.getByRole("region", { name: "通知" });
    await expect(
      toasts.getByRole("alert").filter({ hasText: "フォルダーを開けませんでした" }),
    ).toBeVisible();
    // トーストが消えた後も中央に残る
    await expect(center.getByText("フォルダーを開けませんでした", { exact: true })).toBeVisible();
    await expect(center.getByText("このフォルダーには写真がありません")).toHaveCount(0);
  });
});
