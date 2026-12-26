use std::env;
use std::path::PathBuf;
use std::process;

use audio_pack_qc::image::analyze_image_file;
use audio_pack_qc::qc::{evaluate_qc, Preset};
use audio_pack_qc::wav::analyze_wav_file;
use audio_pack_qc::{format_json, format_text};

#[derive(Debug)]
struct CliArgs {
    audio: Option<PathBuf>,
    cover: Option<PathBuf>,
    preset: Preset,
    format: String,
    strict: bool,
}

fn print_usage() {
    eprintln!(
        "Usage: audio-pack-qc [--audio <wav>] [--cover <jpg|png>] [--preset streaming|promo-reel|telegram] [--format json|text] [--strict]"
    );
}

fn parse_args() -> Result<CliArgs, String> {
    let mut audio: Option<PathBuf> = None;
    let mut cover: Option<PathBuf> = None;
    let mut preset = Preset::Streaming;
    let mut format = "text".to_string();
    let mut strict = false;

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
            "--preset" => {
                let val = it.next().ok_or_else(|| "Missing value for --preset".to_string())?;
                preset = Preset::parse(&val)?;
            }
            "--format" => {
                let val = it.next().ok_or_else(|| "Missing value for --format".to_string())?;
                if val != "json" && val != "text" {
                    return Err(format!("Unknown format '{}'; expected 'json' or 'text'", val));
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
                return Err(format!("Unknown argument: {}", other));
            }
        }
    }

    if audio.is_none() && cover.is_none() {
        return Err("At least one of --audio or --cover must be provided".to_string());
    }

    Ok(CliArgs { audio, cover, preset, format, strict })
}

fn run() -> Result<i32, String> {
    let args = parse_args()?;
    let audio_report = match args.audio {
        Some(ref p) => Some(analyze_wav_file(p)?),
        None => None,
    };
    let cover_report = match args.cover {
        Some(ref p) => Some(analyze_image_file(p)?),
        None => None,
    };
    let qc_report = evaluate_qc(args.preset, audio_report, cover_report);
    let output = if args.format == "json" {
        format_json(&qc_report, args.strict)
    } else {
        format_text(&qc_report, args.strict)
    };
    println!("{}", output);
    Ok(qc_report.exit_code(args.strict))
}

fn main() {
    match run() {
        Ok(code) => process::exit(code),
        Err(err) => {
            eprintln!("error: {}", err);
            print_usage();
            process::exit(2);
        }
    }
}
