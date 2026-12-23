import { listen } from "@tauri-apps/api/event";
import type { UnlistenFn } from "@tauri-apps/api/event";
import {
  cancelSort,
  loadSortSettings,
  pickSortFolder,
  previewSort,
  runSort,
  saveSortOptions,
} from "../api";
import { describeError, toast } from "../toasts.svelte";
import type { ProgressPayload, SortFolder, SortPlan, SortReport, SortSettings } from "../types";
import { sortBlocker } from "../panels/blockers";
import { summarize } from "./sortLabels";

/**
 * 振り分けモードの設定・一覧・実行。
 *
 * 受け箱とルートは Rust が持つ（このストアは表示のために写しを持つだけ）。
 * 一覧は「開いたとき・設定を変えたとき・実行の後・読み直すボタン」で
 * `preview_sort` を呼び直す（spec §8）。
 */
export function createSortRun() {
  let settings = $state<SortSettings | null>(null);
  let plan = $state<SortPlan | null>(null);
  let planError = $state<string | null>(null);
  let loading = $state(false);
  let running = $state(false);
  let progress = $state<ProgressPayload | null>(null);
  let result = $state<SortReport | null>(null);

  /** 古い応答が新しい一覧を上書きしないための番号（フォルダーの連続変更・連打） */
  let refreshToken = 0;

  let registered = $derived(settings !== null && settings.inbox !== null && settings.root !== null);

  /** 実行できるか。移す写真が 1 枚も無いときは押させない。変換の実行中は
   *  このストアが知らないので `converting: false` で数え、App が上乗せして止める */
  let canRun = $derived(
    sortBlocker({ registered, running, converting: false, loading, plan }) === null,
  );

  async function refresh(): Promise<void> {
    const token = ++refreshToken;
    if (!registered) {
      plan = null;
      planError = null;
      loading = false;
      return;
    }
    loading = true;
    try {
      const next = await previewSort();
      if (token !== refreshToken) return;
      plan = next;
      planError = null;
    } catch (e) {
      if (token !== refreshToken) return;
      plan = null;
      planError = describeError(e);
    } finally {
      if (token === refreshToken) loading = false;
    }
  }

  /** 設定を読み書きしている間も、出ている一覧は古い。待っている応答を捨てて読み込み中にする */
  function beginLoading() {
    refreshToken++;
    loading = true;
  }

  /** モードを開いたとき。保存済みの登録を読み、一覧を出す */
  async function load(): Promise<void> {
    beginLoading();
    try {
      settings = await loadSortSettings();
    } catch (e) {
      loading = false;
      toast.error(`振り分けの設定を読めませんでした: ${describeError(e)}`);
      return;
    }
    await refresh();
  }

  return {
    get settings() {
      return settings;
    },
    get plan() {
      return plan;
    },
    get planError() {
      return planError;
    },
    get loading() {
      return loading;
    },
    get registered() {
      return registered;
    },
    get running() {
      return running;
    },
    get progress() {
      return progress;
    },
    get result() {
      return result;
    },

    /** onMount の返り値にそのまま渡せるクリーンアップを返す */
    subscribeProgress(): () => void {
      let unlisten: UnlistenFn | null = null;
      let disposed = false;
      listen<ProgressPayload>("sort-progress", (event) => {
        // 実行が終わった後に届いた分を受けると、閉じられない進捗ダイアログが残る
        if (running) progress = event.payload;
      })
        .then((fn) => {
          if (disposed) fn();
          else unlisten = fn;
        })
        .catch((e) => {
          toast.error(`振り分けの進捗の購読に失敗しました: ${describeError(e)}`);
        });
      return () => {
        disposed = true;
        unlisten?.();
      };
    },

    load,

    async pickFolder(target: SortFolder): Promise<void> {
      try {
        const next = await pickSortFolder(target);
        if (next === null) return;
        settings = next;
      } catch (e) {
        toast.error(`フォルダーの登録に失敗しました: ${describeError(e)}`);
        return;
      }
      await refresh();
    },

    /** 区切り時刻と品質を保存する。スライダーは離したときに呼ぶ */
    async saveOptions(): Promise<void> {
      if (settings === null) return;
      beginLoading();
      try {
        settings = await saveSortOptions(settings.cutoff_hour, settings.quality);
      } catch (e) {
        toast.error(`設定を保存できませんでした: ${describeError(e)}`);
        // 保存されていない値を画面に残さない
        await load();
        return;
      }
      await refresh();
    },

    refresh,

    async run(): Promise<void> {
      if (running || !canRun) return;
      running = true;
      progress = { current: 0, total: plan ? summarize(plan).photos : 0, file_name: "" };
      try {
        const report = await runSort();
        if (report === null) {
          // 利用者が OS の確認で上書きを断った。何も動いていないので一覧もそのまま
          toast.warning("上書きをやめました");
          return;
        }
        result = report;
      } catch (e) {
        toast.error(`振り分けに失敗しました: ${describeError(e)}`);
      } finally {
        running = false;
        progress = null;
      }
      await refresh();
    },

    async cancel(): Promise<void> {
      try {
        await cancelSort();
      } catch (e) {
        toast.error(`キャンセルに失敗しました: ${describeError(e)}`);
      }
    },

    dismissResult() {
      result = null;
    },
  };
}
