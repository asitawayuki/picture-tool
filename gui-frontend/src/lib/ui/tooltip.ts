/**
 * ツールチップの action（D-7）。`<button use:tooltip={"閉じる"}>`。
 *
 * 要素を `document.body` 直下に描く。カラムは `overflow: hidden` なので、
 * カラムの中に描くと切れる。OS の `title` ではなく自前で描くのは、出る遅延と見た目を揃えるため。
 *
 * - ホバー: 500ms 後。キーボードフォーカス（`:focus-visible`）: 即時
 * - 離れる・blur・Esc・押下・アンカーの破棄で消す（`destroy` が必ず body 側の要素を消す）
 * - 要素は `aria-hidden="true"`。名前は `aria-label` が持つので読み上げを二重にしない
 */
const HOVER_DELAY_MS = 500;
const GAP = 6;
const EDGE = 4;

export function tooltip(
  node: HTMLElement,
  text: string,
): { update(text: string): void; destroy(): void } {
  let current = text;
  let el: HTMLElement | null = null;
  let timer: ReturnType<typeof setTimeout> | undefined;

  function place(tip: HTMLElement) {
    const a = node.getBoundingClientRect();
    const t = tip.getBoundingClientRect();
    const below = a.bottom + GAP;
    const top = below + t.height + EDGE <= window.innerHeight ? below : a.top - GAP - t.height;
    const centered = a.left + a.width / 2 - t.width / 2;
    const left = Math.max(EDGE, Math.min(centered, window.innerWidth - t.width - EDGE));
    tip.style.top = `${Math.max(EDGE, top)}px`;
    tip.style.left = `${left}px`;
  }

  function show() {
    clearTimeout(timer);
    if (el || !current) return;
    const tip = document.createElement("div");
    tip.setAttribute("data-tooltip", "");
    tip.setAttribute("aria-hidden", "true");
    tip.textContent = current;
    tip.style.cssText = [
      "position: fixed",
      "z-index: 1000",
      "pointer-events: none",
      "max-width: 280px",
      "padding: var(--space-1) var(--space-2)",
      "border-radius: var(--shape-segment-inner)",
      "background: var(--md-sys-color-inverse-surface)",
      "color: var(--md-sys-color-inverse-on-surface)",
      "font: var(--md-sys-typescale-body-sm)",
      "white-space: normal",
      "overflow-wrap: anywhere",
    ].join(";");
    document.body.appendChild(tip);
    el = tip;
    place(tip);
  }

  function hide() {
    clearTimeout(timer);
    el?.remove();
    el = null;
  }

  const onEnter = () => {
    clearTimeout(timer);
    timer = setTimeout(show, HOVER_DELAY_MS);
  };
  const onFocus = () => {
    if (node.matches(":focus-visible")) show();
  };
  const onKey = (e: KeyboardEvent) => {
    if (e.key === "Escape") hide();
  };

  node.addEventListener("mouseenter", onEnter);
  node.addEventListener("mouseleave", hide);
  node.addEventListener("focus", onFocus);
  node.addEventListener("blur", hide);
  node.addEventListener("keydown", onKey);
  node.addEventListener("pointerdown", hide);

  return {
    update(next) {
      current = next;
      if (el) el.textContent = next;
    },
    destroy() {
      hide();
      node.removeEventListener("mouseenter", onEnter);
      node.removeEventListener("mouseleave", hide);
      node.removeEventListener("focus", onFocus);
      node.removeEventListener("blur", hide);
      node.removeEventListener("keydown", onKey);
      node.removeEventListener("pointerdown", hide);
    },
  };
}
