import { expect, test, type Page } from "@playwright/test";
import { clearStorageOnce, installTauriStub } from "./stub";

/**
 * spec §4-2 の空の状態（F7・F16）。中央（変換・情報）は 3 つの条件で文言を出し、
 * ヘッダーは出したままにする。フォルダー未選択のときだけヘッダーの絞り込みとサイズを無効にする。
 */
const header = (page: Page) => page.getByTestId("grid-header");
const center = (page: Page) => page.locator('[data-region="center"]');
const tiles = (page: Page) => page.getByRole("listbox", { name: "写真" }).getByRole("option");
const openPhotos = (page: Page) =>
  page.getByRole("button", { name: "photos", exact: false }).first().click();

const STARTUP = "フォルダーを開いてください";
const STARTUP_DETAIL = "左の一覧からフォルダーを選ぶと、写真がここに並びます";
const EMPTY_FOLDER = "このフォルダーには写真がありません";
const NO_MATCH = "条件に合う写真がありません";

test.describe("中央の空の状態", () => {
  test("startup shows the next step", async ({ page }) => {
    await installTauriStub(page, { imageCount: 12 });
    await clearStorageOnce(page);
    await page.goto("/");

    await expect(center(page).getByText(STARTUP, { exact: true })).toBeVisible();
    await expect(center(page).getByText(STARTUP_DETAIL, { exact: true })).toBeVisible();
    // ヘッダーは出したまま、絞り込みとサイズだけ無効。**見えている部品で**確かめる
    // （畳まれた部品の disabled を見ても、利用者に見えている状態の検査にならない）
    await expect(header(page)).toBeVisible();
    for (const label of ["検索", "並び順", "評価"]) {
      const control = header(page).getByLabel(label, { exact: true });
      await expect(control).toBeVisible();
      await expect(control).toBeDisabled();
    }
    // サイズは 1440 の変換では D-15 の 1 段目で畳まれるので、情報モードで見る
    await page
      .getByRole("navigation", { name: "モード" })
      .getByRole("button", { name: "情報" })
      .click();
    const size = header(page).getByLabel("サイズ", { exact: true });
    await expect(size).toBeVisible();
    await expect(size).toBeDisabled();
    // 情報モードでも中央は同じ案内
    await expect(center(page).getByText(STARTUP, { exact: true })).toBeVisible();

    // フォルダーを開くと有効に戻る（「いつも無効」で緑にならないように）
    await openPhotos(page);
    await expect(tiles(page).first()).toBeVisible();
    await expect(header(page).getByLabel("検索", { exact: true })).toBeEnabled();
    await expect(size).toBeEnabled();
    await expect(center(page).getByText(STARTUP)).toHaveCount(0);
  });

  test("empty folder", async ({ page }) => {
    await installTauriStub(page, { imageCount: 0 });
    await clearStorageOnce(page);
    await page.goto("/");
    // 前提条件: 開く前は未選択の案内
    await expect(center(page).getByText(STARTUP, { exact: true })).toBeVisible();

    await openPhotos(page);
    await expect(center(page).getByText(EMPTY_FOLDER, { exact: true })).toBeVisible();
    await expect(center(page).getByText(STARTUP)).toHaveCount(0);
    await expect(center(page).getByText(NO_MATCH)).toHaveCount(0);
  });

  test("loading folder is not reported as empty", async ({ page }) => {
    await installTauriStub(page, { imageCount: 0, holdList: true });
    await clearStorageOnce(page);
    await page.goto("/");
    await openPhotos(page);
    // 応答を止めている間: 未選択の案内は消え、「写真がありません」もまだ出さない。
    // 前提条件: 一覧の要求が実際に出ている（出ていなければ何も起きずに緑になる）
    await expect
      .poll(() =>
        page.evaluate(
          () =>
            ((window as any).__stubCalls as { cmd: string }[]).filter(
              (c) => c.cmd === "list_images",
            ).length,
        ),
      )
      .toBeGreaterThan(0);
    await expect(center(page).getByText(STARTUP)).toHaveCount(0);
    await expect(center(page).getByText(EMPTY_FOLDER)).toHaveCount(0);

    await page.evaluate(() => (window as any).__releaseHeld());
    await expect(center(page).getByText(EMPTY_FOLDER, { exact: true })).toBeVisible();
  });

  /**
   * 結果を閉じると一覧を読み直す（`refreshFolder`）。読み直しはトークンを進めるので、
   * 待っている `loadFolder` の応答は捨てられる。読み込み中の印を読み直しの側でも下ろさないと、
   * 中央が空白のまま固着する
   */
  test("refresh during a folder load does not leave the center blank", async ({ page }) => {
    await installTauriStub(page, { imageCount: 12 });
    // 2 回目以降の list_images を止められるようにする（1 回目＝photos を開くのは止めない）
    await page.addInitScript(() => {
      const w = window as any;
      const internals = w.__TAURI_INTERNALS__;
      const original = internals.invoke.bind(internals);
      const waiting: (() => void)[] = [];
      w.__holdLists = false;
      w.__heldLists = 0;
      w.__releaseLists = () => waiting.splice(0).forEach((go) => go());
      internals.invoke = async (cmd: string, args: any) => {
        if (cmd === "list_images" && w.__holdLists) {
          w.__heldLists += 1;
          await new Promise<void>((go) => waiting.push(go));
        }
        return original(cmd, args);
      };
    });
    await clearStorageOnce(page);
    await page.goto("/");
    await openPhotos(page);
    await tiles(page).nth(0).click();
    await page.getByRole("button", { name: "フォルダーを選択..." }).click();
    await page.getByRole("button", { name: "1 枚を変換" }).click();
    const dialog = page.getByRole("dialog", { name: "変換結果" });
    await expect(dialog).toBeVisible();

    // 止めている list_images の数（スタブの呼び出し記録は止めた後に付くので使えない）
    const held = () => page.evaluate(() => (window as any).__heldLists as number);
    await page.evaluate(() => ((window as any).__holdLists = true));
    // 結果のダイアログの裏で別のフォルダーを開く（読み込みを待たせる）。ダイアログがモーダルなので
    // 実際のクリックは届かない ── 順序だけを作るために DOM のイベントで押す
    await page
      .getByRole("button", { name: "archive", exact: false })
      .first()
      .dispatchEvent("click");
    // 前提条件: 読み込みが始まって止まっている（中央は読み込み中で何も出さない）
    await expect.poll(held).toBe(1);
    await expect(tiles(page)).toHaveCount(0);

    await dialog.getByRole("button", { name: "閉じる" }).last().click();
    await expect.poll(held).toBe(2);
    await page.evaluate(() => (window as any).__releaseLists());

    // 読み直しの応答で一覧が出る（固着していれば中央は空白のまま）
    await expect(tiles(page).first()).toBeVisible();
    await expect(center(page).getByText(EMPTY_FOLDER)).toHaveCount(0);
  });

  test("no match", async ({ page }) => {
    await installTauriStub(page, { imageCount: 12 });
    await clearStorageOnce(page);
    await page.goto("/");
    await openPhotos(page);
    // 前提条件: 検索前は写真のタイルが 1 枚以上ある
    await expect(tiles(page).first()).toBeVisible();
    await expect(center(page).getByText(NO_MATCH)).toHaveCount(0);

    await header(page).getByLabel("検索", { exact: true }).fill("存在しない名前");
    await expect(center(page).getByText(NO_MATCH, { exact: true })).toBeVisible();
    await expect(tiles(page)).toHaveCount(0);
    await expect(center(page).getByText(EMPTY_FOLDER)).toHaveCount(0);
    // ヘッダーは出したまま（検索を戻せる）
    await expect(header(page).getByLabel("検索", { exact: true })).toBeEnabled();

    await header(page).getByLabel("検索", { exact: true }).fill("");
    await expect(tiles(page).first()).toBeVisible();
    await expect(center(page).getByText(NO_MATCH)).toHaveCount(0);
  });

  test("metadata without a picked photo shows the panel's empty state", async ({ page }) => {
    await installTauriStub(page, { imageCount: 12 });
    await clearStorageOnce(page);
    await page.goto("/");
    await openPhotos(page);
    // 前提条件: 写真は並んでいる（選んでいないだけ）
    await expect(tiles(page).first()).toBeVisible();
    await page
      .getByRole("navigation", { name: "モード" })
      .getByRole("button", { name: "情報" })
      .click();

    const panel = page.locator('[data-region="right"]');
    await expect(
      panel.getByText("グリッドで写真を 1 枚選んでください", { exact: true }),
    ).toBeVisible();
    await expect(panel.getByRole("button", { name: "保存", exact: true })).toHaveCount(0);
    // 前提条件の対: 1 枚選ぶと保存ボタンが出る（「いつも 0 件」で緑にならないように）
    await tiles(page).first().click();
    await expect(panel.getByRole("button", { name: "保存", exact: true })).toHaveCount(1);
  });
});
