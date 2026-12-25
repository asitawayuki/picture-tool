import { SvelteMap } from "svelte/reactivity";
import { getThumbnail } from "../api";
import { describeError, toast } from "../toasts.svelte";
import type { ImageEntry } from "../types";
import { versionOf } from "./imageVersion";
import { CACHE_BYTE_LIMIT, LruBudget } from "./thumbnailCache";
import { RequestQueue, type RequestKind } from "./requestQueue";

/**
 * サムネイルの取得キューとキャッシュ。
 *
 * サムネイルは解像度ごとに別物なので `path:maxDimension` をキーにする。
 * path だけで持つと列数を変えても再取得されず、低解像度が引き伸ばされる。
 *
 * 値は SvelteMap（リアクティブ）、順序とバイト数は LruBudget、
 * 待ち行列は RequestQueue が持つ。3 つとも役割が分かれている。
 */
export interface ThumbnailQueue {
  /**
   * その解像度の絵。**まだ無ければ同じ写真の別の解像度の絵**（最後に届いたもの）を返す。
   * タイルの大きさが変わると解像度（キャッシュの鍵）も変わるので、届くまでの間に
   * 表示済みの絵がプレースホルダーへ戻ってちらつかないようにする。要求は別に `request` で出す
   */
  get(path: string, maxDimension: number): string | undefined;
  request(path: string, maxDimension: number, kind?: RequestKind, index?: number): void;
  setVisibleRange(start: number, end: number): void;
  resetForFolder(primeCount: number): void;
  /** 一覧を読んだら渡す。前に見たときから変わっている写真の絵を捨てる */
  dropChanged(images: readonly ImageEntry[]): void;
  stats(): { bytes: number; entries: number };
}

const MAX_CONCURRENT = 3;

function keyOf(path: string, maxDimension: number): string {
  return `${path}:${maxDimension}`;
}

export function createThumbnailQueue(): ThumbnailQueue {
  const values = new SvelteMap<string, string>();
  const budget = new LruBudget(CACHE_BYTE_LIMIT);
  const queue = new RequestQueue();
  // 下の 2 つは画面に出さない内部の記録なので、リアクティブにしない
  /** 同一キーの失敗を繰り返し再要求しないための記録 */
  // eslint-disable-next-line svelte/prefer-svelte-reactivity
  const failed = new Set<string>();
  /** 処理中のキー。範囲外の破棄はここには効かない（spec §4-2） */
  // eslint-disable-next-line svelte/prefer-svelte-reactivity
  const inFlight = new Set<string>();
  /** 写真ごとに最後に届いた解像度の鍵。`get` の代わりの絵に使う。LRU で消えていれば使わない */
  // eslint-disable-next-line svelte/prefer-svelte-reactivity
  const latestKey = new Map<string, string>();

  /** 写真ごとに最後に見た版。同じ名前で書き出し直した写真に古い絵を出さないため */
  // eslint-disable-next-line svelte/prefer-svelte-reactivity
  const versions = new Map<string, string>();

  let active = 0;
  let errorReported = false;

  function pump() {
    while (active < MAX_CONCURRENT) {
      const request = queue.take();
      if (!request) return;
      if (values.has(request.key)) continue;

      active++;
      inFlight.add(request.key);
      getThumbnail(request.path, request.size)
        .then((base64) => {
          values.set(request.key, base64);
          latestKey.set(request.path, request.key);
          // base64 は ASCII なので、文字数がそのまま保持バイト数の目安になる
          for (const evicted of budget.admit(request.key, base64.length)) {
            values.delete(evicted);
          }
        })
        .catch((e) => {
          failed.add(request.key);
          // 1 枚ごとにトーストを出すと壊れたフォルダーで埋め尽くされるため
          // **フォルダーごとに**最初の 1 件だけ通知する。セッション単位で抑止すると、
          // 一度どこかで壊れた画像に当たったあとは別のフォルダーでも黙ってしまう
          if (!errorReported) {
            errorReported = true;
            toast.error(`サムネイルを生成できない画像があります: ${describeError(e)}`);
          }
        })
        .finally(() => {
          inFlight.delete(request.key);
          active--;
          pump();
        });
    }
  }

  return {
    get(path, maxDimension) {
      // 欲しい解像度を先に読む。無くてもリアクティブな依存はここで張られるので、
      // 届いた時点で描き直される
      const exact = keyOf(path, maxDimension);
      const fallback = latestKey.get(path);
      const key = values.has(exact) || fallback === undefined ? exact : fallback;
      const value = values.get(key);
      // 参照されたら LRU 上で新しい扱いにする。値そのものは変えないので
      // リアクティブな読み取りの中から呼んでも再描画は誘発しない
      if (value !== undefined) budget.touch(key);
      return value;
    },

    request(path, maxDimension, kind = "pinned", index = -1) {
      const key = keyOf(path, maxDimension);
      if (values.has(key) || failed.has(key) || inFlight.has(key)) return;
      queue.push({ key, path, size: maxDimension, kind, index });
      pump();
    },

    setVisibleRange(start, end) {
      queue.setVisibleRange(start, end);
    },

    resetForFolder(primeCount) {
      queue.reset(primeCount);
      // 抑止はこのフォルダーの分で終わり。次のフォルダーでは改めて 1 件通知する
      errorReported = false;
      // 失敗は一時的なこともある（ネットワークやクラウドのフォルダー）。開き直したらやり直す
      failed.clear();
      // キャッシュは残す。同じフォルダーへ戻ったときに再取得しないため。
      // 溢れれば LRU が古いフォルダー分から順に落とす
    },

    dropChanged(images) {
      // eslint-disable-next-line svelte/prefer-svelte-reactivity
      const changed = new Set<string>();
      for (const image of images) {
        const version = versionOf(image);
        const known = versions.get(image.path);
        if (known !== undefined && known !== version) changed.add(image.path);
        versions.set(image.path, version);
      }
      if (changed.size === 0) return;
      const isChanged = (key: string) => changed.has(key.slice(0, key.lastIndexOf(":")));
      for (const key of [...values.keys()]) {
        if (!isChanged(key)) continue;
        values.delete(key);
        budget.remove(key);
      }
      // 書き出しの途中で読んで失敗した写真も、書き終わっていれば取り直す
      for (const key of [...failed]) if (isChanged(key)) failed.delete(key);
    },

    stats() {
      return { bytes: budget.bytes, entries: budget.size };
    },
  };
}
