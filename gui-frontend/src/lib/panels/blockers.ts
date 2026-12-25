import type { SortPlan } from "../types";
import { summarize } from "../sort/sortLabels";

/**
 * 主ボタンが押せない理由（spec §4-1 の表）。
 *
 * 「押せるか」はこの関数の戻り値が `null` かどうかで決める。無効化と理由の表示を
 * 別の式で書くと、片方だけ直ったときに「理由は出ないのに押せない」が起きる（D-3）。
 * 条件は表の優先順に並べてある。上の行が勝つ。
 */

export type BlockerAction = "pick-output" | "grant";

/** 押せない理由。message が null の行は「無効だが理由の行は出さない」 */
export interface Blocker {
  message: string | null;
  action: BlockerAction | null;
}

export const BLOCKER_ACTION_LABELS: Record<BlockerAction, string> = {
  "pick-output": "出力先を選択…",
  grant: "許可する…",
};

const silent: Blocker = { message: null, action: null };
const say = (message: string, action: BlockerAction | null = null): Blocker => ({
  message,
  action,
});

export function convertBlocker(s: {
  processing: boolean;
  sorting: boolean;
  selectedCount: number;
  outputFolder: string;
}): Blocker | null {
  if (s.processing) return silent;
  if (s.sorting) return say("振り分けの実行中は変換できません");
  if (s.selectedCount === 0) return say("写真を選ぶと変換できます");
  if (s.outputFolder === "") return say("出力先を選ぶと変換できます", "pick-output");
  return null;
}

export function metadataBlocker(s: {
  editable: boolean;
  canWrite: boolean;
  loading: boolean;
  /** いまの写真の値を読めたか */
  loaded: boolean;
  /** 保存しても必ず失敗する理由（Rust の `MetadataRead.unwritable`） */
  unwritable: string | null;
  saving: boolean;
  dirty: boolean;
  /** 箇所ごとの値が食い違っている。変更が無くても、保存すれば揃う */
  mismatched: boolean;
}): Blocker | null {
  if (!s.editable) return say("この形式には書き込めません（JPEG・JPEG XL のみ）");
  // 許可しても保存できないので、許可を求めるより先に言う
  if (s.unwritable !== null) return say(s.unwritable);
  if (!s.canWrite) return say("このフォルダーへの書き込みが未許可です", "grant");
  if (s.saving || s.loading) return silent;
  if (!s.loaded) return say("メタデータを読めなかったため保存できません");
  if (!s.dirty && !s.mismatched) return silent;
  return null;
}

export function sortBlocker(s: {
  registered: boolean;
  /** 登録はあるが、受け箱かルートが今は見つからない */
  missing: boolean;
  running: boolean;
  converting: boolean;
  /** 一覧を読み直している。出ている一覧は古く、実行すると別の行き先になりうる */
  loading: boolean;
  plan: SortPlan | null;
}): Blocker | null {
  if (!s.registered) return say("受け箱とルートを登録すると実行できます");
  if (s.missing) return say("受け箱かルートが見つかりません");
  if (s.converting) return say("変換の実行中は振り分けできません");
  if (s.running) return silent;
  // 一覧の読み込み中・失敗は、一覧の側に出ている
  if (s.loading || s.plan === null) return silent;
  if (summarize(s.plan).photos === 0) return say("振り分けられる写真がありません");
  return null;
}

/**
 * フレームの「保存」。理由の行を出すのは「保存できない状態」だけで、
 * 保存中・変更なしは無効でも行を出さない。
 */
export function frameBlocker(s: {
  saving: boolean;
  nameEmpty: boolean;
  conflict: boolean;
  dirty: boolean;
}): Blocker | null {
  if (s.saving) return silent;
  if (s.nameEmpty) return say("プリセット名を入力してください");
  if (s.conflict) return say("同じ名前のプリセットが既にあります");
  if (!s.dirty) return silent;
  return null;
}
