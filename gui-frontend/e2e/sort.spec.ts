import { expect, test, type Page } from "@playwright/test";
import { clearStorageOnce, installTauriStub, type StubOptions } from "./stub";

/**
 * 振り分けモード（spec 2026-11-25-sort-by-date §8）。
 *
 * スタブの計画は 5 行: 対の JPEG を移す（261123）・JPEG を作る（261123）・
 * 上書き（261124）・撮影日なし・名前の衝突。要約は 3 枚 → 2 フォルダー・上書き 1・残る 2。
 */
async function open(page: Page, options: StubOptions = {}) {
  await installTauriStub(page, options);
  await clearStorageOnce(page);
  await page.goto("/");
}

function modes(page: Page) {
  return page.getByRole("navigation", { name: "モード" });
}

async function openSort(page: Page) {
  await modes(page).getByRole("button", { name: "振り分け" }).click();
}

const list = (page: Page) => page.getByRole("table", { name: "振り分けの一覧" });
const runButton = (page: Page) => page.getByRole("button", { name: "振り分けを実行" });

/** 変換を押せる状態にする（写真を 1 枚選び、出力先を決める） */
async function readyConvert(page: Page) {
  await page.getByRole("button", { name: "photos", exact: false }).first().click();
  await page.getByRole("listbox", { name: "写真" }).getByRole("option").first().click();
  await page.getByRole("button", { name: "フォルダーを選択..." }).click();
  await expect(page.getByRole("button", { name: "1 枚を変換" })).toBeEnabled();
}

test.describe("振り分けモード", () => {
  test("振り分けモードに一覧と行き先が出る", async ({ page }) => {
    await open(page);
    await openSort(page);

    const rows = list(page).getByRole("rowgroup").last().getByRole("row");
    await expect(rows).toHaveCount(5);
    await expect(list(page).getByText("261123").first()).toBeVisible();
    await expect(list(page).getByText("受け箱に残す").first()).toBeVisible();

    const overwriteRow = rows.filter({ hasText: "20261124-DSC05536.jxl" });
    await expect(overwriteRow.getByText("上書き", { exact: true })).toBeVisible();
    // 上書きの印は上書きの行だけにある（他の 4 行には出ない）
    await expect(list(page).getByText("上書き", { exact: true })).toHaveCount(1);
    await expect(
      rows.filter({ hasText: "20261123-DSC05534.jxl" }).getByText("JPEG を移す"),
    ).toBeVisible();
    await expect(
      rows.filter({ hasText: "20261124-DSC05535.jxl" }).getByText("JPEG を作る"),
    ).toBeVisible();
    // 残す行には理由が出る
    await expect(
      rows.filter({ hasText: "20261124-DSC05537.jxl" }).getByText("撮影日時が読めない"),
    ).toBeVisible();
    await expect(
      rows.filter({ hasText: "20261124-DSC05538.jxl" }).getByText("名前が衝突"),
    ).toBeVisible();
  });

  test("header summarizes the plan", async ({ page }) => {
    await open(page);
    await openSort(page);
    const center = page.locator('[data-region="center"]');
    const header = center.locator("header");

    await expect(header.getByText("5 件 · 移す 3 · 残す 2 · 上書き 1")).toBeVisible();
    await expect(header.getByRole("button", { name: "読み直す" })).toBeEnabled();

    // 前提: 受け箱のパスはインスペクターにある（無いと下の「出ない」が何も見ていない）
    const inbox = page
      .locator('[data-region="right"]')
      .getByText("/home/user/LrC", { exact: true });
    await expect(inbox).toBeVisible();
    await expect(center.getByText("/home/user/LrC", { exact: true })).toHaveCount(0);

    // 普通に移す行の状態列は「移動」、上書きの行は「上書き」
    const rows = list(page).getByRole("rowgroup").last().getByRole("row");
    await expect(
      rows.filter({ hasText: "20261123-DSC05534.jxl" }).getByRole("cell").last(),
    ).toHaveText("移動");
    await expect(
      rows.filter({ hasText: "20261124-DSC05536.jxl" }).getByRole("cell").last(),
    ).toHaveText("上書き");
  });

  test("表示名が同じ写真が 2 枚あっても、一覧と結果に 2 行ずつ出る", async ({ page }) => {
    await open(page, { sortDuplicateNames: true });
    await openSort(page);

    const rows = list(page).getByRole("rowgroup").last().getByRole("row");
    await expect(rows).toHaveCount(2);
    // 前提: 2 行の表示名は同じ
    await expect(rows.filter({ hasText: "\uFFFD.jxl" })).toHaveCount(2);

    await runButton(page).click();
    const result = page.getByRole("dialog", { name: "振り分け結果" });
    await expect(result).toBeVisible();
    await expect(result.getByText("\uFFFD.jxl — ゴミ箱へ送れない")).toHaveCount(2);
    await expect(result.getByRole("listitem").filter({ hasText: /^\uFFFD\.jxl$/ })).toHaveCount(2);
  });

  test("要約が枚数・フォルダー数・上書き数を出す", async ({ page }) => {
    await open(page);
    await openSort(page);
    const panel = page.locator('[data-region="right"]');
    await expect(panel.getByText("3 枚 → 2 フォルダー")).toBeVisible();
    await expect(panel.getByText("うち上書き 1 枚")).toBeVisible();
    await expect(panel.getByText("受け箱に残る 2 枚")).toBeVisible();
  });

  test("受け箱かルートが未登録なら実行できない", async ({ page }) => {
    await open(page, { sortRegistered: false });
    await openSort(page);
    await expect(runButton(page)).toBeDisabled();
    await expect(page.getByText("受け箱とルートを登録すると実行できます")).toBeVisible();

    // 登録すれば（前提の裏返し）実行できる。両方そろうまで無効のまま
    const panel = page.locator('[data-region="right"]');
    await panel.getByRole("button", { name: "受け箱を選択..." }).click();
    await expect(runButton(page)).toBeDisabled();
    await panel.getByRole("button", { name: "ルートを選択..." }).click();
    await expect(runButton(page)).toBeEnabled();
    await expect(page.getByText("受け箱とルートを登録すると実行できます")).toHaveCount(0);
    await expect(list(page).getByRole("rowgroup").last().getByRole("row")).toHaveCount(5);
  });

  test("実行すると進捗を出し、結果に移った枚数と残った理由を出す", async ({ page }) => {
    await open(page, { holdSort: true });
    await openSort(page);
    await runButton(page).click();

    const progress = page.getByRole("dialog", { name: "振り分け中..." });
    await expect(progress).toBeVisible();
    await expect(progress.getByText("1 / 3")).toBeVisible();
    await expect(progress.getByText("20261123-DSC05534.jxl")).toBeVisible();
    await expect(page.getByRole("dialog", { name: "振り分け結果" })).toHaveCount(0);

    await page.evaluate(() => (window as any).__releaseHeld());

    const result = page.getByRole("dialog", { name: "振り分け結果" });
    await expect(result).toBeVisible();
    await expect(progress).toHaveCount(0);
    await expect(result.getByText("1 枚を振り分けました")).toBeVisible();
    await expect(result.getByText("20261124-DSC05537.jxl — ゴミ箱へ送れない")).toBeVisible();
    await expect(result.getByText("20261124-DSC05538.jxl")).toBeVisible();

    // 実行の後は一覧を読み直す（preview_sort は開いたときと実行の後の 2 回）
    await expect
      .poll(() =>
        page.evaluate(
          () => (window as any).__stubCalls.filter((c: any) => c.cmd === "preview_sort").length,
        ),
      )
      .toBeGreaterThanOrEqual(2);
  });

  test("上書きを拒否したら何も変わらない", async ({ page }) => {
    await open(page, { sortRunRefused: true });
    await openSort(page);
    const rows = list(page).getByRole("rowgroup").last().getByRole("row");
    await expect(rows).toHaveCount(5);

    await runButton(page).click();

    // 前提条件: run_sort は実際に呼ばれている（呼ばれていなければ「何も変わらない」は自明）
    await expect
      .poll(() =>
        page.evaluate(() => (window as any).__stubCalls.some((c: any) => c.cmd === "run_sort")),
      )
      .toBe(true);
    await expect(
      page.getByRole("region", { name: "通知" }).getByText("上書きをやめました"),
    ).toBeVisible();
    await expect(page.getByRole("dialog")).toHaveCount(0);
    await expect(rows).toHaveCount(5);
    await expect(runButton(page)).toBeEnabled();
  });

  // 実行中は進捗ダイアログが他の操作を覆うので、もう一方のモードへは
  // プログラムからの click でしか行けない（支援技術・ショートカット相当）。
  // それでもボタン側が無効であることを、ここで確かめる
  test("振り分けの実行中は変換を開始できない", async ({ page }) => {
    await open(page, { holdSort: true });
    await readyConvert(page);
    await openSort(page);
    await expect(runButton(page)).toBeEnabled();
    await runButton(page).click();
    await expect(page.getByRole("dialog", { name: "振り分け中..." })).toBeVisible();

    await modes(page).getByRole("button", { name: "変換" }).dispatchEvent("click");
    await expect(modes(page).getByRole("button", { name: "変換" })).toHaveAttribute(
      "aria-current",
      "page",
    );
    await expect(page.getByRole("button", { name: "1 枚を変換" })).toBeDisabled();
    // 振り分けの実行中は理由の行が出る（進捗ではなく変換側の理由）
    await expect(page.getByText("振り分けの実行中は変換できません")).toBeVisible();
  });

  test("変換の実行中は振り分けを開始できない", async ({ page }) => {
    await open(page, { holdProcess: true });
    await readyConvert(page);
    await openSort(page);
    await expect(runButton(page)).toBeEnabled();
    await modes(page).getByRole("button", { name: "変換" }).click();

    await page.getByRole("button", { name: "1 枚を変換" }).click();
    await expect(page.getByRole("dialog", { name: "変換中..." })).toBeVisible();

    await modes(page).getByRole("button", { name: "振り分け" }).dispatchEvent("click");
    await expect(modes(page).getByRole("button", { name: "振り分け" })).toHaveAttribute(
      "aria-current",
      "page",
    );
    await expect(runButton(page)).toBeDisabled();
    await expect(page.getByText("変換の実行中は振り分けできません")).toBeVisible();
  });

  test("振り分けモードでは左カラムが出ない", async ({ page }) => {
    await open(page);
    // 前提条件: 変換モードでは左カラムとハンドルがある
    await expect(page.locator('[data-region="left"]')).toBeVisible();
    await expect(page.getByRole("separator", { name: "左カラムの幅" })).toBeVisible();

    await openSort(page);
    await expect(list(page)).toBeVisible();
    await expect(page.locator('[data-region="left"]')).toHaveCount(0);
    await expect(page.getByRole("separator", { name: "左カラムの幅" })).toHaveCount(0);
  });
});
