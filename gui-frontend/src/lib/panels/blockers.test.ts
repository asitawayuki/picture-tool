import { describe, expect, test } from "bun:test";
import type { KeepReason, SortItem, SortPlan } from "../types";
import {
  BLOCKER_ACTION_LABELS,
  convertBlocker,
  frameBlocker,
  metadataBlocker,
  sortBlocker,
} from "./blockers";

// 期待値は spec §4-1 の表の文言をそのまま書く

const convertReady = { processing: false, sorting: false, selectedCount: 3, outputFolder: "/out" };

describe("convertBlocker（変換「N 枚を変換」）", () => {
  test("すべて揃えば押せる", () => expect(convertBlocker(convertReady)).toBeNull());
  test("実行中は押せないが理由の行は出さない", () =>
    expect(convertBlocker({ ...convertReady, processing: true })).toEqual({
      message: null,
      action: null,
    }));
  test("振り分けの実行中", () =>
    expect(convertBlocker({ ...convertReady, sorting: true })).toEqual({
      message: "振り分けの実行中は変換できません",
      action: null,
    }));
  test("写真が 0 枚", () =>
    expect(convertBlocker({ ...convertReady, selectedCount: 0 })).toEqual({
      message: "写真を選ぶと変換できます",
      action: null,
    }));
  test("出力先が未選択ならリンクを添える", () =>
    expect(convertBlocker({ ...convertReady, outputFolder: "" })).toEqual({
      message: "出力先を選ぶと変換できます",
      action: "pick-output",
    }));
  test("複数の理由では上の行が勝つ", () => {
    expect(
      convertBlocker({ processing: true, sorting: true, selectedCount: 0, outputFolder: "" })
        ?.message,
    ).toBeNull();
    expect(
      convertBlocker({ ...convertReady, sorting: true, selectedCount: 0, outputFolder: "" })
        ?.message,
    ).toBe("振り分けの実行中は変換できません");
    expect(convertBlocker({ ...convertReady, selectedCount: 0, outputFolder: "" })?.message).toBe(
      "写真を選ぶと変換できます",
    );
  });
});

const metaReady = {
  editable: true,
  canWrite: true,
  saving: false,
  dirty: true,
  loading: false,
  loaded: true,
  unwritable: null,
  mismatched: false,
};

describe("metadataBlocker（情報「保存」「保存して次の写真へ」）", () => {
  test("すべて揃えば押せる", () => expect(metadataBlocker(metaReady)).toBeNull());
  test("編集できない形式", () =>
    expect(metadataBlocker({ ...metaReady, editable: false })).toEqual({
      message: "この形式には書き込めません（JPEG・JPEG XL のみ）",
      action: null,
    }));
  test("書き込みが未許可ならリンクを添える", () =>
    expect(metadataBlocker({ ...metaReady, canWrite: false })).toEqual({
      message: "このフォルダーへの書き込みが未許可です",
      action: "grant",
    }));
  test("値を読めなかった写真は、変更があっても保存させない", () =>
    expect(metadataBlocker({ ...metaReady, loaded: false })).toEqual({
      message: "メタデータを読めなかったため保存できません",
      action: null,
    }));
  test("読み込み中は「読めなかった」と言わない", () =>
    expect(metadataBlocker({ ...metaReady, loaded: false, loading: true })).toEqual({
      message: null,
      action: null,
    }));
  test("保存中は押せないが理由の行は出さない", () =>
    expect(metadataBlocker({ ...metaReady, saving: true })).toEqual({
      message: null,
      action: null,
    }));
  test("変更が無いときも理由の行は出さない", () =>
    expect(metadataBlocker({ ...metaReady, dirty: false })).toEqual({
      message: null,
      action: null,
    }));
  test("値が食い違っていれば、変更が無くても保存して揃えられる", () =>
    expect(metadataBlocker({ ...metaReady, dirty: false, mismatched: true })).toBeNull());
  test("保存できないと分かっている写真は、許可を求めずに理由を出す", () =>
    expect(metadataBlocker({ ...metaReady, canWrite: false, unwritable: "理由" })).toEqual({
      message: "理由",
      action: null,
    }));
  test("編集できない形式で未許可でも形式の理由が勝つ", () =>
    expect(metadataBlocker({ ...metaReady, editable: false, canWrite: false })?.message).toBe(
      "この形式には書き込めません（JPEG・JPEG XL のみ）",
    ));
  test("未許可は保存中・変更なしより上", () =>
    expect(
      metadataBlocker({ ...metaReady, canWrite: false, saving: true, dirty: false })?.action,
    ).toBe("grant"));
  test("保存中は変更なしより上でも、どちらも理由の行は出ない", () =>
    expect(metadataBlocker({ ...metaReady, saving: true, dirty: false })?.message).toBeNull());
});

function move(): SortItem {
  return {
    jxl_name: "a.jxl",
    paired_jpeg_name: null,
    taken_at: "2026-11-23 10:00:00",
    action: { kind: "move", folder: "261123", jpeg: "paired", overwrite: false },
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
const planOf = (items: SortItem[]): SortPlan => ({
  inbox: "/i",
  root: "/r",
  items,
  orphan_jpegs: [],
});

const sortReady = {
  registered: true,
  missing: false,
  running: false,
  converting: false,
  loading: false,
  plan: planOf([move()]),
};

describe("sortBlocker（振り分け「振り分けを実行」）", () => {
  test("すべて揃えば押せる", () => expect(sortBlocker(sortReady)).toBeNull());
  test("未登録", () =>
    expect(sortBlocker({ ...sortReady, registered: false })).toEqual({
      message: "受け箱とルートを登録すると実行できます",
      action: null,
    }));
  test("登録したフォルダーが見つからないときは、未登録とは別の理由を出す", () => {
    const text = "受け箱かルートが見つかりません";
    expect(sortBlocker({ ...sortReady, missing: true })).toEqual({ message: text, action: null });
    // 計画を立てられないので plan は null。それでも理由を出す
    expect(sortBlocker({ ...sortReady, missing: true, plan: null })?.message).toBe(text);
  });
  test("変換の実行中", () =>
    expect(sortBlocker({ ...sortReady, converting: true })).toEqual({
      message: "変換の実行中は振り分けできません",
      action: null,
    }));
  test("振り分けの実行中は理由の行を出さない", () =>
    expect(sortBlocker({ ...sortReady, running: true })).toEqual({ message: null, action: null }));
  test("一覧の読み込み中・失敗（plan が null）は理由の行を出さない", () =>
    expect(sortBlocker({ ...sortReady, plan: null })).toEqual({ message: null, action: null }));
  test("一覧を読み直している間は、前の一覧が残っていても押せない", () =>
    expect(sortBlocker({ ...sortReady, loading: true })).toEqual({ message: null, action: null }));
  test("移す写真が 0 枚", () =>
    expect(sortBlocker({ ...sortReady, plan: planOf([]) })).toEqual({
      message: "振り分けられる写真がありません",
      action: null,
    }));
  test("受け箱に残すだけの行しか無いときも 0 枚として扱う", () =>
    expect(
      sortBlocker({ ...sortReady, plan: planOf([keep({ kind: "no_capture_date" })]) })?.message,
    ).toBe("振り分けられる写真がありません"));
  test("未登録は変換の実行中より上", () =>
    expect(sortBlocker({ ...sortReady, registered: false, converting: true })?.message).toBe(
      "受け箱とルートを登録すると実行できます",
    ));
  test("変換の実行中は振り分けの実行中より上", () =>
    expect(sortBlocker({ ...sortReady, converting: true, running: true })?.message).toBe(
      "変換の実行中は振り分けできません",
    ));
  test("振り分けの実行中は plan が無い・0 枚より上（理由の行なし）", () =>
    expect(sortBlocker({ ...sortReady, running: true, plan: planOf([]) })?.message).toBeNull());
});

test("リンクの文言", () => {
  expect(BLOCKER_ACTION_LABELS).toEqual({ "pick-output": "出力先を選択…", grant: "許可する…" });
});

describe("frameBlocker（フレーム「保存」）", () => {
  const ready = { saving: false, nameEmpty: false, conflict: false, dirty: true };

  test("変更があり、名前が使えれば押せる", () => expect(frameBlocker(ready)).toBeNull());
  test("保存中は押せないが理由の行は出さない", () =>
    expect(frameBlocker({ ...ready, saving: true })).toEqual({ message: null, action: null }));
  test("名前が空", () =>
    expect(frameBlocker({ ...ready, nameEmpty: true })).toEqual({
      message: "プリセット名を入力してください",
      action: null,
    }));
  test("別のプリセットと名前が同じ", () =>
    expect(frameBlocker({ ...ready, conflict: true })).toEqual({
      message: "同じ名前のプリセットが既にあります",
      action: null,
    }));
  test("変更がなければ押せないが理由の行は出さない", () =>
    expect(frameBlocker({ ...ready, dirty: false })).toEqual({ message: null, action: null }));

  test("優先順: 保存中 > 名前が空 > 衝突 > 変更なし", () => {
    const all = { saving: true, nameEmpty: true, conflict: true, dirty: false };
    expect(frameBlocker(all)?.message).toBeNull();
    expect(frameBlocker({ ...all, saving: false })?.message).toBe("プリセット名を入力してください");
    expect(frameBlocker({ ...all, saving: false, nameEmpty: false })?.message).toBe(
      "同じ名前のプリセットが既にあります",
    );
    expect(
      frameBlocker({ ...all, saving: false, nameEmpty: false, conflict: false })?.message,
    ).toBeNull();
  });
});
