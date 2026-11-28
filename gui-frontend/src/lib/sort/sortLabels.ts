import type { KeepReason, SortPlan } from "../types";

/**
 * 受け箱に残す理由の文言（一覧の「状態」と結果ダイアログで使う）。
 *
 * `switch` に既定値を置かない。`KeepReason` に種類が増えたとき、
 * ここが戻り値の型エラーで落ちて、文言の付け忘れが型検査で見つかる。
 */
export function keepReasonLabel(reason: KeepReason): string {
  switch (reason.kind) {
    case "no_capture_date":
      return "撮影日時が読めない";
    case "unreadable":
      return `読めない: ${reason.message}`;
    case "ambiguous_pair":
      return "同じ名前の JPEG が複数ある";
    case "hdr_without_pair":
      return "HDR で対の JPEG が無い";
    case "name_collision":
      return "名前が衝突";
    case "overwrite_not_approved":
      return "上書きを承認していない";
    case "trash_unavailable":
      return "ゴミ箱へ送れない";
    case "failed":
      return `失敗: ${reason.message}`;
  }
}

export interface SortSummary {
  /** 移す写真の枚数（受け箱に残すものは含めない） */
  photos: number;
  /** 移し先の日付フォルダーの数（同じ行き先は 1 つと数える） */
  folders: number;
  /** 移す写真のうち、行き先に同名の JPEG XL か JPEG があって置き換えるもの */
  overwrites: number;
  /** 受け箱に残る写真の枚数 */
  kept: number;
}

export function summarize(plan: SortPlan): SortSummary {
  const folders = new Set<string>();
  let photos = 0;
  let overwrites = 0;
  let kept = 0;
  for (const item of plan.items) {
    if (item.action.kind === "move") {
      photos += 1;
      folders.add(item.action.folder);
      if (item.action.overwrite) overwrites += 1;
    } else {
      kept += 1;
    }
  }
  return { photos, folders: folders.size, overwrites, kept };
}

export interface ListSummary {
  total: number;
  move: number;
  keep: number;
  overwrite: number;
}

/** 一覧の上の要約（`N 件 · 移す a · 残す b · 上書き c`）の数。数え方は `summarize` と同じ */
export function listSummary(plan: SortPlan): ListSummary {
  const { photos, kept, overwrites } = summarize(plan);
  return { total: plan.items.length, move: photos, keep: kept, overwrite: overwrites };
}
