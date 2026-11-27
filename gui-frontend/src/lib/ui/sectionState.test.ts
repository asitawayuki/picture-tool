import { describe, expect, test } from "bun:test";
import { SECTION_DEFAULT_OPEN, parseSectionOpen, sectionStorageKey } from "./sectionState";

describe("見出しの開閉の保存値", () => {
  test("保存値が無ければ既定に従う", () => {
    expect(parseSectionOpen(null, true)).toBe(true);
    expect(parseSectionOpen(null, false)).toBe(false);
  });
  test("明示した値は既定に勝つ", () => {
    expect(parseSectionOpen("false", true)).toBe(false);
    expect(parseSectionOpen("true", false)).toBe(true);
  });
  test("壊れた値は既定へ落とす", () => {
    for (const raw of ["", "1", "TRUE", "{}", "null"]) {
      expect(parseSectionOpen(raw, true)).toBe(true);
      expect(parseSectionOpen(raw, false)).toBe(false);
    }
  });
  test("既定で閉じるのは撮影情報・フォント・カスタムテキストだけ（spec §1-3）", () => {
    const closed = Object.entries(SECTION_DEFAULT_OPEN)
      .filter(([, open]) => !open)
      .map(([id]) => id)
      .sort();
    expect(closed).toEqual(["frame.customText", "frame.font", "metadata.exif"]);
  });
  test("見出しごとに別のキーになる", () => {
    expect(sectionStorageKey("metadata.exif")).not.toBe(sectionStorageKey("frame.font"));
  });
});

test("保存キーは picture-tool.section.<id>.open.v1（D-8）", () => {
  expect(sectionStorageKey("convert.mode")).toBe("picture-tool.section.convert.mode.open.v1");
});
