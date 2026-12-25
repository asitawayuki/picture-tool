import { describe, expect, test } from "bun:test";
import { sortPlan } from "../dto.contract";
import type { KeepReason, SortItem, SortPlan } from "../types";
import { countByFolder, keepReasonLabel, listSummary, summarize } from "./sortLabels";

function move(folder: string, overwrite = false): SortItem {
  return {
    jxl_name: `${folder}-${Math.random()}.jxl`,
    paired_jpeg_name: null,
    taken_at: "2026-11-23 10:00:00",
    action: { kind: "move", folder, jpeg: "paired", overwrite },
    stale_pair: false,
    drops_metadata: false,
  };
}

function keep(reason: KeepReason): SortItem {
  return {
    jxl_name: "k.jxl",
    paired_jpeg_name: null,
    taken_at: null,
    action: { kind: "keep", reason },
    stale_pair: false,
    drops_metadata: false,
  };
}

function planOf(items: SortItem[]): SortPlan {
  return { inbox: "/i", root: "/r", items, orphan_jpegs: [] };
}

describe("summarize（右パネルの要約: {photos} 枚 → {folders} フォルダー / うち上書き / 受け箱に残る）", () => {
  test("同じ行き先へ移す写真は、フォルダー数では 1 つと数える", () => {
    const s = summarize(planOf([move("261123"), move("261123"), move("261123"), move("261124")]));
    expect(s.photos).toBe(4);
    expect(s.folders).toBe(2);
  });

  test("残す写真は枚数に入れず、残る枚数として別に数える", () => {
    const s = summarize(
      planOf([
        move("261123"),
        keep({ kind: "no_capture_date" }),
        keep({ kind: "hdr_without_pair" }),
      ]),
    );
    expect(s.photos).toBe(1);
    expect(s.folders).toBe(1);
    expect(s.kept).toBe(2);
  });

  test("上書きは移す写真のうち overwrite のものだけを数える", () => {
    const s = summarize(planOf([move("261123", true), move("261123"), move("261124", true)]));
    expect(s.overwrites).toBe(2);
  });

  test("空の計画は全部 0", () => {
    expect(summarize(planOf([]))).toEqual({ photos: 0, folders: 0, overwrites: 0, kept: 0 });
  });
});

test("countByFolder は日付ごとの枚数を日付の順に返す", () => {
  const photo = (folder: string) => ({
    jxl_name: "a.jxl",
    folder,
    jpeg: "paired" as const,
    overwrote: false,
    warnings: [],
  });
  expect(countByFolder([photo("261124"), photo("261123"), photo("261124")])).toEqual([
    { folder: "261123", count: 1 },
    { folder: "261124", count: 2 },
  ]);
  expect(countByFolder([])).toEqual([]);
});

describe("listSummary（一覧の上の要約: N 件 · 移す a · 残す b · 上書き c）", () => {
  test("移す 3（うち上書き 1）・残す 2 の計画は total 5・move 3・keep 2・overwrite 1", () => {
    const plan = planOf([
      move("261123"),
      move("261123", true),
      move("261124"),
      keep({ kind: "no_capture_date" }),
      keep({ kind: "unreadable", message: "x" }),
    ]);
    expect(listSummary(plan)).toEqual({ total: 5, move: 3, keep: 2, overwrite: 1 });
  });

  test("全部残す計画は move 0・overwrite 0", () => {
    const plan = planOf([keep({ kind: "hdr_without_pair" }), keep({ kind: "no_capture_date" })]);
    expect(listSummary(plan)).toEqual({ total: 2, move: 0, keep: 2, overwrite: 0 });
  });
});

describe("keepReasonLabel（受け箱に残す理由の文言）", () => {
  // 期待値は spec §8 とタスクの文言表から。契約の fixture が全 9 種を含むので、
  // 理由が増えたとき（型は網羅を強制するが、文言の欠けは強制しない）ここで気づく
  const EXPECTED: Record<KeepReason["kind"], string> = {
    no_capture_date: "撮影日時が読めない",
    unreadable: "読めない: Failed to read Exif",
    ambiguous_pair: "同じ名前の JPEG が複数ある",
    hdr_without_pair: "HDR で対の JPEG が無い",
    name_collision: "名前が衝突",
    overwrite_not_approved: "上書きを承認していない",
    trash_unavailable: "ゴミ箱へ送れない",
    changed_after_plan: "振り分けの間に、ほかのアプリが書き直した（もう一度実行すると移せます）",
    failed: "失敗: 書き込めませんでした",
  };

  const reasons = sortPlan.items.flatMap((i) =>
    i.action.kind === "keep" ? [i.action.reason] : [],
  );

  test("契約の fixture は全ての理由を含んでいる（前提）", () => {
    expect(new Set<string>(reasons.map((r) => r.kind))).toEqual(
      new Set<string>(Object.keys(EXPECTED)),
    );
  });

  for (const kind of Object.keys(EXPECTED) as KeepReason["kind"][]) {
    test(`${kind} の文言`, () => {
      const reason = reasons.find((r) => r.kind === kind)!;
      expect(keepReasonLabel(reason)).toBe(EXPECTED[kind]);
    });
  }
});
