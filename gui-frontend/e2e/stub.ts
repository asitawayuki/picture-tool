import type { Page } from "@playwright/test";
import * as dto from "../src/lib/dto.contract";
import type { ConvertSettings } from "../src/lib/types";

/**
 * スタブが返す応答の**形**。`dto.contract.ts`（Rust が実際に serde で吐くもの）から取る。
 *
 * ここに形を書き写すと、境界の写しが 3 つ目に増える（Rust / `types.ts` / このスタブ）。
 * そうなるとスタブだけが古い形のまま緑を出し続ける ── e2e がスタブに当たる設計である
 * 以上、それは検査の網に開いた穴になる。**形は契約から、値だけをここで差し替える。**
 */
const TEMPLATE = {
  folder: dto.folderEntry,
  image: dto.imageEntry,
  exif: dto.exifInfoFilled,
  // 帯の寸法だけは実際の既定値に戻す。契約側は f32 の丸め誤差を避けるために
  // 2 進で割り切れる値を使っており、画面には「25%」と出て実物と違って見える
  preset: {
    ...dto.exifFrameConfigWithBundledFont,
    font: {
      ...dto.exifFrameConfigWithBundledFont.font,
      primary_size: 0.025,
      secondary_size: 0.018,
    },
  },
  result: dto.processResultCompressed,
  preview: dto.previewImage,
  font: dto.fontInfoBundled,
  metadata: dto.metadataRead,
  emptyMetadata: dto.editableMetadataEmpty,
  convertSettings: dto.convertSettingsDefault,
  sortSettings: dto.sortSettings,
  sortSettingsUnregistered: dto.sortSettingsUnregistered,
  sortPlan: dto.sortPlan,
  sortReport: dto.sortReport,
};
type Template = typeof TEMPLATE;

export interface StubOptions {
  /** list_images が返す枚数 */
  imageCount?: number;
  /**
   * `render_exif_frame_preview` が返す警告。
   *
   * ここに載るのは**アセット由来**の警告（カスタム `model_map` の不備など）で、
   * spec §5-3 では「返ってくるので従来どおり toast する」側である。
   * フレーム描画由来の警告は Rust 側で捨てられるため webview には届かない。
   */
  frameWarnings?: string[];
  /**
   * `get_thumbnail` を必ず失敗させる。
   *
   * スタブが「成功しか返せない」と、エラー経路は `vite dev` に素で当てる
   * （`invoke` が全部 reject する）ときしか通らない ── つまり
   * **画面が動いている状態での失敗**が一度も検査されない。
   */
  failThumbnails?: boolean;
  /** read_image_metadata が返す食い違いの警告 */
  metadataWarnings?: string[];
  /** 保存できない写真。画像のインデックス → `read_image_metadata` が返す `unwritable` */
  unwritable?: Record<number, string>;
  /** `write_image_metadata` が返す `notices`（保存の後の知らせ） */
  saveNotices?: string[];
  /** grant_metadata_editing が「許可しない」を返す */
  denyGrant?: boolean;
  /**
   * 特定の写真の★を既定パターンから差し替える。
   * 画像のインデックス（`list_images` が返す 0 始まりの並び順）→ 評価値（1〜5）。
   *
   * 既定は `RATING_PATTERN`（★あり・なしを混ぜたもの）。
   * 「index 0 に★が付いている」のような、既定と違う条件を作るときに使う
   */
  seedRatings?: Record<number, number>;
  /**
   * `os_color_scheme` が返す起動時の OS の明暗。
   *
   * ここを差し替えられないと「システム追従で最初からダーク」が検査できない。
   * webview の `prefers-color-scheme` とは別物である（Linux では OS の設定を
   * 映さないので、Rust が portal から読んだ値をこのコマンドで渡している）。
   */
  osColorScheme?: "light" | "dark";
  /** 前回の変換の設定（`load_convert_settings` の戻り値）。既定は、まだ何も保存していない形 */
  convertSettings?: ConvertSettings;
  /** 受け箱とルートが登録済みか（既定 true）。false なら `load_sort_settings` が未登録を返す */
  sortRegistered?: boolean;
  /** `run_sort` が null を返す（利用者が OS ダイアログで上書きを断った） */
  sortRunRefused?: boolean;
  /**
   * `run_sort` を `window.__releaseHeld()` が呼ばれるまで返さない。
   * 実行中の画面（進捗・他モードのボタンの無効化）を検査するための止め具
   */
  holdSort?: boolean;
  /** `process_images` を `window.__releaseHeld()` が呼ばれるまで返さない */
  holdProcess?: boolean;
  /** `write_image_metadata` を `window.__releaseHeld()` が呼ばれるまで返さない（保存中の画面を検査する） */
  holdWrite?: boolean;
  /** `list_images` を `window.__releaseHeld()` が呼ばれるまで返さない（フォルダーの読み込み中の画面を検査する） */
  holdList?: boolean;
  /** `list_images` を必ず失敗させる（フォルダーを開けなかったときの画面の検査用） */
  failList?: boolean;
  /** 最初の `list_presets` を `window.__releaseHeld()` が呼ばれるまで返さない（一覧の読み込み前にフレームへ入る検査用） */
  holdPresets?: boolean;
  /** `save_preset` を必ず失敗させる（保存して移動の失敗経路の検査用） */
  failSavePreset?: boolean;
  /** 一覧のうち、この index の写真を PNG にする（編集できない形式の画面の検査用） */
  pngIndexes?: number[];
  /** 一覧のうち、この index の写真を JPEG XL にする（JPEG XL も編集できることの検査用） */
  jxlIndexes?: number[];
  /**
   * 計画と結果に、表示名がまったく同じ写真を 2 枚ずつ入れる。
   * 表示名は `to_string_lossy` で作るので、別の写真が同じ名前で届きうる
   */
  sortDuplicateNames?: boolean;
  /**
   * この `maxDimension` の `get_thumbnail` を `window.__releaseHeld()` が呼ばれるまで返さない。
   * 要求解像度が変わった直後（新しい解像度がまだ届かない間）の画面を検査する
   */
  holdThumbnailSizes?: number[];
}

/**
 * Tauri の IPC をスタブする。
 *
 * @tauri-apps/api の invoke は window.__TAURI_INTERNALS__.invoke へ委譲し、
 * listen は transformCallback + `plugin:event|listen` を経由する。
 * この 2 つを用意すれば webview の中の挙動をそのまま再現できる。
 */
export async function installTauriStub(page: Page, options: StubOptions = {}) {
  await page.addInitScript(
    (opts: {
      imageCount: number;
      frameWarnings: string[];
      failThumbnails: boolean;
      metadataWarnings: string[];
      unwritable: Record<number, string>;
      saveNotices: string[];
      denyGrant: boolean;
      seedRatings: Record<number, number>;
      osColorScheme: "light" | "dark";
      convertSettings: ConvertSettings;
      sortRegistered: boolean;
      sortRunRefused: boolean;
      holdSort: boolean;
      holdProcess: boolean;
      holdWrite: boolean;
      holdList: boolean;
      failList: boolean;
      holdPresets: boolean;
      failSavePreset: boolean;
      pngIndexes: number[];
      jxlIndexes: number[];
      sortDuplicateNames: boolean;
      holdThumbnailSizes: number[];
      template: Template;
    }) => {
      const {
        imageCount,
        frameWarnings,
        failThumbnails,
        metadataWarnings,
        unwritable,
        saveNotices,
        denyGrant,
        seedRatings,
        osColorScheme,
        convertSettings,
        sortRegistered,
        sortRunRefused,
        holdSort,
        holdProcess,
        holdWrite,
        holdList,
        failList,
        holdPresets,
        failSavePreset,
        pngIndexes,
        jxlIndexes,
        sortDuplicateNames,
        holdThumbnailSizes,
        template,
      } = opts;
      /** サムネイルは 24 種類だけ作って使い回す。
       *  全部同じにするとデコードが 1 回で済んでしまい、スクロール計測の
       *  負荷が実際より軽く出る。全部別にすると生成自体が計測を汚す。 */
      const POOL_SIZE = 24;
      const pool = new Map<string, string>();

      function jpegFor(index: number, size: number): string {
        const key = `${index % POOL_SIZE}:${size}`;
        const cached = pool.get(key);
        if (cached) return cached;

        const canvas = document.createElement("canvas");
        canvas.width = size;
        canvas.height = Math.round((size * 5) / 4);
        const ctx = canvas.getContext("2d")!;
        const hue = ((index % POOL_SIZE) * 360) / POOL_SIZE;
        const gradient = ctx.createLinearGradient(0, 0, canvas.width, canvas.height);
        gradient.addColorStop(0, `hsl(${hue} 70% 60%)`);
        gradient.addColorStop(1, `hsl(${(hue + 60) % 360} 70% 25%)`);
        ctx.fillStyle = gradient;
        ctx.fillRect(0, 0, canvas.width, canvas.height);
        ctx.fillStyle = "#fff";
        ctx.font = `${Math.round(size / 6)}px sans-serif`;
        ctx.fillText(String(index % POOL_SIZE), size / 8, size / 3);

        const base64 = canvas.toDataURL("image/jpeg", 0.8).split(",")[1];
        pool.set(key, base64);
        return base64;
      }

      function indexOfPath(path: string): number {
        const m = /(\d+)\.(?:jpg|png|jxl)$/.exec(path);
        return m ? Number(m[1]) : 0;
      }

      /**
       * フォルダーを開いた時点で付いている★。**`list_images` が返す。**
       *
       * ★あり・なしを混ぜ、**名前順とも更新日順とも一致しない並び**にする ──
       * 「名前で並べたまま★の条件だけを見ている」実装がすり抜けられないため。
       * **index 0 は必ず未評価**にしてある（`metadata.spec.ts` の
       * 「保存した★がグリッドのタイルにも出る」が「まだ★が付いていない」を
       * 前提条件に取っているので、そこを崩さない）。
       */
      const RATING_PATTERN: (number | null)[] = [null, 5, 3, null, 1, 4, null, 2, 5, null, 3, null];

      /** `seedRatings` の指定が勝ち、無ければ既定パターン */
      function ratingOf(index: number): number | null {
        return seedRatings[index] ?? RATING_PATTERN[index % RATING_PATTERN.length];
      }

      /**
       * Rust 側の保存時正規化を模す（前後の空白を落とす）。
       *
       * `write_image_metadata` が送られた値をそのまま echo すると、
       * 「`saved` は戻り値ではなく送った値で更新する」という退行を e2e が
       * 検出できない（送った値と返す値が常に同じになるため）。ここで
       * 実際に値を変えて返すことで、UI 側が戻り値を使っていることを検査できる形にする
       */
      function normalizeMetadata(metadata: any) {
        const trim = (v: unknown) => {
          if (typeof v !== "string") return null;
          const t = v.trim();
          return t === "" ? null : t;
        };
        return {
          title: trim(metadata?.title),
          comment: trim(metadata?.comment),
          rating: metadata?.rating ?? null,
        };
      }

      /** フォルダーごとに別のパスを返す。同じパスを返すと、フォルダーを変えても
       *  キャッシュが当たってしまい「取り直している」ことを検査できない */
      function storedOrInitial(path: string): any {
        return (
          stored.get(path) ?? {
            ...template.emptyMetadata,
            rating: ratingOf(indexOfPath(path)),
          }
        );
      }
      /** ほかのアプリが写真を書き換えたことにする */
      (window as any).__editOutside = (path: string, fields: Record<string, unknown>) =>
        stored.set(path, { ...storedOrInitial(path), ...fields });

      function imagesFor(folder: string) {
        const dir = folder.replace(/\/+$/, "") || "/photos";
        return Array.from({ length: imageCount }, (_, i) => {
          const ext = pngIndexes.includes(i) ? "png" : jxlIndexes.includes(i) ? "jxl" : "jpg";
          const path = `${dir}/${i}.${ext}`;
          const saved = stored.get(path) as { rating: number | null } | undefined;
          return {
            ...template.image,
            name: `photo-${String(i).padStart(4, "0")}.${ext}`,
            path,
            // 更新日は**隣り合う 2 枚を入れ替えた順**に振る（0↔1, 2↔3, ...）。
            // 名前順・その逆順のどちらとも一致しない並びなので、
            // 「名前で並べたまま向きだけ変えている」実装が更新日順のテストを
            // すり抜けられない。
            // 作成日は取れない環境（Linux の一部 FS）を再現して null のまま
            modified_ms: ((i ^ 1) + 1) * 60_000,
            // 保存済みがあればそれが勝つ（保存 → フォルダーを開き直す経路の再現）
            rating: saved ? saved.rating : ratingOf(i),
          };
        });
      }

      /** 止め具。`hold()` を await している呼び出しを `__releaseHeld()` が全部放す */
      const holders: (() => void)[] = [];
      (window as unknown as Record<string, unknown>).__releaseHeld = () => {
        holders.splice(0).forEach((release) => release());
      };
      function hold(): Promise<void> {
        return new Promise((resolve) => holders.push(resolve));
      }

      // 振り分け。計画は「移す（対の JPEG）・作る・上書き・撮影日なし・名前の衝突」を 1 行ずつ。
      // 形は契約（dto.sortPlan）の行から取り、名前と値だけ差し替える
      const planMove = template.sortPlan.items[0];
      const planOverwrite = template.sortPlan.items[1];
      const planNoDate = template.sortPlan.items[2];
      const planCollision = template.sortPlan.items[6];
      const sortPlanItems = [
        {
          ...planMove,
          jxl_name: "20261123-DSC05534.jxl",
          paired_jpeg_name: "20261123-DSC05534.jpg",
        },
        {
          ...planMove,
          jxl_name: "20261124-DSC05535.jxl",
          paired_jpeg_name: null,
          taken_at: "2026-11-24 01:12:00",
          action: { kind: "move", folder: "261123", jpeg: "generate", overwrite: false },
        },
        { ...planOverwrite, jxl_name: "20261124-DSC05536.jxl" },
        { ...planNoDate, jxl_name: "20261124-DSC05537.jxl" },
        { ...planCollision, jxl_name: "20261124-DSC05538.jxl" },
      ];
      const DUPLICATE_NAME = "\uFFFD.jxl";
      if (sortDuplicateNames) {
        sortPlanItems.splice(
          0,
          sortPlanItems.length,
          { ...planMove, jxl_name: DUPLICATE_NAME, paired_jpeg_name: null },
          { ...planNoDate, jxl_name: DUPLICATE_NAME },
        );
      }
      const sortReport = sortDuplicateNames
        ? {
            ...template.sortReport,
            kept: [0, 1].map(() => ({ ...template.sortReport.kept[0], jxl_name: DUPLICATE_NAME })),
            not_started: [DUPLICATE_NAME, DUPLICATE_NAME],
          }
        : template.sortReport;
      let sortSettings = sortRegistered
        ? { ...template.sortSettings }
        : { ...template.sortSettingsUnregistered };

      const presets = [template.preset];
      let presetsHeld = holdPresets;
      /** 保存済みメタデータ。パスごとに保持し、保存 → 読み直しを繋げる */
      const stored = new Map<string, unknown>();
      let granted = false;

      const callbacks = new Map<number, (payload: unknown) => void>();
      let nextCallbackId = 1;

      /**
       * `listen` された購読。イベント名 → コールバック。
       *
       * これが無いと「Rust から流れてくる」型の挙動（OS のテーマ変更）を
       * 画面に届けられず、追従が一度も検査されない。
       */
      const eventListeners = new Map<string, (event: unknown) => void>();
      (window as unknown as Record<string, unknown>).__emitTauriEvent = (
        event: string,
        payload: unknown,
      ) => {
        eventListeners.get(event)?.({ event, id: 0, payload });
      };

      // どのコマンドが何で呼ばれたかを検査できるようにする。
      // 「Rust へ通知した」型の配線は、画面に出ないので他に確かめようが無い。
      // **コマンドごとに直近 N 件だけ残す**（裁定 V1 / 裁定 X3 Minor#1）。
      // 総件数で切ると、頻繁に呼ばれるコマンド（`get_thumbnail` 等）が
      // `set_unsaved_state` のようなたまにしか呼ばれないコマンドを押し出し、
      // 「最新の set_unsaved_state を見る」検査が理由不明に落ちうる。
      // コマンドごとに分けて間引けば、そのコマンド自身の直近 N 件は必ず残る
      const CALLS_LIMIT_PER_CMD = 50;
      const callsByCmd = new Map<string, { cmd: string; args: unknown }[]>();
      /** 検査用に公開する平坦な一覧。中身はコマンドごとの直近 N 件を連結したもの
       *  （全コマンドをまたいだ呼び出し順は保証しない。既存の検査は cmd で絞ってから
       *  末尾を見るだけなので、その範囲では影響しない） */
      const calls: { cmd: string; args: unknown }[] = [];
      (window as unknown as Record<string, unknown>).__stubCalls = calls;

      function recordCall(cmd: string, args: unknown) {
        const list = callsByCmd.get(cmd) ?? [];
        list.push({ cmd, args });
        if (list.length > CALLS_LIMIT_PER_CMD) list.shift();
        callsByCmd.set(cmd, list);
        calls.length = 0;
        for (const l of callsByCmd.values()) calls.push(...l);
      }

      const handlers: Record<string, (args: any) => unknown> = {
        list_drives: () => ["/"],
        list_directory: () => [
          { ...template.folder, name: "photos", path: "/photos" },
          { ...template.folder, name: "archive", path: "/archive" },
        ],
        list_images: async (a) => {
          if (holdList) await hold();
          if (failList) throw new Error("permission denied");
          return imagesFor(a.path ?? "/photos");
        },
        // 取得の記録を残す。サムネイルは「出ている」だけでは検査にならず、
        // どの解像度で何回取りに来たかを見ないと再取得の有無が判らない
        get_thumbnail: async (a) => {
          const log = ((window as any).__thumbnailRequests ??= []);
          log.push({ path: a.path, maxDimension: a.maxDimension });
          if (failThumbnails) throw new Error("Failed to open image");
          if (holdThumbnailSizes.includes(a.maxDimension as number)) await hold();
          return jpegFor(indexOfPath(a.path), a.maxDimension);
        },
        get_full_image: (a) => jpegFor(indexOfPath(a.path), 800),
        get_image_region: (a) => jpegFor(indexOfPath(a.path) + 1, 900),
        get_exif_info: () => template.exif,
        pick_output_folder: () => "/output",
        load_favorites: () => ["/photos"],
        save_favorites: () => null,
        // 変換の通し検査（Task 10 Step 7）のために、依頼された分だけ成功を返し、
        // 渡された引数を残す。空配列を返すと結果ダイアログが常に
        // 「0 成功 / N 未処理」になり、何を送ったかも見えない
        process_images: async (a) => {
          (window as any).__lastProcessArgs = a;
          if (holdProcess) await hold();
          return {
            results: (a.files as string[]).map((input_path) => ({
              ...template.result,
              input_path,
              output_path: `${a.outputFolder}/${input_path.split("/").pop()}`,
              final_size_mb: 3.2,
              final_quality: 88,
              warnings: [],
            })),
            failures: [],
            warnings: [],
          };
        },
        cancel_processing: () => null,
        load_convert_settings: () => convertSettings,
        save_convert_options: () => null,
        open_output_folder: () => null,
        load_sort_settings: () => sortSettings,
        // 登録の保存を再現する（選んだ先は /inbox・/root 固定）
        pick_sort_folder: ({ target }: { target: "inbox" | "root" }) => {
          sortSettings = { ...sortSettings, [target]: `/${target}` };
          return sortSettings;
        },
        // Tauri は camelCase の引数を受ける。api.ts の綴りと合わせること
        save_sort_options: ({ cutoffHour, quality }: { cutoffHour: number; quality: number }) => {
          sortSettings = { ...sortSettings, cutoff_hour: cutoffHour, quality };
          return sortSettings;
        },
        preview_sort: () => ({
          ...template.sortPlan,
          inbox: sortSettings.inbox ?? "",
          root: sortSettings.root ?? "",
          items: sortPlanItems,
        }),
        run_sort: async () => {
          if (sortRunRefused) return null;
          (window as any).__emitTauriEvent("sort-progress", {
            current: 1,
            total: 3,
            file_name: "20261123-DSC05534.jxl",
          });
          if (holdSort) await hold();
          return sortReport;
        },
        cancel_sort: () => null,
        open_sort_root: () => null,
        // 生成の回数を残す。「同じ警告が二度出ない」の検査は、二度目の生成が
        // 実際に起きたことを前提条件として見ないと、生成されていないだけで成立する
        render_exif_frame_preview: (a) => {
          const log = ((window as any).__framePreviewRequests ??= []);
          log.push({ path: a.path, bgColor: a.bgColor, config: a.config });
          return {
            ...template.preview,
            data_url: `data:image/jpeg;base64,${jpegFor(0, 400)}`,
            warnings: frameWarnings,
          };
        },
        // プリセットは読み書きの往復を検査したい（Task 16 の改名）ので、
        // 配列を実際に書き換える。引数名は api.ts に合わせること
        // （save_preset は { config }、delete_preset は { name }）
        list_presets: async () => {
          // 最初の 1 回だけ止める。保存後の読み直しまで止めると保存が終わらない
          if (presetsHeld) {
            presetsHeld = false;
            await hold();
          }
          return presets;
        },
        save_preset: (a) => {
          if (failSavePreset) throw new Error("disk full");
          const i = presets.findIndex((p) => p.name === a.config.name);
          if (i >= 0) presets[i] = a.config;
          else presets.push(a.config);
          return null;
        },
        delete_preset: (a) => {
          const i = presets.findIndex((p) => p.name === a.name);
          if (i >= 0) presets.splice(i, 1);
          return null;
        },
        list_available_fonts: () => [template.font],
        // 形は契約（template.metadata = dto.metadataRead）から取り、値だけ上書きする。
        // { metadata, warnings } と手で組むと境界の写しが3つ目に増える。
        // **未保存の写真でも★は返す** ── そうしないと、タイルには★が出ているのに
        // パネルは 0 という、実機では起きない食い違いをスタブが作ってしまう
        read_image_metadata: ({ path }: { path: string }) => ({
          ...template.metadata,
          metadata: storedOrInitial(path),
          warnings: stored.has(path) ? [] : metadataWarnings,
          unwritable: unwritable[indexOfPath(path)] ?? null,
        }),
        // 呼ばれた回数を記録する。「連打しても実際の書き込みは1回だけ」を
        // 検査するときの前提条件（本当に1回しか実行されていないか）に使う
        // （Task 15 fix round 裁定 T4 Minor#4）
        // `baseline` から変わった項目だけを書く（Rust の `write_metadata_since`）
        write_image_metadata: async ({
          path,
          baseline,
          metadata,
        }: {
          path: string;
          baseline: any;
          metadata: any;
        }) => {
          const log = ((window as any).__writeMetadataRequests ??= []);
          log.push({ path });
          if (!granted) throw "This folder has not been approved for metadata editing";
          if (holdWrite) await hold();
          const merged = { ...storedOrInitial(path) };
          for (const key of ["title", "comment", "rating"]) {
            if (metadata[key] !== baseline[key]) merged[key] = metadata[key];
          }
          const normalized = normalizeMetadata(merged);
          stored.set(path, normalized);
          return {
            ...template.metadata,
            metadata: normalized,
            warnings: [],
            notices: saveNotices,
          };
        },
        grant_metadata_editing: ({ folder }: { folder: string }) => {
          if (denyGrant) return null;
          granted = true;
          return folder;
        },
        set_unsaved_state: () => null,
        os_color_scheme: () => osColorScheme,
        set_window_theme: () => null,
        "plugin:event|listen": ({ event, handler }: { event: string; handler: number }) => {
          const callback = callbacks.get(handler);
          if (callback) eventListeners.set(event, callback);
          return nextCallbackId++;
        },
        // **本物と同じく購読を外す。** no-op にすると、解除し忘れたコードが
        // スタブの上では正しく見えてしまう
        "plugin:event|unlisten": ({ event }: { event: string }) => {
          eventListeners.delete(event);
          return null;
        },
      };

      (window as any).__TAURI_INTERNALS__ = {
        transformCallback(callback: (payload: unknown) => void) {
          const id = nextCallbackId++;
          callbacks.set(id, callback);
          return id;
        },
        async invoke(cmd: string, args: any) {
          recordCall(cmd, args);
          // 画面を動かした後から失敗させる口。テストが `window.__stubFail` にコマンド名を並べる
          if ((window as any).__stubFail?.includes(cmd)) throw new Error(`stub: ${cmd} の失敗`);
          const handler = handlers[cmd];
          if (!handler) throw new Error(`stub: 未対応のコマンド ${cmd}`);
          return handler(args ?? {});
        },
      };
    },
    {
      imageCount: options.imageCount ?? 24,
      frameWarnings: options.frameWarnings ?? [],
      failThumbnails: options.failThumbnails ?? false,
      metadataWarnings: options.metadataWarnings ?? [],
      unwritable: options.unwritable ?? {},
      saveNotices: options.saveNotices ?? [],
      denyGrant: options.denyGrant ?? false,
      seedRatings: options.seedRatings ?? {},
      osColorScheme: options.osColorScheme ?? "light",
      convertSettings: options.convertSettings ?? TEMPLATE.convertSettings,
      sortRegistered: options.sortRegistered ?? true,
      sortRunRefused: options.sortRunRefused ?? false,
      holdSort: options.holdSort ?? false,
      holdProcess: options.holdProcess ?? false,
      holdWrite: options.holdWrite ?? false,
      holdList: options.holdList ?? false,
      failList: options.failList ?? false,
      holdPresets: options.holdPresets ?? false,
      failSavePreset: options.failSavePreset ?? false,
      pngIndexes: options.pngIndexes ?? [],
      jxlIndexes: options.jxlIndexes ?? [],
      sortDuplicateNames: options.sortDuplicateNames ?? false,
      holdThumbnailSizes: options.holdThumbnailSizes ?? [],
      template: TEMPLATE,
    },
  );
}

/**
 * `localStorage` を**そのテストの最初のナビゲーションでだけ**空にする。
 *
 * `page.addInitScript(() => localStorage.clear())` を直に書いてはいけない。
 * init script は `page.reload()` を含む**すべてのナビゲーションで再実行される**ので、
 * 「幅を変えてリロードしても保たれる」「畳んだ状態がリロード後も残る」といった
 * 永続化の検証が、リロードのたびに消されて必ず落ちる。
 *
 * `sessionStorage` はリロードを跨いで残り、Playwright は 1 テスト 1 コンテキストなので、
 * これで「テストごとに 1 回だけ」が成立する。
 */
export async function clearStorageOnce(page: Page) {
  await page.addInitScript(() => {
    const FLAG = "__pt_storage_cleared";
    if (!sessionStorage.getItem(FLAG)) {
      localStorage.clear();
      sessionStorage.setItem(FLAG, "1");
    }
  });
}

/**
 * `Switch` を切り替える。
 *
 * `getByRole("checkbox", …).click()` は通らない ── `Switch` は透明な `input` の上に
 * `.track`（`position: relative`）が重なる構造で、当たり判定は DOM 順で後ろの
 * `.track` が取るため、Playwright の actionability チェックが
 * `.track intercepts pointer events` で落ちる（Task 4 Step 2 の注記）。
 * 可視ラベルをクリックすれば `label` の既定動作で `input` が切り替わる。
 */
export function toggleSwitch(page: Page, label: string) {
  return page.getByText(label, { exact: true }).click();
}

/**
 * `SegmentedButton` の選択肢を選ぶ。
 *
 * `getByRole("radio", …).click()` は通らない ── `SegmentedButton` の `input` は
 * `position: absolute; opacity: 0; pointer-events: none` で隠してあり、当たり判定は
 * 上に載る `.text` が取る。Playwright の actionability チェックが
 * `.text intercepts pointer events` で落ちる（`Switch` と同じ理由）。
 * 可視ラベルをクリックすれば `label` の既定動作で `input` が選ばれる。
 */
export function selectSegment(page: Page, label: string) {
  return page.getByText(label, { exact: true }).click();
}
