//! ファイル名・フォルダー名の並び順

use std::cmp::Ordering;

/// 名前の昇順。大文字小文字を区別せず、**続いた数字（0-9）は 1 つの数として比べる**
/// （`IMG_2` は `IMG_10` より前）。桁揃えの 0 だけが違う名前は文字の順、
/// 大文字小文字だけが違う名前は元の名前の順で決める。
///
/// **画面側の `gui-frontend/src/lib/browser/nameOrder.ts` と同じ規則であること。**
/// 食い違うと、既定の並び順を選び直しただけで一覧が並び替わる。両方のテストが
/// 同じ見本（`core/tests/fixtures/name_order.json`）を使う
pub fn compare_names(a: &str, b: &str) -> Ordering {
    let (left, right) = (a.to_lowercase(), b.to_lowercase());
    by_number(&left, &right)
        .then_with(|| left.cmp(&right))
        .then_with(|| a.cmp(b))
}

fn by_number(mut a: &str, mut b: &str) -> Ordering {
    loop {
        let (digits_a, digits_b) = (leading_digits(a), leading_digits(b));
        if !digits_a.is_empty() && !digits_b.is_empty() {
            // 桁数に上限が無いので数値にはせず、先頭の 0 を除いた長さ → 文字の順で比べる
            let value = |digits: &'_ str| digits.trim_start_matches('0').to_owned();
            let (x, y) = (value(digits_a), value(digits_b));
            let order = x.len().cmp(&y.len()).then_with(|| x.cmp(&y));
            if order.is_ne() {
                return order;
            }
            a = &a[digits_a.len()..];
            b = &b[digits_b.len()..];
            continue;
        }
        let (mut rest_a, mut rest_b) = (a.chars(), b.chars());
        match (rest_a.next(), rest_b.next()) {
            (Some(x), Some(y)) if x == y => {
                a = rest_a.as_str();
                b = rest_b.as_str();
            }
            (x, y) => return x.cmp(&y),
        }
    }
}

fn leading_digits(text: &str) -> &str {
    let end = text
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(text.len());
    &text[..end]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 見本は並べ終えた形。どの 2 つを取っても、前にあるほうが小さい
    #[test]
    fn every_pair_in_the_shared_sample_is_ordered() {
        let sorted: Vec<String> =
            serde_json::from_str(include_str!("../tests/fixtures/name_order.json")).unwrap();
        for (i, a) in sorted.iter().enumerate() {
            for (j, b) in sorted.iter().enumerate() {
                assert_eq!(compare_names(a, b), i.cmp(&j), "{a} と {b}");
            }
        }
    }
}
