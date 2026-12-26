# Image2ASCII Screensaver (Omarchy Plugin)

A self-contained Omarchy shell plugin powered by a single Rust binary. Pick a local image, a bundled preset, a curated icon, search Iconify or Wikimedia Commons, or open an existing `.txt` screensaver—tweak renderer, dithering, pan and zoom live, preview fullscreen with `omarchy-launch-screensaver`, and apply atomically to `~/.config/omarchy/branding/screensaver.txt` while automatically backing up older screensavers.

![Image2ASCII Screensaver Studio](preview.png)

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

## Usage

1. Click the image icon on the right side of the Omarchy bar to open **Screensaver Studio**.
2. Pick a local image or `.txt` screensaver via **Open File…** / drag-and-drop, click **Current** to load your active `screensaver.txt`, or switch to **Gallery** to choose a built-in preset, curated icon, Iconify SVG, or Wikimedia Commons image.
3. Drag inside the preview box to pan, scroll (or use `−` / `+`) to zoom across the full screensaver frame, and tweak **Mode**, **Dither**, **Auto-crop**, **Invert**, or **Tone & Transform**.
4. Click **Preview Screensaver** to test it fullscreen with `omarchy-launch-screensaver` without modifying `screensaver.txt`, or **Apply** to save it (your previous screensaver is automatically backed up in **History**).

## Dependencies

- **From `release` branch (default)**: none—ships a self-contained stripped `linux-x86_64` Rust binary (`bin/image2ascii-screensaver`) and uses Omarchy's built-in `omarchy-launch-screensaver`.
- **Building from source (`main` branch)**: Rust (`cargo` / `rustc` stable).

## Verifying the Prebuilt Binary

Every `release` build is compiled on GitHub-hosted runners by [`.github/workflows/release.yml`](.github/workflows/release.yml), accompanied by `SHA256SUMS`, and signed with a SLSA Build Provenance attestation (`actions/attest-build-provenance`) binding the binary's SHA-256 digest to the exact source commit:

```bash
gh attestation verify \
  ~/.config/omarchy/plugins/m3ssage.image2ascii-screensaver/bin/image2ascii-screensaver \
  --repo m3ssage/image2ascii-screensaver
```

## Updating

```bash
omarchy plugin update m3ssage.image2ascii-screensaver
```

Or update all installed Omarchy plugins at once with `omarchy plugin update` (or via **OmaPlug**). Your current `screensaver.txt` and backup history are stored outside the plugin folder and are preserved across updates.

## Removal

```bash
omarchy plugin remove m3ssage.image2ascii-screensaver
```

Removing the plugin leaves your current `~/.config/omarchy/branding/screensaver.txt` and backup history (`~/.local/state/m3ssage.image2ascii-screensaver/`) untouched. To restore Omarchy's stock wordmark, click **Reset to Stock** in the **History** tab before removing, or run `omarchy branding screensaver reset`.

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

## Changelog

### v1.0.3
- Disabled automatic HTTP redirects (`redirects(0)`) in the Rust gallery client and validated every redirect `Location` hop against the HTTPS host allowlist *before* sending any request.

### v1.0.2
- Signed prebuilt `release` binaries with GitHub SLSA Build Provenance attestations (`actions/attest-build-provenance`), published `SHA256SUMS`, and attached release assets to GitHub Releases.
- Routed all Gallery thumbnail loading through the Rust backend (`thumbs` subcommand) with strict HTTPS host allowlisting, redirect host re-validation, transfer caps, decode validation, and local ≤64×64 PNG caching so Qt never loads remote URLs directly.

### v1.0.1
- Added thumbnail previews for presets, icons, and search results in the **Gallery** tab.
- Kept linear commit history on the `release` branch (`force_orphan: false`) so `omarchy plugin update` fast-forwards cleanly.
- Switched CI publishing to `v*` tags and manual dispatch, and documented updating and removal in the README.

### v1.0.0
- Initial public release: self-contained Rust monochrome renderer (`braille`, `block`, `ramp`, `edges`) with `diffusion` / `ordered` / `noise` dithering, auto-crop, and tone/transform controls.
- Monitor-proportioned drag-to-pan and scroll-to-zoom preview canvas respecting HiDPI scale and measured font aspect ratio.
- Support for PNG, JPEG, WebP, GIF, BMP, ICO, SVG, TIFF, TGA, PNM, QOI, and plain-text ASCII/Braille art (`.txt`, `.asc`, `.ans`, `.art`) with one-click **Current** loader.
- Built-in presets (including the Omarchy logo), curated Simple Icons, Iconify SVG search, and Wikimedia Commons search.
- Fullscreen preview via `omarchy-launch-screensaver`, atomic writes to `screensaver.txt`, SHA-256-deduplicated backup history, stock reset, and About/Support info card.
