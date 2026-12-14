import type { Page } from "@playwright/test";

export interface ScrollSample {
  /** rAF 間隔の 95 パーセンタイル (ms) */
  p95: number;
  /** 32ms を超えたフレームの割合 (0-1) */
  jankRatio: number;
  frames: number;
}

/**
 * 一定速度で最上部から最下部までスクロールしながら rAF 間隔を測る。
 *
 * スクロールは rAF ごとに scrollTop を等量ずつ進める。wheel イベントだと
 * OS とブラウザのスムーススクロールが挟まり、条件を揃えられない。
 */
export async function measureScroll(
  page: Page,
  selector: string,
  durationMs = 6000,
  axis: "y" | "x" = "y",
): Promise<ScrollSample> {
  return page.evaluate(
    async ({ selector, durationMs, axis }) => {
      const el = document.querySelector<HTMLElement>(selector)!;
      // 横軸（フレームの見本ストリップ）は scrollLeft を動かす
      const horizontal = axis === "x";
      if (horizontal) el.scrollLeft = 0;
      else el.scrollTop = 0;
      await new Promise((r) => requestAnimationFrame(() => r(null)));

      const distance = horizontal
        ? el.scrollWidth - el.clientWidth
        : el.scrollHeight - el.clientHeight;
      const intervals: number[] = [];
      let last = performance.now();
      const start = last;

      await new Promise<void>((resolve) => {
        function tick(now: number) {
          intervals.push(now - last);
          last = now;
          const elapsed = now - start;
          if (elapsed >= durationMs) {
            resolve();
            return;
          }
          const position = (distance * elapsed) / durationMs;
          if (horizontal) el.scrollLeft = position;
          else el.scrollTop = position;
          requestAnimationFrame(tick);
        }
        requestAnimationFrame(tick);
      });

      // 最初の 1 フレームは計測開始のオーバーヘッドを含むので捨てる
      const samples = intervals.slice(1).sort((a, b) => a - b);
      const p95 = samples[Math.floor(samples.length * 0.95)] ?? 0;
      const janky = samples.filter((v) => v > 32).length;
      return { p95, jankRatio: janky / samples.length, frames: samples.length };
    },
    { selector, durationMs, axis },
  );
}

export function median(values: number[]): number {
  const sorted = [...values].sort((a, b) => a - b);
  const mid = Math.floor(sorted.length / 2);
  return sorted.length % 2 === 1 ? sorted[mid] : (sorted[mid - 1] + sorted[mid]) / 2;
}

/**
 * キーを押し続けたときの rAF 間隔を測る（spec §7-2b。1 枚表示で → を押し続ける）。
 *
 * キーリピートは `intervalMs` ごとに `selector` の要素へ keydown を送って模す。
 * 1 枚表示は window ではなく本体の要素でキーを受けるので、送り先は本体にする。
 * 指標は `measureScroll` と同じ（最初の 1 フレームを捨てた p95 と 32ms 超の割合）
 */
export async function measureKeyHold(
  page: Page,
  selector: string,
  key: string,
  intervalMs = 33,
  durationMs = 6000,
): Promise<ScrollSample> {
  return page.evaluate(
    async ({ selector, key, intervalMs, durationMs }) => {
      const el = document.querySelector<HTMLElement>(selector)!;
      await new Promise((r) => requestAnimationFrame(() => r(null)));

      const intervals: number[] = [];
      let last = performance.now();
      const start = last;
      const timer = setInterval(() => {
        el.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true }));
      }, intervalMs);

      await new Promise<void>((resolve) => {
        function tick(now: number) {
          intervals.push(now - last);
          last = now;
          if (now - start >= durationMs) {
            resolve();
            return;
          }
          requestAnimationFrame(tick);
        }
        requestAnimationFrame(tick);
      });
      clearInterval(timer);

      const samples = intervals.slice(1).sort((a, b) => a - b);
      const p95 = samples[Math.floor(samples.length * 0.95)] ?? 0;
      const janky = samples.filter((v) => v > 32).length;
      return { p95, jankRatio: janky / samples.length, frames: samples.length };
    },
    { selector, key, intervalMs, durationMs },
  );
}
