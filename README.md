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
- **QC Presets (`src/qc.rs`)**: `streaming`, `promo-reel`, and `telegram` with structured `pass` / `warn` / `fail` checks and concrete reasons.

## Usage

```bash
audio-pack-qc [--audio <wav>] [--cover <jpg|png>] [--preset streaming|promo-reel|telegram] [--format json|text] [--strict]
```

Exit codes:
- `0`: all checks passed (or only warnings without `--strict`)
- `1`: at least one `fail` check (or at least one `warn` check with `--strict`)
- `2`: invalid arguments, IO error, or parse error

## Build & Test

```bash
cargo test
cargo clippy --all-targets -- -D warnings
cargo build --release
```

## License

MIT
