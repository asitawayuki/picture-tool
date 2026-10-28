//! pad のキャンバスを画素として作らずにエンコーダへ渡す（spec 2026-10-28「2. pad のキャンバスを作らない」）。
//!
//! キャンバスの行は、写真（RGB8）・置く位置・背景色からエンコーダが求めるたびに作る。
//! 写真の行の色変換は取り込んだエンコーダの `RgbImage` に任せる（`RgbImage` を直接渡すのと
//! 同じ `rgb_to_ycbcr` を通るので、出力はキャンバスを作って渡したときとバイト単位で同じ）。

use picture_tool_jpeg::{ImageBuffer, JpegColorType, RgbImage, rgb_to_ycbcr};

/// 写真を背景色のキャンバスの中央に置いた画像。キャンバスの画素は持たない
///
/// `ImageBuffer` としての寸法は `u16` に切り詰める。寸法が `u16` に収まることは、
/// エンコードの前に `encode_with_limit` が確かめる（収まらなければ `Err` で、ここへは来ない）。
pub(crate) struct PaddedRgb {
    photo: image::RgbImage,
    width: u32,
    height: u32,
    /// 写真の左上の位置
    x: u32,
    y: u32,
    bg: [u8; 3],
    /// 背景色の YCbCr（行ごとに求め直さない）
    bg_ycbcr: [u8; 3],
}

impl PaddedRgb {
    /// `width`×`height` のキャンバスの中央に `photo` を置く（写真はキャンバスに収まること）
    pub(crate) fn new(photo: image::RgbImage, width: u32, height: u32, bg: [u8; 3]) -> Self {
        let (w, h) = photo.dimensions();
        assert!(
            w <= width && h <= height,
            "写真 {w}x{h} がキャンバス {width}x{height} に収まらない"
        );
        let (y, cb, cr) = rgb_to_ycbcr(bg[0], bg[1], bg[2]);
        PaddedRgb {
            photo,
            width,
            height,
            x: (width - w) / 2,
            y: (height - h) / 2,
            bg,
            bg_ycbcr: [y, cb, cr],
        }
    }

    pub(crate) fn width(&self) -> u32 {
        self.width
    }

    pub(crate) fn height(&self) -> u32 {
        self.height
    }

    /// キャンバスを画素として作る（最終縮小が効くときだけ使う）
    pub(crate) fn into_rgb_image(self) -> image::RgbImage {
        let mut canvas = image::RgbImage::from_pixel(self.width, self.height, image::Rgb(self.bg));
        image::imageops::replace(&mut canvas, &self.photo, self.x.into(), self.y.into());
        canvas
    }

    /// 写真の画素を `RgbImage` として見る（行の色変換をエンコーダの `RgbImage` に任せるため）
    fn photo_buffer(&self) -> RgbImage<'_> {
        let (w, h) = self.photo.dimensions();
        RgbImage(self.photo.as_raw(), w as u16, h as u16)
    }

    /// キャンバスの行 `y` が写真のどの行にあたるか（余白の行なら `None`）
    fn photo_row(&self, y: u16) -> Option<u16> {
        let row = u32::from(y).checked_sub(self.y)?;
        (row < self.photo.height()).then_some(row as u16)
    }

    /// 写真の左右の余白の幅
    fn margins(&self) -> (usize, usize) {
        let left = self.x as usize;
        (left, (self.width - self.photo.width()) as usize - left)
    }
}

/// `buffer` に `value` を `n` 個足す
fn push_n(buffer: &mut Vec<u8>, value: u8, n: usize) {
    buffer.resize(buffer.len() + n, value);
}

impl ImageBuffer for PaddedRgb {
    fn get_jpeg_color_type(&self) -> JpegColorType {
        JpegColorType::Ycbcr
    }

    fn width(&self) -> u16 {
        self.width as u16
    }

    fn height(&self) -> u16 {
        self.height as u16
    }

    fn fill_buffers(&self, y: u16, buffers: &mut [Vec<u8>; 4]) {
        let Some(row) = self.photo_row(y) else {
            for (buffer, &value) in buffers.iter_mut().zip(&self.bg_ycbcr) {
                push_n(buffer, value, self.width as usize);
            }
            return;
        };
        let (left, right) = self.margins();
        for (buffer, &value) in buffers.iter_mut().zip(&self.bg_ycbcr) {
            push_n(buffer, value, left);
        }
        self.photo_buffer().fill_buffers(row, buffers);
        for (buffer, &value) in buffers.iter_mut().zip(&self.bg_ycbcr) {
            push_n(buffer, value, right);
        }
    }

    fn fill_buffer(&self, y: u16, component: usize, buffer: &mut Vec<u8>) {
        let value = self.bg_ycbcr[component];
        let Some(row) = self.photo_row(y) else {
            push_n(buffer, value, self.width as usize);
            return;
        };
        let (left, right) = self.margins();
        push_n(buffer, value, left);
        self.photo_buffer().fill_buffer(row, component, buffer);
        push_n(buffer, value, right);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::encode::{Embed, Pixels, encode_jpeg, encode_with_limit};
    use crate::exif_frame::layout::fit_to_4_5;

    const PHOTOS: [(u32, u32); 4] = [(37, 20), (20, 37), (9, 9), (1, 3)];
    const BACKGROUNDS: [[u8; 3]; 3] = [[255, 255, 255], [0, 0, 0], [12, 200, 77]];

    /// 決定的な擬似ノイズ（`smooth` なら滑らかな勾配）
    fn photo(w: u32, h: u32, smooth: bool) -> image::RgbImage {
        image::RgbImage::from_fn(w, h, |x, y| {
            if smooth {
                image::Rgb([(x * 255 / w) as u8, (y * 255 / h) as u8, 128])
            } else {
                let n = x.wrapping_mul(2654435761) ^ y.wrapping_mul(40503);
                image::Rgb([(n >> 3) as u8, (n >> 11) as u8, (n >> 19) as u8])
            }
        })
    }

    /// 今の `convert_aspect_ratio_pad` と同じ方法で作ったキャンバス（比較の基準）
    fn materialized(photo: &image::RgbImage, bg: [u8; 3]) -> image::RgbImage {
        let (w, h) = photo.dimensions();
        let (cw, ch) = fit_to_4_5(w, h);
        let mut canvas = image::RgbImage::from_pixel(cw, ch, image::Rgb(bg));
        image::imageops::replace(
            &mut canvas,
            photo,
            ((cw - w) / 2).into(),
            ((ch - h) / 2).into(),
        );
        canvas
    }

    fn padded(photo: image::RgbImage, bg: [u8; 3]) -> PaddedRgb {
        let (cw, ch) = fit_to_4_5(photo.width(), photo.height());
        PaddedRgb::new(photo, cw, ch, bg)
    }

    /// 比べる組み合わせ: 小さな写真 × 背景色、と写真らしい大きさの滑らかな画像
    fn cases() -> Vec<(image::RgbImage, [u8; 3])> {
        let mut cases = Vec::new();
        for (w, h) in PHOTOS {
            for bg in BACKGROUNDS {
                cases.push((photo(w, h, false), bg));
            }
        }
        cases.push((photo(640, 427, true), [255, 255, 255]));
        cases
    }

    #[test]
    fn into_rgb_image_matches_the_current_canvas() {
        for (w, h) in PHOTOS {
            for bg in BACKGROUNDS {
                let p = photo(w, h, false);
                let expected = materialized(&p, bg);
                let got = padded(p, bg).into_rgb_image();
                assert!(got == expected, "{w}x{h} bg={bg:?}");
            }
        }
    }

    #[test]
    fn encoding_padded_matches_encoding_the_canvas() {
        for (p, bg) in cases() {
            let (w, h) = p.dimensions();
            let canvas = materialized(&p, bg);
            let padded = padded(p, bg);
            // 前提: 余白がある（写真だけを書いて一致したのではない）
            assert!(padded.width() > w || padded.height() > h, "{w}x{h}");
            for q in [20, 90] {
                let expected = encode_jpeg(Pixels::Rgb(&canvas), q, &Embed::NONE)
                    .unwrap()
                    .into_vec();
                let got = encode_jpeg(Pixels::Padded(&padded), q, &Embed::NONE)
                    .unwrap()
                    .into_vec();
                assert!(got == expected, "{w}x{h} bg={bg:?} q{q}");

                let (two_pass, report) =
                    encode_with_limit(Pixels::Padded(&padded), q, &Embed::NONE, 0).unwrap();
                // 前提: 上限 0 で 2 パスの書き出し（成分ごとに行を作る経路）を通っている
                assert!(report.two_pass, "{w}x{h} bg={bg:?} q{q}");
                assert!(
                    two_pass.into_vec() == expected,
                    "2 パス {w}x{h} bg={bg:?} q{q}"
                );
            }
        }
    }

    #[test]
    fn too_large_canvas_is_rejected_with_the_same_message() {
        let wide = image::RgbImage::new(65536, 1);
        let rgb = encode_jpeg(Pixels::Rgb(&wide), 90, &Embed::NONE)
            .err()
            .unwrap();
        let padded = PaddedRgb::new(photo(1, 1, false), 65536, 1, [0, 0, 0]);
        let pad = encode_jpeg(Pixels::Padded(&padded), 90, &Embed::NONE)
            .err()
            .unwrap();
        let expected = "Image of 65536x1 is too large to encode as JPEG";
        assert_eq!(rgb.to_string(), expected);
        assert_eq!(pad.to_string(), expected);
    }
}
