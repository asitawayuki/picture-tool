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
    /// 入力が YCbCr（色変換なしで表を最適化する経路に入る）
    Ycbcr,
    Cmyk,
}

impl Color {
    fn bytes_per_pixel(self) -> usize {
        match self {
            Color::Luma => 1,
            Color::Rgb | Color::Bgr | Color::Ycbcr => 3,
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
    /// 取り込み版だけに渡すシンボル列の上限（バイト）。`None` は既定（上限なし）
    symbol_limit: Option<usize>,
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
            symbol_limit: None,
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

/// 同じ設定で `$k`（`picture_tool_jpeg` か `jpeg_encoder`）に書かせる。型が別なのでマクロで共通にする。
/// `$configure` は共通の設定の後にエンコーダ `$e` へ足す設定、`$method` は書く関数（`encode` など）。
/// `(出力, $method の戻り値)` を返す
macro_rules! encode_with {
    ($k:ident, $case:expr, $method:ident, |$e:ident| $configure:block) => {{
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
        {
            let $e = &mut e;
            $configure
        }
        let color = match case.color {
            Color::Luma => ColorType::Luma,
            Color::Rgb => ColorType::Rgb,
            Color::Rgba => ColorType::Rgba,
            Color::Bgr => ColorType::Bgr,
            Color::Ycbcr => ColorType::Ycbcr,
            Color::Cmyk => ColorType::Cmyk,
        };
        let out = e
            .$method(&pixels(case), case.width, case.height, color)
            .expect("encode");
        (bytes, out)
    }};
}

/// 取り込み版と上流が同じバイト列を出すこと
fn assert_same(case: &Case) {
    same_as_upstream(case);
}

/// 取り込み版と上流が同じバイト列を出すことを確かめ、取り込み版の報告を返す
fn same_as_upstream(case: &Case) -> picture_tool_jpeg::EncodeReport {
    let (ours, report) = encode_with!(picture_tool_jpeg, case, encode_with_report, |e| {
        if let Some(limit) = case.symbol_limit {
            e.set_symbol_limit(limit);
        }
    });
    let (upstream, ()) = encode_with!(jpeg_encoder, case, encode, |_e| {});
    assert!(
        upstream.len() > 2 && upstream.starts_with(&[0xFF, 0xD8]),
        "上流の出力が JPEG になっていない: {case:?}"
    );
    assert_eq!(ours, upstream, "{case:?}");
    report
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

/// 上限 0 では最初のシンボルから 2 パスになる。1 パスの比較と同じ組み合わせで上流と同じ
#[test]
fn two_pass_matches_upstream() {
    for (w, h) in SIZES {
        for content in CONTENTS {
            for quality in [20, 49, 50, 90, 100] {
                for sampling in SAMPLINGS {
                    for average in [false, true] {
                        let case = Case {
                            content,
                            quality,
                            sampling,
                            average,
                            symbol_limit: Some(0),
                            ..Case::new(w, h)
                        };
                        let report = same_as_upstream(&case);
                        assert!(report.two_pass, "{case:?} {report:?}");
                    }
                }
            }
        }
    }
}

/// シンボル列を途中まで積んでから 2 パスに切り替えても、上流と同じ
#[test]
fn switching_midway_matches_upstream() {
    for sampling in ["F_1_1", "F_2_2"] {
        let base = Case {
            content: Content::Noise,
            quality: 90,
            sampling,
            ..Case::new(100, 75)
        };
        let unlimited = same_as_upstream(&base);
        // 前提: 上限なしではシンボル列を持つ 1 パス
        assert!(unlimited.symbol_bytes > 0, "{unlimited:?}");
        assert!(!unlimited.two_pass, "{unlimited:?}");

        for limit in [unlimited.symbol_bytes / 3, 1] {
            let report = same_as_upstream(&Case {
                symbol_limit: Some(limit),
                ..base.clone()
            });
            assert!(report.two_pass, "limit={limit} {report:?}");
            if limit > 1 {
                // 前提: 1/3 では、切り替える前にシンボル列を積んでいる（最初から 2 パスではない）
                assert!(report.symbol_bytes > 0, "limit={limit} {report:?}");
            }
        }
    }
}

/// シンボル列に確保した容量は、上限を超えない。上限なしで確保した量ちょうどなら 1 パスに収まる
#[test]
fn symbol_bytes_never_exceed_the_limit() {
    for sampling in ["F_1_1", "F_2_2"] {
        let base = Case {
            content: Content::Noise,
            quality: 90,
            sampling,
            ..Case::new(100, 75)
        };
        let unlimited = same_as_upstream(&base).symbol_bytes;
        // 前提: 1000 と 1/3 が、どれも途中の値になる大きさ
        assert!(unlimited / 3 > 1000, "unlimited={unlimited}");

        for limit in [0, 1, 1000, unlimited / 3, unlimited] {
            let report = same_as_upstream(&Case {
                symbol_limit: Some(limit),
                ..base.clone()
            });
            assert!(report.symbol_bytes <= limit, "limit={limit} {report:?}");
            assert_eq!(
                report.two_pass,
                limit < unlimited,
                "limit={limit} {report:?}"
            );
        }
    }
}

/// 入力の `ColorType::Ycbcr` も表を最適化する経路に入る。1 パス・2 パスのどちらでも上流と同じ
#[test]
fn ycbcr_input_matches_upstream() {
    for (w, h) in SIZES {
        for content in CONTENTS {
            for sampling in ["F_1_1", "F_2_2"] {
                for symbol_limit in [None, Some(0)] {
                    let case = Case {
                        content,
                        sampling,
                        color: Color::Ycbcr,
                        symbol_limit,
                        ..Case::new(w, h)
                    };
                    let report = same_as_upstream(&case);
                    assert_eq!(
                        report.two_pass,
                        symbol_limit.is_some(),
                        "{case:?} {report:?}"
                    );
                }
            }
        }
    }
}

/// 2 パスの書き出しで使う 1 成分ぶんの行は、3 成分を一度に作る行の同じ成分と同じ
#[test]
fn fill_buffer_matches_fill_buffers() {
    use picture_tool_jpeg::{ImageBuffer, RgbImage};
    // 幅 37 は、`fill_buffers` が 16 画素ずつ処理する残りの画素も含む
    let case = Case {
        content: Content::Noise,
        ..Case::new(37, 3)
    };
    let px = pixels(&case);
    let image = RgbImage(&px, case.width, case.height);
    let mut all: [Vec<u8>; 4] = Default::default();
    image.fill_buffers(1, &mut all);
    assert_eq!(all[0].len(), 37, "前提: 1 行ぶんを作っている");
    for (component, expected) in all.iter().take(3).enumerate() {
        let mut one = Vec::new();
        image.fill_buffer(1, component, &mut one);
        assert_eq!(&one, expected, "component={component}");
    }
}

/// 2 パスの書き出すパスは、`&T` で渡しても `T` の `fill_buffer` を使う（出力は既定の実装でも同じで、
/// 違いは 3 成分を作って 1 つを捨てる遅さだけなので、呼ばれた回数で確かめる）
#[test]
fn two_pass_reaches_fill_buffer_through_a_reference() {
    use picture_tool_jpeg::{Encoder, ImageBuffer, JpegColorType, RgbImage};
    use std::cell::Cell;

    /// `RgbImage` に任せ、`fill_buffer` が呼ばれた回数を数える
    struct Counting<'a> {
        inner: RgbImage<'a>,
        fill_buffer_calls: Cell<usize>,
    }

    impl ImageBuffer for Counting<'_> {
        fn get_jpeg_color_type(&self) -> JpegColorType {
            self.inner.get_jpeg_color_type()
        }
        fn width(&self) -> u16 {
            self.inner.width()
        }
        fn height(&self) -> u16 {
            self.inner.height()
        }
        fn fill_buffers(&self, y: u16, buffers: &mut [Vec<u8>; 4]) {
            self.inner.fill_buffers(y, buffers)
        }
        fn fill_buffer(&self, y: u16, component: usize, buffer: &mut Vec<u8>) {
            self.fill_buffer_calls.set(self.fill_buffer_calls.get() + 1);
            self.inner.fill_buffer(y, component, buffer)
        }
    }

    let case = Case {
        content: Content::Noise,
        ..Case::new(37, 21)
    };
    let px = pixels(&case);
    let image = Counting {
        inner: RgbImage(&px, case.width, case.height),
        fill_buffer_calls: Cell::new(0),
    };
    let mut bytes = Vec::new();
    let mut e = Encoder::new(&mut bytes, case.quality);
    e.set_optimized_huffman_tables(true);
    e.set_symbol_limit(0);
    let report = e.encode_image_with_report(&image).expect("encode");
    // 前提: 2 パスの書き出すパス（成分ごとに行を作る）を通っている
    assert!(report.two_pass, "{report:?}");
    assert!(image.fill_buffer_calls.get() > 0);
}
