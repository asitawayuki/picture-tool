import { describe, expect, test } from "bun:test";
import type { ExifFrameConfig } from "../types";
import { defaultFrameConfig } from "./frameDraft.svelte";
import { frameFingerprint } from "./frameValues";

// 仕様（spec §5-3）: 指紋は「保存時と同じ正規化をしたうえで、ディスク上の内容と同じか」を
// 比べるためのもの。キー順や name の前後空白では変わらず、保存される値が変われば必ず変わる

describe("frameFingerprint", () => {
  test("キーの順だけが違う設定は同じ指紋", () => {
    const a = defaultFrameConfig();
    const b = {
      custom_text: a.custom_text,
      font: {
        secondary_size: a.font.secondary_size,
        primary_size: a.font.primary_size,
        font_path: a.font.font_path,
      },
      items: Object.fromEntries(Object.entries(a.items).reverse()),
      position: a.position,
      name: a.name,
    } as ExifFrameConfig;
    expect(frameFingerprint(b)).toBe(frameFingerprint(a));
  });

  test("name の前後空白だけが違う設定は同じ指紋（保存時に trim するので）", () => {
    const a = defaultFrameConfig();
    expect(frameFingerprint({ ...a, name: `  ${a.name}\t` })).toBe(frameFingerprint(a));
  });

  // 1 つでも見落とすと、その編集が「未保存でない」に化けて F1 が戻る
  const edits: [string, (c: ExifFrameConfig) => void][] = [
    ["name", (c) => (c.name = "other")],
    ["name の途中の空白", (c) => (c.name = "de fault")],
    ["position", (c) => (c.position = "left")],
    ["items.date_taken", (c) => (c.items.date_taken = true)],
    ["items.maker_logo", (c) => (c.items.maker_logo = false)],
    ["items.custom_text", (c) => (c.items.custom_text = true)],
    ["font.primary_size", (c) => (c.font.primary_size = 0.03)],
    ["font.secondary_size", (c) => (c.font.secondary_size = 0.02)],
    ["font.font_path", (c) => (c.font.font_path = "/f.ttf")],
    ["custom_text", (c) => (c.custom_text = "@me")],
  ];
  for (const [field, edit] of edits) {
    test(`${field} が違えば別の指紋`, () => {
      const base = defaultFrameConfig();
      const edited = defaultFrameConfig();
      edit(edited);
      expect(frameFingerprint(edited)).not.toBe(frameFingerprint(base));
    });
  }
});
