import { expect, test, type Locator } from "@playwright/test";

/**
 * 部品ギャラリーの検査。
 *
 * spec §6 の段階 2 の完了の目印は「全部品 × 全 state × 明暗を目視できる」。
 * 目視は人が行うが、その前提（節が存在する・明暗の両方が実際に別の色になる）は
 * 機械で確かめられる。ここはその前提だけを見る。
 *
 * 明暗の切り替えは data-theme で行う。tokens.css の 4 ブロック構造が
 * 両方向に効かないと、ここで同じ色が返る。
 */
const SPECIMENS = [
  "Button",
  "IconButton",
  "Icon",
  "Section",
  "Card",
  "TextField",
  "Switch",
  "Slider",
  "Select",
  "SegmentedButton",
  "Rating",
  "LinearProgress",
  "Dialog",
];

test.describe("部品ギャラリー", () => {
  test("すべての節が描画される", async ({ page }) => {
    await page.goto("/gallery.html");
    for (const name of SPECIMENS) {
      await expect(page.locator(`[data-specimen="${name}"]`)).toBeVisible();
    }
  });

  test("data-theme でライトとダークが実際に別の面色になる", async ({ page }) => {
    await page.goto("/gallery.html");

    const surfaceOf = async (theme: "light" | "dark") => {
      await page.evaluate((t) => {
        document.documentElement.dataset.theme = t;
      }, theme);
      return page.locator(".gallery").evaluate((el) => getComputedStyle(el).backgroundColor);
    };

    const light = await surfaceOf("light");
    const dark = await surfaceOf("dark");

    // 前提条件: そもそも色が解決できていないと両方 "rgba(0, 0, 0, 0)" になり、
    // 「違う」という主張が成り立たなくなる
    expect(light).not.toBe("rgba(0, 0, 0, 0)");
    expect(dark).not.toBe("rgba(0, 0, 0, 0)");
    expect(light).not.toBe(dark);
  });

  test("明暗のスクリーンショットを撮る", async ({ page }) => {
    await page.goto("/gallery.html");
    for (const theme of ["light", "dark"] as const) {
      await page.evaluate((t) => {
        document.documentElement.dataset.theme = t;
      }, theme);
      await page.screenshot({
        path: `e2e/__screenshots__/gallery-${theme}.png`,
        fullPage: true,
      });
    }
  });
});

test("TextField(number) は正規化の結果が同値でも表示を戻す", async ({ page }) => {
  await page.goto("/gallery.html");
  const input = page.getByLabel("出力幅の上限");

  // 前提条件: 初期値が 1080（4 の倍数）であること。ここが崩れていると
  // 「1002 を入れても 1000 に戻る」という主張の土台が消える
  await expect(input).toHaveValue("1080");

  // 1004 → 正規化で 1004（4 の倍数なのでそのまま）
  await input.fill("1004");
  await input.blur();
  await expect(input).toHaveValue("1004");

  // 1006 → 正規化で 1004。state は 1004 のまま動かないが、表示は戻る
  await input.fill("1006");
  await input.blur();
  await expect(input).toHaveValue("1004");
});

test("Dialog は Esc で閉じ、フォーカスを元の場所へ返す", async ({ page }) => {
  await page.goto("/gallery.html");
  const opener = page.getByRole("button", { name: "通常のダイアログ" });
  await opener.click();

  const dialog = page.getByRole("dialog", { name: "変換結果" });
  await expect(dialog).toBeVisible();

  await page.keyboard.press("Escape");
  await expect(dialog).toHaveCount(0);
  // focusTrap の destroy が元のフォーカスへ戻すこと
  await expect(opener).toBeFocused();
});

test("Dialog のフォーカスは中に閉じ込められる", async ({ page }) => {
  await page.goto("/gallery.html");
  await page.getByRole("button", { name: "通常のダイアログ" }).click();

  const inside = page.getByRole("dialog", { name: "変換結果" });
  // 前提条件: ダイアログの外にもフォーカス可能な要素が存在すること。
  // 存在しなければ「外へ出ない」は自明に成立してしまう
  expect(await page.getByRole("button", { name: "危険なダイアログ" }).count()).toBe(1);

  for (let i = 0; i < 8; i++) {
    await page.keyboard.press("Tab");
    expect(await inside.evaluate((el) => el.contains(document.activeElement))).toBe(true);
  }
});

test("Rating は同じ★の再クリックで 0 に戻る", async ({ page }) => {
  await page.goto("/gallery.html");
  const rating = page.getByRole("slider", { name: "レーティング" }).first();

  // 前提条件: 初期値が 3
  await expect(rating).toHaveAttribute("aria-valuenow", "3");

  await rating.locator("button").nth(2).click(); // 3 番目の★ = 現在値と同じ
  await expect(rating).toHaveAttribute("aria-valuenow", "0");

  await rating.locator("button").nth(4).click(); // 5 番目の★
  await expect(rating).toHaveAttribute("aria-valuenow", "5");
});

test("Rating は矢印キーで増減し 0〜5 で止まる", async ({ page }) => {
  await page.goto("/gallery.html");
  const rating = page.getByRole("slider", { name: "レーティング" }).first();
  await rating.focus();

  await page.keyboard.press("End");
  await expect(rating).toHaveAttribute("aria-valuenow", "5");
  await page.keyboard.press("ArrowRight");
  await expect(rating).toHaveAttribute("aria-valuenow", "5");

  await page.keyboard.press("Home");
  await expect(rating).toHaveAttribute("aria-valuenow", "0");
  await page.keyboard.press("ArrowLeft");
  await expect(rating).toHaveAttribute("aria-valuenow", "0");
});

/**
 * F4: 無効のボタンは「薄い有効ボタン」ではなく無彩色の灰色になる。
 * computed な色は "rgb()" / "rgba()" / "color(srgb …)" のどれでも返りうるので、
 * 数値を取り出して R=G=B かを見る。完全な透明は色を持たないので無彩色とみなす。
 */
function hasHue(css: string): boolean {
  const body = css.slice(css.indexOf("(") + 1, css.lastIndexOf(")"));
  const [colorPart, alphaPart] = body.split("/");
  const nums = colorPart.match(/-?\d*\.?\d+/g)?.map(Number) ?? [];
  if (nums.length < 3) throw new Error(`色を読めない: ${css}`);
  const alpha = alphaPart !== undefined ? Number(alphaPart.trim()) : (nums[3] ?? 1);
  if (alpha === 0) return false;
  const [r, g, b] = nums;
  const eps = 1e-3 * (css.startsWith("color(") ? 1 : 255);
  return Math.abs(r - g) > eps || Math.abs(g - b) > eps;
}

const DISABLED_BUTTONS = [
  "filled disabled",
  "tonal disabled",
  "outlined disabled",
  "text disabled",
  "filled danger disabled",
  "tonal danger disabled",
  "outlined danger disabled",
  "text danger disabled",
];
const DISABLED_ICON_BUTTONS = ["無効", "無効（オン）", "無効（塗り）", "無効（塗り・オン）"];

for (const theme of ["dark", "light"] as const) {
  test(`disabled Button has no hue (${theme})`, async ({ page }) => {
    await page.goto("/gallery.html");
    await page.evaluate((t) => {
      document.documentElement.dataset.theme = t;
    }, theme);
    const style = (loc: Locator) =>
      loc.evaluate((el) => {
        const s = getComputedStyle(el);
        return { color: s.color, background: s.backgroundColor, border: s.borderTopColor };
      });
    const buttons = page.locator('[data-specimen="Button"]');
    const icons = page.locator('[data-specimen="IconButton"]');

    // 前提条件: 有効な filled / danger / オンの IconButton は色相を持つ。無彩色だと
    // 「無効が無彩色」は何も言っていない
    expect(
      hasHue(
        (await style(buttons.getByRole("button", { name: "filled", exact: true }))).background,
      ),
    ).toBe(true);
    expect(
      hasHue(
        (await style(buttons.getByRole("button", { name: "filled danger", exact: true })))
          .background,
      ),
    ).toBe(true);
    expect(hasHue((await style(icons.getByRole("button", { name: "切替（塗り）" }))).color)).toBe(
      false,
    ); // 未押下は灰
    await icons.getByRole("button", { name: "切替（塗り）" }).click();
    expect(
      hasHue((await style(icons.getByRole("button", { name: "切替（塗り）" }))).background),
    ).toBe(true);
    expect(
      hasHue((await style(icons.getByRole("button", { name: "切替", exact: true }))).color),
    ).toBe(true); // 押下済み .standard.on

    for (const name of DISABLED_BUTTONS) {
      const b = buttons.getByRole("button", { name, exact: true });
      await expect(b).toBeDisabled();
      const v = await style(b);
      for (const c of [v.color, v.background, v.border])
        expect(hasHue(c), `${name}: ${c}`).toBe(false);
      if (name.startsWith("filled") || name.startsWith("tonal")) {
        // 前提条件: 塗りは透明ではなく灰色で出ている
        expect(v.background, name).not.toMatch(/, 0\)$|\/ 0\)$/);
      }
    }
    for (const name of DISABLED_ICON_BUTTONS) {
      const b = icons.getByRole("button", { name, exact: true });
      await expect(b).toBeDisabled();
      const v = await style(b);
      for (const c of [v.color, v.background]) expect(hasHue(c), `${name}: ${c}`).toBe(false);
    }

    await page.screenshot({
      path: `e2e/__screenshots__/gallery-disabled-${theme}.png`,
      animations: "disabled",
    });
  });
}

/**
 * F4 の SegmentedButton 版。選択肢ごとの無効（グリッドのヘッダーの `1 枚`）は、その選択肢だけが
 * 無彩色の灰色になる。グループ全体を無効にしたときは選択面も灰色に落ちる。
 */
for (const theme of ["dark", "light"] as const) {
  test(`disabled segment has no hue (${theme})`, async ({ page }) => {
    await page.goto("/gallery.html");
    await page.evaluate((t) => {
      document.documentElement.dataset.theme = t;
    }, theme);
    const specimen = page.locator('[data-specimen="SegmentedButton"]');
    const style = (loc: Locator) =>
      loc.evaluate((el) => {
        const s = getComputedStyle(el);
        return { color: s.color, background: s.backgroundColor };
      });
    const segment = (group: string, text: string) =>
      specimen.getByRole("radiogroup", { name: group }).locator("label", { hasText: text });

    const partial = "表示（1 枚が無効）";
    // 前提条件: 片方だけ無効で、有効な選択済みの面は色相を持つ（無彩色なら下の検査は何も言わない）
    await expect(
      specimen.getByRole("radiogroup", { name: partial }).getByRole("radio", { name: "1 枚" }),
    ).toBeDisabled();
    await expect(
      specimen.getByRole("radiogroup", { name: partial }).getByRole("radio", { name: "一覧" }),
    ).toBeEnabled();
    expect(hasHue((await style(segment(partial, "一覧"))).background)).toBe(true);

    const off = await style(segment(partial, "1 枚"));
    for (const c of [off.color, off.background]) expect(hasHue(c), `1 枚: ${c}`).toBe(false);
    // 有効な選択肢は灰色に巻き込まれない
    expect(await style(segment(partial, "一覧"))).not.toEqual(off);

    const whole = "表示（全体が無効）";
    await expect(
      specimen.getByRole("radiogroup", { name: whole }).getByRole("radio", { name: "一覧" }),
    ).toBeDisabled();
    for (const text of ["一覧", "1 枚"]) {
      const v = await style(segment(whole, text));
      for (const c of [v.color, v.background])
        expect(hasHue(c), `${whole} ${text}: ${c}`).toBe(false);
    }
  });
}

const TOOLTIP = "[data-tooltip]";

test("tooltip appears on hover and keyboard focus", async ({ page }) => {
  await page.goto("/gallery.html");
  const btn = page
    .locator('[data-specimen="IconButton"]')
    .getByRole("button", { name: "閉じる", exact: true });

  // 前提条件: 操作の前はツールチップが 1 件も無い
  await expect(page.locator(TOOLTIP)).toHaveCount(0);

  // ホバー: 500ms の遅延より前には出ない（出るのは下の assert で確かめる）
  await btn.hover();
  await page.waitForTimeout(200);
  await expect(page.locator(TOOLTIP)).toHaveCount(0);
  await expect(page.locator(TOOLTIP)).toHaveCount(1);
  await expect(page.locator(TOOLTIP)).toHaveText((await btn.getAttribute("aria-label"))!);
  // 要素は読み上げ対象外（名前は aria-label が持つ）
  await expect(page.locator(TOOLTIP)).toHaveAttribute("aria-hidden", "true");

  // 離れると消える。次はキーボードフォーカス（即時）を見るため、
  // 直前の「full width」ボタンから Tab で入る
  await page.mouse.move(0, 0);
  await expect(page.locator(TOOLTIP)).toHaveCount(0);
  await page
    .locator('[data-specimen="Button"]')
    .getByRole("button", { name: "full width" })
    .focus();
  await expect(page.locator(TOOLTIP)).toHaveCount(0);
  await page.keyboard.press("Tab");
  await expect(btn).toBeFocused();
  // 遅延なし: Tab を押した直後の同期的な読み取りで 1 件
  expect(await page.locator(TOOLTIP).count()).toBe(1);
  await expect(page.locator(TOOLTIP)).toHaveText("閉じる");

  // Esc で消える
  await page.keyboard.press("Escape");
  await expect(page.locator(TOOLTIP)).toHaveCount(0);
});

test("tooltip is removed with its anchor", async ({ page }) => {
  await page.goto("/gallery.html");
  const anchor = page.getByRole("button", { name: "消せるボタン", exact: true });
  // ホバーで出す。フォーカスで出すと、要素の除去で blur が走ってツールチップ側の
  // 後始末を経由せず消えてしまい、destroy を検査したことにならない
  await anchor.hover();
  // 前提条件: 消す直前にツールチップが 1 件出ている
  await expect(page.locator(TOOLTIP)).toHaveCount(1);
  await expect(anchor).not.toBeFocused();

  // マウスを動かさずにアンカーだけを消す（mouseleave 経由ではなく、破棄で消えることを見る）
  await page.getByTestId("remove-anchor").evaluate((el) => (el as HTMLElement).click());
  await expect(anchor).toHaveCount(0);
  await expect(page.locator(TOOLTIP)).toHaveCount(0);
});

test("section toggles and remembers its state", async ({ page }) => {
  await page.goto("/gallery.html");
  const scope = () => page.locator('[data-specimen="Section"]');
  const head = () => scope().getByRole("button", { name: "撮影情報（既定で閉）" });
  const body = () => scope().getByText("撮影情報の中身");

  // 前提条件: 撮影情報は既定で閉じ、中身は描かれない
  await expect(head()).toHaveAttribute("aria-expanded", "false");
  await expect(body()).toHaveCount(0);

  await head().click();
  await expect(head()).toHaveAttribute("aria-expanded", "true");
  await expect(body()).toBeVisible();

  await page.reload();
  await expect(head()).toHaveAttribute("aria-expanded", "true");
  await expect(body()).toBeVisible();

  // 開いている節（既定で開）を閉じても保たれる
  const open = scope().getByRole("button", { name: "変換モード（開）" });
  await expect(open).toHaveAttribute("aria-expanded", "true");
  await open.click();
  await page.reload();
  await expect(open).toHaveAttribute("aria-expanded", "false");
  await expect(scope().getByText("中身", { exact: true })).toHaveCount(0);
});

test("tooltip wraps a long label inside its box", async ({ page }) => {
  await page.goto("/gallery.html");
  const btn = page
    .locator('[data-specimen="IconButton"]')
    .getByRole("button", { name: /^とても長い/ });
  await expect(page.locator(TOOLTIP)).toHaveCount(0); // 前提条件
  await btn.hover();
  const tip = page.locator(TOOLTIP);
  await expect(tip).toHaveCount(1);
  const m = await tip.evaluate((el) => ({
    width: el.getBoundingClientRect().width,
    scrollWidth: el.scrollWidth,
    height: el.getBoundingClientRect().height,
    lineHeight: parseFloat(getComputedStyle(el).lineHeight),
    text: el.textContent!.length,
  }));
  // 前提条件: 文字列は 280px に収まらない長さ（折り返しが起きる）。1 行分より高ければ折り返している
  expect(m.height).toBeGreaterThan(m.lineHeight * 1.5);
  // 実幅が自然幅（中身の幅）を下回らない = 中身が箱の外へはみ出していない
  expect(m.width).toBeGreaterThanOrEqual(m.scrollWidth);
  await page.screenshot({
    path: "e2e/__screenshots__/gallery-tooltip-long.png",
    animations: "disabled",
  });
});
