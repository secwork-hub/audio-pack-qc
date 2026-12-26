pub mod image;
pub mod qc;
pub mod wav;

use qc::QcReport;

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

fn fmt_opt_f64(v: Option<f64>, decimals: usize) -> String {
    match v {
        Some(x) if x.is_finite() => format!("{:.*}", decimals, x),
        _ => "null".to_string(),
    }
}

fn fmt_f64(x: f64, decimals: usize) -> String {
    if x.is_finite() {
        format!("{:.*}", decimals, x)
    } else {
        "null".to_string()
    }
}

pub fn format_json(report: &QcReport, strict: bool) -> String {
    let mut out = String::new();
    out.push_str("{\n");
    out.push_str(&format!("  \"preset\": \"{}\",\n", report.preset.as_str()));
    out.push_str(&format!("  \"overall\": \"{}\",\n", report.overall.as_str()));
    out.push_str(&format!("  \"strict\": {},\n", strict));
    out.push_str(&format!("  \"exit_code\": {},\n", report.exit_code(strict)));

    if let Some(ref w) = report.audio {
        out.push_str("  \"audio\": {\n");
        out.push_str(&format!("    \"audio_format\": \"{}\",\n", json_escape(&w.audio_format)));
        out.push_str(&format!("    \"sample_rate\": {},\n", w.sample_rate));
        out.push_str(&format!("    \"channels\": {},\n", w.channels));
        out.push_str(&format!("    \"bits_per_sample\": {},\n", w.bits_per_sample));
        out.push_str(&format!("    \"num_frames\": {},\n", w.num_frames));
        out.push_str(&format!("    \"duration_sec\": {},\n", fmt_f64(w.duration_sec, 4)));
        out.push_str(&format!("    \"sample_peak_dbfs\": {},\n", fmt_opt_f64(w.sample_peak_dbfs, 2)));
        out.push_str(&format!("    \"clipping_samples\": {},\n", w.clipping_samples));
        out.push_str(&format!("    \"true_peak_dbtp\": {},\n", fmt_opt_f64(w.true_peak_dbtp, 2)));
        out.push_str(&format!("    \"rms_dbfs\": {},\n", fmt_opt_f64(w.rms_dbfs, 2)));
        out.push_str(&format!("    \"dc_offset\": {},\n", fmt_f64(w.dc_offset, 6)));
        out.push_str(&format!("    \"integrated_lufs\": {},\n", fmt_opt_f64(w.integrated_lufs, 2)));
        out.push_str(&format!("    \"stereo_correlation\": {},\n", fmt_opt_f64(w.stereo_correlation, 4)));
        out.push_str(&format!("    \"leading_silence_ms\": {},\n", fmt_f64(w.leading_silence_ms, 2)));
        out.push_str(&format!("    \"trailing_silence_ms\": {}\n", fmt_f64(w.trailing_silence_ms, 2)));
        out.push_str("  },\n");
    } else {
        out.push_str("  \"audio\": null,\n");
    }

    if let Some(ref img) = report.cover {
        out.push_str("  \"cover\": {\n");
        out.push_str(&format!("    \"format\": \"{}\",\n", json_escape(&img.format)));
        out.push_str(&format!("    \"width\": {},\n", img.width));
        out.push_str(&format!("    \"height\": {},\n", img.height));
        out.push_str(&format!("    \"aspect_ratio\": {},\n", fmt_f64(img.aspect_ratio, 4)));
        out.push_str(&format!("    \"size_bytes\": {}\n", img.size_bytes));
        out.push_str("  },\n");
    } else {
        out.push_str("  \"cover\": null,\n");
    }

    out.push_str("  \"checks\": [\n");
    for (i, c) in report.checks.iter().enumerate() {
        let comma = if i + 1 < report.checks.len() { "," } else { "" };
        out.push_str(&format!(
            "    {{\"area\": \"{}\", \"id\": \"{}\", \"status\": \"{}\", \"reason\": \"{}\"}}{}\n",
            c.area,
            c.id,
            c.status.as_str(),
            json_escape(&c.reason),
            comma
        ));
    }
    out.push_str("  ]\n");
    out.push('}');
    out
}

pub fn format_text(report: &QcReport, strict: bool) -> String {
    let mut out = String::new();
    out.push_str(&format!(
        "audio-pack-qc | preset={} | overall={} | strict={}\n",
        report.preset.as_str(),
        report.overall.as_str().to_uppercase(),
        strict
    ));

    if let Some(ref w) = report.audio {
        out.push_str(&format!(
            "audio: {} {}Hz {}ch {}-bit | dur={:.3}s | peak={} dBFS | tp={} dBTP | rms={} dBFS | lufs={} | clip={} | dc={:.5} | corr={} | silence={:.1}ms/{:.1}ms\n",
            w.audio_format,
            w.sample_rate,
            w.channels,
            w.bits_per_sample,
            w.duration_sec,
            w.sample_peak_dbfs.map(|v| format!("{:.2}", v)).unwrap_or_else(|| "-inf".into()),
            w.true_peak_dbtp.map(|v| format!("{:.2}", v)).unwrap_or_else(|| "-inf".into()),
            w.rms_dbfs.map(|v| format!("{:.2}", v)).unwrap_or_else(|| "-inf".into()),
            w.integrated_lufs.map(|v| format!("{:.2}", v)).unwrap_or_else(|| "n/a".into()),
            w.clipping_samples,
            w.dc_offset,
            w.stereo_correlation.map(|v| format!("{:.3}", v)).unwrap_or_else(|| "n/a".into()),
            w.leading_silence_ms,
            w.trailing_silence_ms
        ));
    }

    if let Some(ref img) = report.cover {
        out.push_str(&format!(
            "cover: {} {}x{} (ar={:.3}) | {} bytes\n",
            img.format, img.width, img.height, img.aspect_ratio, img.size_bytes
        ));
    }

    out.push_str("checks:\n");
    for c in &report.checks {
        out.push_str(&format!(
            "  [{}] {}.{}: {}\n",
            c.status.as_str().to_uppercase(),
            c.area,
            c.id,
            c.reason
        ));
    }
    out
}
