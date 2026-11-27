/** 右パネルを畳めるのは変換と情報だけ。フレーム・振り分けは畳むと操作が消える（AppShell の doc） */
import { describe, expect, test } from "bun:test";
import { canCollapseRight, MODES } from "./modes";

describe("canCollapseRight", () => {
  test("convert / metadata だけ true", () => {
    expect(canCollapseRight("convert")).toBe(true);
    expect(canCollapseRight("metadata")).toBe(true);
    expect(canCollapseRight("frame")).toBe(false);
    expect(canCollapseRight("sort")).toBe(false);
  });

  test("4 モードが揃っている（真理値表の前提）", () => {
    expect(MODES.map((m) => m.value).sort()).toEqual(["convert", "frame", "metadata", "sort"]);
  });
});
