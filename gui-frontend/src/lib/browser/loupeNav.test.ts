/**
 * 1 枚表示の送り先（spec §2-1）。
 *
 * - `visibleImages` の中なら並びの隣
 * - 今の写真が絞り込みの外なら、`sortImages(images, gridSort)` の並びで今の写真より
 *   後ろ（← なら前）にある最初の絞り込み内の写真。無ければ進まない
 *
 * 並び順そのものは `gridFilter.ts` の `sortImages` が決める（ここでは検査しない）。
 * 期待値は具体的なパスで書き、並べ替えの式を写さない
 */
import { describe, expect, test } from "bun:test";
import type { ImageEntry } from "../types";
import { loupePosition, neighborPath } from "./loupeNav";
import type { GridSort } from "./gridFilter";

function image(name: string): ImageEntry {
  return {
    name,
    path: `/photos/${name}`,
    width: 4000,
    height: 3000,
    size_bytes: 4_500_000,
    modified_ms: null,
    created_ms: null,
    rating: null,
  };
}

const a = image("a.jpg");
const b = image("b.jpg");
const c = image("c.jpg");
const d = image("d.jpg");
const BY_NAME: GridSort = { key: "name", desc: false };
const BY_NAME_DESC: GridSort = { key: "name", desc: true };

describe("neighborPath: 絞り込みの中", () => {
  test("隣へ進む", () => {
    expect(neighborPath([a, b, c], [a, b, c], BY_NAME, b.path, 1)).toBe(c.path);
    expect(neighborPath([a, b, c], [a, b, c], BY_NAME, b.path, -1)).toBe(a.path);
  });

  test("端では進まない", () => {
    expect(neighborPath([a, b, c], [a, b, c], BY_NAME, c.path, 1)).toBeNull();
    expect(neighborPath([a, b, c], [a, b, c], BY_NAME, a.path, -1)).toBeNull();
  });

  test("並びは visible の順で決まる（all の順ではない）", () => {
    // visible が降順に並んでいれば、→ は名前の前の写真へ
    expect(neighborPath([a, b, c], [c, b, a], BY_NAME_DESC, b.path, 1)).toBe(a.path);
  });
});

describe("neighborPath: 絞り込みの外", () => {
  test("並びの後ろ（前）にある最初の絞り込み内の写真へ", () => {
    const all = [a, b, c, d];
    const visible = [a, d];
    expect(neighborPath(all, visible, BY_NAME, b.path, 1)).toBe(d.path);
    expect(neighborPath(all, visible, BY_NAME, b.path, -1)).toBe(a.path);
    expect(neighborPath(all, visible, BY_NAME, c.path, 1)).toBe(d.path);
    expect(neighborPath(all, visible, BY_NAME, c.path, -1)).toBe(a.path);
  });

  test("後ろに絞り込み内の写真が無ければ進まない", () => {
    expect(neighborPath([a, b], [a], BY_NAME, b.path, 1)).toBeNull();
    expect(neighborPath([a, b], [a], BY_NAME, b.path, -1)).toBe(a.path);
  });

  test("降順では「後ろ」は降順の並びの後ろ", () => {
    // 降順の並びは c, b, a。b の後ろは a、前は c（c は絞り込みの外）
    expect(neighborPath([a, b, c], [a], BY_NAME_DESC, b.path, 1)).toBe(a.path);
    expect(neighborPath([a, b, c], [a], BY_NAME_DESC, b.path, -1)).toBeNull();
  });

  test("all の配列順ではなく並び順で辿る", () => {
    // all が名前順でない順で届いても、並び（名前順 a, b, c, d）で辿る
    expect(neighborPath([d, b, c, a], [a, d], BY_NAME, b.path, 1)).toBe(d.path);
    expect(neighborPath([d, b, c, a], [a, d], BY_NAME, b.path, -1)).toBe(a.path);
  });

  test("current がどこにも無ければ進まない", () => {
    expect(neighborPath([a, b], [a, b], BY_NAME, "/photos/zzz.jpg", 1)).toBeNull();
  });
});

describe("loupePosition", () => {
  test("絞り込みの中なら 0 始まりの index と総数", () => {
    expect(loupePosition([a, b, c], b.path)).toEqual({ index: 1, total: 3 });
    expect(loupePosition([a, b, c], a.path)).toEqual({ index: 0, total: 3 });
  });

  test("絞り込みの外なら null", () => {
    expect(loupePosition([a, c], b.path)).toBeNull();
  });
});
