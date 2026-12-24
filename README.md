# Image2ASCII Screensaver (Omarchy Plugin)

A self-contained Omarchy shell plugin powered by a single Rust binary. Pick a local image, a bundled preset, a curated icon, search Iconify or Wikimedia Commons, or open an existing `.txt` screensaver—tweak renderer, dithering, pan and zoom live, preview fullscreen with `omarchy-launch-screensaver`, and apply atomically to `~/.config/omarchy/branding/screensaver.txt` while automatically backing up older screensavers.

![Image2ASCII Screensaver Studio](screenshot.png)

## One-Command Install

The `release` branch is built by GitHub Actions with a precompiled `linux-x86_64` binary (no Rust or Python required on your machine):

```bash
omarchy plugin add https://github.com/m3ssage/image2ascii-screensaver --enable
```

*(Set `release` as the default branch on GitHub—or pass `-b release` / clone the `release` branch—so `omarchy plugin add` pulls the prebuilt binary out of the box.)*

## Features

- **4 monochrome renderers**: `braille` (2×4 dots with `U+2800` blank cells), `block` (2×2 quadrants), `ramp` (measured JetBrainsMono ink-coverage ramp), and `edges` (Sobel line art).
- **First-class dithering**: Floyd–Steinberg `diffusion`, Bayer 8×8 `ordered`, `noise`, and `none`, with automatic blank-canvas recovery for low-contrast images.
- **Monitor-proportioned drag & zoom canvas**: the preview box matches your active monitor's aspect ratio and HiDPI scale—drag to pan, scroll to zoom freely across the whole screensaver frame, or double-click to fit.
- **Image & text formats**: supports PNG, JPEG, WebP, GIF, BMP, ICO, SVG, TIFF, TGA, PNM/PPM/PGM, QOI, and plain-text ASCII/Braille art (`.txt`, `.asc`, `.ans`, `.art`) including a one-click **Current** button for your active `screensaver.txt`.
- **Image controls**: auto-crop flat margins, invert tone, brightness, contrast, gamma, rotation (0/90/180/270°), and horizontal/vertical flip.
- **Built-in & Online Gallery**: Omarchy logo + 6 offline SVG presets, curated Simple Icons, Iconify (200k+ SVG icons), and Wikimedia Commons image search (bounded to fixed HTTPS hosts with size limits and validation).
- **Safe Preview & Backups**:
  - **Preview** stages art in `$XDG_RUNTIME_DIR` and launches `omarchy-launch-screensaver force --input <file>` without touching `screensaver.txt`.
  - **Apply** snapshots your existing `screensaver.txt` into `~/.local/state/m3ssage.image2ascii-screensaver/backups/` (deduplicated by SHA-256, preserving your original) and replaces `screensaver.txt` atomically.
  - **History** tab lets you preview, restore, or delete older screensavers, or reset to Omarchy's stock wordmark.

## Building Locally

```bash
cd rust
cargo test
cargo build --release
mkdir -p ../bin
cp target/release/image2ascii-screensaver ../bin/image2ascii-screensaver
```

Then validate and inspect with Omarchy's plugin tools:

```bash
omarchy plugin validate .
omarchy agent look plugin .
```
