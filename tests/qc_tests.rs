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

use audio_pack_qc::batch::analyze_directory;
use audio_pack_qc::{format_batch_json, format_batch_markdown, format_batch_text, format_markdown};

fn temp_dir(name: &str) -> PathBuf {
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("apq_v020_{name}_{ts}"));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn write_ok_wav(path: &std::path::Path) {
    let sr = 48_000;
    let s = sine_stereo(sr, sr as usize, 1000.0, 0.25, 1.0);
    fs::write(path, build_wav(1, sr, 2, 16, &encode_pcm16(&s))).unwrap();
}

fn write_low_sr_wav(path: &std::path::Path) {
    let sr = 22_050;
    let s = sine_stereo(sr, sr as usize, 1000.0, 0.25, 1.0);
    fs::write(path, build_wav(1, sr, 2, 16, &encode_pcm16(&s))).unwrap();
}

#[test]
fn batch_single_pair_in_root() {
    let dir = temp_dir("single_pair");
    write_ok_wav(&dir.join("track.wav"));
    fs::write(dir.join("cover.jpg"), make_jpeg(0xC0, 1280, 720)).unwrap();

    let report = analyze_directory(&dir, Preset::PromoReel, false).unwrap();
    assert_eq!(report.summary.total, 1);
    assert_eq!(report.summary.passed, 1);
    assert_eq!(report.overall, CheckStatus::Pass);
    assert_eq!(report.items[0].audio.as_deref(), Some("track.wav"));
    assert_eq!(report.items[0].cover.as_deref(), Some("cover.jpg"));

    let _ = fs::remove_dir_all(dir);
}

#[test]
fn batch_multiple_wavs_with_single_cover() {
    let dir = temp_dir("multi_wav_one_cover");
    write_ok_wav(&dir.join("b.wav"));
    write_ok_wav(&dir.join("a.wav"));
    fs::write(dir.join("cover.jpg"), make_jpeg(0xC0, 1280, 720)).unwrap();

    let report = analyze_directory(&dir, Preset::PromoReel, false).unwrap();
    assert_eq!(report.summary.total, 2);
    assert_eq!(report.items[0].audio.as_deref(), Some("a.wav"));
    assert_eq!(report.items[1].audio.as_deref(), Some("b.wav"));
    assert_eq!(report.items[0].cover.as_deref(), Some("cover.jpg"));
    assert_eq!(report.items[1].cover.as_deref(), Some("cover.jpg"));

    let _ = fs::remove_dir_all(dir);
}

#[test]
fn batch_multiple_wavs_without_single_cover() {
    let dir = temp_dir("multi_wav_multi_cover");
    write_ok_wav(&dir.join("one.wav"));
    write_ok_wav(&dir.join("two.wav"));
    fs::write(dir.join("c1.jpg"), make_jpeg(0xC0, 1280, 720)).unwrap();
    fs::write(dir.join("c2.jpg"), make_jpeg(0xC0, 1280, 720)).unwrap();

    let report = analyze_directory(&dir, Preset::PromoReel, false).unwrap();
    assert_eq!(report.summary.total, 2);
    assert!(report.items[0].cover.is_none());
    assert!(report.items[1].cover.is_none());

    let _ = fs::remove_dir_all(dir);
}

#[test]
fn batch_cover_only_dir() {
    let dir = temp_dir("cover_only");
    fs::write(dir.join("cover.jpg"), make_jpeg(0xC0, 1280, 720)).unwrap();

    let report = analyze_directory(&dir, Preset::PromoReel, false).unwrap();
    assert_eq!(report.summary.total, 1);
    assert!(report.items[0].audio.is_none());
    assert_eq!(report.items[0].cover.as_deref(), Some("cover.jpg"));
    assert_eq!(report.overall, CheckStatus::Pass);

    let _ = fs::remove_dir_all(dir);
}

#[test]
fn batch_recursive_vs_default_depth() {
    let root = temp_dir("depth");
    let sub1 = root.join("pack1");
    let sub2 = sub1.join("nested");
    fs::create_dir_all(&sub2).unwrap();
    write_ok_wav(&sub1.join("level1.wav"));
    write_ok_wav(&sub2.join("level2.wav"));

    let shallow = analyze_directory(&root, Preset::PromoReel, false).unwrap();
    assert_eq!(shallow.summary.total, 1);
    assert_eq!(shallow.items[0].id, "pack1/level1.wav");

    let deep = analyze_directory(&root, Preset::PromoReel, true).unwrap();
    assert_eq!(deep.summary.total, 2);
    assert_eq!(deep.items[0].id, "pack1/level1.wav");
    assert_eq!(deep.items[1].id, "pack1/nested/level2.wav");

    let _ = fs::remove_dir_all(root);
}

#[test]
fn batch_empty_dir_returns_error_and_exit_2() {
    let dir = temp_dir("empty");
    fs::write(dir.join("notes.txt"), "not an asset").unwrap();

    let err = analyze_directory(&dir, Preset::PromoReel, false).unwrap_err();
    assert!(err.contains("No audio"));

    let bin = env!("CARGO_BIN_EXE_audio-pack-qc");
    let out = Command::new(bin)
        .args(["--dir", dir.to_str().unwrap(), "--preset", "promo-reel"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));

    let _ = fs::remove_dir_all(dir);
}

#[test]
fn batch_strict_mode_warn_fails_exit_1() {
    let dir = temp_dir("strict_warn");
    write_low_sr_wav(&dir.join("low.wav"));

    let report = analyze_directory(&dir, Preset::Telegram, false).unwrap();
    assert_eq!(report.overall, CheckStatus::Warn);
    assert_eq!(report.summary.warned, 1);
    assert_eq!(report.exit_code(false), 0);
    assert_eq!(report.exit_code(true), 1);

    let bin = env!("CARGO_BIN_EXE_audio-pack-qc");
    let out_ok = Command::new(bin)
        .args(["--dir", dir.to_str().unwrap(), "--preset", "telegram"])
        .output()
        .unwrap();
    assert_eq!(out_ok.status.code(), Some(0));

    let out_strict = Command::new(bin)
        .args([
            "--dir",
            dir.to_str().unwrap(),
            "--preset",
            "telegram",
            "--strict",
        ])
        .output()
        .unwrap();
    assert_eq!(out_strict.status.code(), Some(1));

    let _ = fs::remove_dir_all(dir);
}

#[test]
fn markdown_format_single_and_batch() {
    let dir = temp_dir("md_fmt");
    write_ok_wav(&dir.join("track.wav"));
    fs::write(dir.join("cover.jpg"), make_jpeg(0xC0, 1280, 720)).unwrap();

    let wav_r = analyze_wav_bytes(&fs::read(dir.join("track.wav")).unwrap()).unwrap();
    let img_r = analyze_image_bytes(&fs::read(dir.join("cover.jpg")).unwrap()).unwrap();
    let single = evaluate_qc(Preset::PromoReel, Some(wav_r), Some(img_r));
    let md_single = format_markdown(&single, false);
    assert!(md_single.contains("**audio-pack-qc**"));
    assert!(md_single.contains("| Area | Check | Status | Reason |"));
    assert!(md_single.contains("| Metric | Value |"));

    let batch = analyze_directory(&dir, Preset::PromoReel, false).unwrap();
    let md_batch = format_batch_markdown(&batch, false);
    assert!(md_batch.contains("**audio-pack-qc batch**"));
    assert!(md_batch.contains("| Item | Audio | Cover | Status | Notes |"));
    assert!(md_batch.contains("track.wav"));

    let txt_batch = format_batch_text(&batch, false);
    assert!(txt_batch.contains("audio-pack-qc batch"));

    let json_batch = format_batch_json(&batch, false);
    assert!(json_batch.contains("\"summary\":"));
    assert!(json_batch.contains("\"total\": 1"));

    let _ = fs::remove_dir_all(dir);
}

#[test]
fn cli_batch_json_text_markdown_and_bad_flag_combos() {
    let dir = temp_dir("cli_batch");
    write_ok_wav(&dir.join("track.wav"));
    fs::write(dir.join("cover.jpg"), make_jpeg(0xC0, 1280, 720)).unwrap();
    let bin = env!("CARGO_BIN_EXE_audio-pack-qc");

    for fmt in ["json", "text", "markdown"] {
        let out = Command::new(bin)
            .args([
                "--dir",
                dir.to_str().unwrap(),
                "--preset",
                "promo-reel",
                "--format",
                fmt,
            ])
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(0));
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert!(!stdout.trim().is_empty());
    }

    let out_single_md = Command::new(bin)
        .args([
            "--audio",
            dir.join("track.wav").to_str().unwrap(),
            "--cover",
            dir.join("cover.jpg").to_str().unwrap(),
            "--preset",
            "promo-reel",
            "--format",
            "markdown",
        ])
        .output()
        .unwrap();
    assert_eq!(out_single_md.status.code(), Some(0));
    assert!(String::from_utf8_lossy(&out_single_md.stdout).contains("### Audio Metrics"));

    let out_conflict = Command::new(bin)
        .args([
            "--dir",
            dir.to_str().unwrap(),
            "--audio",
            dir.join("track.wav").to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert_eq!(out_conflict.status.code(), Some(2));

    let out_rec_alone = Command::new(bin).args(["--recursive"]).output().unwrap();
    assert_eq!(out_rec_alone.status.code(), Some(2));

    let _ = fs::remove_dir_all(dir);
}

#[test]
fn parse_overrides_json_valid_and_invalid() {
    use audio_pack_qc::qc::parse_overrides_json;

    let empty = parse_overrides_json("{}").unwrap();
    assert_eq!(empty.lufs_min, None);

    let ok = parse_overrides_json(
        r#"{"lufs_min": -16.5, "lufs_max": -9.0, "true_peak_max": -1.0, "cover_min_width": 1000, "cover_min_height": 1000, "cover_max_mb": 5.5, "dc_offset_max": 0.002, "lead_silence_max_ms": 200, "trail_silence_max_ms": 1500}"#,
    )
    .unwrap();
    assert_eq!(ok.lufs_min, Some(-16.5));
    assert_eq!(ok.cover_min_width, Some(1000));

    assert!(parse_overrides_json("[]").is_err());
    assert!(parse_overrides_json(r#"{"unknown_key": 1}"#).is_err());
    assert!(parse_overrides_json(r#"{"lufs_min": -10, "lufs_max": -14}"#).is_err());
    assert!(parse_overrides_json(r#"{"cover_min_width": -5}"#).is_err());
    assert!(parse_overrides_json(r#"{"cover_max_mb": -1.0}"#).is_err());
    assert!(parse_overrides_json(r#"{"true_peak_max": NaN}"#).is_err());
    assert!(parse_overrides_json(r#"{"true_peak_max": Infinity}"#).is_err());
}

#[test]
fn cli_version_config_overrides_and_summary_only() {
    let bin = env!("CARGO_BIN_EXE_audio-pack-qc");

    for flag in ["--version", "-V"] {
        let out = Command::new(bin).arg(flag).output().unwrap();
        assert_eq!(out.status.code(), Some(0));
        assert_eq!(
            String::from_utf8_lossy(&out.stdout).trim(),
            concat!("audio-pack-qc ", env!("CARGO_PKG_VERSION"))
        );
    }

    let dir = temp_dir("cli_v030");
    write_ok_wav(&dir.join("track.wav"));
    fs::write(dir.join("cover.jpg"), make_jpeg(0xC0, 1280, 720)).unwrap();

    // Cover is 1280x720: passes promo-reel by default, fails when override requires 2000px width.
    let tight_cfg = dir.join("tight.json");
    fs::write(&tight_cfg, r#"{"cover_min_width": 2000}"#).unwrap();

    let out_pass = Command::new(bin)
        .args([
            "--cover",
            dir.join("cover.jpg").to_str().unwrap(),
            "--preset",
            "promo-reel",
        ])
        .output()
        .unwrap();
    assert_eq!(out_pass.status.code(), Some(0));

    let out_fail = Command::new(bin)
        .args([
            "--cover",
            dir.join("cover.jpg").to_str().unwrap(),
            "--preset",
            "promo-reel",
            "--config",
            tight_cfg.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert_eq!(out_fail.status.code(), Some(1));

    // Invalid JSON -> exit 2
    let bad_json = dir.join("bad.json");
    fs::write(&bad_json, "{not valid}").unwrap();
    let out_bad = Command::new(bin)
        .args([
            "--cover",
            dir.join("cover.jpg").to_str().unwrap(),
            "--config",
            bad_json.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert_eq!(out_bad.status.code(), Some(2));

    // Unknown key -> exit 2
    let unk_json = dir.join("unk.json");
    fs::write(&unk_json, r#"{"nope": 1}"#).unwrap();
    let out_unk = Command::new(bin)
        .args([
            "--cover",
            dir.join("cover.jpg").to_str().unwrap(),
            "--config",
            unk_json.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert_eq!(out_unk.status.code(), Some(2));

    // Missing config file -> exit 2
    let out_missing = Command::new(bin)
        .args([
            "--cover",
            dir.join("cover.jpg").to_str().unwrap(),
            "--config",
            dir.join("does-not-exist.json").to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert_eq!(out_missing.status.code(), Some(2));

    // --summary-only in markdown and text
    let out_md_sum = Command::new(bin)
        .args([
            "--dir",
            dir.to_str().unwrap(),
            "--preset",
            "promo-reel",
            "--format",
            "markdown",
            "--summary-only",
        ])
        .output()
        .unwrap();
    assert_eq!(out_md_sum.status.code(), Some(0));
    let md_sum = String::from_utf8_lossy(&out_md_sum.stdout);
    assert!(md_sum.contains("| Item | Audio | Cover | Status |"));
    assert!(!md_sum.contains("| Notes |"));

    let out_txt_sum = Command::new(bin)
        .args([
            "--dir",
            dir.to_str().unwrap(),
            "--preset",
            "promo-reel",
            "--format",
            "text",
            "--summary-only",
            "--config",
            tight_cfg.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert_eq!(out_txt_sum.status.code(), Some(1));
    let txt_sum = String::from_utf8_lossy(&out_txt_sum.stdout);
    assert!(txt_sum.contains("[FAIL] track.wav"));
    assert!(!txt_sum.contains("cover.cover_resolution"));

    let _ = fs::remove_dir_all(dir);
}

fn make_synthetic_report(
    preset: Preset,
    overall: CheckStatus,
    checks: Vec<audio_pack_qc::qc::CheckResult>,
) -> audio_pack_qc::qc::QcReport {
    audio_pack_qc::qc::QcReport {
        preset,
        overall,
        audio: None,
        cover: None,
        checks,
    }
}

#[test]
fn test_format_github_single_with_file_hint() {
    use audio_pack_qc::format_github;
    use audio_pack_qc::qc::CheckResult;

    let report = make_synthetic_report(
        Preset::Streaming,
        CheckStatus::Fail,
        vec![
            CheckResult {
                area: "audio",
                id: "sample_rate",
                status: CheckStatus::Pass,
                reason: "48000 Hz ok".to_string(),
            },
            CheckResult {
                area: "audio",
                id: "loudness",
                status: CheckStatus::Warn,
                reason: "Integrated -16.5 LUFS slightly quiet".to_string(),
            },
            CheckResult {
                area: "cover",
                id: "cover_resolution",
                status: CheckStatus::Fail,
                reason: "800x800 below 1400x1400".to_string(),
            },
        ],
    );

    let out = format_github(&report, false, Some("packs/track.wav"));
    assert!(out.contains("::warning file=packs/track.wav,title=audio-pack-qc:loudness::Integrated -16.5 LUFS slightly quiet"));
    assert!(out.contains("::error file=packs/track.wav,title=audio-pack-qc:cover_resolution::800x800 below 1400x1400"));
    assert!(!out.contains("sample_rate"));
    assert!(out.lines().last().unwrap().starts_with("::notice title=audio-pack-qc::"));
    assert!(out.contains("preset=streaming overall=FAIL pass=1 warn=1 fail=1 strict=false exit=1"));
}

#[test]
fn test_format_github_strict_warn_to_error_and_no_file_hint() {
    use audio_pack_qc::format_github;
    use audio_pack_qc::qc::CheckResult;

    let report = make_synthetic_report(
        Preset::PromoReel,
        CheckStatus::Warn,
        vec![CheckResult {
            area: "audio",
            id: "dc_offset",
            status: CheckStatus::Warn,
            reason: "Minor DC offset".to_string(),
        }],
    );

    let out = format_github(&report, true, None);
    assert!(out.contains("::error title=audio-pack-qc:dc_offset::Minor DC offset"));
    assert!(!out.contains("file="));
    assert!(out.contains("strict=true exit=1"));
}

#[test]
fn test_format_github_escaping() {
    use audio_pack_qc::format_github;
    use audio_pack_qc::qc::CheckResult;

    let report = make_synthetic_report(
        Preset::Telegram,
        CheckStatus::Fail,
        vec![CheckResult {
            area: "audio",
            id: "weird_check",
            status: CheckStatus::Fail,
            reason: "100% bad\r\nline2, still:bad".to_string(),
        }],
    );

    let out = format_github(&report, false, Some("dir/a,b:c%1\n.wav"));
    assert!(out.contains("file=dir/a%2Cb%3Ac%251%0A.wav,"));
    assert!(out.contains("::100%25 bad%0D%0Aline2, still:bad"));
}

#[test]
fn test_format_batch_github_routes_area_file_hints() {
    use audio_pack_qc::batch::{BatchItem, BatchReport, BatchSummary};
    use audio_pack_qc::format_batch_github;
    use audio_pack_qc::qc::CheckResult;

    let batch = BatchReport {
        root: "./packs".to_string(),
        preset: Preset::Streaming,
        overall: CheckStatus::Fail,
        summary: BatchSummary {
            total: 2,
            passed: 0,
            warned: 1,
            failed: 1,
        },
        items: vec![
            BatchItem {
                id: "pack-a".to_string(),
                dir: "pack-a".to_string(),
                audio: Some("pack-a/master.wav".to_string()),
                cover: Some("pack-a/cover.png".to_string()),
                report: make_synthetic_report(
                    Preset::Streaming,
                    CheckStatus::Fail,
                    vec![
                        CheckResult {
                            area: "audio",
                            id: "true_peak",
                            status: CheckStatus::Fail,
                            reason: "Too hot".to_string(),
                        },
                        CheckResult {
                            area: "cover",
                            id: "cover_format",
                            status: CheckStatus::Warn,
                            reason: "Large PNG".to_string(),
                        },
                    ],
                ),
            },
            BatchItem {
                id: "fallback-pack".to_string(),
                dir: "fallback-pack".to_string(),
                audio: None,
                cover: None,
                report: make_synthetic_report(
                    Preset::Streaming,
                    CheckStatus::Warn,
                    vec![CheckResult {
                        area: "audio",
                        id: "silence",
                        status: CheckStatus::Warn,
                        reason: "Long head silence".to_string(),
                    }],
                ),
            },
        ],
    };

    let out = format_batch_github(&batch, false);
    assert!(out.contains("::error file=pack-a/master.wav,title=audio-pack-qc:true_peak::Too hot"));
    assert!(out.contains("::warning file=pack-a/cover.png,title=audio-pack-qc:cover_format::Large PNG"));
    assert!(out.contains("::warning file=fallback-pack,title=audio-pack-qc:silence::Long head silence"));
    assert!(out.lines().last().unwrap().starts_with("::notice title=audio-pack-qc::batch "));
    assert!(out.contains("total=2 pass=0 warn=1 fail=1"));
}

#[test]
fn test_format_html_single_with_audio_and_cover_no_script() {
    use audio_pack_qc::format_html;

    let sr = 48_000u32;
    let samples = sine_mono(sr, sr as usize, 1000.0, 0.25);
    let wav = build_wav(1, sr, 1, 16, &encode_pcm16(&samples));
    let audio_report = analyze_wav_bytes(&wav).unwrap();

    let png = make_png(1400, 1400);
    let cover_report = analyze_image_bytes(&png).unwrap();

    let qc = evaluate_qc(Preset::Streaming, Some(audio_report), Some(cover_report));
    let html = format_html(&qc, false);

    assert!(html.starts_with("<!DOCTYPE html>"));
    assert!(html.contains("<style>"));
    assert!(!html.to_ascii_lowercase().contains("<script"));
    assert!(!html.contains("http://"));
    assert!(!html.contains("https://"));
    assert!(html.contains("Integrated LUFS"));
    assert!(html.contains("True Peak"));
    assert!(html.contains("Duration"));
    assert!(html.contains("Sample Rate"));
    assert!(html.contains("Stereo Corr"));
    assert!(html.contains("1400x1400"));
    assert!(html.contains("<th>Area</th><th>Check</th><th>Status</th><th>Details</th>"));
}

#[test]
fn test_format_html_escapes_special_chars() {
    use audio_pack_qc::format_html;
    use audio_pack_qc::qc::CheckResult;

    let report = make_synthetic_report(
        Preset::Streaming,
        CheckStatus::Fail,
        vec![CheckResult {
            area: "audio",
            id: "xss_check",
            status: CheckStatus::Fail,
            reason: "<script>alert(\"x\")</script> & 'quote'".to_string(),
        }],
    );

    let html = format_html(&report, false);
    assert!(!html.contains("<script>"));
    assert!(html.contains("&lt;script&gt;alert(&quot;x&quot;)&lt;/script&gt; &amp; &#39;quote&#39;"));
}

#[test]
fn test_format_batch_html_contains_banner_and_details() {
    use audio_pack_qc::batch::{BatchItem, BatchReport, BatchSummary};
    use audio_pack_qc::format_batch_html;
    use audio_pack_qc::qc::CheckResult;

    let batch = BatchReport {
        root: "./rel".to_string(),
        preset: Preset::PromoReel,
        overall: CheckStatus::Warn,
        summary: BatchSummary {
            total: 1,
            passed: 0,
            warned: 1,
            failed: 0,
        },
        items: vec![BatchItem {
            id: "reel-1".to_string(),
            dir: ".".to_string(),
            audio: Some("reel-1.wav".to_string()),
            cover: None,
            report: make_synthetic_report(
                Preset::PromoReel,
                CheckStatus::Warn,
                vec![CheckResult {
                    area: "audio",
                    id: "head_silence",
                    status: CheckStatus::Warn,
                    reason: "Head silence 250ms".to_string(),
                }],
            ),
        }],
    };

    let html = format_batch_html(&batch, false);
    assert!(html.contains("audio-pack-qc batch"));
    assert!(html.contains("Pack Summary"));
    assert!(html.contains("Pack Details"));
    assert!(html.contains("reel-1"));
    assert!(html.contains("Head silence 250ms"));
    assert!(!html.to_ascii_lowercase().contains("<script"));
}

#[test]
fn test_cli_github_html_and_version_v040() {
    let bin = env!("CARGO_BIN_EXE_audio-pack-qc");

    let ver = Command::new(bin).arg("--version").output().unwrap();
    assert_eq!(ver.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&ver.stdout).trim(),
        "audio-pack-qc 0.6.0"
    );

    let dir = temp_dir("v040_cli");
    let cover_path = dir.join("cover.png");
    fs::write(&cover_path, make_png(1400, 1400)).unwrap();

    let gh_single = Command::new(bin)
        .args([
            "--cover",
            cover_path.to_str().unwrap(),
            "--preset",
            "streaming",
            "--format",
            "github",
        ])
        .output()
        .unwrap();
    assert_eq!(gh_single.status.code(), Some(0));
    let gh_out = String::from_utf8_lossy(&gh_single.stdout);
    assert!(gh_out.contains("::notice title=audio-pack-qc::"));

    let html_single = Command::new(bin)
        .args([
            "--cover",
            cover_path.to_str().unwrap(),
            "--preset",
            "streaming",
            "--format",
            "html",
        ])
        .output()
        .unwrap();
    assert_eq!(html_single.status.code(), Some(0));
    let html_out = String::from_utf8_lossy(&html_single.stdout);
    assert!(html_out.starts_with("<!DOCTYPE html>"));
    assert!(!html_out.to_ascii_lowercase().contains("<script"));

    let gh_batch = Command::new(bin)
        .args(["--dir", dir.to_str().unwrap(), "--format", "github"])
        .output()
        .unwrap();
    assert_eq!(gh_batch.status.code(), Some(0));
    assert!(String::from_utf8_lossy(&gh_batch.stdout).contains("::notice title=audio-pack-qc::batch"));

    let html_batch = Command::new(bin)
        .args(["--dir", dir.to_str().unwrap(), "--format", "html"])
        .output()
        .unwrap();
    assert_eq!(html_batch.status.code(), Some(0));
    assert!(String::from_utf8_lossy(&html_batch.stdout).contains("Pack Summary"));

    let bad_fmt = Command::new(bin)
        .args(["--cover", cover_path.to_str().unwrap(), "--format", "xml"])
        .output()
        .unwrap();
    assert_eq!(bad_fmt.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&bad_fmt.stderr).contains("github"));
    assert!(String::from_utf8_lossy(&bad_fmt.stderr).contains("html"));

    let _ = fs::remove_dir_all(dir);
}

fn make_wav_with_lufs(lufs: f64, true_peak_dbtp: f64) -> audio_pack_qc::wav::WavReport {
    audio_pack_qc::wav::WavReport {
        sample_rate: 48_000,
        channels: 2,
        bits_per_sample: 24,
        audio_format: "PCM".to_string(),
        num_frames: 48_000,
        duration_sec: 1.0,
        sample_peak_dbfs: Some(true_peak_dbtp - 0.1),
        clipping_samples: 0,
        true_peak_dbtp: Some(true_peak_dbtp),
        rms_dbfs: Some(lufs),
        dc_offset: 0.0,
        integrated_lufs: Some(lufs),
        stereo_correlation: Some(0.95),
        leading_silence_ms: 0.0,
        trailing_silence_ms: 0.0,
    }
}

fn make_image_report(width: u32, height: u32, size_bytes: u64) -> audio_pack_qc::image::ImageReport {
    audio_pack_qc::image::ImageReport {
        format: "PNG".to_string(),
        width,
        height,
        aspect_ratio: width as f64 / height as f64,
        size_bytes,
    }
}

#[test]
fn qc_preset_podcast_pass() {
    let wav = make_wav_with_lufs(-16.0, -1.2);
    let cover = make_image_report(1400, 1400, 1_500_000);
    let report = evaluate_qc(Preset::Podcast, Some(wav), Some(cover));
    assert_eq!(report.preset, Preset::Podcast);
    assert_eq!(report.overall, CheckStatus::Pass);
    assert_eq!(report.exit_code(true), 0);

    let json = format_json(&report, false);
    assert!(json.contains("\"preset\": \"podcast\""));
    assert!(json.contains("\"overall\": \"pass\""));
}

#[test]
fn qc_preset_podcast_fail_and_warn() {
    // LUFS too quiet (-22) fails, cover 1000x1000 warns, cover 3200x3200 fails, non-square fails, >5 MiB fails
    let bad_audio = evaluate_qc(Preset::Podcast, Some(make_wav_with_lufs(-22.0, -1.2)), None);
    assert_eq!(bad_audio.overall, CheckStatus::Fail);
    assert!(bad_audio
        .checks
        .iter()
        .any(|c| c.id == "integrated_lufs" && c.status == CheckStatus::Fail));

    let warn_tp = evaluate_qc(Preset::Podcast, Some(make_wav_with_lufs(-16.0, -0.7)), None);
    assert_eq!(warn_tp.overall, CheckStatus::Warn);

    let fail_tp = evaluate_qc(Preset::Podcast, Some(make_wav_with_lufs(-16.0, -0.3)), None);
    assert_eq!(fail_tp.overall, CheckStatus::Fail);

    let warn_res = evaluate_qc(Preset::Podcast, None, Some(make_image_report(1000, 1000, 500_000)));
    assert_eq!(warn_res.overall, CheckStatus::Warn);

    let fail_low_res = evaluate_qc(Preset::Podcast, None, Some(make_image_report(500, 500, 100_000)));
    assert_eq!(fail_low_res.overall, CheckStatus::Fail);

    let fail_high_res = evaluate_qc(Preset::Podcast, None, Some(make_image_report(3200, 3200, 500_000)));
    assert_eq!(fail_high_res.overall, CheckStatus::Fail);

    let fail_ar = evaluate_qc(Preset::Podcast, None, Some(make_image_report(1600, 900, 500_000)));
    assert_eq!(fail_ar.overall, CheckStatus::Fail);

    let fail_size = evaluate_qc(
        Preset::Podcast,
        None,
        Some(make_image_report(1400, 1400, 6 * 1024 * 1024)),
    );
    assert_eq!(fail_size.overall, CheckStatus::Fail);
}

#[test]
fn qc_preset_youtube_pass() {
    let wav = make_wav_with_lufs(-14.0, -1.2);
    let cover = make_image_report(1280, 720, 1_000_000);
    let report = evaluate_qc(Preset::Youtube, Some(wav), Some(cover));
    assert_eq!(report.preset, Preset::Youtube);
    assert_eq!(report.overall, CheckStatus::Pass);
    assert_eq!(report.exit_code(true), 0);

    let text = format_text(&report, false);
    assert!(text.contains("preset=youtube"));
    assert!(text.contains("overall=PASS"));
}

#[test]
fn qc_preset_youtube_fail_cover_and_size() {
    let fail_size = evaluate_qc(
        Preset::Youtube,
        Some(make_wav_with_lufs(-14.0, -1.1)),
        Some(make_image_report(1280, 720, 2 * 1024 * 1024 + 1024)),
    );
    assert_eq!(fail_size.overall, CheckStatus::Fail);
    assert!(fail_size
        .checks
        .iter()
        .any(|c| c.id == "cover_size" && c.status == CheckStatus::Fail));

    let fail_ar = evaluate_qc(
        Preset::Youtube,
        None,
        Some(make_image_report(1400, 1400, 500_000)),
    );
    assert_eq!(fail_ar.overall, CheckStatus::Fail);
    assert!(fail_ar
        .checks
        .iter()
        .any(|c| c.id == "cover_aspect_ratio" && c.status == CheckStatus::Fail));

    let fail_res = evaluate_qc(
        Preset::Youtube,
        None,
        Some(make_image_report(640, 360, 200_000)),
    );
    assert_eq!(fail_res.overall, CheckStatus::Fail);

    let fail_lufs = evaluate_qc(
        Preset::Youtube,
        Some(make_wav_with_lufs(-20.0, -1.2)),
        None,
    );
    assert_eq!(fail_lufs.overall, CheckStatus::Fail);
}

#[test]
fn default_config_json_roundtrip_all_presets() {
    let cases = [
        (Preset::Streaming, -16.0, -10.0, 1400, 1400, 10.0),
        (Preset::PromoReel, -16.0, -9.0, 720, 720, 5.0),
        (Preset::Telegram, -18.0, -11.0, 640, 360, 5.0),
        (Preset::Podcast, -18.0, -14.0, 1400, 1400, 5.0),
        (Preset::Youtube, -16.0, -12.0, 1280, 720, 2.0),
    ];
    for (preset, lmin, lmax, cw, ch, max_mb) in cases {
        let parsed_preset = Preset::parse(preset.as_str()).unwrap();
        assert_eq!(parsed_preset, preset);
        let raw = audio_pack_qc::qc::default_config_json(preset);
        let ov = audio_pack_qc::qc::parse_overrides_json(&raw).unwrap();
        assert_eq!(ov.lufs_min, Some(lmin));
        assert_eq!(ov.lufs_max, Some(lmax));
        assert_eq!(ov.cover_min_width, Some(cw));
        assert_eq!(ov.cover_min_height, Some(ch));
        assert_eq!(ov.cover_max_mb, Some(max_mb));
    }
}

#[test]
fn cli_init_config_stdout() {
    let bin = env!("CARGO_BIN_EXE_audio-pack-qc");
    let out = Command::new(bin)
        .args(["--preset", "podcast", "--init-config", "-"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0));
    let stdout = String::from_utf8_lossy(&out.stdout);
    let ov = audio_pack_qc::qc::parse_overrides_json(&stdout).unwrap();
    assert_eq!(ov.lufs_min, Some(-18.0));
    assert_eq!(ov.lufs_max, Some(-14.0));
    assert_eq!(ov.cover_min_width, Some(1400));
    assert_eq!(ov.cover_max_mb, Some(5.0));
}

#[test]
fn cli_init_config_file_and_use_with_config() {
    let bin = env!("CARGO_BIN_EXE_audio-pack-qc");
    let dir = temp_dir("v050_init_cfg");
    let cfg_path = dir.join("youtube.json");
    let cover_path = dir.join("thumb.png");
    fs::write(&cover_path, make_png(1280, 720)).unwrap();

    let init = Command::new(bin)
        .args([
            "--preset",
            "youtube",
            "--init-config",
            cfg_path.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert_eq!(init.status.code(), Some(0));
    assert!(cfg_path.exists());
    assert!(String::from_utf8_lossy(&init.stderr).contains("youtube"));

    let run = Command::new(bin)
        .args([
            "--cover",
            cover_path.to_str().unwrap(),
            "--preset",
            "youtube",
            "--config",
            cfg_path.to_str().unwrap(),
            "--format",
            "json",
        ])
        .output()
        .unwrap();
    assert_eq!(run.status.code(), Some(0));
    let out = String::from_utf8_lossy(&run.stdout);
    assert!(out.contains("\"preset\": \"youtube\""));
    assert!(out.contains("\"overall\": \"pass\""));

    let _ = fs::remove_dir_all(dir);
}

#[test]
fn cli_version_v060() {
    let bin = env!("CARGO_BIN_EXE_audio-pack-qc");
    let out = Command::new(bin).arg("--version").output().unwrap();
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&out.stdout).trim(),
        "audio-pack-qc 0.6.0"
    );
}

// =============================================================================
// v0.6.0 tests: pack-to-pack --compare diff, --max-regressions, --format sarif
// =============================================================================

fn make_batch_item(
    id: &str,
    lufs: f64,
    true_peak_dbtp: f64,
    preset: Preset,
) -> audio_pack_qc::batch::BatchItem {
    let report = evaluate_qc(preset, Some(make_wav_with_lufs(lufs, true_peak_dbtp)), None);
    audio_pack_qc::batch::BatchItem {
        id: id.to_string(),
        dir: ".".to_string(),
        audio: Some(id.to_string()),
        cover: None,
        report,
    }
}

fn make_batch_report(root: &str, preset: Preset, items: Vec<audio_pack_qc::batch::BatchItem>) -> audio_pack_qc::batch::BatchReport {
    let mut passed = 0usize;
    let mut warned = 0usize;
    let mut failed = 0usize;
    let mut overall = CheckStatus::Pass;
    for item in &items {
        match item.report.overall {
            CheckStatus::Pass => passed += 1,
            CheckStatus::Warn => {
                warned += 1;
                if overall == CheckStatus::Pass {
                    overall = CheckStatus::Warn;
                }
            }
            CheckStatus::Fail => {
                failed += 1;
                overall = CheckStatus::Fail;
            }
        }
    }
    audio_pack_qc::batch::BatchReport {
        root: root.to_string(),
        preset,
        overall,
        summary: audio_pack_qc::batch::BatchSummary {
            total: items.len(),
            passed,
            warned,
            failed,
        },
        items,
    }
}

fn write_test_wav(path: &std::path::Path, amp: f64) {
    let samples = sine_stereo(48_000, 48_000, 1000.0, amp, 1.0);
    let wav = build_wav(1, 48_000, 2, 16, &encode_pcm16(&samples));
    fs::write(path, wav).unwrap();
}

#[test]
fn compare_improved_and_unchanged_tracks() {
    let before = make_batch_report(
        "before",
        Preset::Streaming,
        vec![
            make_batch_item("track_a.wav", -23.0, -2.0, Preset::Streaming),
            make_batch_item("track_b.wav", -14.0, -1.5, Preset::Streaming),
        ],
    );
    let after = make_batch_report(
        "after",
        Preset::Streaming,
        vec![
            make_batch_item("track_a.wav", -14.0, -1.5, Preset::Streaming),
            make_batch_item("track_b.wav", -14.0, -1.5, Preset::Streaming),
        ],
    );
    let cmp = audio_pack_qc::compare::compare_batches(&before, &after, Some(0));
    assert_eq!(cmp.overall, "improved");
    assert_eq!(cmp.tracks_improved, 1);
    assert_eq!(cmp.tracks_unchanged, 1);
    assert_eq!(cmp.tracks_regressed, 0);
    assert_eq!(cmp.total_new_issues, 0);
    assert!(cmp.total_resolved_issues >= 1);
    assert!(!cmp.gate_failed);
    assert_eq!(cmp.tracks[0].status, "improved");
    assert!((cmp.tracks[0].lufs_delta_db.unwrap() - 9.0).abs() < 1e-6);
    assert_eq!(cmp.tracks[1].status, "unchanged");
}

#[test]
fn compare_regressed_track_and_added_removed_files() {
    let before = make_batch_report(
        "before",
        Preset::Streaming,
        vec![
            make_batch_item("keep.wav", -14.0, -1.5, Preset::Streaming),
            make_batch_item("old_track.wav", -14.0, -1.5, Preset::Streaming),
        ],
    );
    let after = make_batch_report(
        "after",
        Preset::Streaming,
        vec![
            make_batch_item("keep.wav", -14.0, 0.2, Preset::Streaming),
            make_batch_item("new_track.wav", -14.0, -1.5, Preset::Streaming),
        ],
    );
    let cmp = audio_pack_qc::compare::compare_batches(&before, &after, Some(0));
    assert_eq!(cmp.overall, "regressed");
    assert_eq!(cmp.tracks_regressed, 1);
    assert!(cmp.total_new_issues >= 1);
    assert!(cmp.gate_failed);
    assert_eq!(cmp.added_files, vec!["new_track.wav".to_string()]);
    assert_eq!(cmp.removed_files, vec!["old_track.wav".to_string()]);
    assert_eq!(cmp.tracks[0].status, "regressed");
}

#[test]
fn compare_stem_fallback_matching() {
    let before = make_batch_report(
        "before",
        Preset::Streaming,
        vec![make_batch_item("v1/hero.wav", -23.0, -2.0, Preset::Streaming)],
    );
    let after = make_batch_report(
        "after",
        Preset::Streaming,
        vec![make_batch_item("v2/hero.wav", -14.0, -1.5, Preset::Streaming)],
    );
    let cmp = audio_pack_qc::compare::compare_batches(&before, &after, None);
    assert_eq!(cmp.tracks.len(), 1);
    assert_eq!(cmp.tracks[0].before_id, "v1/hero.wav");
    assert_eq!(cmp.tracks[0].after_id, "v2/hero.wav");
    assert_eq!(cmp.tracks[0].status, "improved");
    assert!(cmp.added_files.is_empty());
    assert!(cmp.removed_files.is_empty());
}

#[test]
fn compare_formats_text_json_markdown_html_github() {
    let before = make_batch_report(
        "before",
        Preset::Streaming,
        vec![make_batch_item("a.wav", -14.0, -1.5, Preset::Streaming)],
    );
    let after = make_batch_report(
        "after",
        Preset::Streaming,
        vec![make_batch_item("a.wav", -14.0, 0.2, Preset::Streaming)],
    );
    let cmp = audio_pack_qc::compare::compare_batches(&before, &after, Some(0));

    let text = audio_pack_qc::format_batch_text_with_comparison(&after, false, false, Some(&cmp));
    assert!(text.contains("comparison: overall=REGRESSED"));
    assert!(text.contains("gate=FAIL"));

    let json = audio_pack_qc::format_batch_json_with_comparison(&after, false, Some(&cmp));
    assert!(json.contains("\"comparison\": {"));
    assert!(json.contains("\"overall\": \"regressed\""));
    assert!(json.contains("\"gate_failed\": true"));
    assert!(json.contains("\"lufs_delta_db\":"));
    assert!(json.contains("\"true_peak_delta_db\":"));
    assert!(json.contains("\"duration_delta_sec\":"));

    let md = audio_pack_qc::format_batch_markdown_with_comparison(&after, false, false, Some(&cmp));
    assert!(md.contains("### Pack Comparison"));
    assert!(md.contains("REGRESSED"));
    assert!(md.contains("gate: **FAIL**"));

    let html = audio_pack_qc::format_batch_html_with_comparison(&after, false, Some(&cmp));
    assert!(html.contains("<h2>Pack Comparison</h2>"));
    assert!(html.contains("Diff Overall"));
    assert!(html.contains("REGRESSED"));
    assert!(!html.contains("<script"));

    let gh_fail = audio_pack_qc::format_batch_github_with_comparison(&after, false, Some(&cmp));
    assert!(gh_fail.contains("::error title=audio-pack-qc:compare::regression gate failed"));

    let cmp_pass = audio_pack_qc::compare::compare_batches(&before, &after, Some(5));
    let gh_pass = audio_pack_qc::format_batch_github_with_comparison(&after, false, Some(&cmp_pass));
    assert!(gh_pass.contains("::notice title=audio-pack-qc:compare::"));
}

#[test]
fn cli_max_regressions_without_compare_errors() {
    let dir = temp_path("v060_max_reg_err");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    write_test_wav(&dir.join("track.wav"), 0.28);

    let bin = env!("CARGO_BIN_EXE_audio-pack-qc");
    let out = Command::new(bin)
        .args(["--dir", dir.to_str().unwrap(), "--max-regressions", "0"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("--max-regressions requires --compare"));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn cli_compare_without_dir_errors() {
    let dir = temp_path("v060_cmp_no_dir");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let wav = dir.join("track.wav");
    write_test_wav(&wav, 0.28);

    let bin = env!("CARGO_BIN_EXE_audio-pack-qc");
    let out = Command::new(bin)
        .args([
            "--audio",
            wav.to_str().unwrap(),
            "--compare",
            dir.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("--compare requires --dir"));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn cli_compare_max_regressions_pass_and_fail() {
    let base = temp_path("v060_cmp_gate");
    let _ = fs::remove_dir_all(&base);
    let before = base.join("before");
    let after = base.join("after");
    fs::create_dir_all(&before).unwrap();
    fs::create_dir_all(&after).unwrap();

    // Clean-ish track in before (-14 LUFS approx) vs clipping track in after.
    write_test_wav(&before.join("track.wav"), 0.28);
    write_test_wav(&after.join("track.wav"), 1.0);

    let bin = env!("CARGO_BIN_EXE_audio-pack-qc");
    let fail_out = Command::new(bin)
        .args([
            "--dir",
            after.to_str().unwrap(),
            "--compare",
            before.to_str().unwrap(),
            "--max-regressions",
            "0",
            "--format",
            "json",
        ])
        .output()
        .unwrap();
    assert_eq!(fail_out.status.code(), Some(1));
    let fail_stdout = String::from_utf8_lossy(&fail_out.stdout);
    assert!(fail_stdout.contains("\"gate_failed\": true"));

    let same_out = Command::new(bin)
        .args([
            "--dir",
            before.to_str().unwrap(),
            "--compare",
            before.to_str().unwrap(),
            "--max-regressions",
            "0",
            "--format",
            "json",
        ])
        .output()
        .unwrap();
    assert_eq!(same_out.status.code(), Some(0));
    let same_stdout = String::from_utf8_lossy(&same_out.stdout);
    assert!(same_stdout.contains("\"overall\": \"unchanged\""));
    assert!(same_stdout.contains("\"gate_failed\": false"));

    let _ = fs::remove_dir_all(&base);
}

#[test]
fn cli_batch_json_comparison_null_when_no_compare() {
    let dir = temp_path("v060_cmp_null");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    write_test_wav(&dir.join("track.wav"), 0.28);

    let bin = env!("CARGO_BIN_EXE_audio-pack-qc");
    let out = Command::new(bin)
        .args(["--dir", dir.to_str().unwrap(), "--format", "json"])
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("\"comparison\": null"));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn cli_format_sarif_single_and_batch() {
    let dir = temp_path("v060_sarif");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let wav = dir.join("clip.wav");
    write_test_wav(&wav, 1.0); // guaranteed clipping/peak findings
    let cover = dir.join("cover.png");
    fs::write(&cover, make_png(200, 100)).unwrap(); // guaranteed cover findings

    let bin = env!("CARGO_BIN_EXE_audio-pack-qc");
    let single = Command::new(bin)
        .args([
            "--audio",
            wav.to_str().unwrap(),
            "--cover",
            cover.to_str().unwrap(),
            "--preset",
            "streaming",
            "--format",
            "sarif",
        ])
        .output()
        .unwrap();
    let s_out = String::from_utf8_lossy(&single.stdout);
    assert!(s_out.contains("\"$schema\": \"https://json.schemastore.org/sarif-2.1.0.json\""));
    assert!(s_out.contains("\"version\": \"2.1.0\""));
    assert!(s_out.contains("\"name\": \"audio-pack-qc\""));
    assert!(s_out.contains("\"version\": \"0.6.0\""));
    assert!(s_out.contains("\"informationUri\": \"https://github.com/secwork-hub/audio-pack-qc\""));
    assert!(s_out.contains("\"rules\": ["));
    assert!(s_out.contains("\"results\": ["));
    assert!(s_out.contains("\"ruleId\": \""));
    assert!(s_out.contains("\"artifactLocation\": {\"uri\": \""));

    let batch = Command::new(bin)
        .args([
            "--dir",
            dir.to_str().unwrap(),
            "--preset",
            "streaming",
            "--format",
            "sarif",
        ])
        .output()
        .unwrap();
    let b_out = String::from_utf8_lossy(&batch.stdout);
    assert!(b_out.contains("\"version\": \"2.1.0\""));
    assert!(b_out.contains("\"uri\": \"clip.wav\""));
    assert!(b_out.contains("\"uri\": \"cover.png\""));

    let _ = fs::remove_dir_all(&dir);
}
