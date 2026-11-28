/** 見出し（`Section`）の開閉状態の保存。DOM を持たない純粋な部分（D-8）。 */

export type SectionId =
  | "convert.mode"
  | "convert.output"
  | "convert.frame"
  | "convert.destination"
  | "convert.originals"
  | "metadata.text"
  | "metadata.rating"
  | "metadata.exif"
  | "frame.background"
  | "frame.position"
  | "frame.items"
  | "frame.font"
  | "frame.customText"
  | "sort.inbox"
  | "sort.root"
  | "sort.options"
  | "sort.summary";

/** 既定で閉じるのは撮影情報・フォント・カスタムテキストだけ（spec §1-3）。 */
export const SECTION_DEFAULT_OPEN: Record<SectionId, boolean> = {
  "convert.mode": true,
  "convert.output": true,
  "convert.frame": true,
  "convert.destination": true,
  "convert.originals": true,
  "metadata.text": true,
  "metadata.rating": true,
  "metadata.exif": false,
  "frame.background": true,
  "frame.position": true,
  "frame.items": true,
  "frame.font": false,
  "frame.customText": false,
  "sort.inbox": true,
  "sort.root": true,
  "sort.options": true,
  "sort.summary": true,
};

export function sectionStorageKey(id: SectionId): string {
  return `picture-tool.section.${id}.open.v1`;
}

/** 保存値は `"true"` / `"false"` だけを受け付ける。無い・壊れていれば既定へ。 */
export function parseSectionOpen(raw: string | null, defaultOpen: boolean): boolean {
  if (raw === "true") return true;
  if (raw === "false") return false;
  return defaultOpen;
}
