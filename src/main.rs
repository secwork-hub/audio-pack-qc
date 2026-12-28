use std::env;
use std::fs;
use std::path::PathBuf;
use std::process;

use audio_pack_qc::batch::analyze_directory_with_overrides;
use audio_pack_qc::compare::compare_batches;
use audio_pack_qc::image::analyze_image_file;
use audio_pack_qc::qc::{
    default_config_json, evaluate_qc_with_overrides, parse_overrides_json, Preset, QcOverrides,
};
use audio_pack_qc::wav::analyze_wav_file;
use audio_pack_qc::{
    format_batch_github_with_comparison, format_batch_html_with_comparison,
    format_batch_json_with_comparison, format_batch_markdown_with_comparison, format_batch_sarif,
    format_batch_text_with_comparison, format_github, format_html, format_json, format_markdown,
    format_sarif, format_text,
};

#[derive(Debug)]
struct CliArgs {
    audio: Option<PathBuf>,
    cover: Option<PathBuf>,
    dir: Option<PathBuf>,
    compare: Option<PathBuf>,
    max_regressions: Option<usize>,
    recursive: bool,
    preset: Preset,
    format: String,
    strict: bool,
    config: Option<PathBuf>,
    init_config: Option<String>,
    summary_only: bool,
}

fn print_usage() {
    eprintln!(
        "Usage: audio-pack-qc [--audio <wav>] [--cover <jpg|png>] [--dir <path> [--recursive] [--summary-only] [--compare <before-dir> [--max-regressions <n>]]] [--preset streaming|promo-reel|telegram|podcast|youtube] [--config <json>] [--init-config <path|->] [--format json|text|markdown|github|html|sarif] [--strict] [--version]"
    );
}

fn parse_args() -> Result<CliArgs, String> {
    let mut audio: Option<PathBuf> = None;
    let mut cover: Option<PathBuf> = None;
    let mut dir: Option<PathBuf> = None;
    let mut compare: Option<PathBuf> = None;
    let mut max_regressions: Option<usize> = None;
    let mut recursive = false;
    let mut preset = Preset::Streaming;
    let mut format = "text".to_string();
    let mut strict = false;
    let mut config: Option<PathBuf> = None;
    let mut init_config: Option<String> = None;
    let mut summary_only = false;

    let mut it = env::args().skip(1);
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--audio" => {
                let val = it.next().ok_or_else(|| "Missing value for --audio".to_string())?;
                audio = Some(PathBuf::from(val));
            }
            "--cover" => {
                let val = it.next().ok_or_else(|| "Missing value for --cover".to_string())?;
                cover = Some(PathBuf::from(val));
            }
            "--dir" => {
                let val = it.next().ok_or_else(|| "Missing value for --dir".to_string())?;
                dir = Some(PathBuf::from(val));
            }
            "--compare" => {
                let val = it
                    .next()
                    .ok_or_else(|| "Missing value for --compare".to_string())?;
                compare = Some(PathBuf::from(val));
            }
            "--max-regressions" => {
                let val = it
                    .next()
                    .ok_or_else(|| "Missing value for --max-regressions".to_string())?;
                let parsed = val.parse::<usize>().map_err(|_| {
                    format!("Invalid value '{val}' for --max-regressions; expected non-negative integer")
                })?;
                max_regressions = Some(parsed);
            }
            "--recursive" => recursive = true,
            "--preset" => {
                let val = it.next().ok_or_else(|| "Missing value for --preset".to_string())?;
                preset = Preset::parse(&val)?;
            }
            "--config" => {
                let val = it.next().ok_or_else(|| "Missing value for --config".to_string())?;
                config = Some(PathBuf::from(val));
            }
            "--init-config" => {
                let val = it
                    .next()
                    .ok_or_else(|| "Missing value for --init-config".to_string())?;
                init_config = Some(val);
            }
            "--summary-only" => summary_only = true,
            "--format" => {
                let val = it.next().ok_or_else(|| "Missing value for --format".to_string())?;
                if !matches!(
                    val.as_str(),
                    "json" | "text" | "markdown" | "github" | "html" | "sarif"
                ) {
                    return Err(format!(
                        "Unknown format '{val}'; expected 'json', 'text', 'markdown', 'github', 'html', or 'sarif'"
                    ));
                }
                format = val;
            }
            "--strict" => strict = true,
            "-V" | "--version" => {
                println!("audio-pack-qc {}", env!("CARGO_PKG_VERSION"));
                process::exit(0);
            }
            "-h" | "--help" => {
                print_usage();
                process::exit(0);
            }
            other => return Err(format!("Unknown argument: {other}")),
        }
    }

    if init_config.is_some() {
        return Ok(CliArgs {
            audio,
            cover,
            dir,
            compare,
            max_regressions,
            recursive,
            preset,
            format,
            strict,
            config,
            init_config,
            summary_only,
        });
    }

    if max_regressions.is_some() && compare.is_none() {
        return Err("--max-regressions requires --compare <before-dir>".to_string());
    }

    if dir.is_some() {
        if audio.is_some() || cover.is_some() {
            return Err("--dir cannot be combined with --audio or --cover".to_string());
        }
    } else if compare.is_some() {
        return Err("--compare requires --dir".to_string());
    } else if recursive {
        return Err("--recursive requires --dir".to_string());
    } else if audio.is_none() && cover.is_none() {
        return Err("Provide --dir <path> or at least one of --audio or --cover".to_string());
    }

    Ok(CliArgs {
        audio,
        cover,
        dir,
        compare,
        max_regressions,
        recursive,
        preset,
        format,
        strict,
        config,
        init_config,
        summary_only,
    })
}

fn load_overrides(path: &Option<PathBuf>) -> Result<QcOverrides, String> {
    let Some(p) = path else {
        return Ok(QcOverrides::default());
    };
    let raw = fs::read_to_string(p)
        .map_err(|e| format!("Failed to read config '{}': {e}", p.display()))?;
    parse_overrides_json(&raw).map_err(|e| format!("Invalid config '{}': {e}", p.display()))
}

fn run() -> Result<i32, String> {
    let args = parse_args()?;
    if let Some(ref target) = args.init_config {
        let json = default_config_json(args.preset);
        if target == "-" {
            print!("{json}");
        } else {
            fs::write(target, &json)
                .map_err(|e| format!("Failed to write config '{}': {e}", target))?;
            eprintln!("Wrote default {} config to {}", args.preset.as_str(), target);
        }
        return Ok(0);
    }

    let overrides = load_overrides(&args.config)?;

    if let Some(ref dir) = args.dir {
        let batch_report =
            analyze_directory_with_overrides(dir, args.preset, args.recursive, &overrides)?;
        let comparison = match args.compare {
            Some(ref before_dir) => {
                let before_report = analyze_directory_with_overrides(
                    before_dir,
                    args.preset,
                    args.recursive,
                    &overrides,
                )?;
                Some(compare_batches(
                    &before_report,
                    &batch_report,
                    args.max_regressions,
                ))
            }
            None => None,
        };
        let output = match args.format.as_str() {
            "json" => {
                format_batch_json_with_comparison(&batch_report, args.strict, comparison.as_ref())
            }
            "markdown" => format_batch_markdown_with_comparison(
                &batch_report,
                args.strict,
                args.summary_only,
                comparison.as_ref(),
            ),
            "github" => {
                format_batch_github_with_comparison(&batch_report, args.strict, comparison.as_ref())
            }
            "html" => {
                format_batch_html_with_comparison(&batch_report, args.strict, comparison.as_ref())
            }
            "sarif" => format_batch_sarif(&batch_report, args.strict),
            _ => format_batch_text_with_comparison(
                &batch_report,
                args.strict,
                args.summary_only,
                comparison.as_ref(),
            ),
        };
        println!("{output}");
        if comparison.as_ref().is_some_and(|c| c.gate_failed) {
            return Ok(1);
        }
        return Ok(batch_report.exit_code(args.strict));
    }

    let audio_report = match args.audio {
        Some(ref p) => Some(analyze_wav_file(p)?),
        None => None,
    };
    let cover_report = match args.cover {
        Some(ref p) => Some(analyze_image_file(p)?),
        None => None,
    };
    let qc_report =
        evaluate_qc_with_overrides(audio_report, cover_report, args.preset, &overrides);
    let file_hint = args
        .audio
        .as_ref()
        .or(args.cover.as_ref())
        .map(|p| p.display().to_string());
    let output = match args.format.as_str() {
        "json" => format_json(&qc_report, args.strict),
        "markdown" => format_markdown(&qc_report, args.strict),
        "github" => format_github(&qc_report, args.strict, file_hint.as_deref()),
        "html" => format_html(&qc_report, args.strict),
        "sarif" => format_sarif(&qc_report, args.strict, file_hint.as_deref()),
        _ => format_text(&qc_report, args.strict),
    };
    println!("{output}");
    Ok(qc_report.exit_code(args.strict))
}

fn main() {
    match run() {
        Ok(code) => process::exit(code),
        Err(err) => {
            eprintln!("error: {err}");
            print_usage();
            process::exit(2);
        }
    }
}
