use std::collections::BTreeMap;
use std::fmt::Write;

pub mod batch;
pub mod compare;
pub mod image;
pub mod qc;
pub mod wav;

use batch::BatchReport;
use compare::ComparisonReport;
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

fn write_comparison_json(out: &mut String, cmp: &ComparisonReport) {
    out.push_str("{\n");
    out.push_str(&format!("    \"before_root\": \"{}\",\n", json_escape(&cmp.before_root)));
    out.push_str(&format!("    \"after_root\": \"{}\",\n", json_escape(&cmp.after_root)));
    out.push_str(&format!("    \"overall\": \"{}\",\n", cmp.overall));
    out.push_str(&format!("    \"total_resolved_issues\": {},\n", cmp.total_resolved_issues));
    out.push_str(&format!("    \"total_new_issues\": {},\n", cmp.total_new_issues));
    out.push_str(&format!("    \"tracks_improved\": {},\n", cmp.tracks_improved));
    out.push_str(&format!("    \"tracks_regressed\": {},\n", cmp.tracks_regressed));
    out.push_str(&format!("    \"tracks_unchanged\": {},\n", cmp.tracks_unchanged));
    match cmp.max_regressions {
        Some(n) => out.push_str(&format!("    \"max_regressions\": {n},\n")),
        None => out.push_str("    \"max_regressions\": null,\n"),
    }
    out.push_str(&format!("    \"gate_failed\": {},\n", cmp.gate_failed));

    out.push_str("    \"added_files\": [");
    for (i, f) in cmp.added_files.iter().enumerate() {
        if i > 0 {
            out.push_str(", ");
        }
        out.push_str(&format!("\"{}\"", json_escape(f)));
    }
    out.push_str("],\n");

    out.push_str("    \"removed_files\": [");
    for (i, f) in cmp.removed_files.iter().enumerate() {
        if i > 0 {
            out.push_str(", ");
        }
        out.push_str(&format!("\"{}\"", json_escape(f)));
    }
    out.push_str("],\n");

    out.push_str("    \"tracks\": [\n");
    for (i, t) in cmp.tracks.iter().enumerate() {
        let comma = if i + 1 < cmp.tracks.len() { "," } else { "" };
        out.push_str(&format!(
            "      {{\"id\": \"{}\", \"before_id\": \"{}\", \"after_id\": \"{}\", \"lufs_delta_db\": {}, \"true_peak_delta_db\": {}, \"duration_delta_sec\": {}, \"before_issues\": {}, \"after_issues\": {}, \"resolved_issues\": {}, \"new_issues\": {}, \"status\": \"{}\"}}{comma}\n",
            json_escape(&t.id),
            json_escape(&t.before_id),
            json_escape(&t.after_id),
            fmt_opt_f64(t.lufs_delta_db, 2),
            fmt_opt_f64(t.true_peak_delta_db, 2),
            fmt_opt_f64(t.duration_delta_sec, 4),
            t.before_issues,
            t.after_issues,
            t.resolved_issues,
            t.new_issues,
            t.status
        ));
    }
    out.push_str("    ]\n");
    out.push_str("  }");
}

pub fn format_batch_json(report: &BatchReport, strict: bool) -> String {
    format_batch_json_with_comparison(report, strict, None)
}

pub fn format_batch_json_with_comparison(
    report: &BatchReport,
    strict: bool,
    comparison: Option<&ComparisonReport>,
) -> String {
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
    out.push_str("  ],\n");
    out.push_str("  \"comparison\": ");
    match comparison {
        Some(cmp) => write_comparison_json(&mut out, cmp),
        None => out.push_str("null"),
    }
    out.push('\n');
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

fn gh_escape_data(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '%' => out.push_str("%25"),
            '\r' => out.push_str("%0D"),
            '\n' => out.push_str("%0A"),
            _ => out.push(c),
        }
    }
    out
}

fn gh_escape_prop(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '%' => out.push_str("%25"),
            '\r' => out.push_str("%0D"),
            '\n' => out.push_str("%0A"),
            ',' => out.push_str("%2C"),
            ':' => out.push_str("%3A"),
            _ => out.push(c),
        }
    }
    out
}

fn write_gh_annotation(
    out: &mut String,
    level: &str,
    file_hint: Option<&str>,
    check_id: &str,
    reason: &str,
) {
    let _ = write!(out, "::{level} ");
    if let Some(path) = file_hint {
        if !path.is_empty() {
            let _ = write!(out, "file={},", gh_escape_prop(path));
        }
    }
    let _ = writeln!(
        out,
        "title=audio-pack-qc:{}::{}",
        gh_escape_prop(check_id),
        gh_escape_data(reason)
    );
}

pub fn format_github(report: &QcReport, strict: bool, file_hint: Option<&str>) -> String {
    let mut out = String::new();
    let mut pass_count = 0usize;
    let mut warn_count = 0usize;
    let mut fail_count = 0usize;

    for c in &report.checks {
        match c.status {
            CheckStatus::Pass => pass_count += 1,
            CheckStatus::Warn => {
                warn_count += 1;
                let level = if strict { "error" } else { "warning" };
                write_gh_annotation(&mut out, level, file_hint, c.id, &c.reason);
            }
            CheckStatus::Fail => {
                fail_count += 1;
                write_gh_annotation(&mut out, "error", file_hint, c.id, &c.reason);
            }
        }
    }

    let _ = write!(
        out,
        "::notice title=audio-pack-qc::preset={} overall={} pass={pass_count} warn={warn_count} fail={fail_count} strict={strict} exit={}",
        report.preset.as_str(),
        report.overall.as_str().to_uppercase(),
        report.exit_code(strict)
    );
    out
}

pub fn format_batch_github(report: &BatchReport, strict: bool) -> String {
    let mut out = String::new();

    for item in &report.items {
        for c in &item.report.checks {
            let level = match c.status {
                CheckStatus::Pass => continue,
                CheckStatus::Warn if strict => "error",
                CheckStatus::Warn => "warning",
                CheckStatus::Fail => "error",
            };
            let file_hint = match c.area {
                "audio" => item.audio.as_deref().unwrap_or(item.id.as_str()),
                "cover" => item.cover.as_deref().unwrap_or(item.id.as_str()),
                _ => item.id.as_str(),
            };
            write_gh_annotation(&mut out, level, Some(file_hint), c.id, &c.reason);
        }
    }

    let _ = write!(
        out,
        "::notice title=audio-pack-qc::batch preset={} overall={} total={} pass={} warn={} fail={} strict={strict} exit={}",
        report.preset.as_str(),
        report.overall.as_str().to_uppercase(),
        report.summary.total,
        report.summary.passed,
        report.summary.warned,
        report.summary.failed,
        report.exit_code(strict)
    );
    out
}

fn html_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(c),
        }
    }
    out
}

const HTML_STYLE: &str = "\
:root{--bg:#0d1117;--surface:#161b22;--surface2:#1c232d;--border:#30363d;--text:#e6edf3;--muted:#8b949e;--pass:#3fb950;--pass-bg:rgba(63,185,80,.14);--warn:#d29922;--warn-bg:rgba(210,153,34,.14);--fail:#f85149;--fail-bg:rgba(248,81,73,.14);--accent:#58a6ff;}\
*{box-sizing:border-box;}\
body{margin:0;padding:32px 20px 64px;background:var(--bg);color:var(--text);font-family:-apple-system,BlinkMacSystemFont,'Segoe UI',Roboto,Helvetica,Arial,sans-serif;line-height:1.5;}\
.wrap{max-width:980px;margin:0 auto;}\
header{display:flex;flex-wrap:wrap;align-items:center;justify-content:space-between;gap:12px;padding-bottom:20px;border-bottom:1px solid var(--border);margin-bottom:24px;}\
h1{margin:0;font-size:1.5rem;font-weight:700;letter-spacing:-.02em;}\
h2{margin:28px 0 12px;font-size:1.1rem;font-weight:600;color:var(--text);}\
h3{margin:0 0 10px;font-size:1rem;font-weight:600;}\
.meta{color:var(--muted);font-size:.875rem;margin-top:4px;}\
.pill{display:inline-block;padding:4px 12px;border-radius:999px;font-size:.75rem;font-weight:700;letter-spacing:.04em;text-transform:uppercase;}\
.pill-pass{color:var(--pass);background:var(--pass-bg);border:1px solid rgba(63,185,80,.35);}\
.pill-warn{color:var(--warn);background:var(--warn-bg);border:1px solid rgba(210,153,34,.35);}\
.pill-fail{color:var(--fail);background:var(--fail-bg);border:1px solid rgba(248,81,73,.35);}\
.cards{display:grid;grid-template-columns:repeat(auto-fit,minmax(150px,1fr));gap:12px;margin:16px 0 24px;}\
.card{background:var(--surface);border:1px solid var(--border);border-radius:10px;padding:14px 16px;}\
.card .label{color:var(--muted);font-size:.75rem;text-transform:uppercase;letter-spacing:.04em;}\
.card .val{font-size:1.15rem;font-weight:600;margin-top:4px;font-variant-numeric:tabular-nums;}\
.card .sub{color:var(--muted);font-size:.78rem;margin-top:2px;}\
table{width:100%;border-collapse:collapse;background:var(--surface);border:1px solid var(--border);border-radius:10px;overflow:hidden;font-size:.9rem;}\
th,td{padding:10px 14px;text-align:left;border-bottom:1px solid var(--border);vertical-align:top;}\
th{background:var(--surface2);color:var(--muted);font-size:.75rem;text-transform:uppercase;letter-spacing:.04em;font-weight:600;}\
tr:last-child td{border-bottom:none;}\
code{font-family:ui-monospace,SFMono-Regular,Menlo,Monaco,Consolas,monospace;font-size:.85em;color:var(--accent);}\
.pack{background:var(--surface);border:1px solid var(--border);border-radius:12px;padding:18px 20px;margin:18px 0;}\
.pack-head{display:flex;flex-wrap:wrap;align-items:center;justify-content:space-between;gap:8px;margin-bottom:12px;}\
footer{margin-top:36px;padding-top:16px;border-top:1px solid var(--border);color:var(--muted);font-size:.8rem;}\
";

fn status_pill_class(status: CheckStatus) -> &'static str {
    match status {
        CheckStatus::Pass => "pill-pass",
        CheckStatus::Warn => "pill-warn",
        CheckStatus::Fail => "pill-fail",
    }
}

fn write_html_head(out: &mut String, title: &str) {
    let _ = write!(
        out,
        "<!DOCTYPE html><html lang=\"en\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"><title>{}</title><style>{HTML_STYLE}</style></head><body><main class=\"wrap\">",
        html_escape(title)
    );
}

fn write_html_metric_card(out: &mut String, label: &str, value: &str, sub: Option<&str>) {
    let _ = write!(
        out,
        "<div class=\"card\"><div class=\"label\">{}</div><div class=\"val\">{}</div>",
        html_escape(label),
        html_escape(value)
    );
    if let Some(s) = sub {
        let _ = write!(out, "<div class=\"sub\">{}</div>", html_escape(s));
    }
    out.push_str("</div>");
}

fn fmt_bytes_human(bytes: u64) -> String {
    if bytes >= 1_048_576 {
        format!("{:.2} MB", bytes as f64 / 1_048_576.0)
    } else if bytes >= 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{bytes} B")
    }
}

fn write_html_report_body(out: &mut String, report: &QcReport) {
    if let Some(ref w) = report.audio {
        out.push_str("<h2>Audio Metrics</h2><div class=\"cards\">");
        let lufs = fmt_opt_f64_display(w.integrated_lufs, 2, "n/a");
        let tp = fmt_opt_f64_display(w.true_peak_dbtp, 2, "-inf");
        let dur = format!("{:.2} s", w.duration_sec);
        let sr = format!("{} Hz", w.sample_rate);
        let sr_sub = format!("{} / {}ch / {}-bit", w.audio_format, w.channels, w.bits_per_sample);
        let corr = fmt_opt_f64_display(w.stereo_correlation, 3, "n/a");
        write_html_metric_card(out, "Integrated LUFS", &lufs, Some("BS.1770-4"));
        write_html_metric_card(out, "True Peak", &format!("{tp} dBTP"), None);
        write_html_metric_card(out, "Duration", &dur, None);
        write_html_metric_card(out, "Sample Rate", &sr, Some(&sr_sub));
        write_html_metric_card(out, "Stereo Corr", &corr, None);
        out.push_str("</div>");
    }

    if let Some(ref img) = report.cover {
        out.push_str("<h2>Cover Metrics</h2><div class=\"cards\">");
        let dims = format!("{}x{}", img.width, img.height);
        let ar = format!("AR {:.3}", img.aspect_ratio);
        let size = fmt_bytes_human(img.size_bytes);
        write_html_metric_card(out, "Format", &img.format, None);
        write_html_metric_card(out, "Dimensions", &dims, Some(&ar));
        write_html_metric_card(out, "File Size", &size, Some(&format!("{} bytes", img.size_bytes)));
        out.push_str("</div>");
    }

    out.push_str("<h2>Checks</h2><table><thead><tr><th>Area</th><th>Check</th><th>Status</th><th>Details</th></tr></thead><tbody>");
    for c in &report.checks {
        let status_label = c.status.as_str().to_uppercase();
        let pill = status_pill_class(c.status);
        let _ = write!(
            out,
            "<tr><td>{}</td><td><code>{}</code></td><td><span class=\"pill {pill}\">{status_label}</span></td><td>{}</td></tr>",
            html_escape(c.area),
            html_escape(c.id),
            html_escape(&c.reason)
        );
    }
    out.push_str("</tbody></table>");
}

pub fn format_html(report: &QcReport, strict: bool) -> String {
    let mut out = String::new();
    let title = format!("audio-pack-qc report ({})", report.preset.as_str());
    write_html_head(&mut out, &title);

    let overall_label = report.overall.as_str().to_uppercase();
    let pill = status_pill_class(report.overall);
    let _ = write!(
        out,
        "<header><div><h1>audio-pack-qc</h1><div class=\"meta\">preset: <code>{}</code> &middot; strict: <code>{strict}</code> &middot; exit: <code>{}</code></div></div><span class=\"pill {pill}\">{overall_label}</span></header>",
        html_escape(report.preset.as_str()),
        report.exit_code(strict)
    );

    write_html_report_body(&mut out, report);
    out.push_str("<footer>Generated offline by audio-pack-qc (zero external dependencies, no scripts).</footer></main></body></html>");
    out
}

pub fn format_batch_html(report: &BatchReport, strict: bool) -> String {
    let mut out = String::new();
    let title = format!("audio-pack-qc batch report ({})", report.preset.as_str());
    write_html_head(&mut out, &title);

    let overall_label = report.overall.as_str().to_uppercase();
    let pill = status_pill_class(report.overall);
    let _ = write!(
        out,
        "<header><div><h1>audio-pack-qc batch</h1><div class=\"meta\">root: <code>{}</code> &middot; preset: <code>{}</code> &middot; strict: <code>{strict}</code> &middot; exit: <code>{}</code></div></div><span class=\"pill {pill}\">{overall_label}</span></header>",
        html_escape(&report.root),
        html_escape(report.preset.as_str()),
        report.exit_code(strict)
    );

    out.push_str("<div class=\"cards\">");
    write_html_metric_card(&mut out, "Total", &report.summary.total.to_string(), None);
    write_html_metric_card(&mut out, "Passed", &report.summary.passed.to_string(), None);
    write_html_metric_card(&mut out, "Warned", &report.summary.warned.to_string(), None);
    write_html_metric_card(&mut out, "Failed", &report.summary.failed.to_string(), None);
    out.push_str("</div>");

    out.push_str("<h2>Pack Summary</h2><table><thead><tr><th>Pack</th><th>Audio</th><th>Cover</th><th>Status</th><th>Checks</th></tr></thead><tbody>");
    for item in &report.items {
        let audio_s = item.audio.as_deref().unwrap_or("—");
        let cover_s = item.cover.as_deref().unwrap_or("—");
        let status_label = item.report.overall.as_str().to_uppercase();
        let item_pill = status_pill_class(item.report.overall);
        let check_count = item.report.checks.len();
        let _ = write!(
            out,
            "<tr><td><code>{}</code></td><td>{}</td><td>{}</td><td><span class=\"pill {item_pill}\">{status_label}</span></td><td>{check_count}</td></tr>",
            html_escape(&item.id),
            html_escape(audio_s),
            html_escape(cover_s)
        );
    }
    out.push_str("</tbody></table>");

    out.push_str("<h2>Pack Details</h2>");
    for item in &report.items {
        let status_label = item.report.overall.as_str().to_uppercase();
        let item_pill = status_pill_class(item.report.overall);
        let _ = write!(
            out,
            "<section class=\"pack\"><div class=\"pack-head\"><h3><code>{}</code></h3><span class=\"pill {item_pill}\">{status_label}</span></div>",
            html_escape(&item.id)
        );
        write_html_report_body(&mut out, &item.report);
        out.push_str("</section>");
    }

    out.push_str("<footer>Generated offline by audio-pack-qc (zero external dependencies, no scripts).</footer></main></body></html>");
    out
}

fn fmt_signed_opt(v: Option<f64>, decimals: usize, suffix: &str) -> String {
    match v {
        Some(x) if x.is_finite() => format!("{x:+.decimals$}{suffix}"),
        _ => "n/a".to_string(),
    }
}

pub fn format_batch_text_with_comparison(
    report: &BatchReport,
    strict: bool,
    summary_only: bool,
    comparison: Option<&ComparisonReport>,
) -> String {
    let mut out = format_batch_text_with_options(report, strict, summary_only);
    if let Some(cmp) = comparison {
        let gate_str = match cmp.max_regressions {
            Some(max) if cmp.gate_failed => format!(" | gate=FAIL (new={} > max={max})", cmp.total_new_issues),
            Some(max) => format!(" | gate=PASS (new={} <= max={max})", cmp.total_new_issues),
            None => String::new(),
        };
        let _ = writeln!(
            out,
            "\ncomparison: overall={} | resolved={} | new={} | improved={} | regressed={} | unchanged={}{gate_str}",
            cmp.overall.to_uppercase(),
            cmp.total_resolved_issues,
            cmp.total_new_issues,
            cmp.tracks_improved,
            cmp.tracks_regressed,
            cmp.tracks_unchanged
        );
        for t in &cmp.tracks {
            let _ = writeln!(
                out,
                "  [{}] {} | dLUFS={} | dTP={} | dDur={} | issues {}->{} (-{}/+{})",
                t.status.to_uppercase(),
                t.id,
                fmt_signed_opt(t.lufs_delta_db, 2, " dB"),
                fmt_signed_opt(t.true_peak_delta_db, 2, " dB"),
                fmt_signed_opt(t.duration_delta_sec, 2, " s"),
                t.before_issues,
                t.after_issues,
                t.resolved_issues,
                t.new_issues
            );
        }
        if !cmp.added_files.is_empty() {
            let _ = writeln!(out, "  added: {}", cmp.added_files.join(", "));
        }
        if !cmp.removed_files.is_empty() {
            let _ = writeln!(out, "  removed: {}", cmp.removed_files.join(", "));
        }
    }
    out
}

pub fn format_batch_markdown_with_comparison(
    report: &BatchReport,
    strict: bool,
    summary_only: bool,
    comparison: Option<&ComparisonReport>,
) -> String {
    let mut out = format_batch_markdown_with_options(report, strict, summary_only);
    if let Some(cmp) = comparison {
        let gate_str = match cmp.max_regressions {
            Some(max) if cmp.gate_failed => format!(" | gate: **FAIL** (`{}` > `{max}`)", cmp.total_new_issues),
            Some(max) => format!(" | gate: **PASS** (`{}` <= `{max}`)", cmp.total_new_issues),
            None => String::new(),
        };
        let _ = write!(
            out,
            "\n### Pack Comparison\n\n**Overall**: `{}` | resolved: `{}` | new: `{}` | improved: `{}` | regressed: `{}`{gate_str}\n\n",
            cmp.overall.to_uppercase(),
            cmp.total_resolved_issues,
            cmp.total_new_issues,
            cmp.tracks_improved,
            cmp.tracks_regressed
        );
        if !cmp.tracks.is_empty() {
            out.push_str("| Track | Status | LUFS Δ | True Peak Δ | Duration Δ | Issues (before → after) |\n");
            out.push_str("| --- | --- | --- | --- | --- | --- |\n");
            for t in &cmp.tracks {
                let _ = writeln!(
                    out,
                    "| `{}` | {} | {} | {} | {} | {} → {} (-{}/+{}) |",
                    md_escape(&t.id),
                    t.status.to_uppercase(),
                    fmt_signed_opt(t.lufs_delta_db, 2, " dB"),
                    fmt_signed_opt(t.true_peak_delta_db, 2, " dB"),
                    fmt_signed_opt(t.duration_delta_sec, 2, " s"),
                    t.before_issues,
                    t.after_issues,
                    t.resolved_issues,
                    t.new_issues
                );
            }
        }
        if !cmp.added_files.is_empty() {
            let list: Vec<String> = cmp.added_files.iter().map(|f| format!("`{}`", md_escape(f))).collect();
            let _ = writeln!(out, "\n**Added**: {}", list.join(", "));
        }
        if !cmp.removed_files.is_empty() {
            let list: Vec<String> = cmp.removed_files.iter().map(|f| format!("`{}`", md_escape(f))).collect();
            let _ = writeln!(out, "\n**Removed**: {}", list.join(", "));
        }
    }
    out
}

pub fn format_batch_github_with_comparison(
    report: &BatchReport,
    strict: bool,
    comparison: Option<&ComparisonReport>,
) -> String {
    let mut out = format_batch_github(report, strict);
    if let Some(cmp) = comparison {
        let msg = format!(
            "overall={} resolved={} new={} improved={} regressed={} added={} removed={}",
            cmp.overall.to_uppercase(),
            cmp.total_resolved_issues,
            cmp.total_new_issues,
            cmp.tracks_improved,
            cmp.tracks_regressed,
            cmp.added_files.len(),
            cmp.removed_files.len()
        );
        if cmp.gate_failed {
            let max = cmp.max_regressions.unwrap_or(0);
            let _ = write!(
                out,
                "\n::error title=audio-pack-qc:compare::regression gate failed (new={} > max={max}) {msg}",
                cmp.total_new_issues
            );
        } else {
            let _ = write!(out, "\n::notice title=audio-pack-qc:compare::{msg}");
        }
    }
    out
}

pub fn format_batch_html_with_comparison(
    report: &BatchReport,
    strict: bool,
    comparison: Option<&ComparisonReport>,
) -> String {
    let base = format_batch_html(report, strict);
    let Some(cmp) = comparison else {
        return base;
    };
    let mut cmp_html = String::new();
    cmp_html.push_str("<h2>Pack Comparison</h2><div class=\"cards\">");
    write_html_metric_card(&mut cmp_html, "Diff Overall", &cmp.overall.to_uppercase(), None);
    write_html_metric_card(&mut cmp_html, "Resolved", &cmp.total_resolved_issues.to_string(), None);
    write_html_metric_card(&mut cmp_html, "New Issues", &cmp.total_new_issues.to_string(), None);
    write_html_metric_card(&mut cmp_html, "Improved", &cmp.tracks_improved.to_string(), None);
    write_html_metric_card(&mut cmp_html, "Regressed", &cmp.tracks_regressed.to_string(), None);
    if let Some(max) = cmp.max_regressions {
        let label = if cmp.gate_failed { "FAIL" } else { "PASS" };
        write_html_metric_card(&mut cmp_html, "Gate", label, Some(&format!("max {max}")));
    }
    cmp_html.push_str("</div>");
    if !cmp.tracks.is_empty() {
        cmp_html.push_str("<table><thead><tr><th>Track</th><th>Status</th><th>LUFS Δ</th><th>True Peak Δ</th><th>Duration Δ</th><th>Issues</th></tr></thead><tbody>");
        for t in &cmp.tracks {
            let pill = match t.status {
                "improved" => "pill-pass",
                "regressed" => "pill-fail",
                _ => "pill-warn",
            };
            let _ = write!(
                cmp_html,
                "<tr><td><code>{}</code></td><td><span class=\"pill {pill}\">{}</span></td><td>{}</td><td>{}</td><td>{}</td><td>{} &rarr; {} (-{}/+{})</td></tr>",
                html_escape(&t.id),
                t.status.to_uppercase(),
                html_escape(&fmt_signed_opt(t.lufs_delta_db, 2, " dB")),
                html_escape(&fmt_signed_opt(t.true_peak_delta_db, 2, " dB")),
                html_escape(&fmt_signed_opt(t.duration_delta_sec, 2, " s")),
                t.before_issues,
                t.after_issues,
                t.resolved_issues,
                t.new_issues
            );
        }
        cmp_html.push_str("</tbody></table>");
    }
    if !cmp.added_files.is_empty() {
        let _ = write!(
            cmp_html,
            "<p class=\"meta\"><strong>Added:</strong> {}</p>",
            html_escape(&cmp.added_files.join(", "))
        );
    }
    if !cmp.removed_files.is_empty() {
        let _ = write!(
            cmp_html,
            "<p class=\"meta\"><strong>Removed:</strong> {}</p>",
            html_escape(&cmp.removed_files.join(", "))
        );
    }
    let marker = "<footer>Generated offline";
    if let Some(pos) = base.find(marker) {
        let mut out = String::with_capacity(base.len() + cmp_html.len());
        out.push_str(&base[..pos]);
        out.push_str(&cmp_html);
        out.push_str(&base[pos..]);
        out
    } else {
        let mut out = base;
        out.push_str(&cmp_html);
        out
    }
}

struct SarifFinding {
    rule_id: String,
    level: &'static str,
    message: String,
    uri: String,
}

fn render_sarif(findings: &[SarifFinding]) -> String {
    let mut rules: BTreeMap<&str, (&'static str, &str)> = BTreeMap::new();
    for f in findings {
        rules.entry(f.rule_id.as_str()).or_insert((f.level, f.message.as_str()));
    }

    let mut out = String::new();
    out.push_str("{\n");
    out.push_str("  \"$schema\": \"https://json.schemastore.org/sarif-2.1.0.json\",\n");
    out.push_str("  \"version\": \"2.1.0\",\n");
    out.push_str("  \"runs\": [\n");
    out.push_str("    {\n");
    out.push_str("      \"tool\": {\n");
    out.push_str("        \"driver\": {\n");
    out.push_str("          \"name\": \"audio-pack-qc\",\n");
    out.push_str(&format!("          \"version\": \"{}\",\n", env!("CARGO_PKG_VERSION")));
    out.push_str("          \"informationUri\": \"https://github.com/secwork-hub/audio-pack-qc\",\n");
    out.push_str("          \"rules\": [");
    if !rules.is_empty() {
        out.push('\n');
        let total = rules.len();
        for (i, (rule_id, (level, desc))) in rules.into_iter().enumerate() {
            let comma = if i + 1 < total { "," } else { "" };
            let _ = writeln!(
                out,
                "            {{\"id\": \"{}\", \"shortDescription\": {{\"text\": \"{}\"}}, \"defaultConfiguration\": {{\"level\": \"{level}\"}}}}{comma}",
                json_escape(rule_id),
                json_escape(desc)
            );
        }
        out.push_str("          ");
    }
    out.push_str("]\n");
    out.push_str("        }\n");
    out.push_str("      },\n");
    out.push_str("      \"results\": [");
    if !findings.is_empty() {
        out.push('\n');
        let total = findings.len();
        for (i, f) in findings.iter().enumerate() {
            let comma = if i + 1 < total { "," } else { "" };
            let _ = writeln!(
                out,
                "        {{\"ruleId\": \"{}\", \"level\": \"{}\", \"message\": {{\"text\": \"{}\"}}, \"locations\": [{{\"physicalLocation\": {{\"artifactLocation\": {{\"uri\": \"{}\"}}}}}}]}}{comma}",
                json_escape(&f.rule_id),
                f.level,
                json_escape(&f.message),
                json_escape(&f.uri)
            );
        }
        out.push_str("      ");
    }
    out.push_str("]\n");
    out.push_str("    }\n");
    out.push_str("  ]\n");
    out.push('}');
    out
}

fn sarif_level(status: CheckStatus, strict: bool) -> Option<&'static str> {
    match status {
        CheckStatus::Pass => None,
        CheckStatus::Warn if strict => Some("error"),
        CheckStatus::Warn => Some("warning"),
        CheckStatus::Fail => Some("error"),
    }
}

pub fn format_sarif(report: &QcReport, strict: bool, file_hint: Option<&str>) -> String {
    let uri = file_hint.unwrap_or("pack").replace('\\', "/");
    let mut findings = Vec::new();
    for c in &report.checks {
        if let Some(level) = sarif_level(c.status, strict) {
            findings.push(SarifFinding {
                rule_id: format!("{}.{}", c.area, c.id),
                level,
                message: c.reason.clone(),
                uri: uri.clone(),
            });
        }
    }
    render_sarif(&findings)
}

pub fn format_batch_sarif(report: &BatchReport, strict: bool) -> String {
    let mut findings = Vec::new();
    for item in &report.items {
        for c in &item.report.checks {
            if let Some(level) = sarif_level(c.status, strict) {
                let uri = match c.area {
                    "audio" => item.audio.as_deref().unwrap_or(item.id.as_str()),
                    "cover" => item.cover.as_deref().unwrap_or(item.id.as_str()),
                    _ => item.id.as_str(),
                };
                findings.push(SarifFinding {
                    rule_id: format!("{}.{}", c.area, c.id),
                    level,
                    message: c.reason.clone(),
                    uri: uri.replace('\\', "/"),
                });
            }
        }
    }
    render_sarif(&findings)
}
