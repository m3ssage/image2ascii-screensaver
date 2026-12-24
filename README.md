# Image2ASCII Screensaver (Omarchy Plugin)

A self-contained Omarchy shell plugin powered by a single Rust binary. Pick a local image, a bundled preset, a curated icon, or search Wikimedia Commons—tweak renderer and dithering live, preview it fullscreen with `omarchy-launch-screensaver`, and apply it atomically to `~/.config/omarchy/branding/screensaver.txt` while automatically backing up older screensavers.

## One-Command Install

The `release` branch is built by GitHub Actions with a precompiled `linux-x86_64` binary (no Rust or Python required on your machine):

```bash
omarchy plugin add https://github.com/m3ssage/image2ascii-screensaver --enable
```

*(Set `release` as the default branch on GitHub—or pass `-b release` / clone the `release` branch—so `omarchy plugin add` pulls the prebuilt binary out of the box.)*

## Features

- **4 monochrome renderers**: `braille` (2×4 dots with `U+2800` blank cells), `block` (2×2 quadrants), `ramp` (measured JetBrainsMono ink-coverage ramp), and `edges` (Sobel line art).
- **First-class dithering**: Floyd–Steinberg `diffusion`, Bayer 8×8 `ordered`, `noise`, and `none`, with automatic blank-canvas recovery for low-contrast images.
- **Fullscreen monitor-sized editor**: opens an `OverlayWindow` at your monitor's exact size and character grid—drag to pan, scroll to zoom, double-click to fit, or press `H` to hide the floating dock.
- **Image controls**: auto-crop flat margins, invert tone, brightness, contrast, gamma, rotation (0/90/180/270°), and horizontal/vertical flip.
- **Built-in & Online Gallery**: 6 offline SVG presets + curated Simple Icons + Wikimedia Commons image search (bounded to fixed HTTPS hosts with size limits and validation).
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
