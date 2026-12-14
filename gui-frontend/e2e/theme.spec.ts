import { expect, test, type Page } from "@playwright/test";
import { clearStorageOnce, installTauriStub } from "./stub";
import { expectTopbarNotSquashed } from "./topbar";
import { THEME_STORAGE_KEY } from "../src/lib/shell/theme";
// イベント名は契約から取る。ここに書き写すと、Rust 側の改名でテストだけが
// 古い名前のまま緑を出し続ける（stub.ts が形を契約から取るのと同じ理由）
import { osColorSchemeChangedEvent } from "../src/lib/dto.contract";

/**
 * テーマ（ライト / ダーク / システム追従）。
 *
 * 検査の中心は 2 つ:
 *   - 明示指定は OS の状態を**無視する**（それができないなら「対応した」と言えない）
 *   - システム追従は**起動中の変化にも追従する**（Rust から流れてくるイベント経由）
 *
 * 面色まで見るのは、`data-theme` を書いただけで色が変わらない状態
 * （トークンの割り当て漏れ）を素通りさせないため。
 */
const topbar = (page: Page) => page.locator('[data-region="topbar"]');
// テーマのボタンはモードではないので <nav> の外（トップバーの右端）にある
const themeButton = (page: Page) => topbar(page).getByRole("button", { name: /^テーマ:/ });

/** トップバーの面色。トークンが解決できていれば透明にはならない */
async function topbarColor(page: Page): Promise<string> {
  return topbar(page).evaluate((el) => getComputedStyle(el).backgroundColor);
}

/**
 * 保存値を入れて起動する。`clearStorageOnce` の後に登録するので、その後に走る。
 * リロードを跨ぐ検査では使わない（毎回この値で上書きされる）
 */
async function seedTheme(page: Page, value: "system" | "light" | "dark"): Promise<void> {
  await page.addInitScript(([key, v]) => localStorage.setItem(key, v), [
    THEME_STORAGE_KEY,
    value,
  ] as const);
}

/** Rust が流す OS のテーマ変更を再現する */
async function emitOsScheme(page: Page, scheme: "light" | "dark"): Promise<void> {
  await page.evaluate(
    ([event, s]) => {
      (window as unknown as Record<string, (e: string, p: unknown) => void>).__emitTauriEvent(
        event,
        s,
      );
    },
    [osColorSchemeChangedEvent, scheme] as const,
  );
}

test.describe("テーマ", () => {
  test.beforeEach(async ({ page }) => {
    await clearStorageOnce(page);
  });

  test("既定はダークで、ボタンで ライト → システム → ダーク と巡る", async ({ page }) => {
    await installTauriStub(page);
    await page.goto("/");

    // 既定（保存値なし）。OS はライト（stub の既定）なので、システム追従なら light になる。
    // dark ならそれは既定が dark だから
    await expect(page.locator("html")).toHaveAttribute("data-theme", "dark");
    await expect(themeButton(page)).toHaveAttribute("aria-label", /^テーマ: ダーク/);

    await themeButton(page).click();
    await expect(themeButton(page)).toHaveAttribute("aria-label", /^テーマ: ライト/);
    await expect(page.locator("html")).toHaveAttribute("data-theme", "light");

    await themeButton(page).click();
    await expect(themeButton(page)).toHaveAttribute("aria-label", /^テーマ: システム/);

    await themeButton(page).click();
    await expect(themeButton(page)).toHaveAttribute("aria-label", /^テーマ: ダーク/);
    await expect(page.locator("html")).toHaveAttribute("data-theme", "dark");
  });

  test("§3-1: 保存値があればそれが勝つ", async ({ page }) => {
    await installTauriStub(page);
    // 前提条件: 保存値なしの起動では dark（これが light なら下の主張は既定の変更と無関係になる）
    await page.goto("/");
    await expect(page.locator("html")).toHaveAttribute("data-theme", "dark");

    await seedTheme(page, "light");
    await page.reload();
    await expect(page.locator("html")).toHaveAttribute("data-theme", "light");
    await expect(themeButton(page)).toHaveAttribute("aria-label", /^テーマ: ライト/);
  });

  test("topbar labels are not squashed（テーマの 3 状態それぞれ）", async ({ page }) => {
    await installTauriStub(page);
    await page.goto("/");

    for (const width of [1100, 1440]) {
      await page.setViewportSize({ width, height: 800 });
      for (const label of ["ダーク", "ライト", "システム"]) {
        await expect(themeButton(page)).toHaveAttribute(
          "aria-label",
          new RegExp(`^テーマ: ${label}`),
        );
        await expectTopbarNotSquashed(page, `${width}px / ${label}`);
        await themeButton(page).click();
      }
    }
  });

  test("ライトとダークで実際に面色が変わる", async ({ page }) => {
    await installTauriStub(page);
    await page.goto("/");

    // 既定はダーク
    await expect(page.locator("html")).toHaveAttribute("data-theme", "dark");
    const dark = await topbarColor(page);

    await themeButton(page).click(); // ライト
    await expect(page.locator("html")).toHaveAttribute("data-theme", "light");
    const light = await topbarColor(page);

    // 前提条件: 色が解決できていないと両方 "rgba(0, 0, 0, 0)" になり、
    // 「違う」という主張自体が成り立たなくなる
    expect(light).not.toBe("rgba(0, 0, 0, 0)");
    expect(dark).not.toBe("rgba(0, 0, 0, 0)");
    expect(light).not.toBe(dark);
  });

  test("選んだテーマはリロード後も残る", async ({ page }) => {
    await installTauriStub(page);
    await page.goto("/");

    // 既定のダークと区別がつくよう、ライトを選んでリロードする
    await themeButton(page).click(); // ライト
    await expect(page.locator("html")).toHaveAttribute("data-theme", "light");

    await page.reload();
    await expect(themeButton(page)).toHaveAttribute("aria-label", /^テーマ: ライト/);
    await expect(page.locator("html")).toHaveAttribute("data-theme", "light");
  });

  test("システム追従は起動中の OS の切り替えに追従する", async ({ page }) => {
    await installTauriStub(page);
    await seedTheme(page, "system");
    await page.goto("/");

    // 前提条件: 起動時の OS はライトで、追従状態にある
    await expect(page.locator("html")).toHaveAttribute("data-theme", "light");
    await expect(themeButton(page)).toHaveAttribute("aria-label", /^テーマ: システム/);

    await emitOsScheme(page, "dark");
    await expect(page.locator("html")).toHaveAttribute("data-theme", "dark");

    await emitOsScheme(page, "light");
    await expect(page.locator("html")).toHaveAttribute("data-theme", "light");
  });

  test("ライトを明示していれば OS がダークになっても変わらない", async ({ page }) => {
    await installTauriStub(page);
    await page.goto("/");

    await themeButton(page).click(); // 既定のダークから 1 回で明示的にライト
    await expect(page.locator("html")).toHaveAttribute("data-theme", "light");

    await emitOsScheme(page, "dark");

    // 同じイベントでシステム追従なら dark になることは上のテストが示している。
    // ここで light のままなのは「明示指定が OS を無視する」の結果である
    await expect(page.locator("html")).toHaveAttribute("data-theme", "light");
    await expect(themeButton(page)).toHaveAttribute("aria-label", /^テーマ: ライト/);
  });

  test("起動時に OS がダークならシステム追従で暗く始まる", async ({ page }) => {
    await installTauriStub(page, { osColorScheme: "dark" });
    await seedTheme(page, "system");
    await page.goto("/");

    await expect(page.locator("html")).toHaveAttribute("data-theme", "dark");
    await expect(themeButton(page)).toHaveAttribute("aria-label", /^テーマ: システム/);
  });

  test("解決したテーマがウィンドウへ伝わる（ネイティブのダイアログを揃えるため）", async ({
    page,
  }) => {
    await installTauriStub(page);
    await page.goto("/");

    await themeButton(page).click(); // ライト（既定のダークから 1 回）

    await expect
      .poll(async () =>
        page.evaluate(() => {
          const calls = (window as any).__stubCalls as { cmd: string; args: any }[];
          const hits = calls.filter((c) => c.cmd === "set_window_theme");
          return hits.length === 0 ? null : hits[hits.length - 1].args.theme;
        }),
      )
      .toBe("light");
  });
});
