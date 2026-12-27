use crate::image::ImageReport;
use crate::wav::WavReport;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Preset {
    Streaming,
    PromoReel,
    Telegram,
    Podcast,
    Youtube,
}

impl Preset {
    pub fn parse(s: &str) -> Result<Self, String> {
        match s {
            "streaming" => Ok(Self::Streaming),
            "promo-reel" => Ok(Self::PromoReel),
            "telegram" => Ok(Self::Telegram),
            "podcast" => Ok(Self::Podcast),
            "youtube" => Ok(Self::Youtube),
            _ => Err(format!(
                "Unknown preset '{}'; expected one of: streaming, promo-reel, telegram, podcast, youtube",
                s
            )),
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Streaming => "streaming",
            Self::PromoReel => "promo-reel",
            Self::Telegram => "telegram",
            Self::Podcast => "podcast",
            Self::Youtube => "youtube",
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


#[derive(Debug, Clone, Default, PartialEq)]
pub struct QcOverrides {
    pub lufs_min: Option<f64>,
    pub lufs_max: Option<f64>,
    pub true_peak_max: Option<f64>,
    pub dc_offset_max: Option<f64>,
    pub lead_silence_max_ms: Option<f64>,
    pub trail_silence_max_ms: Option<f64>,
    pub cover_min_width: Option<u32>,
    pub cover_min_height: Option<u32>,
    pub cover_max_mb: Option<f64>,
}

struct JsonParser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> JsonParser<'a> {
    fn new(input: &'a str) -> Self {
        Self { bytes: input.as_bytes(), pos: 0 }
    }
    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len() && matches!(self.bytes[self.pos], b' ' | b'\t' | b'\r' | b'\n') {
            self.pos += 1;
        }
    }
    fn peek(&self) -> Option<u8> { self.bytes.get(self.pos).copied() }
    fn parse_string(&mut self) -> Result<String, String> {
        if self.peek() != Some(b'"') {
            return Err(format!("Expected '\"' at byte offset {}", self.pos));
        }
        self.pos += 1;
        let mut out = String::new();
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            self.pos += 1;
            match b {
                b'"' => return Ok(out),
                b'\\' => {
                    let esc = self.bytes.get(self.pos).copied().ok_or("Unterminated escape in JSON string")?;
                    self.pos += 1;
                    match esc {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        _ => return Err(format!("Unsupported escape '\\{}' in config JSON key", esc as char)),
                    }
                }
                c if c < 0x20 => return Err("Unescaped control character in JSON string".to_string()),
                c if c.is_ascii() => out.push(c as char),
                _ => return Err("Non-ASCII character in config JSON key".to_string()),
            }
        }
        Err("Unterminated JSON string".to_string())
    }
    fn parse_number_str(&mut self) -> Result<&'a str, String> {
        let start = self.pos;
        if self.peek() == Some(b'-') { self.pos += 1; }
        let int_start = self.pos;
        while let Some(b) = self.peek() {
            if b.is_ascii_digit() { self.pos += 1; } else { break; }
        }
        let int_len = self.pos - int_start;
        if int_len == 0 {
            return Err(format!("Invalid JSON number at byte offset {start}: expected digit"));
        }
        if int_len > 1 && self.bytes[int_start] == b'0' {
            return Err(format!("Invalid JSON number at byte offset {start}: leading zero not allowed"));
        }
        if self.peek() == Some(b'.') {
            self.pos += 1;
            let fs = self.pos;
            while let Some(b) = self.peek() {
                if b.is_ascii_digit() { self.pos += 1; } else { break; }
            }
            if self.pos == fs {
                return Err(format!("Invalid JSON number at byte offset {start}: expected digit after '.'"));
            }
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            self.pos += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) { self.pos += 1; }
            let es = self.pos;
            while let Some(b) = self.peek() {
                if b.is_ascii_digit() { self.pos += 1; } else { break; }
            }
            if self.pos == es {
                return Err(format!("Invalid JSON number at byte offset {start}: expected digit in exponent"));
            }
        }
        std::str::from_utf8(&self.bytes[start..self.pos]).map_err(|_| "Invalid UTF-8 in JSON number".to_string())
    }
}

fn parse_finite_f64(raw: &str, key: &str) -> Result<f64, String> {
    let val: f64 = raw.parse().map_err(|_| format!("Invalid number '{raw}' for config key '{key}'"))?;
    if !val.is_finite() {
        return Err(format!("Non-finite number '{raw}' is not allowed for config key '{key}'"));
    }
    Ok(val)
}

fn parse_non_negative_f64(raw: &str, key: &str) -> Result<f64, String> {
    let val = parse_finite_f64(raw, key)?;
    if val < 0.0 {
        return Err(format!("Config key '{key}' must be non-negative (got {val})"));
    }
    Ok(val)
}

fn parse_u32_dim(raw: &str, key: &str) -> Result<u32, String> {
    if raw.starts_with('-') || raw.contains('.') || raw.contains('e') || raw.contains('E') {
        return Err(format!("Config key '{key}' must be a non-negative integer (got {raw})"));
    }
    raw.parse::<u32>().map_err(|_| format!("Config key '{key}' must fit in u32 (got {raw})"))
}

pub fn parse_overrides_json(raw: &str) -> Result<QcOverrides, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Config JSON is empty".to_string());
    }
    let mut p = JsonParser::new(trimmed);
    p.skip_ws();
    if p.peek() != Some(b'{') {
        return Err("Config JSON root must be a flat object '{...}'".to_string());
    }
    p.pos += 1;
    p.skip_ws();
    let mut ov = QcOverrides::default();
    if p.peek() == Some(b'}') {
        p.pos += 1;
        p.skip_ws();
        if p.pos != p.bytes.len() {
            return Err("Unexpected trailing content after config JSON object".to_string());
        }
        return Ok(ov);
    }
    loop {
        p.skip_ws();
        let key = p.parse_string()?;
        p.skip_ws();
        if p.peek() != Some(b':') {
            return Err(format!("Expected ':' after key '{key}' in config JSON"));
        }
        p.pos += 1;
        p.skip_ws();
        let num_str = p.parse_number_str()?;
        match key.as_str() {
            "lufs_min" => ov.lufs_min = Some(parse_finite_f64(num_str, &key)?),
            "lufs_max" => ov.lufs_max = Some(parse_finite_f64(num_str, &key)?),
            "true_peak_max" => ov.true_peak_max = Some(parse_finite_f64(num_str, &key)?),
            "dc_offset_max" => ov.dc_offset_max = Some(parse_non_negative_f64(num_str, &key)?),
            "lead_silence_max_ms" => ov.lead_silence_max_ms = Some(parse_non_negative_f64(num_str, &key)?),
            "trail_silence_max_ms" => ov.trail_silence_max_ms = Some(parse_non_negative_f64(num_str, &key)?),
            "cover_min_width" => ov.cover_min_width = Some(parse_u32_dim(num_str, &key)?),
            "cover_min_height" => ov.cover_min_height = Some(parse_u32_dim(num_str, &key)?),
            "cover_max_mb" => ov.cover_max_mb = Some(parse_non_negative_f64(num_str, &key)?),
            _ => return Err(format!("Unknown config override key: '{key}'")),
        }
        p.skip_ws();
        match p.peek() {
            Some(b',') => p.pos += 1,
            Some(b'}') => { p.pos += 1; break; }
            Some(c) => return Err(format!("Expected ',' or '}}' in config JSON, found '{}'", c as char)),
            None => return Err("Unterminated config JSON object".to_string()),
        }
    }
    p.skip_ws();
    if p.pos != p.bytes.len() {
        return Err("Unexpected trailing content after config JSON object".to_string());
    }
    if let (Some(min), Some(max)) = (ov.lufs_min, ov.lufs_max) {
        if min >= max {
            return Err(format!("Invalid config overrides: lufs_min ({min}) must be less than lufs_max ({max})"));
        }
    }
    Ok(ov)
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
        Preset::Podcast => AudioThresholds {
            lufs_pass: (-18.0, -14.0),
            lufs_warn: (-20.0, -12.0),
            tp_pass: -1.0,
            tp_warn: -0.5,
            dc_pass: 0.001,
            dc_warn: 0.01,
            lead_ms_pass: 250.0,
            lead_ms_warn: 1000.0,
            trail_ms_pass: 1500.0,
            trail_ms_warn: 3000.0,
        },
        Preset::Youtube => AudioThresholds {
            lufs_pass: (-16.0, -12.0),
            lufs_warn: (-18.0, -10.5),
            tp_pass: -1.0,
            tp_warn: -0.5,
            dc_pass: 0.001,
            dc_warn: 0.01,
            lead_ms_pass: 250.0,
            lead_ms_warn: 1000.0,
            trail_ms_pass: 1500.0,
            trail_ms_warn: 3000.0,
        },
    }
}

pub fn default_config_json(preset: Preset) -> String {
    let t = audio_thresholds(preset);
    let (cover_w, cover_h, cover_max_mb) = match preset {
        Preset::Streaming => (1400, 1400, 10.0),
        Preset::PromoReel => (720, 720, 5.0),
        Preset::Telegram => (640, 360, 5.0),
        Preset::Podcast => (1400, 1400, 5.0),
        Preset::Youtube => (1280, 720, 2.0),
    };
    format!(
        "{{\n  \"lufs_min\": {:.1},\n  \"lufs_max\": {:.1},\n  \"true_peak_max\": {:.1},\n  \"dc_offset_max\": {:.3},\n  \"lead_silence_max_ms\": {:.0},\n  \"trail_silence_max_ms\": {:.0},\n  \"cover_min_width\": {},\n  \"cover_min_height\": {},\n  \"cover_max_mb\": {:.1}\n}}\n",
        t.lufs_pass.0,
        t.lufs_pass.1,
        t.tp_pass,
        t.dc_pass,
        t.lead_ms_pass,
        t.trail_ms_pass,
        cover_w,
        cover_h,
        cover_max_mb,
    )
}

fn apply_audio_overrides(mut t: AudioThresholds, overrides: &QcOverrides) -> AudioThresholds {
    if let Some(min) = overrides.lufs_min {
        t.lufs_pass.0 = min;
        t.lufs_warn.0 = min;
        if t.lufs_pass.1 < min { t.lufs_pass.1 = min; }
        if t.lufs_warn.1 < min { t.lufs_warn.1 = min; }
    }
    if let Some(max) = overrides.lufs_max {
        t.lufs_pass.1 = max;
        t.lufs_warn.1 = max;
        if t.lufs_pass.0 > max { t.lufs_pass.0 = max; }
        if t.lufs_warn.0 > max { t.lufs_warn.0 = max; }
    }
    if let Some(tp) = overrides.true_peak_max { t.tp_pass = tp; t.tp_warn = tp; }
    if let Some(dc) = overrides.dc_offset_max { t.dc_pass = dc; t.dc_warn = dc; }
    if let Some(lead) = overrides.lead_silence_max_ms { t.lead_ms_pass = lead; t.lead_ms_warn = lead; }
    if let Some(trail) = overrides.trail_silence_max_ms { t.trail_ms_pass = trail; t.trail_ms_warn = trail; }
    t
}

pub fn evaluate_qc_with_overrides(
    audio: Option<WavReport>,
    cover: Option<ImageReport>,
    preset: Preset,
    overrides: &QcOverrides,
) -> QcReport {
    let mut checks = Vec::new();
    if let Some(ref w) = audio {
        evaluate_audio(preset, w, overrides, &mut checks);
    }
    if let Some(ref img) = cover {
        evaluate_cover(preset, img, overrides, &mut checks);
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

pub fn evaluate_qc(preset: Preset, audio: Option<WavReport>, cover: Option<ImageReport>) -> QcReport {
    evaluate_qc_with_overrides(audio, cover, preset, &QcOverrides::default())
}

fn push_check(checks: &mut Vec<CheckResult>, area: &'static str, id: &'static str, status: CheckStatus, reason: String) {
    checks.push(CheckResult { area, id, status, reason });
}

fn evaluate_audio(preset: Preset, w: &WavReport, overrides: &QcOverrides, checks: &mut Vec<CheckResult>) {
    let t = apply_audio_overrides(audio_thresholds(preset), overrides);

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

fn evaluate_cover(preset: Preset, img: &ImageReport, overrides: &QcOverrides, checks: &mut Vec<CheckResult>) {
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
            if overrides.cover_min_width.is_some() || overrides.cover_min_height.is_some() {
            } else if min_dim >= 1400 {
                push_check(checks, "cover", "cover_resolution", CheckStatus::Pass, format!("{}x{} meets >= 1400px min dimension", img.width, img.height));
            } else if min_dim >= 600 {
                push_check(checks, "cover", "cover_resolution", CheckStatus::Warn, format!("{}x{} below recommended 1400px min dimension", img.width, img.height));
            } else {
                push_check(checks, "cover", "cover_resolution", CheckStatus::Fail, format!("{}x{} below 600px minimum dimension", img.width, img.height));
            }
            let (sp, sw) = overrides.cover_max_mb.map(|m| (m, m)).unwrap_or((10.0, 20.0));
            check_size(size_mb, sp, sw, checks);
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
            if overrides.cover_min_width.is_some() || overrides.cover_min_height.is_some() {
            } else if min_dim >= 720 {
                push_check(checks, "cover", "cover_resolution", CheckStatus::Pass, format!("{}x{} meets >= 720px min dimension", img.width, img.height));
            } else if min_dim >= 480 {
                push_check(checks, "cover", "cover_resolution", CheckStatus::Warn, format!("{}x{} below recommended 720px min dimension", img.width, img.height));
            } else {
                push_check(checks, "cover", "cover_resolution", CheckStatus::Fail, format!("{}x{} below 480px minimum dimension", img.width, img.height));
            }
            let (sp, sw) = overrides.cover_max_mb.map(|m| (m, m)).unwrap_or((5.0, 10.0));
            check_size(size_mb, sp, sw, checks);
        }
        Preset::Telegram => {
            if (0.75..=2.0).contains(&ar) {
                push_check(checks, "cover", "cover_aspect_ratio", CheckStatus::Pass, format!("Aspect ratio {:.3} within [0.75, 2.0] Telegram range", ar));
            } else if (0.5..=2.5).contains(&ar) {
                push_check(checks, "cover", "cover_aspect_ratio", CheckStatus::Warn, format!("Aspect ratio {:.3} slightly wide/tall for Telegram preview", ar));
            } else {
                push_check(checks, "cover", "cover_aspect_ratio", CheckStatus::Fail, format!("Aspect ratio {:.3} outside [0.5, 2.5] Telegram bounds", ar));
            }
            if overrides.cover_min_width.is_some() || overrides.cover_min_height.is_some() {
            } else if img.width >= 640 && img.height >= 360 {
                push_check(checks, "cover", "cover_resolution", CheckStatus::Pass, format!("{}x{} meets >= 640x360", img.width, img.height));
            } else if min_dim >= 320 {
                push_check(checks, "cover", "cover_resolution", CheckStatus::Warn, format!("{}x{} below recommended 640x360", img.width, img.height));
            } else {
                push_check(checks, "cover", "cover_resolution", CheckStatus::Fail, format!("{}x{} below 320px minimum dimension", img.width, img.height));
            }
            let (sp, sw) = overrides.cover_max_mb.map(|m| (m, m)).unwrap_or((5.0, 10.0));
            check_size(size_mb, sp, sw, checks);
        }
        Preset::Podcast => {
            if (0.98..=1.02).contains(&ar) {
                push_check(checks, "cover", "cover_aspect_ratio", CheckStatus::Pass, format!("Aspect ratio {:.3} matches 1:1 podcast square", ar));
            } else {
                push_check(checks, "cover", "cover_aspect_ratio", CheckStatus::Fail, format!("Aspect ratio {:.3} is not 1:1 square [0.98, 1.02] required for podcast cover", ar));
            }
            if overrides.cover_min_width.is_some() || overrides.cover_min_height.is_some() {
            } else if img.width > 3000 || img.height > 3000 {
                push_check(checks, "cover", "cover_resolution", CheckStatus::Fail, format!("{}x{} exceeds 3000x3000 maximum podcast cover resolution", img.width, img.height));
            } else if img.width >= 1400 && img.height >= 1400 {
                push_check(checks, "cover", "cover_resolution", CheckStatus::Pass, format!("{}x{} meets 1400x1400..=3000x3000 podcast cover spec", img.width, img.height));
            } else if img.width >= 600 && img.height >= 600 {
                push_check(checks, "cover", "cover_resolution", CheckStatus::Warn, format!("{}x{} below recommended 1400x1400 podcast cover resolution", img.width, img.height));
            } else {
                push_check(checks, "cover", "cover_resolution", CheckStatus::Fail, format!("{}x{} below 600x600 minimum podcast cover resolution", img.width, img.height));
            }
            let (sp, sw) = overrides.cover_max_mb.map(|m| (m, m)).unwrap_or((5.0, 5.0));
            check_size(size_mb, sp, sw, checks);
        }
        Preset::Youtube => {
            if (1.70..=1.85).contains(&ar) {
                push_check(checks, "cover", "cover_aspect_ratio", CheckStatus::Pass, format!("Aspect ratio {:.3} matches 16:9 YouTube thumbnail", ar));
            } else {
                push_check(checks, "cover", "cover_aspect_ratio", CheckStatus::Fail, format!("Aspect ratio {:.3} outside [1.70, 1.85] YouTube 16:9 thumbnail range", ar));
            }
            if overrides.cover_min_width.is_some() || overrides.cover_min_height.is_some() {
            } else if img.width >= 1280 && img.height >= 720 {
                push_check(checks, "cover", "cover_resolution", CheckStatus::Pass, format!("{}x{} meets >= 1280x720 YouTube thumbnail resolution", img.width, img.height));
            } else {
                push_check(checks, "cover", "cover_resolution", CheckStatus::Fail, format!("{}x{} below 1280x720 minimum YouTube thumbnail resolution", img.width, img.height));
            }
            let (sp, sw) = overrides.cover_max_mb.map(|m| (m, m)).unwrap_or((2.0, 2.0));
            check_size(size_mb, sp, sw, checks);
        }
    }
    if overrides.cover_min_width.is_some() || overrides.cover_min_height.is_some() {
        let req_w = overrides.cover_min_width.unwrap_or(0);
        let req_h = overrides.cover_min_height.unwrap_or(0);
        if img.width >= req_w && img.height >= req_h {
            push_check(checks, "cover", "cover_resolution", CheckStatus::Pass, format!("{}x{} meets override >= {}x{}", img.width, img.height, req_w, req_h));
        } else {
            push_check(checks, "cover", "cover_resolution", CheckStatus::Fail, format!("{}x{} below override minimum {}x{}", img.width, img.height, req_w, req_h));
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
