//! 取り込んだエンコーダの出力が、上流の `jpeg-encoder` 0.7.1 とバイト単位で同じであること。
//!
//! 期待値は自分で計算せず、上流に同じ設定で書かせた出力を基準にする（spec「出力はバイト一致」）。
//! 設定は上流・取り込み版の両方へ同じ値で渡す。

/// 画素の中身。どちらも決定的
#[derive(Clone, Copy, Debug)]
enum Content {
    /// 位置から作る滑らかな値（量子化後に 0 が多く並ぶ）
    Gradient,
    /// 固定の種の LCG（高周波で、Huffman 表が偏らない）
    Noise,
}

#[derive(Clone, Copy, Debug)]
enum Color {
    Luma,
    Rgb,
    Rgba,
    Bgr,
    Cmyk,
}

impl Color {
    fn bytes_per_pixel(self) -> usize {
        match self {
            Color::Luma => 1,
            Color::Rgb | Color::Bgr => 3,
            Color::Rgba | Color::Cmyk => 4,
        }
    }
}

#[derive(Clone, Copy, Debug)]
enum Tables {
    Default,
    /// 任意の固定の 64 要素
    Custom,
}

#[derive(Clone, Debug)]
struct Case {
    width: u16,
    height: u16,
    content: Content,
    quality: u8,
    /// `SamplingFactor` の名前（`F_2_2` など）。両クレートの enum へ対応づける
    sampling: &'static str,
    average: bool,
    tables: Tables,
    optimize: bool,
    progressive: bool,
    restart_interval: Option<u16>,
    color: Color,
    icc_len: Option<usize>,
    exif: Option<Vec<u8>>,
}

impl Case {
    fn new(width: u16, height: u16) -> Case {
        Case {
            width,
            height,
            content: Content::Gradient,
            quality: 90,
            sampling: "F_2_2",
            average: true,
            tables: Tables::Default,
            optimize: true,
            progressive: false,
            restart_interval: None,
            color: Color::Rgb,
            icc_len: None,
            exif: None,
        }
    }
}

fn pixels(case: &Case) -> Vec<u8> {
    let bpp = case.color.bytes_per_pixel();
    let (w, h) = (usize::from(case.width), usize::from(case.height));
    let mut out = Vec::with_capacity(w * h * bpp);
    let mut state: u32 = 0x1234_5678;
    for y in 0..h {
        for x in 0..w {
            for c in 0..bpp {
                out.push(match case.content {
                    Content::Gradient => ((x * 3 + y * 2 + c * 61) / 2 % 256) as u8,
                    Content::Noise => {
                        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                        (state >> 24) as u8
                    }
                });
            }
        }
    }
    out
}

fn custom_table() -> Box<[u16; 64]> {
    let mut t = [0u16; 64];
    for (i, v) in t.iter_mut().enumerate() {
        *v = ((i * 7) % 50 + 2) as u16;
    }
    Box::new(t)
}

/// 同じ設定で `$k`（`picture_tool_jpeg` か `jpeg_encoder`）に書かせる。型が別なのでマクロで共通にする
macro_rules! encode_with {
    ($k:ident, $case:expr) => {{
        use $k::{
            ChromaSubsamplingMethod, ColorType, Encoder, QuantizationTableType, SamplingFactor,
        };
        let case: &Case = $case;
        let mut bytes = Vec::new();
        let mut e = Encoder::new(&mut bytes, case.quality);
        e.set_sampling_factor(match case.sampling {
            "F_1_1" => SamplingFactor::F_1_1,
            "F_2_1" => SamplingFactor::F_2_1,
            "F_1_2" => SamplingFactor::F_1_2,
            "F_2_2" => SamplingFactor::F_2_2,
            "F_4_1" => SamplingFactor::F_4_1,
            "F_4_2" => SamplingFactor::F_4_2,
            "F_1_4" => SamplingFactor::F_1_4,
            "F_2_4" => SamplingFactor::F_2_4,
            other => panic!("unknown sampling {other}"),
        });
        e.set_chroma_subsampling_method(if case.average {
            ChromaSubsamplingMethod::Average
        } else {
            ChromaSubsamplingMethod::Nearest
        });
        if let Tables::Custom = case.tables {
            e.set_quantization_tables(
                QuantizationTableType::Custom(custom_table()),
                QuantizationTableType::Custom(custom_table()),
            );
        }
        e.set_optimized_huffman_tables(case.optimize);
        e.set_progressive(case.progressive);
        if let Some(n) = case.restart_interval {
            e.set_restart_interval(n);
        }
        if let Some(n) = case.icc_len {
            let icc: Vec<u8> = (0..n).map(|i| (i % 251) as u8).collect();
            e.add_icc_profile(&icc).unwrap();
        }
        if let Some(exif) = &case.exif {
            e.add_exif_metadata(exif).unwrap();
        }
        let color = match case.color {
            Color::Luma => ColorType::Luma,
            Color::Rgb => ColorType::Rgb,
            Color::Rgba => ColorType::Rgba,
            Color::Bgr => ColorType::Bgr,
            Color::Cmyk => ColorType::Cmyk,
        };
        e.encode(&pixels(case), case.width, case.height, color)
            .expect("encode");
        bytes
    }};
}

/// 取り込み版と上流が同じバイト列を出すこと
fn assert_same(case: &Case) {
    let ours = encode_with!(picture_tool_jpeg, case);
    let upstream = encode_with!(jpeg_encoder, case);
    assert!(
        upstream.len() > 2 && upstream.starts_with(&[0xFF, 0xD8]),
        "上流の出力が JPEG になっていない: {case:?}"
    );
    assert_eq!(ours, upstream, "{case:?}");
}

const SIZES: [(u16, u16); 8] = [
    (1, 1),
    (7, 9),
    (8, 8),
    (16, 16),
    (17, 33),
    (33, 17),
    (100, 75),
    (64, 48),
];
const SAMPLINGS: [&str; 8] = [
    "F_1_1", "F_2_1", "F_1_2", "F_2_2", "F_4_1", "F_4_2", "F_1_4", "F_2_4",
];
const CONTENTS: [Content; 2] = [Content::Gradient, Content::Noise];

#[test]
fn optimized_rgb_matches_upstream() {
    for (w, h) in SIZES {
        for content in CONTENTS {
            for quality in [20, 49, 50, 90, 100] {
                for sampling in SAMPLINGS {
                    for average in [false, true] {
                        assert_same(&Case {
                            content,
                            quality,
                            sampling,
                            average,
                            ..Case::new(w, h)
                        });
                    }
                }
            }
        }
    }
}

#[test]
fn optimized_rgb_with_custom_tables_matches_upstream() {
    for (w, h) in SIZES {
        for content in CONTENTS {
            for sampling in ["F_1_1", "F_2_2"] {
                assert_same(&Case {
                    content,
                    sampling,
                    tables: Tables::Custom,
                    ..Case::new(w, h)
                });
            }
        }
    }
}

#[test]
fn other_rgb_layouts_match_upstream() {
    for (w, h) in SIZES {
        for content in CONTENTS {
            for color in [Color::Rgba, Color::Bgr] {
                for sampling in ["F_1_1", "F_2_2"] {
                    assert_same(&Case {
                        content,
                        color,
                        sampling,
                        ..Case::new(w, h)
                    });
                }
            }
        }
    }
}

#[test]
fn fallback_paths_match_upstream() {
    for (w, h) in [(7, 9), (17, 33), (100, 75)] {
        for content in CONTENTS {
            for optimize in [false, true] {
                let base = Case {
                    content,
                    optimize,
                    ..Case::new(w, h)
                };
                // 最適化なし: interleaved に入る F_2_2 と入らない F_4_2
                for sampling in ["F_2_2", "F_4_2"] {
                    assert_same(&Case {
                        sampling,
                        ..base.clone()
                    });
                }
                assert_same(&Case {
                    progressive: true,
                    ..base.clone()
                });
                // 上流は最適化ありとリスタートの併用で、DC の頻度をリセット抜きで数えるため
                // 表に無い符号を引いて panic する（debug_assert）。比べられるのは最適化なしだけ
                if !optimize {
                    assert_same(&Case {
                        restart_interval: Some(4),
                        ..base.clone()
                    });
                }
                for color in [Color::Luma, Color::Cmyk] {
                    assert_same(&Case {
                        color,
                        ..base.clone()
                    });
                }
            }
        }
    }
}

#[test]
fn app_segments_match_upstream() {
    // 70,000B は 1 つの APP2 に収まらず分割される
    assert_same(&Case {
        icc_len: Some(70_000),
        exif: Some((0..300).map(|i| (i % 256) as u8).collect()),
        ..Case::new(33, 17)
    });
    assert_same(&Case {
        icc_len: Some(70_000),
        ..Case::new(33, 17)
    });
    assert_same(&Case {
        exif: Some(vec![b'M', b'M', 0, 42, 0, 0, 0, 8]),
        ..Case::new(33, 17)
    });
}

/// 表を最適化する経路のシンボル列は固定の大きさ（数 KiB）の塊に分けて持つ。
/// 継ぎ目を何度もまたぐ大きさ（成分ごとに数十個の塊）でも比べる
#[test]
fn image_spanning_many_symbol_chunks_matches_upstream() {
    for sampling in ["F_1_1", "F_2_2"] {
        let case = Case {
            content: Content::Noise,
            quality: 100,
            sampling,
            ..Case::new(401, 303)
        };
        // 前提: シンボル列が多くの塊にまたがること（塊の大きさが 64KiB でも 4 つを超える）
        let report = report_for(&case);
        assert!(
            report.symbol_bytes > 4 * 65_536,
            "塊の継ぎ目を通っていない: {report:?}"
        );
        assert_same(&case);
    }
}

/// `Case` の画素・品質・サンプリングで、取り込み版の報告を得る（RGB・最適化の有無だけを見る）
fn report_for(case: &Case) -> picture_tool_jpeg::EncodeReport {
    use picture_tool_jpeg::{Encoder, RgbImage, SamplingFactor};
    assert!(matches!(case.color, Color::Rgb), "RGB だけを扱う");
    let mut bytes = Vec::new();
    let mut e = Encoder::new(&mut bytes, case.quality);
    e.set_sampling_factor(match case.sampling {
        "F_1_1" => SamplingFactor::F_1_1,
        "F_2_2" => SamplingFactor::F_2_2,
        other => panic!("unknown sampling {other}"),
    });
    e.set_optimized_huffman_tables(case.optimize);
    let px = pixels(case);
    let image = RgbImage(&px, case.width, case.height);
    // `&T` も `ImageBuffer` として渡せる（core が同じ画像を何度も書くため）
    e.encode_image_with_report(&image).expect("encode")
}

#[test]
fn optimized_path_reports_its_symbols() {
    let report = report_for(&Case {
        content: Content::Noise,
        sampling: "F_1_1",
        ..Case::new(64, 48)
    });
    assert!(!report.two_pass, "{report:?}");
    assert!(report.symbol_bytes > 0, "{report:?}");
}

#[test]
fn fallback_path_reports_no_symbols() {
    let case = Case {
        content: Content::Noise,
        sampling: "F_1_1",
        ..Case::new(64, 48)
    };
    // 前提: 同じ画像を最適化ありで書けばシンボル列を持つ（0 なのが経路の違いによること）
    assert!(report_for(&case).symbol_bytes > 0);
    let report = report_for(&Case {
        optimize: false,
        ..case
    });
    assert_eq!(report.symbol_bytes, 0, "{report:?}");
    assert!(!report.two_pass, "{report:?}");
}

/// シンボル列は係数ブロックを丸ごと持つのではなく、0 でない係数の数で増減する
#[test]
fn symbol_bytes_track_detail() {
    let base = Case {
        sampling: "F_1_1",
        ..Case::new(64, 48)
    };
    let gradient = report_for(&Case {
        content: Content::Gradient,
        ..base.clone()
    });
    let noise = report_for(&Case {
        content: Content::Noise,
        ..base
    });
    assert!(
        gradient.symbol_bytes < noise.symbol_bytes,
        "gradient={gradient:?} noise={noise:?}"
    );
}
