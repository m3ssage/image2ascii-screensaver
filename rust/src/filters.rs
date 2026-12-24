//! Tone and orientation filters applied after crop and before downsampling.

use image::{imageops, Rgba, RgbaImage};

#[derive(Debug, Clone)]
pub struct FilterSpec {
    pub brightness: f32,
    pub contrast: f32,
    pub gamma: f32,
    pub invert: bool,
    pub rotate: i32,
    pub flip_x: bool,
    pub flip_y: bool,
}

impl Default for FilterSpec {
    fn default() -> Self {
        Self {
            brightness: 1.0,
            contrast: 1.0,
            gamma: 1.0,
            invert: false,
            rotate: 0,
            flip_x: false,
            flip_y: false,
        }
    }
}

fn clamp_u8(v: f32) -> u8 {
    v.round().clamp(0.0, 255.0) as u8
}

/// Rotate clockwise by an arbitrary angle, expanding the canvas and leaving
/// transparent corners (matching ascii-art's free-rotation contract).
fn rotate_free_cw(img: &RgbaImage, deg: f32) -> RgbaImage {
    let (w, h) = img.dimensions();
    let rad = deg.to_radians();
    let cos = rad.cos();
    let sin = rad.sin();

    let new_w = ((w as f32 * cos.abs()) + (h as f32 * sin.abs())).ceil().max(1.0) as u32;
    let new_h = ((w as f32 * sin.abs()) + (h as f32 * cos.abs())).ceil().max(1.0) as u32;

    let cx = (w as f32 - 1.0) * 0.5;
    let cy = (h as f32 - 1.0) * 0.5;
    let ncx = (new_w as f32 - 1.0) * 0.5;
    let ncy = (new_h as f32 - 1.0) * 0.5;

    let mut out = RgbaImage::from_pixel(new_w, new_h, Rgba([0, 0, 0, 0]));

    for ny in 0..new_h {
        let dy = ny as f32 - ncy;
        for nx in 0..new_w {
            let dx = nx as f32 - ncx;
            // Inverse rotation (CCW) to sample source.
            let sx = dx * cos + dy * sin + cx;
            let sy = -dx * sin + dy * cos + cy;

            if sx < 0.0 || sy < 0.0 || sx >= (w as f32 - 1.0) || sy >= (h as f32 - 1.0) {
                continue;
            }
            let x0 = sx.floor() as u32;
            let y0 = sy.floor() as u32;
            let x1 = (x0 + 1).min(w - 1);
            let y1 = (y0 + 1).min(h - 1);
            let fx = sx - x0 as f32;
            let fy = sy - y0 as f32;

            let p00 = img.get_pixel(x0, y0).0;
            let p10 = img.get_pixel(x1, y0).0;
            let p01 = img.get_pixel(x0, y1).0;
            let p11 = img.get_pixel(x1, y1).0;

            let mut px = [0u8; 4];
            for c in 0..4 {
                let top = p00[c] as f32 * (1.0 - fx) + p10[c] as f32 * fx;
                let bot = p01[c] as f32 * (1.0 - fx) + p11[c] as f32 * fx;
                px[c] = clamp_u8(top * (1.0 - fy) + bot * fy);
            }
            out.put_pixel(nx, ny, Rgba(px));
        }
    }
    out
}

pub fn apply_filters(img: &RgbaImage, spec: &FilterSpec) -> RgbaImage {
    let mut out = img.clone();

    let angle = spec.rotate.rem_euclid(360);
    out = match angle {
        0 => out,
        90 => imageops::rotate90(&out),
        180 => imageops::rotate180(&out),
        270 => imageops::rotate270(&out),
        other => rotate_free_cw(&out, other as f32),
    };

    if spec.flip_x {
        out = imageops::flip_horizontal(&out);
    }
    if spec.flip_y {
        out = imageops::flip_vertical(&out);
    }

    let need_tone = (spec.brightness - 1.0).abs() > 1e-4
        || (spec.contrast - 1.0).abs() > 1e-4
        || (spec.gamma - 1.0).abs() > 1e-4
        || spec.invert;

    if !need_tone {
        return out;
    }

    let inv_gamma = 1.0 / spec.gamma.max(0.05);
    let mut lut = [0u8; 256];
    for (i, slot) in lut.iter_mut().enumerate() {
        let mut v = i as f32 / 255.0;
        // Brightness
        v *= spec.brightness;
        // Contrast around mid-grey 0.5
        v = (v - 0.5) * spec.contrast + 0.5;
        v = v.clamp(0.0, 1.0);
        // Gamma
        if (spec.gamma - 1.0).abs() > 1e-4 {
            v = v.powf(inv_gamma);
        }
        // Invert
        if spec.invert {
            v = 1.0 - v;
        }
        *slot = clamp_u8(v * 255.0);
    }

    for px in out.pixels_mut() {
        px[0] = lut[px[0] as usize];
        px[1] = lut[px[1] as usize];
        px[2] = lut[px[2] as usize];
    }

    out
}
