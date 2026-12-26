use crate::image::ImageReport;
use crate::wav::WavReport;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Preset {
    Streaming,
    PromoReel,
    Telegram,
}

impl Preset {
    pub fn parse(s: &str) -> Result<Self, String> {
        match s {
            "streaming" => Ok(Self::Streaming),
            "promo-reel" => Ok(Self::PromoReel),
            "telegram" => Ok(Self::Telegram),
            _ => Err(format!(
                "Unknown preset '{}'; expected one of: streaming, promo-reel, telegram",
                s
            )),
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Streaming => "streaming",
            Self::PromoReel => "promo-reel",
            Self::Telegram => "telegram",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CheckStatus {
    Pass,
    Warn,
    Fail,
}

impl CheckStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Pass => "pass",
            Self::Warn => "warn",
            Self::Fail => "fail",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckResult {
    pub area: &'static str,
    pub id: &'static str,
    pub status: CheckStatus,
    pub reason: String,
}

#[derive(Debug, Clone)]
pub struct QcReport {
    pub preset: Preset,
    pub overall: CheckStatus,
    pub audio: Option<WavReport>,
    pub cover: Option<ImageReport>,
    pub checks: Vec<CheckResult>,
}

impl QcReport {
    pub fn exit_code(&self, strict: bool) -> i32 {
        match self.overall {
            CheckStatus::Fail => 1,
            CheckStatus::Warn if strict => 1,
            _ => 0,
        }
    }
}

struct AudioThresholds {
    lufs_pass: (f64, f64),
    lufs_warn: (f64, f64),
    tp_pass: f64,
    tp_warn: f64,
    dc_pass: f64,
    dc_warn: f64,
    lead_ms_pass: f64,
    lead_ms_warn: f64,
    trail_ms_pass: f64,
    trail_ms_warn: f64,
}

fn audio_thresholds(preset: Preset) -> AudioThresholds {
    match preset {
        Preset::Streaming => AudioThresholds {
            lufs_pass: (-16.0, -10.0),
            lufs_warn: (-20.0, -8.0),
            tp_pass: -1.0,
            tp_warn: -0.5,
            dc_pass: 0.001,
            dc_warn: 0.01,
            lead_ms_pass: 250.0,
            lead_ms_warn: 1000.0,
            trail_ms_pass: 1500.0,
            trail_ms_warn: 3000.0,
        },
        Preset::PromoReel => AudioThresholds {
            lufs_pass: (-16.0, -9.0),
            lufs_warn: (-20.0, -7.0),
            tp_pass: -1.0,
            tp_warn: -0.1,
            dc_pass: 0.002,
            dc_warn: 0.01,
            lead_ms_pass: 150.0,
            lead_ms_warn: 500.0,
            trail_ms_pass: 500.0,
            trail_ms_warn: 1500.0,
        },
        Preset::Telegram => AudioThresholds {
            lufs_pass: (-18.0, -11.0),
            lufs_warn: (-24.0, -8.0),
            tp_pass: -1.0,
            tp_warn: -0.3,
            dc_pass: 0.002,
            dc_warn: 0.01,
            lead_ms_pass: 250.0,
            lead_ms_warn: 800.0,
            trail_ms_pass: 1000.0,
            trail_ms_warn: 2500.0,
        },
    }
}

pub fn evaluate_qc(preset: Preset, audio: Option<WavReport>, cover: Option<ImageReport>) -> QcReport {
    let mut checks = Vec::new();
    if let Some(ref w) = audio {
        evaluate_audio(preset, w, &mut checks);
    }
    if let Some(ref img) = cover {
        evaluate_cover(preset, img, &mut checks);
    }
    let overall = if checks.iter().any(|c| c.status == CheckStatus::Fail) {
        CheckStatus::Fail
    } else if checks.iter().any(|c| c.status == CheckStatus::Warn) {
        CheckStatus::Warn
    } else {
        CheckStatus::Pass
    };
    QcReport { preset, overall, audio, cover, checks }
}

fn push_check(checks: &mut Vec<CheckResult>, area: &'static str, id: &'static str, status: CheckStatus, reason: String) {
    checks.push(CheckResult { area, id, status, reason });
}

fn evaluate_audio(preset: Preset, w: &WavReport, checks: &mut Vec<CheckResult>) {
    let t = audio_thresholds(preset);

    if w.sample_rate >= 44_100 {
        push_check(checks, "audio", "sample_rate", CheckStatus::Pass, format!("{} Hz meets >= 44100 Hz", w.sample_rate));
    } else {
        push_check(checks, "audio", "sample_rate", CheckStatus::Warn, format!("{} Hz is below recommended 44100 Hz", w.sample_rate));
    }

    if w.clipping_samples == 0 {
        push_check(checks, "audio", "clipping", CheckStatus::Pass, "0 clipping samples (|x| >= 0.9999)".to_string());
    } else {
        push_check(checks, "audio", "clipping", CheckStatus::Fail, format!("{} clipping sample(s) detected (|x| >= 0.9999)", w.clipping_samples));
    }

    match w.true_peak_dbtp {
        None => push_check(checks, "audio", "true_peak", CheckStatus::Fail, "Audio is silent (no measurable true peak)".to_string()),
        Some(tp) if tp <= t.tp_pass => push_check(checks, "audio", "true_peak", CheckStatus::Pass, format!("{:.2} dBTP <= {:.1} dBTP", tp, t.tp_pass)),
        Some(tp) if tp <= t.tp_warn => push_check(checks, "audio", "true_peak", CheckStatus::Warn, format!("{:.2} dBTP exceeds {:.1} dBTP target (limit {:.1} dBTP)", tp, t.tp_pass, t.tp_warn)),
        Some(tp) => push_check(checks, "audio", "true_peak", CheckStatus::Fail, format!("{:.2} dBTP exceeds {:.1} dBTP ceiling", tp, t.tp_warn)),
    }

    match w.integrated_lufs {
        None if w.duration_sec < 0.4 => push_check(checks, "audio", "integrated_lufs", CheckStatus::Warn, format!("Duration {:.3}s < 0.400s minimum BS.1770-4 gating block", w.duration_sec)),
        None => push_check(checks, "audio", "integrated_lufs", CheckStatus::Fail, "Audio is effectively silent (below -70.0 LUFS gate)".to_string()),
        Some(lufs) if lufs >= t.lufs_pass.0 && lufs <= t.lufs_pass.1 => push_check(checks, "audio", "integrated_lufs", CheckStatus::Pass, format!("{:.2} LUFS within [{:.1}, {:.1}] target", lufs, t.lufs_pass.0, t.lufs_pass.1)),
        Some(lufs) if lufs >= t.lufs_warn.0 && lufs <= t.lufs_warn.1 => push_check(checks, "audio", "integrated_lufs", CheckStatus::Warn, format!("{:.2} LUFS outside [{:.1}, {:.1}] target (acceptable [{:.1}, {:.1}])", lufs, t.lufs_pass.0, t.lufs_pass.1, t.lufs_warn.0, t.lufs_warn.1)),
        Some(lufs) => push_check(checks, "audio", "integrated_lufs", CheckStatus::Fail, format!("{:.2} LUFS outside [{:.1}, {:.1}] range for {}", lufs, t.lufs_warn.0, t.lufs_warn.1, preset.as_str())),
    }

    let abs_dc = w.dc_offset.abs();
    if abs_dc <= t.dc_pass {
        push_check(checks, "audio", "dc_offset", CheckStatus::Pass, format!("DC offset {:.5} within +/-{:.3}", w.dc_offset, t.dc_pass));
    } else if abs_dc <= t.dc_warn {
        push_check(checks, "audio", "dc_offset", CheckStatus::Warn, format!("DC offset {:.5} exceeds +/-{:.3} target", w.dc_offset, t.dc_pass));
    } else {
        push_check(checks, "audio", "dc_offset", CheckStatus::Fail, format!("DC offset {:.5} exceeds +/-{:.3} ceiling", w.dc_offset, t.dc_warn));
    }

    if w.channels == 2 {
        match w.stereo_correlation {
            None => push_check(checks, "audio", "stereo_correlation", CheckStatus::Warn, "Stereo correlation undefined (zero-energy channel)".to_string()),
            Some(c) if c >= 0.0 => push_check(checks, "audio", "stereo_correlation", CheckStatus::Pass, format!("Stereo correlation {:.3} (>= 0.0)", c)),
            Some(c) if c >= -0.2 => push_check(checks, "audio", "stereo_correlation", CheckStatus::Warn, format!("Stereo correlation {:.3} slightly negative (-0.2..0.0)", c)),
            Some(c) => push_check(checks, "audio", "stereo_correlation", CheckStatus::Fail, format!("Stereo correlation {:.3} indicates severe phase cancellation (< -0.2)", c)),
        }
    }

    if w.leading_silence_ms <= t.lead_ms_pass {
        push_check(checks, "audio", "leading_silence", CheckStatus::Pass, format!("Leading silence {:.1} ms <= {:.0} ms", w.leading_silence_ms, t.lead_ms_pass));
    } else if w.leading_silence_ms <= t.lead_ms_warn {
        push_check(checks, "audio", "leading_silence", CheckStatus::Warn, format!("Leading silence {:.1} ms exceeds {:.0} ms target", w.leading_silence_ms, t.lead_ms_pass));
    } else {
        push_check(checks, "audio", "leading_silence", CheckStatus::Fail, format!("Leading silence {:.1} ms exceeds {:.0} ms limit", w.leading_silence_ms, t.lead_ms_warn));
    }

    if w.trailing_silence_ms <= t.trail_ms_pass {
        push_check(checks, "audio", "trailing_silence", CheckStatus::Pass, format!("Trailing silence {:.1} ms <= {:.0} ms", w.trailing_silence_ms, t.trail_ms_pass));
    } else if w.trailing_silence_ms <= t.trail_ms_warn {
        push_check(checks, "audio", "trailing_silence", CheckStatus::Warn, format!("Trailing silence {:.1} ms exceeds {:.0} ms target", w.trailing_silence_ms, t.trail_ms_pass));
    } else {
        push_check(checks, "audio", "trailing_silence", CheckStatus::Fail, format!("Trailing silence {:.1} ms exceeds {:.0} ms limit", w.trailing_silence_ms, t.trail_ms_warn));
    }
}

fn evaluate_cover(preset: Preset, img: &ImageReport, checks: &mut Vec<CheckResult>) {
    let min_dim = img.width.min(img.height);
    let ar = img.aspect_ratio;
    let size_mb = img.size_bytes as f64 / (1024.0 * 1024.0);

    match preset {
        Preset::Streaming => {
            let diff = (ar - 1.0).abs();
            if diff <= 0.02 {
                push_check(checks, "cover", "cover_aspect_ratio", CheckStatus::Pass, format!("Aspect ratio {:.3} matches 1:1 streaming square", ar));
            } else if diff <= 0.1 {
                push_check(checks, "cover", "cover_aspect_ratio", CheckStatus::Warn, format!("Aspect ratio {:.3} slightly off 1:1 square", ar));
            } else {
                push_check(checks, "cover", "cover_aspect_ratio", CheckStatus::Fail, format!("Aspect ratio {:.3} is not 1:1 square required for streaming", ar));
            }
            if min_dim >= 1400 {
                push_check(checks, "cover", "cover_resolution", CheckStatus::Pass, format!("{}x{} meets >= 1400px min dimension", img.width, img.height));
            } else if min_dim >= 600 {
                push_check(checks, "cover", "cover_resolution", CheckStatus::Warn, format!("{}x{} below recommended 1400px min dimension", img.width, img.height));
            } else {
                push_check(checks, "cover", "cover_resolution", CheckStatus::Fail, format!("{}x{} below 600px minimum dimension", img.width, img.height));
            }
            check_size(size_mb, 10.0, 20.0, checks);
        }
        Preset::PromoReel => {
            let standard = (ar - (16.0 / 9.0)).abs() <= 0.08 || (ar - (9.0 / 16.0)).abs() <= 0.08 || (ar - 1.0).abs() <= 0.08;
            if standard {
                push_check(checks, "cover", "cover_aspect_ratio", CheckStatus::Pass, format!("Aspect ratio {:.3} matches 16:9, 9:16, or 1:1 promo framing", ar));
            } else if (0.5..=2.0).contains(&ar) {
                push_check(checks, "cover", "cover_aspect_ratio", CheckStatus::Warn, format!("Aspect ratio {:.3} is usable but not standard 16:9 / 9:16 / 1:1", ar));
            } else {
                push_check(checks, "cover", "cover_aspect_ratio", CheckStatus::Fail, format!("Aspect ratio {:.3} outside [0.5, 2.0] promo bounds", ar));
            }
            if min_dim >= 720 {
                push_check(checks, "cover", "cover_resolution", CheckStatus::Pass, format!("{}x{} meets >= 720px min dimension", img.width, img.height));
            } else if min_dim >= 480 {
                push_check(checks, "cover", "cover_resolution", CheckStatus::Warn, format!("{}x{} below recommended 720px min dimension", img.width, img.height));
            } else {
                push_check(checks, "cover", "cover_resolution", CheckStatus::Fail, format!("{}x{} below 480px minimum dimension", img.width, img.height));
            }
            check_size(size_mb, 5.0, 10.0, checks);
        }
        Preset::Telegram => {
            if (0.75..=2.0).contains(&ar) {
                push_check(checks, "cover", "cover_aspect_ratio", CheckStatus::Pass, format!("Aspect ratio {:.3} within [0.75, 2.0] Telegram range", ar));
            } else if (0.5..=2.5).contains(&ar) {
                push_check(checks, "cover", "cover_aspect_ratio", CheckStatus::Warn, format!("Aspect ratio {:.3} slightly wide/tall for Telegram preview", ar));
            } else {
                push_check(checks, "cover", "cover_aspect_ratio", CheckStatus::Fail, format!("Aspect ratio {:.3} outside [0.5, 2.5] Telegram bounds", ar));
            }
            if img.width >= 640 && img.height >= 360 {
                push_check(checks, "cover", "cover_resolution", CheckStatus::Pass, format!("{}x{} meets >= 640x360", img.width, img.height));
            } else if min_dim >= 320 {
                push_check(checks, "cover", "cover_resolution", CheckStatus::Warn, format!("{}x{} below recommended 640x360", img.width, img.height));
            } else {
                push_check(checks, "cover", "cover_resolution", CheckStatus::Fail, format!("{}x{} below 320px minimum dimension", img.width, img.height));
            }
            check_size(size_mb, 5.0, 10.0, checks);
        }
    }
}

fn check_size(size_mb: f64, pass_mb: f64, warn_mb: f64, checks: &mut Vec<CheckResult>) {
    if size_mb <= pass_mb {
        push_check(checks, "cover", "cover_size", CheckStatus::Pass, format!("{:.2} MiB <= {:.0} MiB", size_mb, pass_mb));
    } else if size_mb <= warn_mb {
        push_check(checks, "cover", "cover_size", CheckStatus::Warn, format!("{:.2} MiB exceeds {:.0} MiB target", size_mb, pass_mb));
    } else {
        push_check(checks, "cover", "cover_size", CheckStatus::Fail, format!("{:.2} MiB exceeds {:.0} MiB limit", size_mb, warn_mb));
    }
}
