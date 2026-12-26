mod crop;
mod dither;
mod filters;
mod gallery;
mod ramp;
mod render;
mod storage;

use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Args, Parser, Subcommand, ValueEnum};
use serde::Serialize;

use crate::dither::DitherMode;
use crate::filters::FilterSpec;
use crate::render::{
    is_text_file, load_image, render_image, render_text_file, Background, RenderMode, RenderOptions,
    RenderOutput,
};

#[derive(Parser)]
#[command(
    name = "image2ascii-screensaver",
    version,
    about = "Self-contained monochrome image-to-ASCII renderer and Omarchy screensaver manager"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Clone, Copy, ValueEnum)]
enum ModeArg {
    Braille,
    Block,
    Ramp,
    Edges,
}

impl From<ModeArg> for RenderMode {
    fn from(v: ModeArg) -> Self {
        match v {
            ModeArg::Braille => RenderMode::Braille,
            ModeArg::Block => RenderMode::Block,
            ModeArg::Ramp => RenderMode::Ramp,
            ModeArg::Edges => RenderMode::Edges,
        }
    }
}

#[derive(Clone, Copy, ValueEnum)]
enum DitherArg {
    None,
    Ordered,
    Diffusion,
    Noise,
}

impl From<DitherArg> for DitherMode {
    fn from(v: DitherArg) -> Self {
        match v {
            DitherArg::None => DitherMode::None,
            DitherArg::Ordered => DitherMode::Ordered,
            DitherArg::Diffusion => DitherMode::Diffusion,
            DitherArg::Noise => DitherMode::Noise,
        }
    }
}

#[derive(Clone, Copy, ValueEnum)]
enum BgArg {
    Dark,
    Light,
}

impl From<BgArg> for Background {
    fn from(v: BgArg) -> Self {
        match v {
            BgArg::Dark => Background::Dark,
            BgArg::Light => Background::Light,
        }
    }
}

#[derive(Args)]
struct RenderArgs {
    /// Path to the input image (PNG, JPEG, WebP, GIF, BMP, ICO, SVG)
    image: PathBuf,
    #[arg(long, value_enum, default_value_t = ModeArg::Braille)]
    mode: ModeArg,
    #[arg(long, value_enum, default_value_t = DitherArg::Diffusion)]
    dither: DitherArg,
    #[arg(long, default_value_t = 80)]
    width: u32,
    #[arg(long)]
    height: Option<u32>,
    #[arg(long, default_value_t = 0.5)]
    font_ratio: f64,
    #[arg(long, default_value_t = 1.0)]
    zoom: f64,
    #[arg(long, default_value_t = 0.0, allow_hyphen_values = true)]
    pan_x: f64,
    #[arg(long, default_value_t = 0.0, allow_hyphen_values = true)]
    pan_y: f64,
    #[arg(long, value_enum, default_value_t = BgArg::Dark)]
    background: BgArg,
    #[arg(long, default_value_t = true, action = clap::ArgAction::Set)]
    crop: bool,
    #[arg(long, default_value_t = false)]
    invert: bool,
    #[arg(long, default_value_t = 1.0)]
    brightness: f32,
    #[arg(long, default_value_t = 1.0)]
    contrast: f32,
    #[arg(long, default_value_t = 1.0)]
    gamma: f32,
    #[arg(long, default_value_t = 0)]
    rotate: i32,
    #[arg(long, default_value_t = false)]
    flip_x: bool,
    #[arg(long, default_value_t = false)]
    flip_y: bool,
    #[arg(long, default_value_t = 0.15)]
    edge_threshold: f64,
    #[arg(long)]
    chars: Option<String>,
    #[arg(long, default_value_t = 42)]
    seed: u64,
    /// Optional human-readable label for backup history
    #[arg(long)]
    label: Option<String>,
}

impl RenderArgs {
    fn to_options(&self) -> RenderOptions {
        RenderOptions {
            mode: self.mode.into(),
            dither: self.dither.into(),
            width: self.width,
            height: self.height,
            font_ratio: self.font_ratio.clamp(0.2, 2.0),
            zoom: self.zoom.clamp(0.1, 8.0),
            pan_x: self.pan_x.clamp(-2.0, 2.0),
            pan_y: self.pan_y.clamp(-2.0, 2.0),
            background: self.background.into(),
            crop: self.crop,
            alpha_threshold: 128,
            edge_threshold: self.edge_threshold.clamp(0.01, 1.0),
            chars: self.chars.clone(),
            measured_ramp: true,
            seed: self.seed,
            filters: FilterSpec {
                brightness: self.brightness.clamp(0.1, 3.0),
                contrast: self.contrast.clamp(0.1, 3.0),
                gamma: self.gamma.clamp(0.1, 3.0),
                invert: self.invert,
                rotate: self.rotate,
                flip_x: self.flip_x,
                flip_y: self.flip_y,
            },
        }
    }

    fn effective_label(&self) -> String {
        if let Some(ref l) = self.label {
            if !l.trim().is_empty() {
                return l.trim().to_string();
            }
        }
        self.image
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Custom image")
            .to_string()
    }
}

#[derive(Subcommand)]
enum Command {
    /// Render an image and return JSON with ASCII art, dimensions, and warnings
    Render(RenderArgs),
    /// Render and stage to the runtime preview file (does not touch screensaver.txt)
    Preview(RenderArgs),
    /// Backup current screensaver.txt and atomically apply the rendered art
    Apply(RenderArgs),
    /// Manage screensaver.txt backups
    Backups {
        #[command(subcommand)]
        action: BackupAction,
    },
    /// Backup current screensaver.txt and remove it to restore Omarchy stock
    ResetStock,
    /// List bundled presets and curated icons
    Presets {
        #[arg(long)]
        dir: PathBuf,
    },
    /// Search curated icons and Wikimedia Commons
    Search {
        query: String,
        #[arg(long, default_value_t = 12)]
        limit: usize,
    },
    /// Fetch and cache an allowed gallery image URL
    Fetch {
        #[arg(long)]
        id: String,
        #[arg(long)]
        url: String,
    },
    /// Fetch, validate, and cache bounded thumbnails for allowed gallery items
    Thumbs {
        #[arg(long)]
        items_json: String,
    },
}

#[derive(Subcommand)]
enum BackupAction {
    List,
    Read { id: String },
    Stage { id: String },
    Restore { id: String },
    Delete { id: String },
}

#[derive(Serialize)]
struct ErrorResponse {
    ok: bool,
    error: String,
}

fn print_json<T: Serialize>(value: &T) {
    if let Ok(s) = serde_json::to_string(value) {
        println!("{}", s);
    }
}

fn render_source(args: &RenderArgs) -> Result<RenderOutput, String> {
    let opts = args.to_options();
    if is_text_file(&args.image) {
        render_text_file(&args.image, &opts)
    } else {
        let img = load_image(&args.image)?;
        Ok(render_image(&img, &opts))
    }
}

fn run() -> Result<(), String> {
    let cli = Cli::parse();

    match cli.command {
        Command::Render(args) => {
            let out = render_source(&args)?;
            print_json(&serde_json::json!({
                "ok": true,
                "art": out.art,
                "cols": out.cols,
                "rows": out.rows,
                "warnings": out.warnings,
                "is_text": out.is_text,
            }));
        }
        Command::Preview(args) => {
            let out = render_source(&args)?;
            let draft = storage::stage_preview(&out.art)?;
            print_json(&serde_json::json!({
                "ok": true,
                "draft": draft.to_string_lossy(),
                "cols": out.cols,
                "rows": out.rows,
                "warnings": out.warnings,
                "is_text": out.is_text,
            }));
        }
        Command::Apply(args) => {
            let out = render_source(&args)?;
            let (target, backup) = storage::apply_screensaver(&out.art, &args.effective_label())?;
            print_json(&serde_json::json!({
                "ok": true,
                "path": target.to_string_lossy(),
                "cols": out.cols,
                "rows": out.rows,
                "warnings": out.warnings,
                "backup": backup,
                "is_text": out.is_text,
            }));
        }
        Command::Backups { action } => match action {
            BackupAction::List => {
                let entries = storage::list_backups();
                print_json(&serde_json::json!({
                    "ok": true,
                    "backups": entries,
                }));
            }
            BackupAction::Read { id } => {
                let (entry, art) = storage::read_backup(&id)?;
                print_json(&serde_json::json!({
                    "ok": true,
                    "backup": entry,
                    "art": art,
                }));
            }
            BackupAction::Stage { id } => {
                let (entry, art) = storage::read_backup(&id)?;
                let draft = storage::stage_preview(&art)?;
                print_json(&serde_json::json!({
                    "ok": true,
                    "backup": entry,
                    "draft": draft.to_string_lossy(),
                }));
            }
            BackupAction::Restore { id } => {
                let (path, entry) = storage::restore_backup(&id)?;
                print_json(&serde_json::json!({
                    "ok": true,
                    "path": path.to_string_lossy(),
                    "backup": entry,
                }));
            }
            BackupAction::Delete { id } => {
                storage::delete_backup(&id)?;
                print_json(&serde_json::json!({ "ok": true }));
            }
        },
        Command::ResetStock => {
            let backup = storage::reset_stock()?;
            print_json(&serde_json::json!({
                "ok": true,
                "backup": backup,
            }));
        }
        Command::Presets { dir } => {
            let items = gallery::list_presets(&dir);
            print_json(&serde_json::json!({
                "ok": true,
                "items": items,
            }));
        }
        Command::Search { query, limit } => {
            let items = gallery::search_online(&query, limit)?;
            print_json(&serde_json::json!({
                "ok": true,
                "items": items,
            }));
        }
        Command::Fetch { id, url } => {
            let path = gallery::fetch_url(&id, &url)?;
            print_json(&serde_json::json!({
                "ok": true,
                "path": path.to_string_lossy(),
            }));
        }
        Command::Thumbs { items_json } => {
            let items: Vec<gallery::ThumbRequest> = serde_json::from_str(&items_json)
                .map_err(|e| format!("invalid items json: {}", e))?;
            let thumbs = gallery::fetch_thumbs(&items);
            print_json(&serde_json::json!({
                "ok": true,
                "thumbs": thumbs,
            }));
        }
    }

    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            print_json(&ErrorResponse {
                ok: false,
                error: err.clone(),
            });
            eprintln!("image2ascii-screensaver: {}", err);
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgba, RgbaImage};

    fn gradient_image(w: u32, h: u32, lo: u8, hi: u8) -> RgbaImage {
        let mut img = RgbaImage::new(w, h);
        for y in 0..h {
            for x in 0..w {
                let t = x as f32 / (w.max(2) - 1) as f32;
                let v = (lo as f32 + t * (hi as f32 - lo as f32)).round() as u8;
                img.put_pixel(x, y, Rgba([v, v, v, 255]));
            }
        }
        img
    }

    #[test]
    fn braille_uses_u2800_and_never_collapses_low_contrast_band() {
        // Entire tonal band sits below 0.5 (0.08..0.24) — must NOT collapse to blank!
        let img = gradient_image(64, 32, 20, 60);
        let opts = RenderOptions {
            mode: RenderMode::Braille,
            dither: DitherMode::Diffusion,
            width: 30,
            crop: false,
            ..Default::default()
        };
        let out = render_image(&img, &opts);
        let has_ink = out
            .art
            .chars()
            .any(|c| c != '\n' && c != ' ' && c != '\u{2800}');
        assert!(has_ink, "low-contrast band collapsed to blank braille canvas");
    }

    #[test]
    fn flat_image_crop_warns_and_preserves_image() {
        let img = RgbaImage::from_pixel(32, 32, Rgba([100, 100, 100, 255]));
        let out = render_image(&img, &RenderOptions::default());
        assert!(!out.warnings.is_empty(), "expected crop warning on flat image");
        assert!(out.cols >= 10 && out.rows >= 4);
    }

    #[test]
    fn all_modes_produce_non_empty_output() {
        let img = gradient_image(80, 40, 0, 255);
        for mode in [
            RenderMode::Braille,
            RenderMode::Block,
            RenderMode::Ramp,
            RenderMode::Edges,
        ] {
            let opts = RenderOptions {
                mode,
                width: 40,
                crop: false,
                ..Default::default()
            };
            let out = render_image(&img, &opts);
            assert_eq!(out.cols, 40);
            assert!(!out.art.trim().is_empty(), "mode {:?} produced empty art", mode);
        }
    }

    #[test]
    fn svg_preset_renders_cleanly() {
        let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100">
            <circle cx="50" cy="50" r="40" fill="#ffffff"/>
        </svg>"##;
        let img = crate::render::load_image_bytes(svg, Some("svg")).expect("svg decode");
        let out = render_image(&img, &RenderOptions::default());
        assert!(out.art.chars().any(|c| c > '\u{2800}'));
    }

    #[test]
    fn viewport_zoom_and_pan_preserve_exact_grid() {
        let img = gradient_image(64, 64, 180, 255);
        let opts = RenderOptions {
            mode: RenderMode::Braille,
            width: 60,
            height: Some(20),
            zoom: 0.6,
            pan_x: 0.2,
            pan_y: -0.1,
            crop: false,
            ..Default::default()
        };
        let out = render_image(&img, &opts);
        assert_eq!(out.cols, 60);
        assert_eq!(out.rows, 20);
        let lines: Vec<&str> = out.art.lines().collect();
        assert_eq!(lines.len(), 20);
        assert!(lines.iter().all(|l| l.chars().count() == 60));
        assert!(out.art.chars().any(|c| c > '\u{2800}'));
    }

    #[test]
    fn text_file_passthrough_and_pan_work() {
        let tmp = std::env::temp_dir().join("image2ascii_test_art.txt");
        std::fs::write(&tmp, "  /\\  \n /  \\ \n/____\\\n").unwrap();
        let out = render_text_file(&tmp, &RenderOptions::default()).unwrap();
        assert!(out.is_text);
        assert_eq!(out.cols, 6);
        assert_eq!(out.rows, 3);
        assert!(out.art.contains("/____\\"));

        let panned = render_text_file(
            &tmp,
            &RenderOptions {
                width: 20,
                height: Some(10),
                pan_x: 0.1,
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(panned.cols, 20);
        assert_eq!(panned.rows, 10);
        let _ = std::fs::remove_file(&tmp);
    }
}
