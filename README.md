# audio-pack-qc

Zero-dependency Rust CLI and library for offline quality-control checks on audio release packs (WAV audio + JPEG/PNG cover artwork).

## Features

- **Pure Rust stdlib (`edition = "2021"`)** — zero external Cargo dependencies, fully offline build and test.
- **WAV Parser & Analyzer (`src/wav.rs`)**: 16-bit PCM, 24-bit PCM, and 32-bit IEEE float (including `WAVE_FORMAT_EXTENSIBLE`):
  - `sample_rate`, `channels`, `bits_per_sample`, `audio_format`, `duration_sec`
  - `sample_peak_dbfs`, `clipping_samples` (`|x| >= 0.9999`)
  - `true_peak_dbtp` (4x cubic / Catmull-Rom oversampling)
  - `rms_dbfs`, `dc_offset`
  - `integrated_lufs` (ITU-R BS.1770-4 K-weighting 2-stage biquad, 400 ms blocks / 75% overlap, -70 LUFS absolute gate, -10 LU relative gate)
  - `stereo_correlation` (Pearson correlation for 2-channel audio)
  - `leading_silence_ms`, `trailing_silence_ms` (-60 dBFS threshold)
- **Cover Header Parser (`src/image.rs`)**: JPEG (`SOF0`/`SOF1`/`SOF2`) and PNG (`IHDR`) dimension, aspect ratio, file size, and corruption/truncation detection.
- **Batch Directory Mode (`src/batch.rs`)**: deterministic directory traversal (`--dir <path>`, default depth 1, `--recursive` for full tree) with automatic `.wav` + cover pairing inside each folder.
- **QC Presets (`src/qc.rs`)**: `streaming`, `promo-reel`, and `telegram` with structured `pass` / `warn` / `fail` checks and concrete reasons.
- **Output Formats (`src/lib.rs`)**: `text`, `json`, and GitHub-Flavored `markdown` for both single-pack and batch runs.

## Usage

```bash
audio-pack-qc [--audio <wav>] [--cover <jpg|png>] [--dir <path> [--recursive]] [--preset streaming|promo-reel|telegram] [--format json|text|markdown] [--strict]
```

### Examples

Single release pack (JSON output):
```bash
audio-pack-qc --audio master.wav --cover cover.jpg --preset streaming --format json
```

Single release pack (PR-ready Markdown table):
```bash
audio-pack-qc --audio master.wav --cover cover.jpg --preset promo-reel --format markdown
```

Batch QC across a folder and its immediate subfolders:
```bash
audio-pack-qc --dir ./release-packs --preset promo-reel --format markdown
```

Recursive batch QC in strict mode (warnings fail with exit code `1`):
```bash
audio-pack-qc --dir ./release-packs --recursive --preset streaming --format json --strict
```

### Asset Pairing Rules (`--dir`)

Within each scanned directory (`.wav` and `.jpg`/`.jpeg`/`.png`, sorted deterministically by relative path):
- 1 `.wav` + 1 cover → paired pack QC
- Multiple `.wav` + 1 cover → each `.wav` paired with that cover
- Multiple `.wav` without exactly 1 cover → each `.wav` evaluated separately
- Cover(s) only (no `.wav`) → cover-only QC
- Empty directory tree (no supported assets) → error with exit code `2`

Exit codes:
- `0`: all checks passed (or only warnings without `--strict`)
- `1`: at least one `fail` check (or at least one `warn` check with `--strict`)
- `2`: invalid arguments, empty `--dir`, IO error, or parse error

## Prebuilt Release Binaries

Tagged releases (`v*.*.*`) publish cross-platform binaries via GitHub Releases (`.github/workflows/release.yml`):
- Linux (`x86_64`): `audio-pack-qc-<tag>-x86_64-linux.tar.gz`
- Windows (`x86_64`): `audio-pack-qc-<tag>-x86_64-windows.zip`
- Checksums: `SHA256SUMS.txt`

## Build & Test

```bash
cargo test --all-targets
cargo clippy --all-targets -- -D warnings
cargo build --release
```

## License

MIT
