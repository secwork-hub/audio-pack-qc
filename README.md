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
- **QC Presets (`src/qc.rs`)**: `streaming`, `promo-reel`, `telegram`, `podcast`, and `youtube` with structured `pass` / `warn` / `fail` checks and concrete reasons.
- **Output Formats (`src/lib.rs`)**: `text`, `json`, GitHub-Flavored `markdown`, GitHub Actions workflow annotations (`github`), self-contained dark-mode HTML5 (`html`), and SARIF 2.1.0 (`sarif`) for both single-pack and batch runs.

## Usage

```bash
audio-pack-qc [--audio <wav>] [--cover <jpg|png>] [--dir <path> [--recursive] [--summary-only] [--compare <before-dir> [--max-regressions <n>]]] [--preset streaming|promo-reel|telegram|podcast|youtube] [--config <json>] [--init-config <path|->] [--format json|text|markdown|github|html|sarif] [--strict] [--version]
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

GitHub Actions PR annotations (single pack or batch):
```bash
audio-pack-qc --dir ./release-packs --preset streaming --format github
```

Standalone dark-mode HTML5 QC report (zero external assets or scripts):
```bash
audio-pack-qc --audio master.wav --cover cover.jpg --preset streaming --format html > report.html
```

Pack-to-pack mastering diff with regression CI gate:
```bash
audio-pack-qc --dir ./after-packs --compare ./before-packs --max-regressions 0 --preset streaming --format markdown
```

SARIF 2.1.0 output for GitHub Code Scanning / static analysis tooling:
```bash
audio-pack-qc --dir ./release-packs --preset streaming --format sarif > results.sarif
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

## Presets

| Preset | Target LUFS | Pass Range | Warn Range | True Peak (pass / warn) | Cover Spec |
| --- | --- | --- | --- | --- | --- |
| `streaming` | -14.0 | [-16.0, -10.0] | [-20.0, -8.0] | -1.0 / -0.5 dBTP | 1:1 square, >=1400px, <=10 MiB |
| `promo-reel` | -14.0 | [-16.0, -9.0] | [-20.0, -7.0] | -1.0 / -0.1 dBTP | 16:9/9:16/1:1, >=720px, <=5 MiB |
| `telegram` | -14.0 | [-18.0, -11.0] | [-24.0, -8.0] | -1.0 / -0.3 dBTP | [0.75, 2.0], >=640x360, <=5 MiB |
| `podcast` | -16.0 | [-18.0, -14.0] | [-20.0, -12.0] | -1.0 / -0.5 dBTP | 1:1 square [0.98, 1.02], 1400x1400..=3000x3000, <=5 MiB |
| `youtube` | -14.0 | [-16.0, -12.0] | [-18.0, -10.5] | -1.0 / -0.5 dBTP | 16:9 [1.70, 1.85], >=1280x720, <=2 MiB |

Generate a starter override config for any preset with `--init-config`:

```bash
audio-pack-qc --preset podcast --init-config -
audio-pack-qc --preset youtube --init-config ./qc-youtube.json
```

## GitHub Action (`v0.6.0`)

Use the composite action to verify release packs in CI and post Markdown results to the job summary:

```yaml
- uses: secwork-hub/audio-pack-qc@v0.6.0
  with:
    dir: ./release-packs
    recursive: "true"
    preset: streaming
    format: markdown
    config: ./qc-overrides.json
    strict: "true"
    write-summary: "true"
```

### Threshold Overrides (`--config <json>`)

Pass a flat JSON object of numeric overrides to customize preset bounds:

```json
{
  "lufs_min": -16.0,
  "lufs_max": -10.0,
  "true_peak_max": -1.0,
  "dc_offset_max": 0.002,
  "lead_silence_max_ms": 200,
  "trail_silence_max_ms": 1200,
  "cover_min_width": 1400,
  "cover_min_height": 1400,
  "cover_max_mb": 10.0
}
```

## Build & Test

```bash
cargo test --all-targets
cargo clippy --all-targets -- -D warnings
cargo build --release
```

## License

MIT
