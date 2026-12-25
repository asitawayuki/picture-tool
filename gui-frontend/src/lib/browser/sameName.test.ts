import { expect, test } from "bun:test";
import { sameNameCount } from "./sameName";

test("拡張子だけが違う写真を組で数える", () => {
  expect(sameNameCount(["a.jxl", "a.jpg", "b.jpg", "c.jxl", "c.jpg", "c.png"])).toBe(2);
});

test("名前が違えば数えない", () => {
  expect(sameNameCount([])).toBe(0);
  // 名前の途中の点は拡張子ではない
  expect(sameNameCount(["a.1.jpg", "a.2.jpg", "a.jpg"])).toBe(0);
});
