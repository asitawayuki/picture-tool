//! Exifフレーム v2 統合テスト
//!
//! 仕様の出所:
//! - README.md「動作仕様」（4:5 への変換、元の画像ファイルは上書きしない）
//! - docs/superpowers/specs/2026-03-29-exif-frame-v2-design.md
//! - 全体レビュー修正計画 S4（4:5 は厳密比較、crop/quality の無視は出力比率で検証）
use picture_tool_core::exif_frame::*;
use picture_tool_core::*;
use std::path::PathBuf;
use tempfile::TempDir;

fn create_test_image(width: u32, height: u32) -> image::DynamicImage {
    image::DynamicImage::ImageRgb8(image::RgbImage::new(width, height))
}

fn default_exif() -> ExifInfo {
    ExifInfo {
        camera_make: Some("SONY".to_string()),
        camera_model: Some("ILCE-7M4".to_string()),
        lens_model: Some("FE 24-70mm F2.8 GM II".to_string()),
        focal_length: Some("35mm".to_string()),
        f_number: Some("f/2.8".to_string()),
        shutter_speed: Some("1/250s".to_string()),
        iso: Some(400),
        date_taken: None,
        orientation: None,
    }
}

/// ユーザー設定ディレクトリに依存しない（＝実行環境で結果が変わらない）アセット
fn default_assets() -> ExifAssets {
    ExifAssets::load(AssetDirs {
        user_logos_dir: None,
        user_fonts_dir: None,
        user_model_map: None,
        user_presets_dir: None,
    })
    .expect("bundled exif assets must load")
}

/// 一時ディレクトリにテスト用JPEGファイルを書き出して PathBuf を返す
fn write_test_jpeg(dir: &TempDir, width: u32, height: u32, name: &str) -> PathBuf {
    let path = dir.path().join(name);
    let img = create_test_image(width, height);
    img.save(&path).expect("Failed to save test JPEG");
    path
}

/// 出力 4:5 は「おおむね 0.8」ではなく整数比の厳密条件。
/// 許容誤差つきの比較では 1px のずれを原理的に検出できない（S4-C1）。
fn assert_exactly_4_5(img: &image::DynamicImage, ctx: &str) {
    assert_eq!(
        img.width() * 5,
        img.height() * 4,
        "expected an exact 4:5 canvas, got {}x{} ({})",
        img.width(),
        img.height(),
        ctx
    );
}

// ---- Test 1: 横構図 → 4:5 ----

#[test]
fn pad_exif_landscape_produces_4_5() {
    let result = render_exif_frame(
        &create_test_image(1200, 800),
        &default_exif(),
        &ExifFrameConfig::default(),
        &BackgroundColor::Black,
        &default_assets(),
    )
    .unwrap()
    .image;
    assert_exactly_4_5(&result, "landscape 1200x800");
}

// ---- Test 2: 縦構図 → 4:5 ----

#[test]
fn pad_exif_portrait_produces_4_5() {
    let result = render_exif_frame(
        &create_test_image(800, 1200),
        &default_exif(),
        &ExifFrameConfig::default(),
        &BackgroundColor::White,
        &default_assets(),
    )
    .unwrap()
    .image;
    assert_exactly_4_5(&result, "portrait 800x1200");
}

// ---- Test 3: 既に4:5 → 正常に処理できる ----

#[test]
fn pad_exif_already_4_5_still_works() {
    let result = render_exif_frame(
        &create_test_image(800, 1000),
        &default_exif(),
        &ExifFrameConfig::default(),
        &BackgroundColor::Black,
        &default_assets(),
    )
    .unwrap()
    .image;
    assert_exactly_4_5(&result, "already 4:5 800x1000");
}

/// 4の倍数・5の倍数に揃っていない実写サイズでも 4:5 が崩れないこと。
/// 従来のテストが 20 の倍数しか使っていなかったために C1 が素通りした。
#[test]
fn pad_exif_produces_exact_4_5_for_non_round_sizes() {
    let assets = default_assets();
    // 高解像度の網羅は layout 側のユニットテストが担う（あちらは計算だけなので一瞬）。
    // ここは「レイアウト結果どおりにキャンバスが作られるか」の確認なので、
    // Lanczos3 リサイズが現実的な時間で終わるサイズに絞る。
    for (w, h) in [(400, 501), (399, 502), (401, 499), (1001, 1000), (207, 203)] {
        for position in [
            ExifPosition::Auto,
            ExifPosition::Bottom,
            ExifPosition::Top,
            ExifPosition::Right,
            ExifPosition::Left,
        ] {
            let config = ExifFrameConfig {
                position,
                ..Default::default()
            };
            let result = render_exif_frame(
                &create_test_image(w, h),
                &default_exif(),
                &config,
                &BackgroundColor::Black,
                &assets,
            )
            .unwrap()
            .image;
            assert_exactly_4_5(&result, &format!("{}x{} position={:?}", w, h, position));
        }
    }
}

// ---- Test 4: EXIF情報なし → クラッシュしない ----

#[test]
fn pad_exif_no_exif_data_doesnt_crash() {
    let result = render_exif_frame(
        &create_test_image(1200, 800),
        &ExifInfo::default(), // 全フィールドNone
        &ExifFrameConfig::default(),
        &BackgroundColor::Black,
        &default_assets(),
    );
    assert!(
        result.is_ok(),
        "render_exif_frame should not crash with empty ExifInfo"
    );
}

/// 短辺が閾値未満の画像は Exif フレームを諦めるが、
/// **4:5 への変換は放棄しない**（skip_exif は「Exif を描かない」であって
/// 「何もしない」ではない）。
#[test]
fn tiny_image_skips_exif_but_still_becomes_4_5() {
    let result = render_exif_frame(
        &create_test_image(150, 100),
        &default_exif(),
        &ExifFrameConfig::default(),
        &BackgroundColor::Black,
        &default_assets(),
    )
    .unwrap()
    .image;
    assert_exactly_4_5(&result, "tiny 150x100 (skip_exif path)");
    assert!(
        result.width() >= 150 && result.height() >= 100,
        "the photo must still fit inside the canvas, got {}x{}",
        result.width(),
        result.height()
    );
}

/// 仕様: フォントが読めなければ Exif フレームを諦めて pad にフォールバックし、
/// その事実を warnings で呼び出し元に伝える。panic してはならない（S4-C5）。
#[test]
fn unloadable_font_falls_back_to_pad_with_a_warning() {
    let tmp = TempDir::new().unwrap();
    let input = write_test_jpeg(&tmp, 1200, 800, "input_badfont.jpg");

    let config = ProcessingConfig {
        mode: ConversionMode::Pad,
        bg_color: BackgroundColor::Black,
        quality: 85,
        max_size_mb: 8,
        delete_originals: false,
        max_width: None,
    };
    let ef_config = ExifFrameConfig {
        font: FontConfig {
            font_path: Some("/nonexistent/definitely-not-a-font.ttf".to_string()),
            ..Default::default()
        },
        ..Default::default()
    };

    let result = process_image(
        &input,
        tmp.path(),
        &config,
        Some(&ef_config),
        Some(&default_assets()),
    )
    .expect("a broken font must not fail the whole conversion");

    assert!(
        result.warnings.iter().any(|w| w.contains("Exif frame")),
        "the fallback must be reported to the caller, got {:?}",
        result.warnings
    );
    let out = image::open(&result.output_path).unwrap();
    assert_exactly_4_5(&out, "pad fallback output");
}

// ---- Test 5: Cropモードは exif_frame 設定を無視する ----

/// 「無視する」を出力で検証する。`is_ok()` だけだと Exif フレームが
/// 誤って適用されてもテストは通ってしまう。
#[test]
fn crop_mode_ignores_exif_frame_config() {
    let tmp = TempDir::new().unwrap();
    let input = write_test_jpeg(&tmp, 1200, 800, "input_crop.jpg");

    let config = ProcessingConfig {
        mode: ConversionMode::Crop,
        bg_color: BackgroundColor::Black,
        quality: 85,
        max_size_mb: 8,
        delete_originals: false,
        max_width: None,
    };

    let result = process_image(
        &input,
        tmp.path(),
        &config,
        Some(&ExifFrameConfig::default()),
        Some(&default_assets()),
    )
    .expect("crop mode with exif config should succeed");

    // crop は元画像から 4:5 を切り出す。パディングもExifバーも足さないので
    // 高さは変わらず、幅だけが 4:5 になるまで削られる。
    let out = image::open(&result.output_path).unwrap();
    assert_exactly_4_5(&out, "crop mode output");
    assert_eq!(out.height(), 800, "crop must not add or remove height");
    assert_eq!(out.width(), 640, "1200x800 cropped to 4:5 is 640x800");
}

// ---- Test 6: Qualityモードは exif_frame 設定を無視する ----

#[test]
fn quality_mode_ignores_exif_frame_config() {
    let tmp = TempDir::new().unwrap();
    // 4:5 でないサイズを使う。800x1000 だと「何もしない」と
    // 「4:5に変換した」を出力から区別できない。
    let input = write_test_jpeg(&tmp, 1200, 800, "input_quality.jpg");

    let config = ProcessingConfig {
        mode: ConversionMode::Quality,
        bg_color: BackgroundColor::White,
        quality: 90,
        max_size_mb: 8,
        delete_originals: false,
        max_width: None,
    };

    let result = process_image(
        &input,
        tmp.path(),
        &config,
        Some(&ExifFrameConfig::default()),
        Some(&default_assets()),
    )
    .expect("quality mode with exif config should succeed");

    let out = image::open(&result.output_path).unwrap();
    assert_eq!(
        (out.width(), out.height()),
        (1200, 800),
        "quality mode must preserve the original dimensions"
    );
}

// =========================================================
// プレビュー生成（S6-M16 で GUI から core に移した経路）
// =========================================================

/// data URI の prefix を持たない生の base64 を JPEG としてデコードする
fn decode_preview(base64_jpeg: &str) -> image::DynamicImage {
    use base64::Engine as _;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(base64_jpeg)
        .expect("preview must be valid base64");
    image::load_from_memory(&bytes).expect("preview must be a decodable JPEG")
}

#[test]
fn exif_frame_preview_is_exactly_4_5() {
    // プレビューは「出力がどう見えるか」を示すものなので、出力と同じく
    // 厳密な 4:5 でなければならない（S4-C1 と同じ不変条件）。
    // 4 の倍数にも 5 の倍数にも揃っていないサイズを使う。
    let tmp = TempDir::new().unwrap();
    let input = write_test_jpeg(&tmp, 400, 501, "photo.jpg");

    let base64 = generate_exif_frame_preview_base64(
        &ExifFramePreviewSource::load(&input, 400).unwrap(),
        &ExifFrameConfig::default(),
        &BackgroundColor::White,
        &default_assets(),
    )
    .expect("preview generation must succeed")
    .base64;

    let preview = decode_preview(&base64);
    let (w, h) = (preview.width(), preview.height());
    assert_eq!(
        w * 5,
        h * 4,
        "preview must be exactly 4:5 but was {}x{}",
        w,
        h
    );
}

#[test]
fn exif_frame_preview_fits_within_the_requested_size() {
    // プレビューは実寸ではなく指定した上限に収まる縮小版であること。
    // （縮小を飛ばすと巨大な base64 が webview に流れる）
    let tmp = TempDir::new().unwrap();
    let input = write_test_jpeg(&tmp, 2000, 2500, "big.jpg");

    let base64 = generate_exif_frame_preview_base64(
        &ExifFramePreviewSource::load(&input, 400).unwrap(),
        &ExifFrameConfig::default(),
        &BackgroundColor::White,
        &default_assets(),
    )
    .expect("preview generation must succeed")
    .base64;

    let preview = decode_preview(&base64);
    // Exif バーのぶんだけ元画像より大きくなるが、桁が変わるほどではない
    assert!(
        preview.width() <= 600 && preview.height() <= 700,
        "preview was not downscaled: {}x{}",
        preview.width(),
        preview.height()
    );
}

#[test]
fn exif_frame_preview_rejects_an_unreadable_file() {
    let tmp = TempDir::new().unwrap();
    let path = tmp.path().join("broken.jpg");
    std::fs::write(&path, b"not a JPEG").unwrap();

    assert!(ExifFramePreviewSource::load(&path, 400).is_err());
}

// =========================================================
// max_width と Exif フレームの相互作用（spec §8 / §9 #7, #9）
// =========================================================

/// テスト用: pad + Exif フレーム + max_width の設定
fn pad_exif_config(max_width: Option<u32>) -> ProcessingConfig {
    ProcessingConfig {
        mode: ConversionMode::Pad,
        bg_color: BackgroundColor::Black,
        quality: 85,
        max_size_mb: 8,
        delete_originals: false,
        max_width,
    }
}

/// 仕様: Exif フレームつきでも出力キャンバスは目標サイズちょうどに着地する（#7）。
///
/// **前提条件として「フレームが実際に描かれている」ことも確かめる。**
/// skip_exif に落ちていると、この検査は「フレームを描かなかったから寸法が合った」
/// だけで green になり、何も守らない（S4 で踏んだ罠。#9 が skip 時の警告を
/// 固定しているので、警告が無いことがフレーム描画の witness になる）。
#[test]
fn exif_frame_with_max_width_lands_exactly_on_the_target_canvas() {
    let tmp = TempDir::new().unwrap();
    let input = write_test_jpeg(&tmp, 3000, 2000, "framed.jpg");

    let result = process_image(
        &input,
        tmp.path(),
        &pad_exif_config(Some(1080)),
        Some(&ExifFrameConfig::default()),
        Some(&default_assets()),
    )
    .expect("pad + exif frame + max_width must succeed");

    // 前提条件: フレームが省略されていない
    assert!(
        !result
            .warnings
            .iter()
            .any(|w| w.contains("Exif frame skipped")),
        "前提が崩れている: フレームが描かれていないので寸法の検査に意味が無い ({:?})",
        result.warnings
    );

    let out = image::open(&result.output_path).unwrap();
    assert_eq!(
        (out.width(), out.height()),
        (1080, 1350),
        "max_width=1080 の出力は 1080x1350"
    );
    assert_exactly_4_5(&out, "framed output with max_width");
}

/// 仕様: 縮小の結果フレームが描けなくなったら、そのことを呼び出し元へ伝える（#9）。
///
/// 2376x400 のパノラマに max_width=1080 を指定すると写真が 1080x182 になり、
/// 短辺が MIN_SHORT_SIDE(200) を割ってフレームが消える。
/// max_width 無しなら短辺 400 でフレームは出るので、**この引き金は本機能が
/// 新設するもの**である。同じ入力の指定なし版を並べて、それを固定する。
#[test]
fn a_frame_dropped_by_the_width_limit_is_reported_in_warnings() {
    let tmp = TempDir::new().unwrap();
    let input = write_test_jpeg(&tmp, 2376, 400, "panorama.jpg");

    let without_limit = process_image(
        &input,
        tmp.path(),
        &pad_exif_config(None),
        Some(&ExifFrameConfig::default()),
        Some(&default_assets()),
    )
    .expect("pad + exif frame must succeed");
    assert!(
        !without_limit
            .warnings
            .iter()
            .any(|w| w.contains("Exif frame skipped")),
        "前提が崩れている: 上限なしでもフレームが出ていない ({:?})",
        without_limit.warnings
    );

    let with_limit = process_image(
        &input,
        tmp.path(),
        &pad_exif_config(Some(1080)),
        Some(&ExifFrameConfig::default()),
        Some(&default_assets()),
    )
    .expect("pad + exif frame + max_width must succeed");

    assert!(
        with_limit
            .warnings
            .iter()
            .any(|w| w.contains("Exif frame skipped")),
        "フレームが消えたことが呼び出し元に伝わっていない ({:?})",
        with_limit.warnings
    );
}

// =========================================================
// 帯の中の画素
// =========================================================

/// 帯の中で、背景とはっきり違う画素の位置。帯を横長に見たとき（縦の帯は時計回りに 90 度回して
/// 描くので、逆に戻したとき）の座標（左からの位置, 上からの位置）
fn ink_in_band(
    exif: &ExifInfo,
    config: &ExifFrameConfig,
    bg: BackgroundColor,
    (photo_w, photo_h): (u32, u32),
) -> (Vec<(u32, u32)>, u32) {
    let photo = image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(
        photo_w,
        photo_h,
        image::Rgb([128, 128, 128]),
    ));
    let layout = layout::calculate_pad_exif_layout(photo_w, photo_h, config);
    assert!(!layout.skip_exif, "前提: 帯を描く大きさ");
    let framed = render_exif_frame(&photo, exif, config, &bg, &default_assets()).unwrap();
    let band = framed.image.to_rgb8();
    let band = image::imageops::crop_imm(
        &band,
        layout.exif_area_x,
        layout.exif_area_y,
        layout.exif_area_width,
        layout.exif_area_height,
    )
    .to_image();
    let band = if layout.is_rotated {
        image::imageops::rotate270(&band)
    } else {
        band
    };
    let bg = i32::from(bg.to_rgba()[0]);
    // 2 段目の文字色（白背景で #888、黒背景で #aaa）と背景の差は 119 以上。字の縁は薄くなるので、その半分ほどから数える
    let ink = band
        .enumerate_pixels()
        .filter(|(_, _, p)| p.0.iter().any(|&c| (i32::from(c) - bg).abs() > 50))
        .map(|(x, y, _)| (x, y))
        .collect();
    (ink, band.height())
}

/// `keep` の項目だけを出す設定
fn only(keep: impl Fn(&mut DisplayItems), position: ExifPosition) -> ExifFrameConfig {
    let mut items = DisplayItems {
        maker_logo: false,
        lens_brand_logo: false,
        camera_model: false,
        lens_model: false,
        focal_length: false,
        f_number: false,
        shutter_speed: false,
        iso: false,
        date_taken: false,
        custom_text: false,
    };
    keep(&mut items);
    ExifFrameConfig {
        position,
        items,
        custom_text: "photo by me".to_string(),
        ..Default::default()
    }
}

const POSITIONS_AND_PHOTOS: [(ExifPosition, (u32, u32)); 4] = [
    (ExifPosition::Bottom, (1500, 1000)),
    (ExifPosition::Top, (1500, 1000)),
    (ExifPosition::Right, (1000, 1500)),
    (ExifPosition::Left, (1000, 1500)),
];

/// 白黒どちらの背景でも、どの向きの帯でも、2 段の文字が読める。1 段目が上、2 段目が下
#[test]
fn both_lines_of_text_are_legible_on_either_background() {
    let exif = default_exif();
    for (position, photo) in POSITIONS_AND_PHOTOS {
        for bg in [BackgroundColor::White, BackgroundColor::Black] {
            let ctx = format!("{position:?} {bg:?}");
            let config = only(
                |items| {
                    items.camera_model = true;
                    items.iso = true;
                },
                position,
            );
            let (ink, thickness) = ink_in_band(&exif, &config, bg, photo);
            let upper = ink.iter().filter(|(_, y)| *y < thickness / 2).count();
            let lower = ink.len() - upper;
            // カメラ名は 8 文字、ISO は 7 文字。どちらも薄い線だけでなく字の画素がある
            assert!(upper > 100, "{ctx}: 1 段目が読めない（{upper} 画素）");
            assert!(lower > 100, "{ctx}: 2 段目が読めない（{lower} 画素）");
        }
    }
}

/// どの項目も、入れると帯に出て、切ると出ない
#[test]
fn every_display_item_is_drawn_only_when_it_is_on() {
    let exif = ExifInfo {
        date_taken: Some("2026-12-25 10:00:00".to_string()),
        ..default_exif()
    };
    let size = (1500, 1000);
    let bg = BackgroundColor::White;
    let (none, _) = ink_in_band(&exif, &only(|_| {}, ExifPosition::Bottom), bg, size);
    assert_eq!(none, [], "全部切れば何も描かない");

    type TurnOn = fn(&mut DisplayItems);
    let items: [(&str, TurnOn); 10] = [
        ("maker_logo", |i| i.maker_logo = true),
        ("lens_brand_logo", |i| i.lens_brand_logo = true),
        ("camera_model", |i| i.camera_model = true),
        ("lens_model", |i| i.lens_model = true),
        ("focal_length", |i| i.focal_length = true),
        ("f_number", |i| i.f_number = true),
        ("shutter_speed", |i| i.shutter_speed = true),
        ("iso", |i| i.iso = true),
        ("date_taken", |i| i.date_taken = true),
        ("custom_text", |i| i.custom_text = true),
    ];
    let mut seen: Vec<(&str, Vec<(u32, u32)>)> = Vec::new();
    for (name, turn_on) in items {
        let (ink, _) = ink_in_band(&exif, &only(turn_on, ExifPosition::Bottom), bg, size);
        assert!(!ink.is_empty(), "{name}: 何も描かれない");
        for (other, drawn) in &seen {
            assert_ne!(drawn, &ink, "{name} と {other} が同じ絵になった");
        }
        seen.push((name, ink));
    }
}

/// メーカーロゴは帯の始まり、レンズのロゴは終わりに置く。縦の帯は時計回りに回すので、上から下へ読む
#[test]
fn logos_sit_at_the_ends_of_the_band_in_every_orientation() {
    for (position, photo) in POSITIONS_AND_PHOTOS {
        let xs = |keep: fn(&mut DisplayItems)| {
            let (ink, _) = ink_in_band(
                &default_exif(),
                &only(keep, position),
                BackgroundColor::White,
                photo,
            );
            assert!(!ink.is_empty(), "{position:?}");
            let xs = ink.into_iter().map(|(x, _)| x);
            (xs.clone().min().unwrap(), xs.max().unwrap())
        };
        let (maker_start, maker_end) = xs(|i| i.maker_logo = true);
        let (lens_start, lens_end) = xs(|i| i.lens_brand_logo = true);
        assert!(maker_start < 40, "{position:?}: {maker_start}");
        assert!(maker_end < lens_start, "{position:?}");
        assert!(lens_end > 1000, "{position:?}: {lens_end}");
    }
}

/// レンズのロゴは 2 段目の文字の 1.2 倍の高さいっぱいに描く（画像の余白で縮まない）。
/// 黒い背景では字も読める
#[test]
fn the_g_master_logo_fills_its_height_and_is_legible_on_black() {
    for bg in [BackgroundColor::White, BackgroundColor::Black] {
        let config = only(|i| i.lens_brand_logo = true, ExifPosition::Bottom);
        let (ink, _) = ink_in_band(&default_exif(), &config, bg, (1500, 1000));
        let span = |of: fn(&(u32, u32)) -> u32| {
            let values = ink.iter().map(of);
            values.clone().max().unwrap() - values.min().unwrap() + 1
        };
        // 短辺 1000 の 1.8% の 1.2 倍 = 21px。横は 167:47
        let (width, height) = (span(|p| p.0), span(|p| p.1));
        assert!((19..=21).contains(&height), "{bg:?}: 高さ {height}");
        assert!(
            (70..=75).contains(&width),
            "{bg:?}: 幅 {width}（字まで見える）"
        );
    }
}

/// 文字の設定を大きくすると、出力の字も大きくなる（帯の太さで頭打ちにならない）
#[test]
fn larger_font_settings_draw_larger_text() {
    let text_height = |primary_size: f32, secondary_size: f32, keep: fn(&mut DisplayItems)| {
        let mut config = only(keep, ExifPosition::Bottom);
        config.font.primary_size = primary_size;
        config.font.secondary_size = secondary_size;
        let (ink, _) = ink_in_band(
            &default_exif(),
            &config,
            BackgroundColor::White,
            (1500, 1000),
        );
        let ys = ink.iter().map(|p| p.1);
        ys.clone().max().unwrap() - ys.min().unwrap() + 1
    };
    let primary =
        [0.015, 0.025, 0.035, 0.05].map(|s| text_height(s, 0.018, |i| i.camera_model = true));
    let secondary = [0.01, 0.018, 0.025, 0.035].map(|s| text_height(0.025, s, |i| i.iso = true));
    for heights in [primary, secondary] {
        assert!(heights.is_sorted_by(|a, b| a < b), "{heights:?}");
        let ratio = f64::from(heights[3]) / f64::from(heights[1]);
        assert!(
            (1.75..=2.15).contains(&ratio),
            "既定のほぼ 2 倍になる: {heights:?}"
        );
    }
}
