use std::fs;
use std::path::Path;

const CLIP_THRESHOLD: f64 = 0.9999;
const SILENCE_THRESHOLD_LIN: f64 = 0.001; // -60 dBFS
const ABS_GATE_LUFS: f64 = -70.0;

#[derive(Debug, Clone, PartialEq)]
pub struct WavReport {
    pub sample_rate: u32,
    pub channels: u16,
    pub bits_per_sample: u16,
    pub audio_format: String,
    pub num_frames: usize,
    pub duration_sec: f64,
    pub sample_peak_dbfs: Option<f64>,
    pub clipping_samples: u64,
    pub true_peak_dbtp: Option<f64>,
    pub rms_dbfs: Option<f64>,
    pub dc_offset: f64,
    pub integrated_lufs: Option<f64>,
    pub stereo_correlation: Option<f64>,
    pub leading_silence_ms: f64,
    pub trailing_silence_ms: f64,
}

#[derive(Debug, Clone, Copy)]
enum SampleKind {
    Pcm16,
    Pcm24,
    Float32,
}

#[derive(Debug, Clone, Copy)]
struct Biquad {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
    z1: f64,
    z2: f64,
}

impl Biquad {
    fn new(b0: f64, b1: f64, b2: f64, a1: f64, a2: f64) -> Self {
        Self {
            b0,
            b1,
            b2,
            a1,
            a2,
            z1: 0.0,
            z2: 0.0,
        }
    }

    #[inline]
    fn process(&mut self, x: f64) -> f64 {
        let y = self.b0 * x + self.z1;
        self.z1 = self.b1 * x - self.a1 * y + self.z2;
        self.z2 = self.b2 * x - self.a2 * y;
        y
    }
}

fn k_weighting_filters(sample_rate: u32) -> (Biquad, Biquad) {
    if sample_rate == 48_000 {
        let shelf = Biquad::new(
            1.53512485958697,
            -2.69169618940638,
            1.19839281085285,
            -1.69065929318241,
            0.73248077421585,
        );
        let hpf = Biquad::new(
            1.0,
            -2.0,
            1.0,
            -1.99004745483398,
            0.99007225036621,
        );
        return (shelf, hpf);
    }

    let fs = sample_rate as f64;

    let f0_s = 1681.974450955533_f64;
    let g_s = 3.999843853973347_f64;
    let q_s = 0.7071752369554196_f64;
    let k_s = (std::f64::consts::PI * f0_s / fs).tan();
    let vh = 10.0_f64.powf(g_s / 20.0);
    let vb = vh.powf(0.4996667741545416);
    let a0_s = 1.0 + k_s / q_s + k_s * k_s;
    let shelf = Biquad::new(
        (vh + vb * k_s / q_s + k_s * k_s) / a0_s,
        2.0 * (k_s * k_s - vh) / a0_s,
        (vh - vb * k_s / q_s + k_s * k_s) / a0_s,
        2.0 * (k_s * k_s - 1.0) / a0_s,
        (1.0 - k_s / q_s + k_s * k_s) / a0_s,
    );

    let f0_h = 38.13547087602444_f64;
    let q_h = 0.5003270373238773_f64;
    let k_h = (std::f64::consts::PI * f0_h / fs).tan();
    let a0_h = 1.0 + k_h / q_h + k_h * k_h;
    let hpf = Biquad::new(
        1.0 / a0_h,
        -2.0 / a0_h,
        1.0 / a0_h,
        2.0 * (k_h * k_h - 1.0) / a0_h,
        (1.0 - k_h / q_h + k_h * k_h) / a0_h,
    );

    (shelf, hpf)
}

#[inline]
fn lin_to_db(x: f64) -> Option<f64> {
    if x > 0.0 && x.is_finite() {
        Some(20.0 * x.log10())
    } else {
        None
    }
}

#[inline]
fn catmull_rom(p0: f64, p1: f64, p2: f64, p3: f64, t: f64) -> f64 {
    let t2 = t * t;
    let t3 = t2 * t;
    0.5 * ((2.0 * p1)
        + (-p0 + p2) * t
        + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * t2
        + (-p0 + 3.0 * p1 - 3.0 * p2 + p3) * t3)
}

fn read_u16_le(bytes: &[u8], off: usize) -> Result<u16, String> {
    if off + 2 > bytes.len() {
        return Err("Unexpected EOF reading u16".into());
    }
    Ok(u16::from_le_bytes([bytes[off], bytes[off + 1]]))
}

fn read_u32_le(bytes: &[u8], off: usize) -> Result<u32, String> {
    if off + 4 > bytes.len() {
        return Err("Unexpected EOF reading u32".into());
    }
    Ok(u32::from_le_bytes([
        bytes[off],
        bytes[off + 1],
        bytes[off + 2],
        bytes[off + 3],
    ]))
}

pub fn analyze_wav_file(path: &Path) -> Result<WavReport, String> {
    let data = fs::read(path).map_err(|e| format!("Failed to read WAV '{}': {}", path.display(), e))?;
    analyze_wav_bytes(&data)
}

pub fn analyze_wav_bytes(data: &[u8]) -> Result<WavReport, String> {
    if data.len() < 12 {
        return Err("WAV file too short (< 12 bytes)".into());
    }
    if &data[0..4] != b"RIFF" || &data[8..12] != b"WAVE" {
        return Err("Not a valid RIFF/WAVE file".into());
    }

    let mut pos = 12usize;
    let mut fmt_parsed = false;
    let mut format_tag = 0u16;
    let mut channels = 0u16;
    let mut sample_rate = 0u32;
    let mut bits_per_sample = 0u16;
    let mut data_slice: Option<&[u8]> = None;

    while pos + 8 <= data.len() {
        let chunk_id = &data[pos..pos + 4];
        let chunk_size = read_u32_le(data, pos + 4)? as usize;
        let payload_start = pos + 8;
        let payload_end = payload_start.saturating_add(chunk_size);
        if payload_end > data.len() {
            return Err(format!(
                "Truncated chunk '{}' (expected {} bytes, only {} available)",
                String::from_utf8_lossy(chunk_id),
                chunk_size,
                data.len().saturating_sub(payload_start)
            ));
        }
        let payload = &data[payload_start..payload_end];

        if chunk_id == b"fmt " {
            if payload.len() < 16 {
                return Err("WAV fmt chunk too short (< 16 bytes)".into());
            }
            let raw_tag = read_u16_le(payload, 0)?;
            channels = read_u16_le(payload, 2)?;
            sample_rate = read_u32_le(payload, 4)?;
            bits_per_sample = read_u16_le(payload, 14)?;

            if raw_tag == 0xFFFE {
                if payload.len() < 40 {
                    return Err("WAVE_FORMAT_EXTENSIBLE fmt chunk too short (< 40 bytes)".into());
                }
                let subformat_guid = &payload[24..40];
                const PCM_GUID: [u8; 16] = [
                    0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x10, 0x00,
                    0x80, 0x00, 0x00, 0xAA, 0x00, 0x38, 0x9B, 0x71,
                ];
                const FLOAT_GUID: [u8; 16] = [
                    0x03, 0x00, 0x00, 0x00, 0x00, 0x00, 0x10, 0x00,
                    0x80, 0x00, 0x00, 0xAA, 0x00, 0x38, 0x9B, 0x71,
                ];
                if subformat_guid == PCM_GUID {
                    format_tag = 1;
                } else if subformat_guid == FLOAT_GUID {
                    format_tag = 3;
                } else {
                    return Err("Unsupported WAVE_FORMAT_EXTENSIBLE subformat GUID".into());
                }
            } else {
                format_tag = raw_tag;
            }
            fmt_parsed = true;
        } else if chunk_id == b"data" {
            data_slice = Some(payload);
        }

        pos = payload_end + (chunk_size & 1);
    }

    if !fmt_parsed {
        return Err("Missing 'fmt ' chunk in WAV file".into());
    }
    let raw_audio = data_slice.ok_or_else(|| "Missing 'data' chunk in WAV file".to_string())?;

    if channels == 0 {
        return Err("WAV file reports 0 channels".into());
    }
    if sample_rate == 0 {
        return Err("WAV file reports 0 Hz sample rate".into());
    }

    let (sample_kind, audio_format_name, bytes_per_sample) = match (format_tag, bits_per_sample) {
        (1, 16) => (SampleKind::Pcm16, "pcm_s16le", 2usize),
        (1, 24) => (SampleKind::Pcm24, "pcm_s24le", 3usize),
        (3, 32) => (SampleKind::Float32, "ieee_f32le", 4usize),
        _ => {
            return Err(format!(
                "Unsupported WAV format (tag={}, bits_per_sample={}); supported: 16-bit PCM, 24-bit PCM, 32-bit IEEE float",
                format_tag, bits_per_sample
            ));
        }
    };

    let ch = channels as usize;
    let frame_size = bytes_per_sample * ch;
    let num_frames = raw_audio.len() / frame_size;
    let duration_sec = num_frames as f64 / sample_rate as f64;

    if num_frames == 0 {
        return Ok(WavReport {
            sample_rate,
            channels,
            bits_per_sample,
            audio_format: audio_format_name.to_string(),
            num_frames: 0,
            duration_sec: 0.0,
            sample_peak_dbfs: None,
            clipping_samples: 0,
            true_peak_dbtp: None,
            rms_dbfs: None,
            dc_offset: 0.0,
            integrated_lufs: None,
            stereo_correlation: None,
            leading_silence_ms: 0.0,
            trailing_silence_ms: 0.0,
        });
    }

    let mut planar: Vec<Vec<f64>> = (0..ch).map(|_| Vec::with_capacity(num_frames)).collect();

    let mut sample_peak = 0.0_f64;
    let mut clipping_samples = 0u64;
    let mut sum_sq = 0.0_f64;
    let mut sum_all = 0.0_f64;
    let total_samples = (num_frames * ch) as f64;

    let mut first_active: Option<usize> = None;
    let mut last_active: Option<usize> = None;

    for frame in 0..num_frames {
        let frame_base = frame * frame_size;
        let mut frame_max_abs = 0.0_f64;
        for (c, chan_buf) in planar.iter_mut().enumerate() {
            let off = frame_base + c * bytes_per_sample;
            let s = match sample_kind {
                SampleKind::Pcm16 => {
                    let v = i16::from_le_bytes([raw_audio[off], raw_audio[off + 1]]);
                    v as f64 / 32768.0
                }
                SampleKind::Pcm24 => {
                    let b0 = raw_audio[off] as i32;
                    let b1 = (raw_audio[off + 1] as i32) << 8;
                    let b2 = (raw_audio[off + 2] as i32) << 16;
                    let raw = b0 | b1 | b2;
                    let signed = if raw & 0x80_0000 != 0 {
                        raw | !0xFF_FFFF
                    } else {
                        raw
                    };
                    signed as f64 / 8_388_608.0
                }
                SampleKind::Float32 => {
                    let v = f32::from_le_bytes([
                        raw_audio[off],
                        raw_audio[off + 1],
                        raw_audio[off + 2],
                        raw_audio[off + 3],
                    ]);
                    if v.is_finite() { v as f64 } else { 0.0 }
                }
            };
            let a = s.abs();
            if a > sample_peak {
                sample_peak = a;
            }
            if a >= CLIP_THRESHOLD {
                clipping_samples += 1;
            }
            if a > frame_max_abs {
                frame_max_abs = a;
            }
            sum_sq += s * s;
            sum_all += s;
            chan_buf.push(s);
        }

        if frame_max_abs >= SILENCE_THRESHOLD_LIN {
            if first_active.is_none() {
                first_active = Some(frame);
            }
            last_active = Some(frame);
        }
    }

    let rms = (sum_sq / total_samples).sqrt();
    let dc_offset = sum_all / total_samples;

    let (leading_silence_ms, trailing_silence_ms) = match (first_active, last_active) {
        (Some(f), Some(l)) => {
            let lead = f as f64 * 1000.0 / sample_rate as f64;
            let trail = (num_frames - 1 - l) as f64 * 1000.0 / sample_rate as f64;
            (lead, trail)
        }
        _ => {
            let full_ms = duration_sec * 1000.0;
            (full_ms, full_ms)
        }
    };

    let stereo_correlation = if ch == 2 {
        let left = &planar[0];
        let right = &planar[1];
        let mut s_lr = 0.0_f64;
        let mut s_ll = 0.0_f64;
        let mut s_rr = 0.0_f64;
        for i in 0..num_frames {
            let l = left[i];
            let r = right[i];
            s_lr += l * r;
            s_ll += l * l;
            s_rr += r * r;
        }
        let denom = (s_ll * s_rr).sqrt();
        if denom > 0.0 {
            Some((s_lr / denom).clamp(-1.0, 1.0))
        } else {
            None
        }
    } else {
        None
    };

    let mut true_peak = sample_peak;
    for chan in &planar {
        let n = chan.len();
        if n < 2 {
            continue;
        }
        for i in 0..(n - 1) {
            let p0 = if i == 0 { chan[0] } else { chan[i - 1] };
            let p1 = chan[i];
            let p2 = chan[i + 1];
            let p3 = if i + 2 >= n { chan[n - 1] } else { chan[i + 2] };
            for t in [0.25_f64, 0.5_f64, 0.75_f64] {
                let v = catmull_rom(p0, p1, p2, p3, t).abs();
                if v > true_peak {
                    true_peak = v;
                }
            }
        }
    }

    let integrated_lufs = compute_integrated_lufs(&planar, sample_rate);

    Ok(WavReport {
        sample_rate,
        channels,
        bits_per_sample,
        audio_format: audio_format_name.to_string(),
        num_frames,
        duration_sec,
        sample_peak_dbfs: lin_to_db(sample_peak),
        clipping_samples,
        true_peak_dbtp: lin_to_db(true_peak),
        rms_dbfs: lin_to_db(rms),
        dc_offset,
        integrated_lufs,
        stereo_correlation,
        leading_silence_ms,
        trailing_silence_ms,
    })
}

fn compute_integrated_lufs(planar: &[Vec<f64>], sample_rate: u32) -> Option<f64> {
    let ch = planar.len();
    let num_frames = planar.first()?.len();
    let block_len = ((sample_rate as f64) * 0.4).round() as usize;
    let step_len = ((sample_rate as f64) * 0.1).round() as usize;

    if block_len == 0 || step_len == 0 || num_frames < block_len {
        return None;
    }

    let mut prefix_sq: Vec<Vec<f64>> = Vec::with_capacity(ch);
    for chan in planar {
        let (mut shelf, mut hpf) = k_weighting_filters(sample_rate);
        let mut ps = Vec::with_capacity(num_frames + 1);
        ps.push(0.0_f64);
        let mut acc = 0.0_f64;
        for &s in chan {
            let y1 = shelf.process(s);
            let y2 = hpf.process(y1);
            acc += y2 * y2;
            ps.push(acc);
        }
        prefix_sq.push(ps);
    }

    let weights: Vec<f64> = (0..ch)
        .map(|c| match ch {
            6 if c == 3 => 0.0,
            5 | 6 if c >= 3 => 1.41,
            _ => 1.0,
        })
        .collect();

    let mut block_powers: Vec<f64> = Vec::new();
    let mut start = 0usize;
    while start + block_len <= num_frames {
        let end = start + block_len;
        let mut weighted_ms = 0.0_f64;
        for c in 0..ch {
            let sum = prefix_sq[c][end] - prefix_sq[c][start];
            let ms = sum / (block_len as f64);
            weighted_ms += weights[c] * ms;
        }
        if weighted_ms > 0.0 {
            let lufs = -0.691 + 10.0 * weighted_ms.log10();
            if lufs > ABS_GATE_LUFS {
                block_powers.push(weighted_ms);
            }
        }
        start += step_len;
    }

    if block_powers.is_empty() {
        return None;
    }

    let abs_mean = block_powers.iter().sum::<f64>() / (block_powers.len() as f64);
    let abs_lufs = -0.691 + 10.0 * abs_mean.log10();
    let rel_gate_lufs = abs_lufs - 10.0;

    let gated: Vec<f64> = block_powers
        .into_iter()
        .filter(|&p| (-0.691 + 10.0 * p.log10()) > rel_gate_lufs)
        .collect();

    if gated.is_empty() {
        return None;
    }

    let final_mean = gated.iter().sum::<f64>() / (gated.len() as f64);
    Some(-0.691 + 10.0 * final_mean.log10())
}
