//! Unified quantiser and dithering engine (none, ordered, diffusion, noise).
//!
//! Includes ascii-art's narrow blank-canvas recovery guard: if direct
//! quantisation collapses non-uniform content to a constant extreme level
//! (all-blank or all-solid), remap the valid range across the quantiser's
//! target range and quantise again.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DitherMode {
    None,
    Ordered,
    Diffusion,
    Noise,
}

const BAYER8: [[u8; 8]; 8] = [
    [0, 32, 8, 40, 2, 34, 10, 42],
    [48, 16, 56, 24, 50, 18, 58, 26],
    [12, 44, 4, 36, 14, 46, 6, 38],
    [60, 28, 52, 20, 62, 30, 54, 22],
    [3, 35, 11, 43, 1, 33, 9, 41],
    [51, 19, 59, 27, 49, 17, 57, 25],
    [15, 47, 7, 39, 13, 45, 5, 37],
    [63, 31, 55, 23, 61, 29, 53, 21],
];

fn nearest(targets: &[f64], value: f64) -> usize {
    if value <= targets[0] {
        return 0;
    }
    let last = targets.len() - 1;
    if value >= targets[last] {
        return last;
    }
    let mut lo = 0usize;
    let mut hi = last;
    while hi - lo > 1 {
        let mid = (lo + hi) / 2;
        if value < targets[mid] {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    if value - targets[lo] <= targets[hi] - value {
        lo
    } else {
        hi
    }
}

fn mean_step(targets: &[f64]) -> f64 {
    if targets.len() < 2 {
        1.0
    } else {
        (targets[targets.len() - 1] - targets[0]) / (targets.len() - 1) as f64
    }
}

fn valid_range(values: &[f64], valid: &[bool]) -> Option<(f64, f64)> {
    let mut low = f64::INFINITY;
    let mut high = f64::NEG_INFINITY;
    for (&v, &ok) in values.iter().zip(valid.iter()) {
        if !ok {
            continue;
        }
        if v < low {
            low = v;
        }
        if v > high {
            high = v;
        }
    }
    if low.is_finite() {
        Some((low, high))
    } else {
        None
    }
}

fn collapsed(values: &[f64], out: &[usize], valid: &[bool], levels: usize) -> bool {
    let Some((low, high)) = valid_range(values, valid) else {
        return false;
    };
    if high - low <= 1e-9 {
        return false;
    }
    let mut first: Option<usize> = None;
    for (&idx, &ok) in out.iter().zip(valid.iter()) {
        if !ok {
            continue;
        }
        match first {
            None => first = Some(idx),
            Some(f) if f != idx => return false,
            _ => {}
        }
    }
    matches!(first, Some(0)) || matches!(first, Some(f) if f == levels - 1)
}

fn spread_to_targets(values: &[f64], targets: &[f64], valid: &[bool]) -> Vec<f64> {
    let Some((low, high)) = valid_range(values, valid) else {
        return values.to_vec();
    };
    let span = high - low;
    if span <= 1e-9 {
        return values.to_vec();
    }
    let t_low = targets[0];
    let t_span = targets[targets.len() - 1] - t_low;
    let scale = t_span / span;
    values
        .iter()
        .zip(valid.iter())
        .map(|(&v, &ok)| if ok { t_low + (v - low) * scale } else { v })
        .collect()
}

/// Deterministic xorshift64* PRNG for noise dithering.
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Self(if seed == 0 { 0x9E37_79B9_7F4A_7C15 } else { seed })
    }

    fn next_f64(&mut self) -> f64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        let v = x.wrapping_mul(0x2545_F491_4F6C_DD1D);
        ((v >> 11) as f64) * (1.0 / ((1u64 << 53) as f64))
    }
}

fn quantize_once(
    values: &[f64],
    valid: &[bool],
    width: usize,
    height: usize,
    targets: &[f64],
    mode: DitherMode,
    seed: u64,
) -> Vec<usize> {
    let mut out = vec![0usize; width * height];
    if targets.len() <= 1 {
        return out;
    }

    match mode {
        DitherMode::None => {
            for i in 0..values.len() {
                if valid[i] {
                    out[i] = nearest(targets, values[i]);
                }
            }
        }
        DitherMode::Ordered => {
            let step = mean_step(targets);
            for y in 0..height {
                let brow = &BAYER8[y & 7];
                for x in 0..width {
                    let i = y * width + x;
                    if !valid[i] {
                        continue;
                    }
                    let offset = ((brow[x & 7] as f64 + 0.5) / 64.0 - 0.5) * step;
                    out[i] = nearest(targets, values[i] + offset);
                }
            }
        }
        DitherMode::Noise => {
            let mut rng = Rng::new(seed);
            let step = mean_step(targets);
            for i in 0..values.len() {
                if !valid[i] {
                    continue;
                }
                let offset = (rng.next_f64() - 0.5) * step;
                out[i] = nearest(targets, values[i] + offset);
            }
        }
        DitherMode::Diffusion => {
            let mut work = values.to_vec();
            for y in 0..height {
                for x in 0..width {
                    let i = y * width + x;
                    if !valid[i] {
                        continue;
                    }
                    let v = work[i].clamp(0.0, 1.0);
                    let idx = nearest(targets, v);
                    out[i] = idx;
                    let err = v - targets[idx];
                    if err != 0.0 {
                        if x + 1 < width && valid[i + 1] {
                            work[i + 1] += err * (7.0 / 16.0);
                        }
                        if y + 1 < height {
                            let next = (y + 1) * width;
                            if x > 0 && valid[next + x - 1] {
                                work[next + x - 1] += err * (3.0 / 16.0);
                            }
                            if valid[next + x] {
                                work[next + x] += err * (5.0 / 16.0);
                            }
                            if x + 1 < width && valid[next + x + 1] {
                                work[next + x + 1] += err * (1.0 / 16.0);
                            }
                        }
                    }
                }
            }
        }
    }
    out
}

pub fn quantize(
    values: &[f64],
    valid: &[bool],
    width: usize,
    height: usize,
    targets: &[f64],
    mode: DitherMode,
    seed: u64,
) -> Vec<usize> {
    let out = quantize_once(values, valid, width, height, targets, mode, seed);
    if collapsed(values, &out, valid, targets.len()) {
        let spread = spread_to_targets(values, targets, valid);
        return quantize_once(&spread, valid, width, height, targets, mode, seed);
    }
    out
}
