use std::f64::consts::PI;
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

use audio_pack_qc::image::analyze_image_bytes;
use audio_pack_qc::qc::{evaluate_qc, CheckStatus, Preset};
use audio_pack_qc::wav::analyze_wav_bytes;
use audio_pack_qc::{format_json, format_text};

fn build_wav(format_tag: u16, sample_rate: u32, channels: u16, bits: u16, payload: &[u8]) -> Vec<u8> {
    let block_align = channels * (bits / 8);
    let byte_rate = sample_rate * block_align as u32;
    let riff_size = 36u32 + payload.len() as u32;
    let mut b = Vec::with_capacity(44 + payload.len());
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&riff_size.to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&format_tag.to_le_bytes());
    b.extend_from_slice(&channels.to_le_bytes());
    b.extend_from_slice(&sample_rate.to_le_bytes());
    b.extend_from_slice(&byte_rate.to_le_bytes());
    b.extend_from_slice(&block_align.to_le_bytes());
    b.extend_from_slice(&bits.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    b.extend_from_slice(payload);
    b
}

fn encode_pcm16(samples: &[f64]) -> Vec<u8> {
    let mut out = Vec::with_capacity(samples.len() * 2);
    for &s in samples {
        let v = (s.clamp(-1.0, 1.0) * 32767.0).round() as i16;
        out.extend_from_slice(&v.to_le_bytes());
    }
    out
}

fn encode_pcm24(samples: &[f64]) -> Vec<u8> {
    let mut out = Vec::with_capacity(samples.len() * 3);
    for &s in samples {
        let v = (s.clamp(-1.0, 1.0) * 8_388_607.0).round() as i32;
        let bytes = v.to_le_bytes();
        out.extend_from_slice(&bytes[0..3]);
    }
    out
}

fn encode_f32(samples: &[f64]) -> Vec<u8> {
    let mut out = Vec::with_capacity(samples.len() * 4);
    for &s in samples {
        out.extend_from_slice(&(s as f32).to_le_bytes());
    }
    out
}

fn sine_mono(sample_rate: u32, frames: usize, freq: f64, amp: f64) -> Vec<f64> {
    (0..frames)
        .map(|i| amp * (2.0 * PI * freq * (i as f64) / (sample_rate as f64)).sin())
        .collect()
}

fn sine_stereo(sample_rate: u32, frames: usize, freq: f64, amp: f64, right_sign: f64) -> Vec<f64> {
    let mut out = Vec::with_capacity(frames * 2);
    for i in 0..frames {
        let v = amp * (2.0 * PI * freq * (i as f64) / (sample_rate as f64)).sin();
        out.push(v);
        out.push(v * right_sign);
    }
    out
}

fn make_png(width: u32, height: u32) -> Vec<u8> {
    let mut b = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    b.extend_from_slice(&13u32.to_be_bytes());
    b.extend_from_slice(b"IHDR");
    b.extend_from_slice(&width.to_be_bytes());
    b.extend_from_slice(&height.to_be_bytes());
    b.extend_from_slice(&[8, 6, 0, 0, 0]);
    b.extend_from_slice(&[0, 0, 0, 0]); // dummy CRC
    b
}

fn make_jpeg(sof_marker: u8, width: u16, height: u16) -> Vec<u8> {
    let mut b = vec![0xFF, 0xD8];
    // APP0 segment
    b.extend_from_slice(&[0xFF, 0xE0, 0x00, 0x06, b'J', b'F', b'I', b'F']);
    // SOFx segment (length = 11)
    b.extend_from_slice(&[0xFF, sof_marker, 0x00, 0x0B, 0x08]);
    b.extend_from_slice(&height.to_be_bytes());
    b.extend_from_slice(&width.to_be_bytes());
    b.extend_from_slice(&[0x01, 0x01, 0x11, 0x00]);
    b.extend_from_slice(&[0xFF, 0xD9]);
    b
}

fn temp_path(name: &str) -> PathBuf {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    std::env::temp_dir().join(format!("audio_pack_qc_{}_{}_{}", std::process::id(), nanos, name))
}

#[test]
fn wav_16bit_sine_metrics() {
    let sr = 48_000;
    let s = sine_mono(sr, sr as usize, 1000.0, 0.25);
    let wav = build_wav(1, sr, 1, 16, &encode_pcm16(&s));
    let r = analyze_wav_bytes(&wav).unwrap();
    assert_eq!(r.audio_format, "pcm_s16le");
    assert_eq!(r.sample_rate, 48_000);
    assert_eq!(r.channels, 1);
    assert_eq!(r.bits_per_sample, 16);
    assert!((r.duration_sec - 1.0).abs() < 1e-4);
    assert_eq!(r.clipping_samples, 0);
    assert!(r.dc_offset.abs() < 1e-4);
    assert!((r.sample_peak_dbfs.unwrap() - (-12.04)).abs() < 0.1);
    assert!((r.rms_dbfs.unwrap() - (-15.05)).abs() < 0.1);
    assert!(r.integrated_lufs.unwrap() > -18.0 && r.integrated_lufs.unwrap() < -10.0);
    assert!(r.stereo_correlation.is_none());
}

#[test]
fn wav_24bit_sine_metrics() {
    let sr = 48_000;
    let s = sine_stereo(sr, sr as usize, 1000.0, 0.2, 1.0);
    let wav = build_wav(1, sr, 2, 24, &encode_pcm24(&s));
    let r = analyze_wav_bytes(&wav).unwrap();
    assert_eq!(r.audio_format, "pcm_s24le");
    assert_eq!(r.bits_per_sample, 24);
    assert_eq!(r.channels, 2);
    assert_eq!(r.clipping_samples, 0);
    assert!((r.stereo_correlation.unwrap() - 1.0).abs() < 1e-4);
    assert!(r.integrated_lufs.is_some());
}

#[test]
fn wav_32bit_float_sine_metrics() {
    let sr = 44_100;
    let s = sine_stereo(sr, sr as usize, 1000.0, 0.25, 1.0);
    let wav = build_wav(3, sr, 2, 32, &encode_f32(&s));
    let r = analyze_wav_bytes(&wav).unwrap();
    assert_eq!(r.audio_format, "ieee_f32le");
    assert_eq!(r.sample_rate, 44_100);
    assert_eq!(r.bits_per_sample, 32);
    assert!((r.stereo_correlation.unwrap() - 1.0).abs() < 1e-4);
    assert!(r.integrated_lufs.unwrap() > -16.0 && r.integrated_lufs.unwrap() < -9.0);
}

#[test]
fn wav_extensible_pcm16() {
    let sr = 48_000;
    let s = sine_mono(sr, sr as usize, 440.0, 0.2);
    let payload = encode_pcm16(&s);
    let mut b = Vec::new();
    let riff_size = 60u32 + payload.len() as u32;
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&riff_size.to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&40u32.to_le_bytes());
    b.extend_from_slice(&0xFFFEu16.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&sr.to_le_bytes());
    b.extend_from_slice(&(sr * 2).to_le_bytes());
    b.extend_from_slice(&2u16.to_le_bytes());
    b.extend_from_slice(&16u16.to_le_bytes());
    b.extend_from_slice(&22u16.to_le_bytes()); // cbSize
    b.extend_from_slice(&16u16.to_le_bytes()); // validBits
    b.extend_from_slice(&4u32.to_le_bytes());  // channelMask
    b.extend_from_slice(&[
        0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x10, 0x00,
        0x80, 0x00, 0x00, 0xAA, 0x00, 0x38, 0x9B, 0x71,
    ]);
    b.extend_from_slice(b"data");
    b.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    b.extend_from_slice(&payload);
    let r = analyze_wav_bytes(&b).unwrap();
    assert_eq!(r.audio_format, "pcm_s16le");
    assert_eq!(r.channels, 1);
}

#[test]
fn wav_silence_metrics() {
    let sr = 48_000;
    let s = vec![0.0_f64; sr as usize];
    let wav = build_wav(1, sr, 1, 16, &encode_pcm16(&s));
    let r = analyze_wav_bytes(&wav).unwrap();
    assert!(r.sample_peak_dbfs.is_none());
    assert!(r.true_peak_dbtp.is_none());
    assert!(r.rms_dbfs.is_none());
    assert!(r.integrated_lufs.is_none());
    assert!((r.leading_silence_ms - 1000.0).abs() < 1.0);
    assert!((r.trailing_silence_ms - 1000.0).abs() < 1.0);
    let qc = evaluate_qc(Preset::Streaming, Some(r), None);
    assert_eq!(qc.overall, CheckStatus::Fail);
}

#[test]
fn wav_clipping_detection() {
    let sr = 48_000;
    let mut s = sine_mono(sr, sr as usize, 1000.0, 0.25);
    s[100] = 1.0;
    s[101] = -1.0;
    s[102] = 0.99995;
    let wav = build_wav(3, sr, 1, 32, &encode_f32(&s));
    let r = analyze_wav_bytes(&wav).unwrap();
    assert_eq!(r.clipping_samples, 3);
    let qc = evaluate_qc(Preset::Streaming, Some(r), None);
    let clip = qc.checks.iter().find(|c| c.id == "clipping").unwrap();
    assert_eq!(clip.status, CheckStatus::Fail);
}

#[test]
fn wav_dc_offset_detection() {
    let sr = 48_000;
    let s: Vec<f64> = sine_mono(sr, sr as usize, 1000.0, 0.2).into_iter().map(|v| v + 0.05).collect();
    let wav = build_wav(3, sr, 1, 32, &encode_f32(&s));
    let r = analyze_wav_bytes(&wav).unwrap();
    assert!((r.dc_offset - 0.05).abs() < 1e-3);
    let qc = evaluate_qc(Preset::Streaming, Some(r), None);
    let dc = qc.checks.iter().find(|c| c.id == "dc_offset").unwrap();
    assert_eq!(dc.status, CheckStatus::Fail);
}

#[test]
fn wav_antiphase_stereo_correlation() {
    let sr = 48_000;
    let s = sine_stereo(sr, sr as usize, 1000.0, 0.25, -1.0);
    let wav = build_wav(1, sr, 2, 16, &encode_pcm16(&s));
    let r = analyze_wav_bytes(&wav).unwrap();
    assert!((r.stereo_correlation.unwrap() - (-1.0)).abs() < 1e-3);
    let qc = evaluate_qc(Preset::Streaming, Some(r), None);
    let ph = qc.checks.iter().find(|c| c.id == "stereo_correlation").unwrap();
    assert_eq!(ph.status, CheckStatus::Fail);
}

#[test]
fn wav_head_and_tail_silence() {
    let sr = 48_000;
    let lead = (sr / 10) as usize; // 100 ms
    let body = (sr / 2) as usize;  // 500 ms
    let trail = (sr / 5) as usize; // 200 ms
    let mut s = vec![0.0_f64; lead];
    s.extend(sine_mono(sr, body, 1000.0, 0.25));
    s.extend(vec![0.0_f64; trail]);
    let wav = build_wav(1, sr, 1, 16, &encode_pcm16(&s));
    let r = analyze_wav_bytes(&wav).unwrap();
    assert!((r.leading_silence_ms - 100.0).abs() < 2.0);
    assert!((r.trailing_silence_ms - 200.0).abs() < 2.0);
}

#[test]
fn wav_invalid_magic_rejected() {
    assert!(analyze_wav_bytes(b"NOT_A_WAV_FILE_AT_ALL").is_err());
}

#[test]
fn wav_truncated_chunk_rejected() {
    let mut wav = build_wav(1, 48_000, 1, 16, &[0u8; 200]);
    wav.truncate(60);
    assert!(analyze_wav_bytes(&wav).is_err());
}

#[test]
fn wav_unsupported_bits_rejected() {
    let wav = build_wav(1, 48_000, 1, 8, &[128u8; 100]);
    assert!(analyze_wav_bytes(&wav).is_err());
}

#[test]
fn wav_true_peak_ge_sample_peak() {
    let sr = 48_000;
    let s = sine_mono(sr, sr as usize, 12_000.0, 0.5);
    let wav = build_wav(3, sr, 1, 32, &encode_f32(&s));
    let r = analyze_wav_bytes(&wav).unwrap();
    assert!(r.true_peak_dbtp.unwrap() + 1e-6 >= r.sample_peak_dbfs.unwrap());
}

#[test]
fn image_valid_png_ihdr() {
    let r = analyze_image_bytes(&make_png(1600, 1600)).unwrap();
    assert_eq!(r.format, "png");
    assert_eq!(r.width, 1600);
    assert_eq!(r.height, 1600);
    assert!((r.aspect_ratio - 1.0).abs() < 1e-6);
}

#[test]
fn image_truncated_png_rejected() {
    let mut p = make_png(1600, 1600);
    p.truncate(20);
    assert!(analyze_image_bytes(&p).is_err());
}

#[test]
fn image_corrupt_png_first_chunk_rejected() {
    let mut p = make_png(1600, 1600);
    p[12..16].copy_from_slice(b"BAD!");
    assert!(analyze_image_bytes(&p).is_err());
}

#[test]
fn image_valid_jpeg_sof0() {
    let r = analyze_image_bytes(&make_jpeg(0xC0, 1280, 720)).unwrap();
    assert_eq!(r.format, "jpeg");
    assert_eq!(r.width, 1280);
    assert_eq!(r.height, 720);
    assert!((r.aspect_ratio - (16.0 / 9.0)).abs() < 1e-3);
}

#[test]
fn image_valid_jpeg_sof1() {
    let r = analyze_image_bytes(&make_jpeg(0xC1, 1080, 1920)).unwrap();
    assert_eq!(r.format, "jpeg");
    assert_eq!(r.width, 1080);
    assert_eq!(r.height, 1920);
}

#[test]
fn image_valid_jpeg_sof2() {
    let r = analyze_image_bytes(&make_jpeg(0xC2, 1500, 1500)).unwrap();
    assert_eq!(r.format, "jpeg");
    assert_eq!(r.width, 1500);
    assert_eq!(r.height, 1500);
}

#[test]
fn image_corrupt_jpeg_sos_before_sof() {
    let bad = vec![0xFF, 0xD8, 0xFF, 0xDA, 0x00, 0x02];
    assert!(analyze_image_bytes(&bad).is_err());
}

#[test]
fn image_truncated_jpeg_rejected() {
    let bad = vec![0xFF, 0xD8, 0xFF, 0xC0, 0x00, 0x0B, 0x08, 0x01];
    assert!(analyze_image_bytes(&bad).is_err());
}

#[test]
fn qc_preset_streaming_pass_and_ar_fail() {
    let sr = 48_000;
    let s = sine_stereo(sr, sr as usize, 1000.0, 0.25, 1.0);
    let wav = analyze_wav_bytes(&build_wav(1, sr, 2, 16, &encode_pcm16(&s))).unwrap();
    let square = analyze_image_bytes(&make_png(1500, 1500)).unwrap();
    let wide = analyze_image_bytes(&make_jpeg(0xC0, 1280, 720)).unwrap();

    let pass = evaluate_qc(Preset::Streaming, Some(wav.clone()), Some(square));
    assert_eq!(pass.overall, CheckStatus::Pass);
    assert_eq!(pass.exit_code(false), 0);

    let fail = evaluate_qc(Preset::Streaming, Some(wav), Some(wide));
    assert_eq!(fail.overall, CheckStatus::Fail);
    assert_eq!(fail.exit_code(false), 1);
}

#[test]
fn qc_preset_promo_reel_and_telegram_pass() {
    let sr = 48_000;
    let s = sine_stereo(sr, sr as usize, 1000.0, 0.25, 1.0);
    let wav = analyze_wav_bytes(&build_wav(1, sr, 2, 16, &encode_pcm16(&s))).unwrap();
    let cover = analyze_image_bytes(&make_jpeg(0xC0, 1280, 720)).unwrap();

    let promo = evaluate_qc(Preset::PromoReel, Some(wav.clone()), Some(cover.clone()));
    assert_eq!(promo.overall, CheckStatus::Pass);
    let tg = evaluate_qc(Preset::Telegram, Some(wav), Some(cover));
    assert_eq!(tg.overall, CheckStatus::Pass);

    let json = format_json(&promo, false);
    assert!(json.contains("\"preset\": \"promo-reel\""));
    assert!(json.contains("\"overall\": \"pass\""));
    let text = format_text(&tg, false);
    assert!(text.contains("preset=telegram"));
    assert!(text.contains("overall=PASS"));
}

#[test]
fn cli_exit_codes_and_output_formats() {
    let bin = env!("CARGO_BIN_EXE_audio-pack-qc");
    let sr = 48_000;
    let ok_wav = temp_path("ok.wav");
    let ok_jpg = temp_path("ok.jpg");
    let bad_jpg = temp_path("bad.jpg");
    let low_sr_wav = temp_path("low_sr.wav");

    let s = sine_stereo(sr, sr as usize, 1000.0, 0.25, 1.0);
    fs::write(&ok_wav, build_wav(1, sr, 2, 16, &encode_pcm16(&s))).unwrap();
    fs::write(&ok_jpg, make_jpeg(0xC0, 1280, 720)).unwrap();
    fs::write(&bad_jpg, b"not-an-image").unwrap();

    let low = sine_stereo(22_050, 22_050, 1000.0, 0.25, 1.0);
    fs::write(&low_sr_wav, build_wav(1, 22_050, 2, 16, &encode_pcm16(&low))).unwrap();

    // Pass -> exit 0, valid JSON markers
    let out_pass = Command::new(bin)
        .args(["--audio", ok_wav.to_str().unwrap(), "--cover", ok_jpg.to_str().unwrap(), "--preset", "promo-reel", "--format", "json"])
        .output()
        .unwrap();
    assert_eq!(out_pass.status.code(), Some(0));
    let stdout = String::from_utf8_lossy(&out_pass.stdout);
    assert!(stdout.contains("\"overall\": \"pass\""));

    // Warn without --strict -> exit 0; with --strict -> exit 1
    let out_warn = Command::new(bin)
        .args(["--audio", low_sr_wav.to_str().unwrap(), "--preset", "telegram", "--format", "text"])
        .output()
        .unwrap();
    assert_eq!(out_warn.status.code(), Some(0));

    let out_strict = Command::new(bin)
        .args(["--audio", low_sr_wav.to_str().unwrap(), "--preset", "telegram", "--format", "text", "--strict"])
        .output()
        .unwrap();
    assert_eq!(out_strict.status.code(), Some(1));

    // Streaming fail on 16:9 cover -> exit 1
    let out_fail = Command::new(bin)
        .args(["--cover", ok_jpg.to_str().unwrap(), "--preset", "streaming", "--format", "json"])
        .output()
        .unwrap();
    assert_eq!(out_fail.status.code(), Some(1));

    // Missing args -> exit 2
    let out_no_args = Command::new(bin).output().unwrap();
    assert_eq!(out_no_args.status.code(), Some(2));

    // Corrupt image -> exit 2
    let out_bad_img = Command::new(bin)
        .args(["--cover", bad_jpg.to_str().unwrap(), "--preset", "telegram"])
        .output()
        .unwrap();
    assert_eq!(out_bad_img.status.code(), Some(2));

    let _ = fs::remove_file(ok_wav);
    let _ = fs::remove_file(ok_jpg);
    let _ = fs::remove_file(bad_jpg);
    let _ = fs::remove_file(low_sr_wav);
}
