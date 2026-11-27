/**
 * アイコンの線画（D-6）。Lucide（https://lucide.dev）から写した。
 *
 * 取得元: https://unpkg.com/lucide-static@0.460.0/icons/<lucide 名>.svg（版 0.460.0）
 * 各エントリ末尾のコメントが対応する Lucide 名。`circle` / `rect` / `line` / `polyline` は
 * `path` の `d` に直してある（`Icon.svelte` は `path` だけを描く）。`{@html}` は使わない。
 *
 * Lucide のライセンス（ISC）:
 *
 * ISC License
 *
 * Copyright (c) for portions of Lucide are held by Cole Bemis 2013-2022 as part of Feather (MIT). All other copyright (c) for Lucide are held by Lucide Contributors 2022.
 *
 * Permission to use, copy, modify, and/or distribute this software for any
 * purpose with or without fee is hereby granted, provided that the above
 * copyright notice and this permission notice appear in all copies.
 *
 * THE SOFTWARE IS PROVIDED "AS IS" AND THE AUTHOR DISCLAIMS ALL WARRANTIES
 * WITH REGARD TO THIS SOFTWARE INCLUDING ALL IMPLIED WARRANTIES OF
 * MERCHANTABILITY AND FITNESS. IN NO EVENT SHALL THE AUTHOR BE LIABLE FOR
 * ANY SPECIAL, DIRECT, INDIRECT, OR CONSEQUENTIAL DAMAGES OR ANY DAMAGES
 * WHATSOEVER RESULTING FROM LOSS OF USE, DATA OR PROFITS, WHETHER IN AN
 * ACTION OF CONTRACT, NEGLIGENCE OR OTHER TORTIOUS ACTION, ARISING OUT OF
 * OR IN CONNECTION WITH THE USE OR PERFORMANCE OF THIS SOFTWARE.
 */
export const ICONS = {
  convert: [
    "M8 3 4 7l4 4",
    "M4 7h16",
    "m16 21 4-4-4-4",
    "M20 17H4",
  ], // lucide: arrow-left-right
  info: [
    "M2 12a10 10 0 1 0 20 0a10 10 0 1 0 -20 0",
    "M12 16v-4",
    "M12 8h.01",
  ], // lucide: info
  frame: [
    "M22 6L2 6",
    "M22 18L2 18",
    "M6 2L6 22",
    "M18 2L18 22",
  ], // lucide: frame
  sort: [
    "M16 3h5v5",
    "M8 3H3v5",
    "M12 22v-8.3a4 4 0 0 0-1.172-2.872L3 3",
    "m15 9 6-6",
  ], // lucide: split
  "theme-system": [
    "M4 3H20a2 2 0 0 1 2 2V15a2 2 0 0 1 -2 2H4a2 2 0 0 1 -2 -2V5a2 2 0 0 1 2 -2Z",
    "M8 21L16 21",
    "M12 17L12 21",
  ], // lucide: monitor
  "theme-light": [
    "M8 12a4 4 0 1 0 8 0a4 4 0 1 0 -8 0",
    "M12 2v2",
    "M12 20v2",
    "m4.93 4.93 1.41 1.41",
    "m17.66 17.66 1.41 1.41",
    "M2 12h2",
    "M20 12h2",
    "m6.34 17.66-1.41 1.41",
    "m19.07 4.93-1.41 1.41",
  ], // lucide: sun
  "theme-dark": [
    "M12 3a6 6 0 0 0 9 9 9 9 0 1 1-9-9Z",
  ], // lucide: moon
  "panel-open": [
    "M5 3H19a2 2 0 0 1 2 2V19a2 2 0 0 1 -2 2H5a2 2 0 0 1 -2 -2V5a2 2 0 0 1 2 -2Z",
    "M15 3v18",
    "m10 15-3-3 3-3",
  ], // lucide: panel-right-open
  "panel-close": [
    "M5 3H19a2 2 0 0 1 2 2V19a2 2 0 0 1 -2 2H5a2 2 0 0 1 -2 -2V5a2 2 0 0 1 2 -2Z",
    "M15 3v18",
    "m8 9 3 3-3 3",
  ], // lucide: panel-right-close
  folder: [
    "M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z",
  ], // lucide: folder
  "folder-open": [
    "m6 14 1.5-2.9A2 2 0 0 1 9.24 10H20a2 2 0 0 1 1.94 2.5l-1.54 6a2 2 0 0 1-1.95 1.5H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h3.9a2 2 0 0 1 1.69.9l.81 1.2a2 2 0 0 0 1.67.9H18a2 2 0 0 1 2 2v2",
  ], // lucide: folder-open
  star: [
    "M11.525 2.295a.53.53 0 0 1 .95 0l2.31 4.679a2.123 2.123 0 0 0 1.595 1.16l5.166.756a.53.53 0 0 1 .294.904l-3.736 3.638a2.123 2.123 0 0 0-.611 1.878l.882 5.14a.53.53 0 0 1-.771.56l-4.618-2.428a2.122 2.122 0 0 0-1.973 0L6.396 21.01a.53.53 0 0 1-.77-.56l.881-5.139a2.122 2.122 0 0 0-.611-1.879L2.16 9.795a.53.53 0 0 1 .294-.906l5.165-.755a2.122 2.122 0 0 0 1.597-1.16z",
  ], // lucide: star
  save: [
    "M15.2 3a2 2 0 0 1 1.4.6l3.8 3.8a2 2 0 0 1 .6 1.4V19a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2z",
    "M17 21v-7a1 1 0 0 0-1-1H8a1 1 0 0 0-1 1v7",
    "M7 3v4a1 1 0 0 0 1 1h7",
  ], // lucide: save
  add: [
    "M5 12h14",
    "M12 5v14",
  ], // lucide: plus
  delete: [
    "M3 6h18",
    "M19 6v14c0 1-1 2-2 2H7c-1 0-2-1-2-2V6",
    "M8 6V4c0-1 1-2 2-2h4c1 0 2 1 2 2v2",
    "M10 11L10 17",
    "M14 11L14 17",
  ], // lucide: trash-2
  edit: [
    "M21.174 6.812a1 1 0 0 0-3.986-3.987L3.842 16.174a2 2 0 0 0-.5.83l-1.321 4.352a.5.5 0 0 0 .623.622l4.353-1.32a2 2 0 0 0 .83-.497z",
    "m15 5 4 4",
  ], // lucide: pencil
  close: [
    "M18 6 6 18",
    "m6 6 12 12",
  ], // lucide: x
  "chevron-left": [
    "m15 18-6-6 6-6",
  ], // lucide: chevron-left
  "chevron-right": [
    "m9 18 6-6-6-6",
  ], // lucide: chevron-right
  "chevron-down": [
    "m6 9 6 6 6-6",
  ], // lucide: chevron-down
  "arrow-up": [
    "m5 12 7-7 7 7",
    "M12 19V5",
  ], // lucide: arrow-up
  "arrow-down": [
    "M12 5v14",
    "m19 12-7 7-7-7",
  ], // lucide: arrow-down
  search: [
    "M3 11a8 8 0 1 0 16 0a8 8 0 1 0 -16 0",
    "m21 21-4.3-4.3",
  ], // lucide: search
  filter: [
    "M3 6h18",
    "M7 12h10",
    "M10 18h4",
  ], // lucide: list-filter
  grid: [
    "M4 3H9a1 1 0 0 1 1 1V9a1 1 0 0 1 -1 1H4a1 1 0 0 1 -1 -1V4a1 1 0 0 1 1 -1Z",
    "M15 3H20a1 1 0 0 1 1 1V9a1 1 0 0 1 -1 1H15a1 1 0 0 1 -1 -1V4a1 1 0 0 1 1 -1Z",
    "M15 14H20a1 1 0 0 1 1 1V20a1 1 0 0 1 -1 1H15a1 1 0 0 1 -1 -1V15a1 1 0 0 1 1 -1Z",
    "M4 14H9a1 1 0 0 1 1 1V20a1 1 0 0 1 -1 1H4a1 1 0 0 1 -1 -1V15a1 1 0 0 1 1 -1Z",
  ], // lucide: layout-grid
  loupe: [
    "M3 11a8 8 0 1 0 16 0a8 8 0 1 0 -16 0",
    "M21 21L16.65 16.65",
    "M11 8L11 14",
    "M8 11L14 11",
  ], // lucide: zoom-in
  check: [
    "M20 6 9 17l-5-5",
  ], // lucide: check
  image: [
    "M5 3H19a2 2 0 0 1 2 2V19a2 2 0 0 1 -2 2H5a2 2 0 0 1 -2 -2V5a2 2 0 0 1 2 -2Z",
    "M7 9a2 2 0 1 0 4 0a2 2 0 1 0 -4 0",
    "m21 15-3.086-3.086a2 2 0 0 0-2.828 0L6 21",
  ], // lucide: image
  warning: [
    "m21.73 18-8-14a2 2 0 0 0-3.48 0l-8 14A2 2 0 0 0 4 21h16a2 2 0 0 0 1.73-3",
    "M12 9v4",
    "M12 17h.01",
  ], // lucide: triangle-alert
  loading: [
    "M21 12a9 9 0 1 1-6.219-8.56",
  ], // lucide: loader-circle
} as const satisfies Record<string, readonly string[]>;

export type IconName = keyof typeof ICONS;
