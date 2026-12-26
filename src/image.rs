use std::fs;
use std::path::Path;

const PNG_SIG: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];

#[derive(Debug, Clone, PartialEq)]
pub struct ImageReport {
    pub format: String,
    pub width: u32,
    pub height: u32,
    pub aspect_ratio: f64,
    pub size_bytes: u64,
}

pub fn analyze_image_file(path: &Path) -> Result<ImageReport, String> {
    let data = fs::read(path).map_err(|e| format!("Failed to read image '{}': {}", path.display(), e))?;
    analyze_image_bytes(&data)
}

pub fn analyze_image_bytes(data: &[u8]) -> Result<ImageReport, String> {
    if data.len() >= 8 && data[0..8] == PNG_SIG {
        parse_png(data)
    } else if data.len() >= 2 && data[0] == 0xFF && data[1] == 0xD8 {
        parse_jpeg(data)
    } else {
        Err("Unsupported or corrupt image header (expected PNG or JPEG)".into())
    }
}

fn parse_png(data: &[u8]) -> Result<ImageReport, String> {
    if data.len() < 29 {
        return Err("Truncated PNG header (missing complete IHDR chunk)".into());
    }
    let chunk_len = u32::from_be_bytes([data[8], data[9], data[10], data[11]]);
    if &data[12..16] != b"IHDR" {
        return Err("Invalid PNG: first chunk is not IHDR".into());
    }
    if chunk_len < 13 {
        return Err(format!("Invalid PNG: IHDR length {} < 13", chunk_len));
    }
    let width = u32::from_be_bytes([data[16], data[17], data[18], data[19]]);
    let height = u32::from_be_bytes([data[20], data[21], data[22], data[23]]);
    if width == 0 || height == 0 {
        return Err("Invalid PNG: width or height is 0".into());
    }

    Ok(ImageReport {
        format: "png".to_string(),
        width,
        height,
        aspect_ratio: width as f64 / height as f64,
        size_bytes: data.len() as u64,
    })
}

fn parse_jpeg(data: &[u8]) -> Result<ImageReport, String> {
    let mut pos = 2usize;
    while pos < data.len() {
        if data[pos] != 0xFF {
            return Err("Corrupt JPEG stream: expected marker prefix 0xFF".into());
        }
        while pos < data.len() && data[pos] == 0xFF {
            pos += 1;
        }
        if pos >= data.len() {
            return Err("Truncated JPEG header at marker byte".into());
        }
        let marker = data[pos];
        pos += 1;

        if marker == 0xD8 || marker == 0xD9 || marker == 0x01 || (0xD0..=0xD7).contains(&marker) {
            if marker == 0xD9 {
                break;
            }
            continue;
        }

        if marker == 0xDA {
            return Err("Invalid JPEG: reached SOS marker before any SOF0/SOF1/SOF2 frame header".into());
        }

        if pos + 2 > data.len() {
            return Err("Truncated JPEG segment length".into());
        }
        let seg_len = u16::from_be_bytes([data[pos], data[pos + 1]]) as usize;
        if seg_len < 2 {
            return Err(format!("Invalid JPEG segment length {} (< 2)", seg_len));
        }
        let seg_end = pos + seg_len;
        if seg_end > data.len() {
            return Err("Truncated JPEG segment payload".into());
        }

        if matches!(marker, 0xC0 | 0xC1 | 0xC2) {
            if seg_len < 7 {
                return Err("Truncated JPEG SOF header".into());
            }
            let height = u16::from_be_bytes([data[pos + 3], data[pos + 4]]) as u32;
            let width = u16::from_be_bytes([data[pos + 5], data[pos + 6]]) as u32;
            if width == 0 || height == 0 {
                return Err("Invalid JPEG: width or height is 0".into());
            }
            return Ok(ImageReport {
                format: "jpeg".to_string(),
                width,
                height,
                aspect_ratio: width as f64 / height as f64,
                size_bytes: data.len() as u64,
            });
        }

        pos = seg_end;
    }

    Err("Invalid JPEG: no SOF0/SOF1/SOF2 frame header found".into())
}
