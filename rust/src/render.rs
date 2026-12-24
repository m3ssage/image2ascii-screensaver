//! Monochrome image-to-ASCII rendering pipeline (braille, block, ramp, edges).

use std::io::{Cursor, Read};
use std::path::Path;

use image::{imageops::FilterType, ImageReader, Limits, Rgba, RgbaImage};
use serde::{Deserialize, Serialize};

const MAX_LOCAL_FILE_BYTES: u64 = 50 * 1024 * 1024;
const MAX_IMAGE_DIM: u32 = 16_384;
const MAX_DECODE_ALLOC: u64 = 256 * 1024 * 1024;

use crate::crop::apply_crop;
use crate::dither::{quantize, DitherMode};
use crate::filters::{apply_filters, FilterSpec};
use crate::ramp::build_ramp;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RenderMode {
    Braille,
    Block,
    Ramp,
    Edges,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Background {
    Dark,
    Light,
}

#[derive(Debug, Clone)]
pub struct RenderOptions {
    pub mode: RenderMode,
    pub dither: DitherMode,
    pub width: u32,
    pub height: Option<u32>,
    pub font_ratio: f64,
    pub zoom: f64,
    pub pan_x: f64,
    pub pan_y: f64,
    pub background: Background,
    pub crop: bool,
    pub alpha_threshold: u8,
    pub edge_threshold: f64,
    pub chars: Option<String>,
    pub measured_ramp: bool,
    pub seed: u64,
    pub filters: FilterSpec,
}

impl Default for RenderOptions {
    fn default() -> Self {
        Self {
            mode: RenderMode::Braille,
            dither: DitherMode::Diffusion,
            width: 80,
            height: None,
            font_ratio: 0.5,
            zoom: 1.0,
            pan_x: 0.0,
            pan_y: 0.0,
            background: Background::Dark,
            crop: true,
            alpha_threshold: 128,
            edge_threshold: 0.15,
            chars: None,
            measured_ramp: true,
            seed: 42,
            filters: FilterSpec::default(),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct RenderOutput {
    pub art: String,
    pub cols: u32,
    pub rows: u32,
    pub warnings: Vec<String>,
    pub is_text: bool,
}

pub fn is_text_file(path: &Path) -> bool {
    matches!(
        path.extension().and_then(|s| s.to_str()).map(|s| s.to_ascii_lowercase()).as_deref(),
        Some("txt" | "asc" | "ans" | "art" | "nfo")
    )
}

/// Strip ANSI CSI escape sequences so `.ans` or coloured text files load cleanly
/// as plain UTF-8 for `omarchy-screensaver`.
fn strip_ansi(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\x1b' && matches!(chars.peek(), Some('[')) {
            chars.next();
            for c in chars.by_ref() {
                if ('@'..='~').contains(&c) {
                    break;
                }
            }
            continue;
        }
        if ch != '\r' {
            out.push(ch);
        }
    }
    out
}

/// Load a plain-text / ASCII / Braille file directly without re-rasterising it.
/// When pan is zero, returns the exact file content verbatim; when panned,
/// repositions it inside the target `(cols x rows)` screensaver frame.
pub fn render_text_file(path: &Path, opts: &RenderOptions) -> Result<RenderOutput, String> {
    let raw = std::fs::read_to_string(path)
        .map_err(|e| format!("cannot read text file {}: {}", path.display(), e))?;
    let clean = strip_ansi(&raw);
    let src_lines: Vec<Vec<char>> = clean.lines().map(|l| l.chars().collect()).collect();
    if src_lines.is_empty() {
        return Err("text file is empty".into());
    }

    let src_rows = src_lines.len();
    let src_cols = src_lines.iter().map(|l| l.len()).max().unwrap_or(0);

    let panned = opts.pan_x.abs() > 1e-4 || opts.pan_y.abs() > 1e-4;
    if !panned {
        let mut art = clean;
        if !art.ends_with('\n') {
            art.push('\n');
        }
        return Ok(RenderOutput {
            art,
            cols: src_cols as u32,
            rows: src_rows as u32,
            warnings: Vec::new(),
            is_text: true,
        });
    }

    let target_cols = opts.width.clamp(10, 320) as usize;
    let target_rows = opts
        .height
        .unwrap_or(src_rows.max(12) as u32)
        .clamp(4, 160) as usize;

    let uses_braille = clean
        .chars()
        .any(|c| ('\u{2800}'..='\u{28FF}').contains(&c));
    let fill = if uses_braille { '\u{2800}' } else { '\u{00A0}' };

    let mut grid = vec![vec![fill; target_cols]; target_rows];
    let x0 = ((target_cols as f64 - src_cols as f64) * 0.5
        + opts.pan_x * target_cols as f64)
        .round() as isize;
    let y0 = ((target_rows as f64 - src_rows as f64) * 0.5
        + opts.pan_y * target_rows as f64)
        .round() as isize;

    for (sy, row) in src_lines.iter().enumerate() {
        let dy = y0 + sy as isize;
        if dy < 0 || dy >= target_rows as isize {
            continue;
        }
        for (sx, &ch) in row.iter().enumerate() {
            let dx = x0 + sx as isize;
            if dx < 0 || dx >= target_cols as isize {
                continue;
            }
            if ch != ' ' || !uses_braille {
                grid[dy as usize][dx as usize] = ch;
            }
        }
    }

    let lines: Vec<String> = grid
        .into_iter()
        .map(|row| row.into_iter().collect())
        .collect();

    Ok(RenderOutput {
        art: lines.join("\n") + "\n",
        cols: target_cols as u32,
        rows: target_rows as u32,
        warnings: Vec::new(),
        is_text: true,
    })
}

const BRAILLE_BITS: [[u8; 2]; 4] = [[0x01, 0x08], [0x02, 0x10], [0x04, 0x20], [0x40, 0x80]];

const QUADRANT_GLYPHS: [char; 16] = [
    ' ', '\u{2597}', '\u{2596}', '\u{2584}', '\u{259d}', '\u{2590}', '\u{259e}', '\u{259f}',
    '\u{2598}', '\u{259a}', '\u{258c}', '\u{2599}', '\u{2580}', '\u{259c}', '\u{259b}', '\u{2588}',
];

const BLOCK_TARGETS: [f64; 5] = [0.0, 0.25, 0.5, 0.75, 1.0];
const EDGE_GLYPHS: [char; 4] = ['-', '|', '/', '\\'];

/// Load raster images via `image` or SVGs via `resvg` (rasterised at crisp resolution),
/// enforcing file-size and decode-allocation limits against decompression bombs.
pub fn load_image(path: &Path) -> Result<RgbaImage, String> {
    let file = std::fs::File::open(path)
        .map_err(|e| format!("cannot read {}: {}", path.display(), e))?;
    let mut bytes = Vec::new();
    file.take(MAX_LOCAL_FILE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("cannot read {}: {}", path.display(), e))?;
    if bytes.len() as u64 > MAX_LOCAL_FILE_BYTES {
        return Err("image file exceeds 50 MB limit".into());
    }
    load_image_bytes(&bytes, path.extension().and_then(|s| s.to_str()))
}

pub fn load_image_bytes(bytes: &[u8], ext_hint: Option<&str>) -> Result<RgbaImage, String> {
    let is_svg = matches!(ext_hint, Some(e) if e.eq_ignore_ascii_case("svg"))
        || bytes
            .iter()
            .take(512)
            .copied()
            .collect::<Vec<_>>()
            .windows(4)
            .any(|w| w.eq_ignore_ascii_case(b"<svg"));

    if is_svg {
        return render_svg(bytes);
    }

    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|e| format!("unsupported or corrupt image: {}", e))?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_IMAGE_DIM);
    limits.max_image_height = Some(MAX_IMAGE_DIM);
    limits.max_alloc = Some(MAX_DECODE_ALLOC);
    reader.limits(limits);

    let dyn_img = reader
        .decode()
        .map_err(|e| format!("unsupported or corrupt image: {}", e))?;
    Ok(dyn_img.to_rgba8())
}

fn render_svg(bytes: &[u8]) -> Result<RgbaImage, String> {
    let opt = resvg::usvg::Options::default();
    let tree = resvg::usvg::Tree::from_data(bytes, &opt)
        .map_err(|e| format!("invalid SVG: {}", e))?;
    let size = tree.size();
    let max_dim = size.width().max(size.height()).max(1.0);
    let scale = (1024.0 / max_dim).clamp(0.5, 16.0);
    let w = (size.width() * scale).ceil().max(1.0) as u32;
    let h = (size.height() * scale).ceil().max(1.0) as u32;

    let mut pixmap = resvg::tiny_skia::Pixmap::new(w, h)
        .ok_or_else(|| "SVG dimensions out of bounds".to_string())?;
    let transform = resvg::tiny_skia::Transform::from_scale(scale, scale);
    resvg::render(&tree, transform, &mut pixmap.as_mut());

    // Convert premultiplied RGBA from tiny-skia to straight RGBA.
    let mut out = RgbaImage::new(w, h);
    let data = pixmap.data();
    for y in 0..h {
        for x in 0..w {
            let i = ((y * w + x) * 4) as usize;
            let a = data[i + 3];
            let (r, g, b) = if a == 0 {
                (0, 0, 0)
            } else if a == 255 {
                (data[i], data[i + 1], data[i + 2])
            } else {
                let af = a as f32 / 255.0;
                (
                    ((data[i] as f32 / af).round().clamp(0.0, 255.0)) as u8,
                    ((data[i + 1] as f32 / af).round().clamp(0.0, 255.0)) as u8,
                    ((data[i + 2] as f32 / af).round().clamp(0.0, 255.0)) as u8,
                )
            };
            out.put_pixel(x, y, Rgba([r, g, b, a]));
        }
    }
    Ok(out)
}

fn compute_grid(img_w: u32, img_h: u32, opts: &RenderOptions) -> (u32, u32) {
    let cols = opts.width.clamp(10, 320);
    let aspect = (img_h as f64 / img_w.max(1) as f64) * opts.font_ratio;
    let rows = match opts.height {
        Some(h) if h > 0 => h.clamp(4, 160),
        _ => (cols as f64 * aspect).round().clamp(4.0, 160.0) as u32,
    };
    (cols, rows)
}

/// Sample `composited` into a `(gw, gh)` viewport buffer honoring `zoom`,
/// `pan_x`, `pan_y`, and `font_ratio`. Only the visible sub-region of the
/// source image is resized so high zoom levels stay fast and bounded.
fn sample_viewport(
    composited: &RgbaImage,
    gw: u32,
    gh: u32,
    sub_x: u32,
    sub_y: u32,
    opts: &RenderOptions,
    bg_rgb: [u8; 3],
) -> (RgbaImage, bool) {
    let mut canvas = RgbaImage::from_pixel(gw, gh, Rgba([bg_rgb[0], bg_rgb[1], bg_rgb[2], 0]));
    let src_w = composited.width().max(1) as f64;
    let src_h = composited.height().max(1) as f64;

    let sample_px_ratio = (opts.font_ratio * (sub_y as f64 / sub_x as f64)).max(0.05);
    let fit_scale = ((gw as f64 * sample_px_ratio) / src_w).min(gh as f64 / src_h);
    let zoom = opts.zoom.clamp(0.1, 8.0);

    let dst_w = ((src_w * fit_scale * zoom) / sample_px_ratio).max(1.0);
    let dst_h = (src_h * fit_scale * zoom).max(1.0);

    let cx = gw as f64 * (0.5 + opts.pan_x);
    let cy = gh as f64 * (0.5 + opts.pan_y);
    let dst_x0 = cx - dst_w * 0.5;
    let dst_y0 = cy - dst_h * 0.5;
    let dst_x1 = dst_x0 + dst_w;
    let dst_y1 = dst_y0 + dst_h;

    let vis_x0 = dst_x0.max(0.0).floor() as i64;
    let vis_y0 = dst_y0.max(0.0).floor() as i64;
    let vis_x1 = dst_x1.min(gw as f64).ceil() as i64;
    let vis_y1 = dst_y1.min(gh as f64).ceil() as i64;

    if vis_x1 <= vis_x0 || vis_y1 <= vis_y0 {
        return (canvas, true);
    }

    let vis_w = (vis_x1 - vis_x0) as u32;
    let vis_h = (vis_y1 - vis_y0) as u32;

    let sx0 = (((vis_x0 as f64 - dst_x0) / dst_w) * src_w)
        .floor()
        .clamp(0.0, src_w - 1.0) as u32;
    let sy0 = (((vis_y0 as f64 - dst_y0) / dst_h) * src_h)
        .floor()
        .clamp(0.0, src_h - 1.0) as u32;
    let sx1 = (((vis_x1 as f64 - dst_x0) / dst_w) * src_w)
        .ceil()
        .clamp((sx0 + 1) as f64, src_w) as u32;
    let sy1 = (((vis_y1 as f64 - dst_y0) / dst_h) * src_h)
        .ceil()
        .clamp((sy0 + 1) as f64, src_h) as u32;

    let sub = image::imageops::crop_imm(composited, sx0, sy0, sx1 - sx0, sy1 - sy0).to_image();
    let resized = image::imageops::resize(&sub, vis_w, vis_h, FilterType::Triangle);

    for y in 0..vis_h {
        let dy = (vis_y0 as u32) + y;
        if dy >= gh {
            break;
        }
        for x in 0..vis_w {
            let dx = (vis_x0 as u32) + x;
            if dx >= gw {
                break;
            }
            canvas.put_pixel(dx, dy, *resized.get_pixel(x, y));
        }
    }

    (canvas, true)
}

fn luminance(r: u8, g: u8, b: u8) -> f64 {
    (0.2126 * r as f64 + 0.7152 * g as f64 + 0.0722 * b as f64) / 255.0
}

pub fn render_image(img: &RgbaImage, opts: &RenderOptions) -> RenderOutput {
    let mut warnings = Vec::new();
    let working = if opts.crop {
        let cr = apply_crop(img, opts.alpha_threshold);
        if let Some(w) = cr.warning {
            warnings.push(w);
        }
        cr.image
    } else {
        img.clone()
    };

    let filtered = apply_filters(&working, &opts.filters);
    let (cols, rows) = compute_grid(filtered.width(), filtered.height(), opts);

    let (sub_x, sub_y) = match opts.mode {
        RenderMode::Braille => (2u32, 4u32),
        RenderMode::Block => (2, 2),
        RenderMode::Ramp | RenderMode::Edges => (1, 1),
    };
    let gw = (cols * sub_x) as usize;
    let gh = (rows * sub_y) as usize;

    // Composite semi-transparent pixels against the terminal background so
    // anti-aliased edges fade smoothly, while tracking alpha validity.
    let bg_rgb: [f64; 3] = match opts.background {
        Background::Dark => [0.0, 0.0, 0.0],
        Background::Light => [255.0, 255.0, 255.0],
    };
    let mut composited = RgbaImage::new(filtered.width(), filtered.height());
    let mut has_alpha = false;
    for (x, y, px) in filtered.enumerate_pixels() {
        let a = px[3];
        if a < 255 {
            has_alpha = true;
            let af = a as f64 / 255.0;
            let r = (px[0] as f64 * af + bg_rgb[0] * (1.0 - af)).round() as u8;
            let g = (px[1] as f64 * af + bg_rgb[1] * (1.0 - af)).round() as u8;
            let b = (px[2] as f64 * af + bg_rgb[2] * (1.0 - af)).round() as u8;
            composited.put_pixel(x, y, Rgba([r, g, b, a]));
        } else {
            composited.put_pixel(x, y, *px);
        }
    }

    let viewport_mode = opts.height.is_some()
        || (opts.zoom - 1.0).abs() > 1e-4
        || opts.pan_x.abs() > 1e-4
        || opts.pan_y.abs() > 1e-4;

    let bg_u8 = [bg_rgb[0] as u8, bg_rgb[1] as u8, bg_rgb[2] as u8];
    let (resized, use_alpha_mask) = if viewport_mode {
        sample_viewport(&composited, gw as u32, gh as u32, sub_x, sub_y, opts, bg_u8)
    } else {
        (
            image::imageops::resize(&composited, gw as u32, gh as u32, FilterType::Triangle),
            has_alpha,
        )
    };

    let light = opts.background == Background::Light;
    let mut desired = Vec::with_capacity(gw * gh);
    let mut lum = Vec::with_capacity(gw * gh);
    let mut valid = Vec::with_capacity(gw * gh);

    for px in resized.pixels() {
        let l = luminance(px[0], px[1], px[2]);
        lum.push(l);
        desired.push(if light { 1.0 - l } else { l });
        valid.push(!use_alpha_mask || px[3] >= opts.alpha_threshold);
    }

    let lines = match opts.mode {
        RenderMode::Braille => render_braille(
            &desired,
            &valid,
            cols as usize,
            rows as usize,
            opts,
            viewport_mode,
        ),
        RenderMode::Block => render_block(
            &desired,
            &valid,
            cols as usize,
            rows as usize,
            opts,
            viewport_mode,
        ),
        RenderMode::Ramp => render_ramp(
            &desired,
            &valid,
            cols as usize,
            rows as usize,
            opts,
            viewport_mode,
        ),
        RenderMode::Edges => render_edges(
            &lum,
            &valid,
            cols as usize,
            rows as usize,
            opts,
            viewport_mode,
        ),
    };

    RenderOutput {
        art: lines.join("\n") + "\n",
        cols,
        rows,
        warnings,
        is_text: false,
    }
}

fn render_ramp(
    desired: &[f64],
    valid: &[bool],
    cols: usize,
    rows: usize,
    opts: &RenderOptions,
    keep_full_frame: bool,
) -> Vec<String> {
    let ramp = build_ramp(opts.chars.as_deref(), opts.measured_ramp);
    let indices = quantize(
        desired,
        valid,
        cols,
        rows,
        &ramp.targets,
        opts.dither,
        opts.seed,
    );

    let blank = if keep_full_frame { '\u{00A0}' } else { ' ' };
    let mut lines = Vec::with_capacity(rows);
    for y in 0..rows {
        let mut line = String::with_capacity(cols * 2);
        for x in 0..cols {
            let i = y * cols + x;
            let ch = if valid[i] { ramp.glyphs[indices[i]] } else { blank };
            line.push(if keep_full_frame && ch == ' ' { '\u{00A0}' } else { ch });
        }
        lines.push(line);
    }
    lines
}

fn render_braille(
    desired: &[f64],
    valid: &[bool],
    cols: usize,
    rows: usize,
    opts: &RenderOptions,
    keep_full_frame: bool,
) -> Vec<String> {
    let gw = cols * 2;
    let gh = rows * 4;
    let indices = quantize(desired, valid, gw, gh, &[0.0, 1.0], opts.dither, opts.seed);

    let mut lines = Vec::with_capacity(rows);
    for cy in 0..rows {
        let mut line = String::with_capacity(cols * 3);
        for cx in 0..cols {
            let mut bits = 0u8;
            let mut any_valid = false;
            for (dy, row_bits) in BRAILLE_BITS.iter().enumerate() {
                let srow = (cy * 4 + dy) * gw;
                for (dx, &bit) in row_bits.iter().enumerate() {
                    let i = srow + cx * 2 + dx;
                    if !valid[i] {
                        continue;
                    }
                    any_valid = true;
                    if indices[i] != 0 {
                        bits |= bit;
                    }
                }
            }
            if any_valid || keep_full_frame {
                // U+2800 blank braille survives whitespace-stripping pipelines
                // and preserves full-screen pan/zoom framing.
                line.push(char::from_u32(0x2800 + bits as u32).unwrap_or('\u{2800}'));
            } else {
                line.push(' ');
            }
        }
        lines.push(line);
    }
    lines
}

fn render_block(
    desired: &[f64],
    valid: &[bool],
    cols: usize,
    rows: usize,
    opts: &RenderOptions,
    keep_full_frame: bool,
) -> Vec<String> {
    let gw = cols * 2;
    let mut means = vec![0.0; cols * rows];
    let mut cell_valid = vec![false; cols * rows];
    let mut qvals = vec![[0.0; 4]; cols * rows];

    for cy in 0..rows {
        for cx in 0..cols {
            let ci = cy * cols + cx;
            let mut sum = 0.0;
            let mut count = 0usize;
            for dy in 0..2 {
                for dx in 0..2 {
                    let qi = dy * 2 + dx;
                    let si = (cy * 2 + dy) * gw + cx * 2 + dx;
                    qvals[ci][qi] = desired[si];
                    if valid[si] {
                        sum += desired[si];
                        count += 1;
                    }
                }
            }
            if count > 0 {
                cell_valid[ci] = true;
                means[ci] = sum / count as f64;
            }
        }
    }

    let levels = quantize(
        &means,
        &cell_valid,
        cols,
        rows,
        &BLOCK_TARGETS,
        opts.dither,
        opts.seed,
    );

    let blank = if keep_full_frame { '\u{00A0}' } else { ' ' };
    let mut lines = Vec::with_capacity(rows);
    for y in 0..rows {
        let mut line = String::with_capacity(cols * 3);
        for x in 0..cols {
            let ci = y * cols + x;
            if !cell_valid[ci] {
                line.push(blank);
                continue;
            }
            let n_on = levels[ci];
            let mut order = [0usize, 1, 2, 3];
            order.sort_by(|&a, &b| {
                qvals[ci][b]
                    .total_cmp(&qvals[ci][a])
                    .then_with(|| a.cmp(&b))
            });
            let mut bits = 0usize;
            for &idx in order.iter().take(n_on) {
                bits |= 1 << (3 - idx);
            }
            let ch = QUADRANT_GLYPHS[bits];
            line.push(if keep_full_frame && ch == ' ' { '\u{00A0}' } else { ch });
        }
        lines.push(line);
    }
    lines
}

fn render_edges(
    lum: &[f64],
    valid: &[bool],
    cols: usize,
    rows: usize,
    opts: &RenderOptions,
    keep_full_frame: bool,
) -> Vec<String> {
    let at = |x: isize, y: isize| -> f64 {
        if x < 0 || y < 0 || x >= cols as isize || y >= rows as isize {
            0.0
        } else {
            lum[y as usize * cols + x as usize]
        }
    };

    let mut mags = vec![0.0; cols * rows];
    let mut dirs = vec![0usize; cols * rows];
    let mut peak = 0.0_f64;

    for y in 0..rows {
        for x in 0..cols {
            let ix = x as isize;
            let iy = y as isize;
            let tl = at(ix - 1, iy - 1);
            let tc = at(ix, iy - 1);
            let tr = at(ix + 1, iy - 1);
            let ml = at(ix - 1, iy);
            let mr = at(ix + 1, iy);
            let bl = at(ix - 1, iy + 1);
            let bc = at(ix, iy + 1);
            let br = at(ix + 1, iy + 1);

            let gx = (tr + 2.0 * mr + br) - (tl + 2.0 * ml + bl);
            let gy = (bl + 2.0 * bc + br) - (tl + 2.0 * tc + tr);
            let mag = gx.hypot(gy);
            let i = y * cols + x;
            mags[i] = mag;
            if mag > peak {
                peak = mag;
            }
            dirs[i] = if gx.abs() >= 2.0 * gy.abs() {
                1
            } else if gy.abs() >= 2.0 * gx.abs() {
                0
            } else if gx * gy >= 0.0 {
                3
            } else {
                2
            };
        }
    }

    let blank = if keep_full_frame { '\u{00A0}' } else { ' ' };
    let mut grid = vec![blank; cols * rows];
    if peak > 0.0 {
        let mut cutoff = opts.edge_threshold * peak;
        let mut drawn = 0usize;
        for i in 0..cols * rows {
            if valid[i] && mags[i] >= cutoff {
                grid[i] = EDGE_GLYPHS[dirs[i]];
                drawn += 1;
            }
        }
        if drawn == 0 {
            let valid_peak = mags
                .iter()
                .zip(valid.iter())
                .filter(|(_, &ok)| ok)
                .map(|(&m, _)| m)
                .fold(0.0_f64, f64::max);
            if valid_peak > 0.0 {
                cutoff = valid_peak;
                for i in 0..cols * rows {
                    if valid[i] && mags[i] >= cutoff {
                        grid[i] = EDGE_GLYPHS[dirs[i]];
                    }
                }
            }
        }
    }

    let mut lines = Vec::with_capacity(rows);
    for y in 0..rows {
        let mut line = String::with_capacity(cols);
        for x in 0..cols {
            line.push(grid[y * cols + x]);
        }
        lines.push(line);
    }
    lines
}
