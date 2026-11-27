import type { IconName } from "../ui/icons";

export type AppMode = "convert" | "metadata" | "frame" | "sort";

/**
 * トップバーのモードのタブ（spec §3-5）。
 *
 * ラベルは日本語。「メタデータ」ではなく「情報」にしてあるのは、タブを短く保って
 * 1100px 幅でもテーマ・開閉ボタンと並んで潰れないようにするため。
 * タブの数や文字数を変えたら e2e の `topbar labels are not squashed` を見直すこと。
 */
export const MODES: { value: AppMode; label: string; icon: IconName }[] = [
  { value: "convert", label: "変換", icon: "convert" },
  { value: "metadata", label: "情報", icon: "info" },
  { value: "frame", label: "フレーム", icon: "frame" },
  { value: "sort", label: "振り分け", icon: "sort" },
];

/**
 * 右パネルを畳めるモード。フレーム・振り分けは右パネルに操作（保存・登録の変更）が
 * あり、畳んだ状態を持ち越すと戻せなくなるので、保存値に関わらず常に出す。
 */
export function canCollapseRight(mode: AppMode): boolean {
  return mode === "convert" || mode === "metadata";
}
