/**
 * 1 枚表示の送り先と位置（spec §2-1。D-10）。UI を起動せずに検査できるよう純関数にしてある。
 *
 * 1 枚表示は、絞り込みから外れた写真も出し続ける（「未評価だけ」で★を付けて保存すると、
 * 保存した写真自身が外れるため）。外れた写真からの ← → は、並び順の中で隣の絞り込み内の
 * 写真へ進む。**並び順を決めるのは `gridFilter.ts` の `sortImages` だけ**なので、ここは
 * それを呼ぶだけで、順序の規則を持たない
 */
import { sortImages, type GridSort } from "./gridFilter";
import type { ImageEntry } from "../types";

/** spec §2-1: visible の並びで隣。current が visible に無ければ sortImages(all, sort) の中で current より後ろ（前）にある最初の visible の写真 */
export function neighborPath(
  all: readonly ImageEntry[],
  visible: readonly ImageEntry[],
  sort: GridSort,
  current: string,
  direction: 1 | -1,
): string | null {
  const index = visible.findIndex((image) => image.path === current);
  if (index >= 0) return visible[index + direction]?.path ?? null;

  const ordered = sortImages(all, sort);
  const from = ordered.findIndex((image) => image.path === current);
  if (from < 0) return null;
  const shown = new Set(visible.map((image) => image.path));
  for (let i = from + direction; i >= 0 && i < ordered.length; i += direction) {
    if (shown.has(ordered[i].path)) return ordered[i].path;
  }
  return null;
}

/** 「n / N」。current が visible に無ければ null（＝「絞り込みの外」） */
export function loupePosition(
  visible: readonly ImageEntry[],
  current: string,
): { index: number; total: number } | null {
  const index = visible.findIndex((image) => image.path === current);
  return index < 0 ? null : { index, total: visible.length };
}
