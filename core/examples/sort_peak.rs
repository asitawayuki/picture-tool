//! 配布用 JPEG（撮影日での振り分け）1 枚のピーク RSS 計測。
//! `sort_peak <jxl> <dest.jpg> [quality]`。見積もりを stderr に出し、1 枚を作る（予算は借りない）。
//! `/usr/bin/time -f "%M %e"` で包んで使う（`docs/superpowers/plans/2026-11-25-sort-by-date.md` の実施メモ Task 5）

use std::path::Path;

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let (Some(jxl), Some(dest)) = (args.get(1), args.get(2)) else {
        anyhow::bail!("usage: sort_peak <jxl> <dest.jpg> [quality]");
    };
    let quality = args.get(3).map_or(Ok(90), |q| q.parse())?;
    eprintln!(
        "estimate_sort: {}",
        picture_tool_core::estimate_sort(Path::new(jxl))?
    );
    let warnings = picture_tool_core::write_distribution_jpeg_for_measure(
        Path::new(jxl),
        quality,
        Path::new(dest),
    )?;
    for w in warnings {
        eprintln!("warning: {w}");
    }
    Ok(())
}
