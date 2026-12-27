use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::image::analyze_image_file;
use crate::qc::{evaluate_qc_with_overrides, CheckStatus, Preset, QcOverrides, QcReport};
use crate::wav::analyze_wav_file;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BatchSummary {
    pub total: usize,
    pub passed: usize,
    pub warned: usize,
    pub failed: usize,
}

#[derive(Debug, Clone)]
pub struct BatchItem {
    pub id: String,
    pub dir: String,
    pub audio: Option<String>,
    pub cover: Option<String>,
    pub report: QcReport,
}

#[derive(Debug, Clone)]
pub struct BatchReport {
    pub root: String,
    pub preset: Preset,
    pub overall: CheckStatus,
    pub summary: BatchSummary,
    pub items: Vec<BatchItem>,
}

impl BatchReport {
    pub fn exit_code(&self, strict: bool) -> i32 {
        match self.overall {
            CheckStatus::Fail => 1,
            CheckStatus::Warn if strict => 1,
            _ => 0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AssetKind {
    Wav,
    Cover,
}

fn classify_asset(path: &Path) -> Option<AssetKind> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    match ext.as_str() {
        "wav" => Some(AssetKind::Wav),
        "jpg" | "jpeg" | "png" => Some(AssetKind::Cover),
        _ => None,
    }
}

fn to_rel_slash(root: &Path, path: &Path) -> String {
    let rel = path.strip_prefix(root).unwrap_or(path);
    let parts: Vec<String> = rel
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect();
    if parts.is_empty() {
        ".".to_string()
    } else {
        parts.join("/")
    }
}

fn collect_dir(
    root: &Path,
    dir: &Path,
    depth: usize,
    recursive: bool,
    grouped: &mut BTreeMap<String, (Vec<PathBuf>, Vec<PathBuf>)>,
) -> Result<(), String> {
    let entries = fs::read_dir(dir)
        .map_err(|e| format!("Failed to read directory '{}': {e}", dir.display()))?;

    let mut subdirs: Vec<PathBuf> = Vec::new();
    let mut wavs: Vec<PathBuf> = Vec::new();
    let mut covers: Vec<PathBuf> = Vec::new();

    for entry in entries {
        let entry = entry
            .map_err(|e| format!("Failed to read directory entry in '{}': {e}", dir.display()))?;
        let path = entry.path();
        let file_type = entry
            .file_type()
            .map_err(|e| format!("Failed to inspect '{}': {e}", path.display()))?;

        if file_type.is_dir() {
            if recursive || depth == 0 {
                subdirs.push(path);
            }
        } else if file_type.is_file() {
            match classify_asset(&path) {
                Some(AssetKind::Wav) => wavs.push(path),
                Some(AssetKind::Cover) => covers.push(path),
                None => {}
            }
        }
    }

    if !wavs.is_empty() || !covers.is_empty() {
        wavs.sort_by_key(|p| to_rel_slash(root, p));
        covers.sort_by_key(|p| to_rel_slash(root, p));
        let key = to_rel_slash(root, dir);
        grouped.insert(key, (wavs, covers));
    }

    subdirs.sort_by_key(|p| to_rel_slash(root, p));
    for subdir in subdirs {
        collect_dir(root, &subdir, depth + 1, recursive, grouped)?;
    }

    Ok(())
}

pub fn analyze_directory(
    root: &Path,
    preset: Preset,
    recursive: bool,
) -> Result<BatchReport, String> {
    analyze_directory_with_overrides(root, preset, recursive, &QcOverrides::default())
}

pub fn analyze_directory_with_overrides(
    root: &Path,
    preset: Preset,
    recursive: bool,
    overrides: &QcOverrides,
) -> Result<BatchReport, String> {
    if !root.exists() {
        return Err(format!("Directory does not exist: '{}'", root.display()));
    }
    if !root.is_dir() {
        return Err(format!("Path is not a directory: '{}'", root.display()));
    }

    let mut grouped: BTreeMap<String, (Vec<PathBuf>, Vec<PathBuf>)> = BTreeMap::new();
    collect_dir(root, root, 0, recursive, &mut grouped)?;

    let mut items: Vec<BatchItem> = Vec::new();

    for (dir_rel, (wavs, covers)) in grouped {
        if !wavs.is_empty() {
            let shared_cover = if covers.len() == 1 {
                Some(&covers[0])
            } else {
                None
            };
            for wav_path in &wavs {
                let audio_report = analyze_wav_file(wav_path)?;
                let cover_report = match shared_cover {
                    Some(c) => Some(analyze_image_file(c)?),
                    None => None,
                };
                let report = evaluate_qc_with_overrides(Some(audio_report), cover_report, preset, overrides);
                let audio_rel = to_rel_slash(root, wav_path);
                let cover_rel = shared_cover.map(|c| to_rel_slash(root, c));
                items.push(BatchItem {
                    id: audio_rel.clone(),
                    dir: dir_rel.clone(),
                    audio: Some(audio_rel),
                    cover: cover_rel,
                    report,
                });
            }
        } else {
            for cover_path in &covers {
                let cover_report = analyze_image_file(cover_path)?;
                let report = evaluate_qc_with_overrides(None, Some(cover_report), preset, overrides);
                let cover_rel = to_rel_slash(root, cover_path);
                items.push(BatchItem {
                    id: cover_rel.clone(),
                    dir: dir_rel.clone(),
                    audio: None,
                    cover: Some(cover_rel),
                    report,
                });
            }
        }
    }

    if items.is_empty() {
        return Err(format!(
            "No audio (.wav) or cover (.jpg/.jpeg/.png) assets found in '{}'",
            root.display()
        ));
    }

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

    let summary = BatchSummary {
        total: items.len(),
        passed,
        warned,
        failed,
    };

    Ok(BatchReport {
        root: root.display().to_string(),
        preset,
        overall,
        summary,
        items,
    })
}
