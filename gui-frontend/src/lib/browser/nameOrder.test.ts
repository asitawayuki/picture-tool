import { expect, test } from "bun:test";
import sorted from "../../../../core/tests/fixtures/name_order.json";
import { compareNames } from "./nameOrder";

// 見本は Rust のテスト（core/src/name_order.rs）と同じもの。並べ終えた形で書いてある
test("見本のどの 2 つを取っても、前にあるほうが小さい", () => {
  expect(sorted.length).toBeGreaterThan(20);
  sorted.forEach((a, i) => {
    sorted.forEach((b, j) => {
      expect([a, b, Math.sign(compareNames(a, b))]).toEqual([a, b, Math.sign(i - j)]);
    });
  });
});
