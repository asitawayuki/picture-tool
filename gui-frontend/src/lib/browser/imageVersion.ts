import type { ImageEntry } from "../types";

/** ファイルの中身の版。同じパスでも、書き出し直すと変わる。★の表示だけの更新では変わらない */
export function versionOf(image: ImageEntry): string {
  return `${image.modified_ms}:${image.size_bytes}`;
}
