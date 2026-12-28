use std::collections::{BTreeMap, BTreeSet};

use crate::batch::{BatchItem, BatchReport};
use crate::qc::CheckStatus;

#[derive(Debug, Clone)]
pub struct TrackDiff {
    pub id: String,
    pub before_id: String,
    pub after_id: String,
    pub lufs_delta_db: Option<f64>,
    pub true_peak_delta_db: Option<f64>,
    pub duration_delta_sec: Option<f64>,
    pub before_issues: usize,
    pub after_issues: usize,
    pub resolved_issues: usize,
    pub new_issues: usize,
    pub status: &'static str,
}

#[derive(Debug, Clone)]
pub struct ComparisonReport {
    pub before_root: String,
    pub after_root: String,
    pub overall: &'static str,
    pub total_resolved_issues: usize,
    pub total_new_issues: usize,
    pub tracks_improved: usize,
    pub tracks_regressed: usize,
    pub tracks_unchanged: usize,
    pub max_regressions: Option<usize>,
    pub gate_failed: bool,
    pub tracks: Vec<TrackDiff>,
    pub added_files: Vec<String>,
    pub removed_files: Vec<String>,
}

fn normalize_rel_path(id: &str) -> String {
    id.replace('\\', "/").to_ascii_lowercase()
}

fn filename_stem(id: &str) -> String {
    let norm = normalize_rel_path(id);
    let fname = norm.rsplit('/').next().unwrap_or(norm.as_str());
    match fname.rsplit_once('.') {
        Some((stem, _)) if !stem.is_empty() => stem.to_string(),
        _ => fname.to_string(),
    }
}

fn issue_keys(item: &BatchItem) -> BTreeSet<(&'static str, &'static str)> {
    item.report
        .checks
        .iter()
        .filter(|c| c.status != CheckStatus::Pass)
        .map(|c| (c.area, c.id))
        .collect()
}

fn compute_track_diff(before: &BatchItem, after: &BatchItem) -> TrackDiff {
    let (lufs_delta_db, true_peak_delta_db, duration_delta_sec) =
        match (&before.report.audio, &after.report.audio) {
            (Some(b), Some(a)) => {
                let lufs = match (b.integrated_lufs, a.integrated_lufs) {
                    (Some(bv), Some(av)) if bv.is_finite() && av.is_finite() => Some(av - bv),
                    _ => None,
                };
                let tp = match (b.true_peak_dbtp, a.true_peak_dbtp) {
                    (Some(bv), Some(av)) if bv.is_finite() && av.is_finite() => Some(av - bv),
                    _ => None,
                };
                let dur = if b.duration_sec.is_finite() && a.duration_sec.is_finite() {
                    Some(a.duration_sec - b.duration_sec)
                } else {
                    None
                };
                (lufs, tp, dur)
            }
            _ => (None, None, None),
        };

    let b_issues = issue_keys(before);
    let a_issues = issue_keys(after);
    let before_issues = b_issues.len();
    let after_issues = a_issues.len();
    let resolved_issues = b_issues.difference(&a_issues).count();
    let new_issues = a_issues.difference(&b_issues).count();

    let status = if resolved_issues > new_issues || after_issues < before_issues {
        "improved"
    } else if new_issues > resolved_issues || after_issues > before_issues {
        "regressed"
    } else {
        "unchanged"
    };

    TrackDiff {
        id: after.id.clone(),
        before_id: before.id.clone(),
        after_id: after.id.clone(),
        lufs_delta_db,
        true_peak_delta_db,
        duration_delta_sec,
        before_issues,
        after_issues,
        resolved_issues,
        new_issues,
        status,
    }
}

pub fn compare_batches(
    before: &BatchReport,
    after: &BatchReport,
    max_regressions: Option<usize>,
) -> ComparisonReport {
    let mut before_by_norm: BTreeMap<String, usize> = BTreeMap::new();
    for (idx, item) in before.items.iter().enumerate() {
        before_by_norm.insert(normalize_rel_path(&item.id), idx);
    }

    let mut matched_before = vec![false; before.items.len()];
    let mut matched_after = vec![false; after.items.len()];
    let mut pairs: Vec<(usize, usize)> = Vec::new();

    // Pass 1: exact normalized relative path match.
    for (a_idx, a_item) in after.items.iter().enumerate() {
        let key = normalize_rel_path(&a_item.id);
        if let Some(&b_idx) = before_by_norm.get(&key) {
            if !matched_before[b_idx] {
                matched_before[b_idx] = true;
                matched_after[a_idx] = true;
                pairs.push((b_idx, a_idx));
            }
        }
    }

    // Pass 2: fallback to filename stem for unmatched items.
    let mut before_by_stem: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (idx, item) in before.items.iter().enumerate() {
        if !matched_before[idx] {
            before_by_stem
                .entry(filename_stem(&item.id))
                .or_default()
                .push(idx);
        }
    }
    for (a_idx, a_item) in after.items.iter().enumerate() {
        if matched_after[a_idx] {
            continue;
        }
        let stem = filename_stem(&a_item.id);
        if let Some(candidates) = before_by_stem.get_mut(&stem) {
            if let Some(&b_idx) = candidates.iter().find(|&&i| !matched_before[i]) {
                matched_before[b_idx] = true;
                matched_after[a_idx] = true;
                pairs.push((b_idx, a_idx));
            }
        }
    }

    let mut tracks: Vec<TrackDiff> = pairs
        .into_iter()
        .map(|(b_idx, a_idx)| compute_track_diff(&before.items[b_idx], &after.items[a_idx]))
        .collect();
    tracks.sort_by(|a, b| a.id.cmp(&b.id));

    let mut added_files: Vec<String> = after
        .items
        .iter()
        .enumerate()
        .filter(|(idx, _)| !matched_after[*idx])
        .map(|(_, item)| item.id.clone())
        .collect();
    added_files.sort();

    let mut removed_files: Vec<String> = before
        .items
        .iter()
        .enumerate()
        .filter(|(idx, _)| !matched_before[*idx])
        .map(|(_, item)| item.id.clone())
        .collect();
    removed_files.sort();

    let mut total_resolved_issues = 0usize;
    let mut total_new_issues = 0usize;
    let mut tracks_improved = 0usize;
    let mut tracks_regressed = 0usize;
    let mut tracks_unchanged = 0usize;

    for t in &tracks {
        total_resolved_issues += t.resolved_issues;
        total_new_issues += t.new_issues;
        match t.status {
            "improved" => tracks_improved += 1,
            "regressed" => tracks_regressed += 1,
            _ => tracks_unchanged += 1,
        }
    }

    let overall = if total_new_issues > total_resolved_issues || tracks_regressed > tracks_improved {
        "regressed"
    } else if total_resolved_issues > total_new_issues || tracks_improved > tracks_regressed {
        "improved"
    } else {
        "unchanged"
    };

    let gate_failed = max_regressions.is_some_and(|max| total_new_issues > max);

    ComparisonReport {
        before_root: before.root.clone(),
        after_root: after.root.clone(),
        overall,
        total_resolved_issues,
        total_new_issues,
        tracks_improved,
        tracks_regressed,
        tracks_unchanged,
        max_regressions,
        gate_failed,
        tracks,
        added_files,
        removed_files,
    }
}
