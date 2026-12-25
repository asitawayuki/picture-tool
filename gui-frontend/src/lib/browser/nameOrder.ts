/**
 * ファイル名の並び順。大文字小文字を区別せず、続いた数字（0-9）は 1 つの数として比べる
 * （`IMG_2` は `IMG_10` より前）。
 *
 * **Rust 側の `core/src/name_order.rs` と同じ規則であること。** 食い違うと、既定の並び順を
 * 選び直しただけで一覧が並び替わる。両方のテストが同じ見本
 * （`core/tests/fixtures/name_order.json`）を使う
 */
export function compareNames(a: string, b: string): number {
  const left = a.toLowerCase();
  const right = b.toLowerCase();
  return byNumber(left, right) || byCodePoint(left, right) || byCodePoint(a, b);
}

function byNumber(a: string, b: string): number {
  let i = 0;
  let j = 0;
  while (i < a.length && j < b.length) {
    const endA = digitsEnd(a, i);
    const endB = digitsEnd(b, j);
    if (endA > i && endB > j) {
      // 桁数に上限が無いので数値にはせず、先頭の 0 を除いた長さ → 文字の順で比べる
      const x = a.slice(i, endA).replace(/^0+/, "");
      const y = b.slice(j, endB).replace(/^0+/, "");
      const order = x.length - y.length || byCodePoint(x, y);
      if (order !== 0) return order;
      i = endA;
      j = endB;
      continue;
    }
    const x = a.codePointAt(i)!;
    const y = b.codePointAt(j)!;
    if (x !== y) return x - y;
    const width = x > 0xffff ? 2 : 1;
    i += width;
    j += width;
  }
  return a.length - i - (b.length - j);
}

function digitsEnd(text: string, start: number): number {
  let end = start;
  while (end < text.length && text[end] >= "0" && text[end] <= "9") end += 1;
  return end;
}

/** `<` は UTF-16 の単位で比べるので、絵文字などで Rust の順と食い違う */
function byCodePoint(a: string, b: string): number {
  let i = 0;
  while (i < a.length && i < b.length) {
    const x = a.codePointAt(i)!;
    const y = b.codePointAt(i)!;
    if (x !== y) return x - y;
    i += x > 0xffff ? 2 : 1;
  }
  return a.length - b.length;
}
