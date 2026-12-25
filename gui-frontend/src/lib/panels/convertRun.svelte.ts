import { listen } from "@tauri-apps/api/event";
import type { UnlistenFn } from "@tauri-apps/api/event";
import {
  cancelProcessing,
  loadConvertSettings,
  openOutputFolder,
  pickOutputFolder,
  processImages,
  saveConvertOptions,
} from "../api";
import { describeError, toast } from "../toasts.svelte";
import type {
  ConvertOptions,
  ExifFrameConfig,
  ImageEntry,
  ProcessBatchResponse,
  ProcessingConfig,
  ProgressPayload,
} from "../types";
import type { createPresetStore } from "./presets.svelte";

export interface ConvertResult {
  /** 変換を依頼した画像。キャンセル分は results にも failures にも現れない */
  requested: ImageEntry[];
  response: ProcessBatchResponse;
  /** 利用者がキャンセルした場合、未処理分は「失敗」ではないので区別する */
  cancelled: boolean;
  outputFolder: string;
  /** 元ファイルの削除を頼んだか（頼んだときだけ、消した枚数を出す） */
  deleteRequested: boolean;
}

/** 設定を変えてから保存するまでの間（ms）。スライダーのドラッグ中に書き続けない */
const SAVE_DELAY = 300;

/**
 * 変換モードの設定と実行。
 *
 * 設定（出力先・変換設定・Exif フレームの有無）まで持たせてあるのは、
 * それらを使うのが「変換の実行」だけであり、App.svelte に置くと
 * spec §3-5 の「4 状態とパネルの差し替えだけ」が崩れるため。
 * 選択（どの写真を変換するか）は App が持ち、run の引数で渡す。
 *
 * 設定は次の起動でも使う。**「元ファイルを削除」だけは覚えず、毎回オフで始める**
 */
export function createConvertRun(presets: ReturnType<typeof createPresetStore>) {
  let processing = $state(false);
  let progress = $state<ProgressPayload | null>(null);
  let result = $state<ConvertResult | null>(null);
  let cancelRequested = false;

  let outputFolder = $state("");
  const config = $state<ProcessingConfig>({
    mode: "crop",
    bg_color: "white",
    quality: 90,
    max_size_mb: 8,
    delete_originals: false,
    max_width: null,
  });
  let exifFrameEnabled = $state(false);

  /** 保存してある設定。null の間（復元の前・読めなかったとき）は保存しない ── 初期値で上書きするため */
  let savedOptions = $state.raw<string | null>(null);
  const currentOptions = $derived<ConvertOptions>({
    mode: config.mode,
    bg_color: config.bg_color,
    quality: config.quality,
    max_size_mb: config.max_size_mb,
    max_width: config.max_width,
    exif_frame: exifFrameEnabled,
    preset: presets.selectedName,
  });

  $effect(() => {
    const options = currentOptions;
    const next = JSON.stringify(options);
    if (savedOptions === null || savedOptions === next) return;
    const timer = setTimeout(() => {
      savedOptions = next;
      saveConvertOptions(options).catch((e) => {
        toast.error(`変換の設定を保存できませんでした: ${describeError(e)}`);
      });
    }, SAVE_DELAY);
    return () => clearTimeout(timer);
  });

  /** 確認待ちの依頼。元ファイル削除が有効なときだけ埋まる */
  let pending = $state<{
    requested: ImageEntry[];
    exifFrameConfig: ExifFrameConfig | null;
  } | null>(null);

  async function start(
    requested: ImageEntry[],
    exifFrameConfig: ExifFrameConfig | null,
  ): Promise<void> {
    if (processing || requested.length === 0 || outputFolder === "") return;

    processing = true;
    cancelRequested = false;
    progress = { current: 0, total: requested.length, file_name: "" };

    try {
      const files = requested.map((img) => img.path);
      const folder = outputFolder;
      const deleteRequested = config.delete_originals;
      const response = await processImages(files, folder, config, exifFrameConfig);
      result = {
        requested,
        response,
        cancelled: cancelRequested,
        outputFolder: folder,
        deleteRequested,
      };
    } catch (e) {
      toast.error(`変換に失敗しました: ${describeError(e)}`);
    } finally {
      processing = false;
      progress = null;
    }
  }

  return {
    get processing() {
      return processing;
    },
    get config() {
      return config;
    },
    get outputFolder() {
      return outputFolder;
    },
    get exifFrameEnabled() {
      return exifFrameEnabled;
    },
    set exifFrameEnabled(next: boolean) {
      exifFrameEnabled = next;
    },
    /** 元ファイル削除の確認待ちなら、その対象枚数。待っていなければ null */
    get confirming(): number | null {
      return pending === null ? null : pending.requested.length;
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

      listen<ProgressPayload>("processing-progress", (event) => {
        // イベントは invoke の応答とは別の経路で届く。変換が終わった後に届いた分を
        // 受けると、閉じられない進捗ダイアログが残る
        if (processing) progress = event.payload;
      })
        .then((fn) => {
          if (disposed) fn();
          else unlisten = fn;
        })
        .catch((e) => {
          toast.error(`変換の進捗の購読に失敗しました: ${describeError(e)}`);
        });

      return () => {
        disposed = true;
        unlisten?.();
      };
    },

    /** 前回の設定を戻す。プリセットの一覧を読む前に呼ぶ（無い名前は一覧の側が既定へ落とす） */
    async restore(): Promise<void> {
      const initial = JSON.stringify(currentOptions);
      try {
        const { output_folder, options } = await loadConvertSettings();
        // 応答を待つ間（出力先が応答しないドライブにあるときなど）に利用者が変えたものは、上書きしない
        if (outputFolder === "") outputFolder = output_folder ?? "";
        if (JSON.stringify(currentOptions) !== initial) {
          savedOptions = JSON.stringify(options);
          return;
        }
        const { exif_frame, preset, ...rest } = options;
        Object.assign(config, rest);
        exifFrameEnabled = exif_frame;
        presets.selectedName = preset;
        savedOptions = JSON.stringify(currentOptions);
      } catch (e) {
        toast.error(`変換の設定を読み込めませんでした: ${describeError(e)}`);
      }
    },

    /** 直前の変換の出力先を開く */
    async openOutput(): Promise<void> {
      try {
        await openOutputFolder();
      } catch (e) {
        toast.error(`出力先を開けませんでした: ${describeError(e)}`);
      }
    },

    /** 出力先を選ぶ。ダイアログは Rust 側が開く（S6-H8） */
    async pickOutput(startFrom?: string): Promise<void> {
      try {
        // ここで選ばれたフォルダーだけがバックエンドの書き込み許可対象になる
        const selected = await pickOutputFolder(startFrom || undefined);
        if (selected) outputFolder = selected;
      } catch (e) {
        toast.error(`出力先の選択に失敗しました: ${describeError(e)}`);
      }
    },

    /**
     * 変換を依頼する。Exif フレームは pad モードで有効にしたときだけ適用する。
     * 元ファイルの一括削除は取り消せないため、その場合だけ確認を挟む。
     */
    request(requested: ImageEntry[], preset: ExifFrameConfig | null): void {
      const wantsFrame = config.mode === "pad" && exifFrameEnabled;
      // 黙ってフレームなしで変換しない。元を消す設定なら、作り直すこともできなくなる
      if (wantsFrame && preset === null) {
        toast.error("フレームのプリセットを読み込めていないため、変換を始めませんでした。");
        return;
      }
      const exifFrameConfig = wantsFrame ? preset : null;
      if (config.delete_originals) {
        pending = { requested, exifFrameConfig };
        return;
      }
      void start(requested, exifFrameConfig);
    },

    /** 確認ダイアログの「削除して変換」 */
    confirm(): void {
      const next = pending;
      pending = null;
      if (next) void start(next.requested, next.exifFrameConfig);
    },

    /** 確認ダイアログの「キャンセル」 */
    dismissConfirm(): void {
      pending = null;
    },

    async cancel(): Promise<void> {
      try {
        cancelRequested = true;
        await cancelProcessing();
      } catch (e) {
        toast.error(`キャンセルに失敗しました: ${describeError(e)}`);
      }
    },

    dismissResult() {
      result = null;
    },
  };
}
