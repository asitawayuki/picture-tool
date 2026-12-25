import { readImageMetadata, writeImageMetadata } from "../api";
import type { MetadataRead } from "../types";
import {
  emptyValues,
  sameValues,
  toMetadata,
  toValues,
  type MetadataValues,
} from "./metadataValues";

/**
 * メタデータの下書き。
 *
 * 離脱経路のうち写真の切替 / モードの切替 / フォルダー変更の 3 つは
 * `isDirty` を通してガード済み（Task 15 / 刷新 spec §3-4）。判定をここ 1 箇所に
 * 置いてあるので、呼び出し側は分岐を増やさずに済む。ウィンドウを閉じる経路も
 * `isDirty` を `App.svelte` が `setUnsavedState` 経由で Rust へ伝える形で配線済み
 * （Task 16）。
 */
export function createMetadataDraft() {
  let path = $state<string | null>(null);
  let values = $state<MetadataValues>(emptyValues());
  let saved = $state<MetadataValues>(emptyValues());
  let warnings = $state<string[]>([]);
  let notices = $state<string[]>([]);
  let unwritable = $state<string | null>(null);
  let loading = $state(false);
  /** いまの写真の値を読めたか。読めないまま保存すると、空の欄が「消す」としてファイルへ書かれる */
  let loaded = $state(false);
  let saving = $state(false);
  // getter で毎回比べると、読む側の $effect が値の編集 1 文字ごとに再実行される
  // （App.svelte はそのたびに set_unsaved_state を呼んでいた）。$derived は真偽が
  // 変わったときだけ通知する
  const isDirty = $derived(!sameValues(values, saved));

  /** 写真を連打したときに、古い応答が新しい下書きを上書きしないよう守る */
  let token = 0;

  /** ファイルの実際の中身を採る */
  function adopt(read: MetadataRead) {
    saved = toValues(read.metadata);
    values = toValues(read.metadata);
    warnings = read.warnings;
    unwritable = read.unwritable;
    notices = read.notices;
  }

  return {
    get path() {
      return path;
    },
    get values() {
      return values;
    },
    /** 箇所ごとの値の食い違い。保存すると全箇所が揃うので自然に消える */
    get warnings() {
      return warnings;
    },
    /** 直前の保存について伝えること */
    get notices() {
      return notices;
    },
    /** 保存しても必ず失敗する理由。欄とボタンを無効にする */
    get unwritable() {
      return unwritable;
    },
    get loading() {
      return loading;
    },
    get loaded() {
      return loaded;
    },
    get saving() {
      return saving;
    },
    get isDirty(): boolean {
      return isDirty;
    },

    async load(next: string | null) {
      path = next;
      const current = ++token;
      warnings = [];
      notices = [];
      unwritable = null;
      loaded = false;
      saved = emptyValues();
      values = emptyValues();
      if (next === null) {
        loading = false;
        return;
      }
      loading = true;
      try {
        const read = await readImageMetadata(next);
        if (current !== token) return;
        adopt(read);
        loaded = true;
      } finally {
        if (current === token) loading = false;
      }
    },

    /**
     * 同じ写真を読み直す（フォルダーの読み直しに合わせる）。未保存の変更があれば何もしない。
     *
     * `load` と違い、欄を空にも無効にもしない ── 画面をちらつかせず、入力中のフォーカスも奪わない。
     * 応答を待つ間に入力・保存・写真の切替が始まっていたら、応答を捨てる
     */
    async reload(): Promise<void> {
      const target = path;
      if (target === null || !loaded || saving || isDirty) return;
      const current = token;
      const read = await readImageMetadata(target);
      if (current !== token || isDirty) return;
      // 直前の保存の知らせは、読み直しでは消さない
      adopt({ ...read, notices });
    },

    /**
     * 保存する。**戻り値は「実際に書き込んだか」**（Task 15 / 裁定 R1）。
     * `path === null` / 値を読めていない / 保存中 / 保存中に写真が変わった、の早期 return は
     * すべて `false` を返す ── 呼び出し元の未保存ガードはこれを「離脱してよいか」の
     * 判断に使うので、「何もしなかった」を「保存した」と区別できないと
     * 未保存の下書きを黙って捨てて離脱してしまう。
     *
     * 実際に書けたときは、応答の**ファイルの実際の中身**を保存済みの値に採る。
     * 送った値をそのまま saved にすると、Rust 側の正規化（空文字→タグ削除など）と
     * 食い違って未保存表示が消えなくなる。
     */
    async save(): Promise<boolean> {
      if (path === null || !loaded || saving) return false;
      const target = path;
      const sending = toMetadata($state.snapshot(values));
      const baseline = toMetadata($state.snapshot(saved));
      // 往復中の `reload` の応答は保存前の中身なので、捨てさせる
      token++;
      saving = true;
      try {
        const read = await writeImageMetadata(target, baseline, sending);
        // 保存中に別の写真へ移っていたら、いまの下書きを上書きしない
        if (target !== path) return false;
        adopt(read);
        return true;
      } finally {
        saving = false;
      }
    },

    discard() {
      values = { ...saved };
    },
  };
}
