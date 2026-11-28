import { expect, type Page } from "@playwright/test";

/**
 * トップバーの部品が潰れていないことを検査する（memory: overflow-tests-miss-flex-shrink）。
 *
 * `scrollWidth <= clientWidth` では flex の縮みで中身ごと潰れても成立してしまうので、
 * 部品ごとに「実幅（getBoundingClientRect）が自然幅（scrollWidth）以上」かつ
 * 「ラベルが 1 行（高さが行高の 1.5 倍未満）」を見る。
 * 検査対象が 0 件だと何も見ずに通るので、タブ 4 つ・ボタン 1 つ以上を先に確かめる。
 */
export async function expectTopbarNotSquashed(page: Page, where: string): Promise<void> {
  const parts = await page.evaluate(() => {
    const bar = document.querySelector('[data-region="topbar"]')!;
    const items = Array.from(bar.querySelectorAll("button")).map((el) => {
      const label = el.querySelector(".label");
      const text = label?.textContent?.trim() ?? el.getAttribute("aria-label") ?? "";
      const box = el.getBoundingClientRect();
      const out = {
        name: text,
        isTab: label !== null,
        width: box.width,
        natural: el.scrollWidth,
        labelWidth: 0,
        labelNatural: 0,
        labelHeight: 0,
        lineHeight: 0,
      };
      if (label) {
        const l = label.getBoundingClientRect();
        out.labelWidth = l.width;
        out.labelNatural = label.scrollWidth;
        out.labelHeight = l.height;
        out.lineHeight = parseFloat(getComputedStyle(label).lineHeight);
      }
      return out;
    });
    return items;
  });

  expect(parts.filter((p) => p.isTab).length, `${where}: タブが 4 つ`).toBe(4);
  expect(parts.length, `${where}: テーマのボタンがある`).toBeGreaterThanOrEqual(5);
  for (const p of parts) {
    expect(p.width, `${where}: ${p.name} の実幅が自然幅を下回る`).toBeGreaterThanOrEqual(
      p.natural
    );
    if (p.isTab) {
      expect(Number.isFinite(p.lineHeight), `${where}: ${p.name} の line-height が数値`).toBe(true);
      expect(p.labelWidth, `${where}: ${p.name} のラベルが潰れている`).toBeGreaterThanOrEqual(
        p.labelNatural
      );
      expect(p.labelHeight, `${where}: ${p.name} が 2 行に折れている`).toBeLessThan(
        p.lineHeight * 1.5
      );
    }
  }
}
