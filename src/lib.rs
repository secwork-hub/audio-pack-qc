pub mod batch;
pub mod image;
pub mod qc;
pub mod wav;

use batch::BatchReport;
use qc::{CheckStatus, QcReport};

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

fn md_escape(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace('|', "\\|")
        .replace('\n', " ")
        .replace('\r', "")
}

fn fmt_opt_f64(v: Option<f64>, decimals: usize) -> String {
    match v {
        Some(x) if x.is_finite() => format!("{x:.decimals$}"),
        _ => "null".to_string(),
    }
}

fn fmt_opt_f64_display(v: Option<f64>, decimals: usize, fallback: &str) -> String {
    match v {
        Some(x) if x.is_finite() => format!("{x:.decimals$}"),
        _ => fallback.to_string(),
    }
}

fn fmt_f64(x: f64, decimals: usize) -> String {
    if x.is_finite() {
        format!("{x:.decimals$}")
    } else {
        "null".to_string()
    }
}

fn write_qc_report_json(out: &mut String, report: &QcReport, strict: bool, indent: &str) {
    let p = indent;
    out.push_str(&format!("{p}{{\n"));
    out.push_str(&format!(
        "{p}  \"preset\": \"{}\",\n",
        report.preset.as_str()
    ));
    out.push_str(&format!(
        "{p}  \"overall\": \"{}\",\n",
        report.overall.as_str()
    ));
    out.push_str(&format!("{p}  \"strict\": {strict},\n"));
    out.push_str(&format!(
        "{p}  \"exit_code\": {},\n",
        report.exit_code(strict)
    ));

    if let Some(ref w) = report.audio {
        out.push_str(&format!("{p}  \"audio\": {{\n"));
        out.push_str(&format!(
            "{p}    \"audio_format\": \"{}\",\n",
            json_escape(&w.audio_format)
        ));
        out.push_str(&format!("{p}    \"sample_rate\": {},\n", w.sample_rate));
        out.push_str(&format!("{p}    \"channels\": {},\n", w.channels));
        out.push_str(&format!(
            "{p}    \"bits_per_sample\": {},\n",
            w.bits_per_sample
        ));
        out.push_str(&format!("{p}    \"num_frames\": {},\n", w.num_frames));
        out.push_str(&format!(
            "{p}    \"duration_sec\": {},\n",
            fmt_f64(w.duration_sec, 4)
        ));
        out.push_str(&format!(
            "{p}    \"sample_peak_dbfs\": {},\n",
            fmt_opt_f64(w.sample_peak_dbfs, 2)
        ));
        out.push_str(&format!(
            "{p}    \"clipping_samples\": {},\n",
            w.clipping_samples
        ));
        out.push_str(&format!(
            "{p}    \"true_peak_dbtp\": {},\n",
            fmt_opt_f64(w.true_peak_dbtp, 2)
        ));
        out.push_str(&format!(
            "{p}    \"rms_dbfs\": {},\n",
            fmt_opt_f64(w.rms_dbfs, 2)
        ));
        out.push_str(&format!(
            "{p}    \"dc_offset\": {},\n",
            fmt_f64(w.dc_offset, 6)
        ));
        out.push_str(&format!(
            "{p}    \"integrated_lufs\": {},\n",
            fmt_opt_f64(w.integrated_lufs, 2)
        ));
        out.push_str(&format!(
            "{p}    \"stereo_correlation\": {},\n",
            fmt_opt_f64(w.stereo_correlation, 4)
        ));
        out.push_str(&format!(
            "{p}    \"leading_silence_ms\": {},\n",
            fmt_f64(w.leading_silence_ms, 2)
        ));
        out.push_str(&format!(
            "{p}    \"trailing_silence_ms\": {}\n",
            fmt_f64(w.trailing_silence_ms, 2)
        ));
        out.push_str(&format!("{p}  }},\n"));
    } else {
        out.push_str(&format!("{p}  \"audio\": null,\n"));
    }

    if let Some(ref img) = report.cover {
        out.push_str(&format!("{p}  \"cover\": {{\n"));
        out.push_str(&format!(
            "{p}    \"format\": \"{}\",\n",
            json_escape(&img.format)
        ));
        out.push_str(&format!("{p}    \"width\": {},\n", img.width));
        out.push_str(&format!("{p}    \"height\": {},\n", img.height));
        out.push_str(&format!(
            "{p}    \"aspect_ratio\": {},\n",
            fmt_f64(img.aspect_ratio, 4)
        ));
        out.push_str(&format!("{p}    \"size_bytes\": {}\n", img.size_bytes));
        out.push_str(&format!("{p}  }},\n"));
    } else {
        out.push_str(&format!("{p}  \"cover\": null,\n"));
    }

    out.push_str(&format!("{p}  \"checks\": [\n"));
    for (i, c) in report.checks.iter().enumerate() {
        let comma = if i + 1 < report.checks.len() { "," } else { "" };
        out.push_str(&format!(
            "{p}    {{\"area\": \"{}\", \"id\": \"{}\", \"status\": \"{}\", \"reason\": \"{}\"}}{comma}\n",
            c.area,
            c.id,
            c.status.as_str(),
            json_escape(&c.reason)
        ));
    }
    out.push_str(&format!("{p}  ]\n"));
    out.push_str(&format!("{p}}}"));
}

pub fn format_json(report: &QcReport, strict: bool) -> String {
    let mut out = String::new();
    write_qc_report_json(&mut out, report, strict, "");
    out
}

pub fn format_text(report: &QcReport, strict: bool) -> String {
    let mut out = String::new();
    out.push_str(&format!(
        "audio-pack-qc | preset={} | overall={} | strict={strict}\n",
        report.preset.as_str(),
        report.overall.as_str().to_uppercase()
    ));

    if let Some(ref w) = report.audio {
        let peak = fmt_opt_f64_display(w.sample_peak_dbfs, 2, "-inf");
        let tp = fmt_opt_f64_display(w.true_peak_dbtp, 2, "-inf");
        let rms = fmt_opt_f64_display(w.rms_dbfs, 2, "-inf");
        let lufs = fmt_opt_f64_display(w.integrated_lufs, 2, "n/a");
        let corr = fmt_opt_f64_display(w.stereo_correlation, 3, "n/a");
        out.push_str(&format!(
            "audio: {} {}Hz {}ch {}-bit | dur={:.3}s | peak={peak} dBFS | tp={tp} dBTP | rms={rms} dBFS | lufs={lufs} | clip={} | dc={:.5} | corr={corr} | silence={:.1}ms/{:.1}ms\n",
            w.audio_format,
            w.sample_rate,
            w.channels,
            w.bits_per_sample,
            w.duration_sec,
            w.clipping_samples,
            w.dc_offset,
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

pub fn format_markdown(report: &QcReport, strict: bool) -> String {
    let mut out = String::new();
    let overall = report.overall.as_str().to_uppercase();
    out.push_str(&format!(
        "**audio-pack-qc** | preset: `{}` | overall: **{overall}** | strict: `{strict}` | exit: `{}`\n",
        report.preset.as_str(),
        report.exit_code(strict)
    ));

    if let Some(ref w) = report.audio {
        let peak = fmt_opt_f64_display(w.sample_peak_dbfs, 2, "-inf");
        let tp = fmt_opt_f64_display(w.true_peak_dbtp, 2, "-inf");
        let rms = fmt_opt_f64_display(w.rms_dbfs, 2, "-inf");
        let lufs = fmt_opt_f64_display(w.integrated_lufs, 2, "n/a");
        let corr = fmt_opt_f64_display(w.stereo_correlation, 3, "n/a");
        out.push_str("\n### Audio Metrics\n\n");
        out.push_str("| Metric | Value |\n");
        out.push_str("| --- | --- |\n");
        out.push_str(&format!(
            "| Format | {} {} Hz / {} ch / {}-bit |\n",
            md_escape(&w.audio_format),
            w.sample_rate,
            w.channels,
            w.bits_per_sample
        ));
        out.push_str(&format!("| Duration | {:.3} s |\n", w.duration_sec));
        out.push_str(&format!("| Integrated LUFS | {lufs} |\n"));
        out.push_str(&format!("| True Peak | {tp} dBTP |\n"));
        out.push_str(&format!("| Sample Peak | {peak} dBFS |\n"));
        out.push_str(&format!("| RMS | {rms} dBFS |\n"));
        out.push_str(&format!("| Clipping Samples | {} |\n", w.clipping_samples));
        out.push_str(&format!("| DC Offset | {:.6} |\n", w.dc_offset));
        out.push_str(&format!("| Stereo Correlation | {corr} |\n"));
        out.push_str(&format!(
            "| Silence (head / tail) | {:.1} ms / {:.1} ms |\n",
            w.leading_silence_ms, w.trailing_silence_ms
        ));
    }

    if let Some(ref img) = report.cover {
        out.push_str("\n### Cover Metrics\n\n");
        out.push_str("| Metric | Value |\n");
        out.push_str("| --- | --- |\n");
        out.push_str(&format!("| Format | {} |\n", md_escape(&img.format)));
        out.push_str(&format!("| Dimensions | {}x{} |\n", img.width, img.height));
        out.push_str(&format!("| Aspect Ratio | {:.3} |\n", img.aspect_ratio));
        out.push_str(&format!("| File Size | {} bytes |\n", img.size_bytes));
    }

    out.push_str("\n### Checks\n\n");
    out.push_str("| Area | Check | Status | Reason |\n");
    out.push_str("| --- | --- | --- | --- |\n");
    for c in &report.checks {
        out.push_str(&format!(
            "| {} | `{}` | {} | {} |\n",
            c.area,
            c.id,
            c.status.as_str().to_uppercase(),
            md_escape(&c.reason)
        ));
    }
    out
}

fn json_opt_str(v: &Option<String>) -> String {
    match v {
        Some(s) => format!("\"{}\"", json_escape(s)),
        None => "null".to_string(),
    }
}

pub fn format_batch_json(report: &BatchReport, strict: bool) -> String {
    let mut out = String::new();
    out.push_str("{\n");
    out.push_str(&format!("  \"root\": \"{}\",\n", json_escape(&report.root)));
    out.push_str(&format!(
        "  \"preset\": \"{}\",\n",
        report.preset.as_str()
    ));
    out.push_str(&format!(
        "  \"overall\": \"{}\",\n",
        report.overall.as_str()
    ));
    out.push_str(&format!("  \"strict\": {strict},\n"));
    out.push_str(&format!(
        "  \"exit_code\": {},\n",
        report.exit_code(strict)
    ));
    out.push_str("  \"summary\": {\n");
    out.push_str(&format!("    \"total\": {},\n", report.summary.total));
    out.push_str(&format!("    \"passed\": {},\n", report.summary.passed));
    out.push_str(&format!("    \"warned\": {},\n", report.summary.warned));
    out.push_str(&format!("    \"failed\": {}\n", report.summary.failed));
    out.push_str("  },\n");
    out.push_str("  \"items\": [\n");
    for (i, item) in report.items.iter().enumerate() {
        let comma = if i + 1 < report.items.len() { "," } else { "" };
        out.push_str("    {\n");
        out.push_str(&format!("      \"id\": \"{}\",\n", json_escape(&item.id)));
        out.push_str(&format!(
            "      \"dir\": \"{}\",\n",
            json_escape(&item.dir)
        ));
        out.push_str(&format!(
            "      \"audio\": {},\n",
            json_opt_str(&item.audio)
        ));
        out.push_str(&format!(
            "      \"cover\": {},\n",
            json_opt_str(&item.cover)
        ));
        out.push_str(&format!(
            "      \"overall\": \"{}\",\n",
            item.report.overall.as_str()
        ));
        out.push_str(&format!(
            "      \"exit_code\": {},\n",
            item.report.exit_code(strict)
        ));
        out.push_str("      \"report\": ");
        let mut nested = String::new();
        write_qc_report_json(&mut nested, &item.report, strict, "      ");
        out.push_str(nested.trim_start());
        out.push('\n');
        out.push_str(&format!("    }}{comma}\n"));
    }
    out.push_str("  ]\n");
    out.push('}');
    out
}

pub fn format_batch_text(report: &BatchReport, strict: bool) -> String {
    format_batch_text_with_options(report, strict, false)
}

pub fn format_batch_text_with_options(
    report: &BatchReport,
    strict: bool,
    summary_only: bool,
) -> String {
    let mut out = String::new();
    out.push_str(&format!(
        "audio-pack-qc batch | root={} | preset={} | overall={} | strict={strict} | total={} pass={} warn={} fail={}\n",
        report.root,
        report.preset.as_str(),
        report.overall.as_str().to_uppercase(),
        report.summary.total,
        report.summary.passed,
        report.summary.warned,
        report.summary.failed
    ));

    if summary_only {
        for item in &report.items {
            out.push_str(&format!(
                "  [{}] {}\n",
                item.report.overall.as_str().to_uppercase(),
                item.id
            ));
        }
        return out;
    }

    for item in &report.items {
        let audio_s = item.audio.as_deref().unwrap_or("-");
        let cover_s = item.cover.as_deref().unwrap_or("-");
        out.push_str(&format!(
            "\n-- [{}] {} (audio={audio_s} | cover={cover_s})\n",
            item.report.overall.as_str().to_uppercase(),
            item.id
        ));
        for c in &item.report.checks {
            if c.status != CheckStatus::Pass {
                out.push_str(&format!(
                    "   [{}] {}.{}: {}\n",
                    c.status.as_str().to_uppercase(),
                    c.area,
                    c.id,
                    c.reason
                ));
            }
        }
    }
    out
}

pub fn format_batch_markdown(report: &BatchReport, strict: bool) -> String {
    format_batch_markdown_with_options(report, strict, false)
}

pub fn format_batch_markdown_with_options(
    report: &BatchReport,
    strict: bool,
    summary_only: bool,
) -> String {
    let mut out = String::new();
    let overall = report.overall.as_str().to_uppercase();
    out.push_str(&format!(
        "**audio-pack-qc batch** | preset: `{}` | overall: **{overall}** | strict: `{strict}` | exit: `{}` | total: {} (pass: {}, warn: {}, fail: {})\n\n",
        report.preset.as_str(),
        report.exit_code(strict),
        report.summary.total,
        report.summary.passed,
        report.summary.warned,
        report.summary.failed
    ));

    if summary_only {
        out.push_str("| Item | Audio | Cover | Status |\n");
        out.push_str("| --- | --- | --- | --- |\n");
        for item in &report.items {
            let audio_s = item.audio.as_deref().map(|s| format!("`{}`", md_escape(s))).unwrap_or_else(|| "—".to_string());
            let cover_s = item.cover.as_deref().map(|s| format!("`{}`", md_escape(s))).unwrap_or_else(|| "—".to_string());
            let status = item.report.overall.as_str().to_uppercase();
            out.push_str(&format!("| `{}` | {audio_s} | {cover_s} | {status} |\n", md_escape(&item.id)));
        }
        return out;
    }

    out.push_str("| Item | Audio | Cover | Status | Notes |\n");
    out.push_str("| --- | --- | --- | --- | --- |\n");
    for item in &report.items {
        let audio_s = item
            .audio
            .as_deref()
            .map(|s| format!("`{}`", md_escape(s)))
            .unwrap_or_else(|| "—".to_string());
        let cover_s = item
            .cover
            .as_deref()
            .map(|s| format!("`{}`", md_escape(s)))
            .unwrap_or_else(|| "—".to_string());
        let status = item.report.overall.as_str().to_uppercase();
        let issues: Vec<String> = item
            .report
            .checks
            .iter()
            .filter(|c| c.status != CheckStatus::Pass)
            .map(|c| {
                format!(
                    "{} {}.{}: {}",
                    c.status.as_str().to_uppercase(),
                    c.area,
                    c.id,
                    md_escape(&c.reason)
                )
            })
            .collect();
        let notes = if issues.is_empty() {
            "All checks passed".to_string()
        } else {
            issues.join("; ")
        };
        out.push_str(&format!(
            "| `{}` | {audio_s} | {cover_s} | {status} | {notes} |\n",
            md_escape(&item.id)
        ));
    }
    out
}
