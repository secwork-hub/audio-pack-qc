use std::env;
use std::path::PathBuf;
use std::process;

use audio_pack_qc::batch::analyze_directory;
use audio_pack_qc::image::analyze_image_file;
use audio_pack_qc::qc::{evaluate_qc, Preset};
use audio_pack_qc::wav::analyze_wav_file;
use audio_pack_qc::{
    format_batch_json, format_batch_markdown, format_batch_text, format_json, format_markdown,
    format_text,
};

#[derive(Debug)]
struct CliArgs {
    audio: Option<PathBuf>,
    cover: Option<PathBuf>,
    dir: Option<PathBuf>,
    recursive: bool,
    preset: Preset,
    format: String,
    strict: bool,
}

fn print_usage() {
    eprintln!(
        "Usage: audio-pack-qc [--audio <wav>] [--cover <jpg|png>] [--dir <path> [--recursive]] [--preset streaming|promo-reel|telegram] [--format json|text|markdown] [--strict]"
    );
}

fn parse_args() -> Result<CliArgs, String> {
    let mut audio: Option<PathBuf> = None;
    let mut cover: Option<PathBuf> = None;
    let mut dir: Option<PathBuf> = None;
    let mut recursive = false;
    let mut preset = Preset::Streaming;
    let mut format = "text".to_string();
    let mut strict = false;

    let mut it = env::args().skip(1);
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--audio" => {
                let val = it
                    .next()
                    .ok_or_else(|| "Missing value for --audio".to_string())?;
                audio = Some(PathBuf::from(val));
            }
            "--cover" => {
                let val = it
                    .next()
                    .ok_or_else(|| "Missing value for --cover".to_string())?;
                cover = Some(PathBuf::from(val));
            }
            "--dir" => {
                let val = it
                    .next()
                    .ok_or_else(|| "Missing value for --dir".to_string())?;
                dir = Some(PathBuf::from(val));
            }
            "--recursive" => {
                recursive = true;
            }
            "--preset" => {
                let val = it
                    .next()
                    .ok_or_else(|| "Missing value for --preset".to_string())?;
                preset = Preset::parse(&val)?;
            }
            "--format" => {
                let val = it
                    .next()
                    .ok_or_else(|| "Missing value for --format".to_string())?;
                if val != "json" && val != "text" && val != "markdown" {
                    return Err(format!(
                        "Unknown format '{val}'; expected 'json', 'text', or 'markdown'"
                    ));
                }
                format = val;
            }
            "--strict" => {
                strict = true;
            }
            "-h" | "--help" => {
                print_usage();
                process::exit(0);
            }
            other => {
                return Err(format!("Unknown argument: {other}"));
            }
        }
    }

    if dir.is_some() {
        if audio.is_some() || cover.is_some() {
            return Err("--dir cannot be combined with --audio or --cover".to_string());
        }
    } else if recursive {
        return Err("--recursive requires --dir".to_string());
    } else if audio.is_none() && cover.is_none() {
        return Err("Provide --dir <path> or at least one of --audio or --cover".to_string());
    }

    Ok(CliArgs {
        audio,
        cover,
        dir,
        recursive,
        preset,
        format,
        strict,
    })
}

fn run() -> Result<i32, String> {
    let args = parse_args()?;
    if let Some(ref dir) = args.dir {
        let batch_report = analyze_directory(dir, args.preset, args.recursive)?;
        let output = match args.format.as_str() {
            "json" => format_batch_json(&batch_report, args.strict),
            "markdown" => format_batch_markdown(&batch_report, args.strict),
            _ => format_batch_text(&batch_report, args.strict),
        };
        println!("{output}");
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
    let qc_report = evaluate_qc(args.preset, audio_report, cover_report);
    let output = match args.format.as_str() {
        "json" => format_json(&qc_report, args.strict),
        "markdown" => format_markdown(&qc_report, args.strict),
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
