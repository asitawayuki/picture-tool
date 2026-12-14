import type { createPresetStore } from "./presets.svelte";
import type { ExifFrameConfig } from "../types";
import { frameFingerprint } from "./frameValues";

/** バンドルプリセット名。ユーザーファイルが無くても常に存在するため削除させない */
export const BUNDLED_PRESET_NAME = "default";

export function defaultFrameConfig(): ExifFrameConfig {
  return {
    name: BUNDLED_PRESET_NAME,
    position: "auto",
    items: {
      maker_logo: true,
      lens_brand_logo: true,
      camera_model: true,
      lens_model: true,
      focal_length: true,
      f_number: true,
      shutter_speed: true,
      iso: true,
      date_taken: false,
      custom_text: false,
    },
    font: { font_path: null, primary_size: 0.025, secondary_size: 0.018 },
    custom_text: "",
  };
}

/**
 * プリセットは必ず深いコピーを取ってから編集する。
 * シャローコピーだと items / font が一覧側のオブジェクトと同一参照になり、
 * 編集がそのまま一覧を書き換えてしまう。
 */
function clone(preset: ExifFrameConfig): ExifFrameConfig {
  return structuredClone($state.snapshot(preset));
}

/**
 * フレーム編集の下書き。
 *
 * spec §2 のファイル構成表には無いが、この下書きは左（一覧）・中央（プレビュー）・
 * 右（設定）の 3 カラムにまたがって共有されるため、`App.svelte` に置くと
 * spec §3-5（App は 4 状態とパネルの差し替えのみ）が崩れる。
 */
export function createFrameDraft(presets: ReturnType<typeof createPresetStore>) {
  let draft = $state<ExifFrameConfig | null>(null);
  /**
   * **編集中の下書きがディスク上のどのプリセットか。** 新規作成中は `""`。
   * `draft.name` は改名で先に動くので、旧名をここに残しておく必要がある
   * （保存後にこの名前を削除するのが「改名」の実体）。
   */
  let editingName = $state("");
  /**
   * `select` が一覧に名前を見つけられず既定値から起こした下書きの指紋。
   * 一覧の読み込み前・失敗時に起きる。**編集されるまで dirty にしない**ための印で、
   * 指紋が変わったら（＝編集されたら）「既定値から起こした未編集の下書き」ではなくなる。
   * それ以外の経路で下書きを起こしたら null に戻す
   */
  let fallbackFingerprint = $state<string | null>(null);
  let saving = $state(false);

  /**
   * 下書きを起こす。`onSelect={frame.select}` のように剥がして渡されるので、
   * クロージャの関数にしてある（オブジェクトのメソッドにすると
   * save / remove から `this` 経由でしか呼べなくなる）。
   */
  function select(name: string) {
    const found = presets.presets.find((p) => p.name === name);
    draft = found ? clone(found) : defaultFrameConfig();
    // 見つからなければディスク上の実体が無い＝新規扱い
    editingName = found ? found.name : "";
    fallbackFingerprint = found ? null : frameFingerprint(draft);
  }

  function snapshot(): ExifFrameConfig {
    const snap = structuredClone($state.snapshot(draft!));
    snap.name = snap.name.trim();
    return snap;
  }

  /** 一覧の項目をダブルクリックして名前を変えた状態 */
  function renamed(): boolean {
    return draft !== null && editingName !== "" && draft.name.trim() !== editingName;
  }

  /** 別のプリセットと同じ名前になっている */
  function conflicting(): boolean {
    if (draft === null) return false;
    const name = draft.name.trim();
    return name !== editingName && presets.presets.some((p) => p.name === name);
  }

  function pristineFallback(): boolean {
    return (
      draft !== null &&
      fallbackFingerprint !== null &&
      frameFingerprint(draft) === fallbackFingerprint
    );
  }

  /** spec §5-3 の定義。＋で作った下書き・改名中・内容がディスク上のプリセットと違う */
  function dirty(): boolean {
    if (draft === null || pristineFallback()) return false;
    if (editingName === "") return true;
    const onDisk = presets.presets.find((p) => p.name === editingName);
    // ディスク上に実体が無い（外から消えた）下書きは、保存しなければ失われる
    if (!onDisk) return true;
    return renamed() || frameFingerprint(draft) !== frameFingerprint(onDisk);
  }

  return {
    get draft() {
      return draft;
    },
    get editingName() {
      return editingName;
    },
    /** ディスク上に対応するプリセットが無い（＝新規作成中） */
    get isNew(): boolean {
      return draft !== null && editingName === "";
    },
    get isRenamed(): boolean {
      return renamed();
    },
    /**
     * 既存の別プリセットと名前がぶつかっている。
     * 通すと「上書き ＋ 旧名の削除」で 2 つが 1 つになるため保存させない
     */
    get nameConflict(): boolean {
      return conflicting();
    },
    get canSave(): boolean {
      return draft !== null && draft.name.trim().length > 0 && !conflicting();
    },
    get isDirty(): boolean {
      return dirty();
    },
    /** 既定値から起こしたまま触られていない下書き（一覧の読み込み前にフレームへ入った場合など） */
    get isPristineFallback(): boolean {
      return pristineFallback();
    },
    get saving(): boolean {
      return saving;
    },
    get canDelete(): boolean {
      return editingName !== "" && editingName !== BUNDLED_PRESET_NAME;
    },

    select,

    /**
     * 一覧の読み込みが終わったとき、下書きが「既定値から起こした未編集のもの」なら起こし直す。
     * そのままだと一覧に現れた同名のプリセットと `conflicting()` が真になり、
     * 何も触っていないのに保存できなくなる（spec §5-3）
     */
    reselectIfPristineFallback(name: string) {
      if (pristineFallback()) select(name);
    },

    /** 一覧の項目をダブルクリックしての改名（spec §5-3）。
     *  ここでは下書きの名前を変えるだけで、旧名の削除は保存時に行う */
    rename(name: string) {
      if (draft) draft.name = name;
    },

    createNew() {
      draft = defaultFrameConfig();
      fallbackFingerprint = null;
      // 既存と衝突しない名前を作る
      let n = 1;
      while (presets.presets.some((p) => p.name === `preset-${n}`)) n++;
      draft.name = `preset-${n}`;
      editingName = "";
    },

    /**
     * 下書きをディスクへ書く。改名なら「新しい名前で保存 → 旧名を削除」。
     *
     * 保存後に editingName を新しい名前へ合わせ直すのが要点で、これをしないと
     * 改名の直後にもう一度保存したときに `from` が消えた旧名を指し、
     * 存在しないプリセットを削除しようとする。
     */
    async save(): Promise<boolean> {
      if (draft === null || saving) return false;
      saving = true;
      try {
        const snap = snapshot();
        const from = renamed() ? editingName : null;
        const ok = from ? await presets.rename(from, snap) : await presets.save(snap);
        if (ok) select(snap.name);
        return ok;
      } finally {
        saving = false;
      }
    },

    /**
     * プリセットを削除する。編集中のものを消した場合は選び直す。
     * 下書きがディスク上に無い実体を指したままだと、そのまま保存したときに
     * 消したはずのプリセットが復活する。
     */
    async remove(name: string): Promise<void> {
      await presets.remove(name);
      if (editingName === name) select(presets.selectedName);
    },
  };
}
