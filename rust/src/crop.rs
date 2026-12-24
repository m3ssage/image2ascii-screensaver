//! Edge-safe margin cropping, matching ascii-art's conservative contract.
//!
//! Two detectors in order:
//! 1. Alpha: when any pixel is below `alpha_threshold`, crop to the bounding box
//!    of opaque pixels.
//! 2. Border colour: measure the per-channel median of each edge and scan inward
//!    only while the entire row/column lies within `BORDER_TOLERANCE` of it.
//!
//! Never empties an image: if nothing can be cropped or the image is flat, it is
//! returned unchanged along with a warning.

use image::{imageops, RgbaImage};

pub const BORDER_TOLERANCE: i32 = 16;

pub struct CropResult {
    pub image: RgbaImage,
    pub warning: Option<String>,
}

fn median_channel(values: &mut [u8]) -> u8 {
    if values.is_empty() {
        return 0;
    }
    values.sort_unstable();
    values[values.len() / 2]
}

fn edge_median_rgb(img: &RgbaImage, coords: impl Iterator<Item = (u32, u32)>) -> [u8; 3] {
    let mut rs = Vec::new();
    let mut gs = Vec::new();
    let mut bs = Vec::new();
    for (x, y) in coords {
        let p = img.get_pixel(x, y);
        rs.push(p[0]);
        gs.push(p[1]);
        bs.push(p[2]);
    }
    [
        median_channel(&mut rs),
        median_channel(&mut gs),
        median_channel(&mut bs),
    ]
}

fn within_tolerance(p: [u8; 3], target: [u8; 3], tol: i32) -> bool {
    (p[0] as i32 - target[0] as i32).abs() <= tol
        && (p[1] as i32 - target[1] as i32).abs() <= tol
        && (p[2] as i32 - target[2] as i32).abs() <= tol
}

fn alpha_box(img: &RgbaImage, threshold: u8) -> Option<(u32, u32, u32, u32)> {
    let (w, h) = img.dimensions();
    let mut has_transparent = false;
    let mut min_x = w;
    let mut min_y = h;
    let mut max_x = 0u32;
    let mut max_y = 0u32;
    let mut any_opaque = false;

    for y in 0..h {
        for x in 0..w {
            let a = img.get_pixel(x, y)[3];
            if a < threshold {
                has_transparent = true;
            } else {
                any_opaque = true;
                if x < min_x {
                    min_x = x;
                }
                if y < min_y {
                    min_y = y;
                }
                if x >= max_x {
                    max_x = x + 1;
                }
                if y >= max_y {
                    max_y = y + 1;
                }
            }
        }
    }

    if !has_transparent {
        return None;
    }
    if !any_opaque {
        return Some((0, 0, 0, 0));
    }
    Some((min_x, min_y, max_x, max_y))
}

fn border_box(img: &RgbaImage, tol: i32) -> Option<(u32, u32, u32, u32)> {
    let (w, h) = img.dimensions();
    if w == 0 || h == 0 {
        return None;
    }

    let top_col = edge_median_rgb(img, (0..w).map(|x| (x, 0)));
    let bot_col = edge_median_rgb(img, (0..w).map(|x| (x, h - 1)));
    let left_col = edge_median_rgb(img, (0..h).map(|y| (0, y)));
    let right_col = edge_median_rgb(img, (0..h).map(|y| (w - 1, y)));

    let mut top = 0u32;
    while top < h
        && (0..w).all(|x| {
            let p = img.get_pixel(x, top);
            within_tolerance([p[0], p[1], p[2]], top_col, tol)
        })
    {
        top += 1;
    }

    let mut bottom = h;
    while bottom > top
        && (0..w).all(|x| {
            let p = img.get_pixel(x, bottom - 1);
            within_tolerance([p[0], p[1], p[2]], bot_col, tol)
        })
    {
        bottom -= 1;
    }

    let mut left = 0u32;
    while left < w
        && (0..h).all(|y| {
            let p = img.get_pixel(left, y);
            within_tolerance([p[0], p[1], p[2]], left_col, tol)
        })
    {
        left += 1;
    }

    let mut right = w;
    while right > left
        && (0..h).all(|y| {
            let p = img.get_pixel(right - 1, y);
            within_tolerance([p[0], p[1], p[2]], right_col, tol)
        })
    {
        right -= 1;
    }

    if right <= left || bottom <= top {
        return None;
    }
    Some((left, top, right, bottom))
}

pub fn apply_crop(img: &RgbaImage, alpha_threshold: u8) -> CropResult {
    let (w, h) = img.dimensions();
    let full = (0, 0, w, h);

    if let Some(abox) = alpha_box(img, alpha_threshold) {
        if abox == (0, 0, 0, 0) {
            return CropResult {
                image: img.clone(),
                warning: Some(
                    "crop: nothing to keep -- every pixel is below the alpha threshold".into(),
                ),
            };
        }
        if abox != full {
            let sub = imageops::crop_imm(img, abox.0, abox.1, abox.2 - abox.0, abox.3 - abox.1)
                .to_image();
            return CropResult {
                image: sub,
                warning: None,
            };
        }
    }

    match border_box(img, BORDER_TOLERANCE) {
        None => CropResult {
            image: img.clone(),
            warning: Some("crop: nothing to keep -- the image is a single flat colour".into()),
        },
        Some(b) if b == full => CropResult {
            image: img.clone(),
            warning: Some("crop: no flat border found, image left as is".into()),
        },
        Some(b) => {
            let sub = imageops::crop_imm(img, b.0, b.1, b.2 - b.0, b.3 - b.1).to_image();
            CropResult {
                image: sub,
                warning: None,
            }
        }
    }
}
