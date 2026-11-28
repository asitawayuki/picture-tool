import type { ExifFrameConfig } from "../types";

/** キーを辞書順に並べ直した複製。値の同一性をキーの順に左右されず比べるため */
function canonical(value: unknown): unknown {
  if (Array.isArray(value)) return value.map(canonical);
  if (value !== null && typeof value === "object") {
    const out: Record<string, unknown> = {};
    for (const key of Object.keys(value).sort()) {
      out[key] = canonical((value as Record<string, unknown>)[key]);
    }
    return out;
  }
  return value;
}

/**
 * 保存時と同じ正規化（name の前後空白を除く）をし、キー順に依らない文字列にする。
 * 下書きとディスク上のプリセットが同じ内容かの比較に使う（spec §5-3）。
 *
 * 設定のフィールドを足しても、全フィールドを走査するのでここは直さなくてよい
 * （フィールドを列挙する形にすると、足したフィールドの編集が「未保存でない」に化ける）。
 */
export function frameFingerprint(config: ExifFrameConfig): string {
  return JSON.stringify(canonical({ ...config, name: config.name.trim() }));
}
