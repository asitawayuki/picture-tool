/**
 * 拡張子だけが違う写真（JPEG XL と JPEG など）の組の数。どちらの出力も `X_processed` になり、
 * 名前では元が分からない。CLI の `same_name_warning` と同じ知らせに使う
 */
export function sameNameCount(names: readonly string[]): number {
  const counts = new Map<string, number>();
  for (const name of names) {
    const stem = name.replace(/\.[^.]*$/, "");
    counts.set(stem, (counts.get(stem) ?? 0) + 1);
  }
  return [...counts.values()].filter((count) => count > 1).length;
}
