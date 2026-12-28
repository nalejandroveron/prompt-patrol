use std::collections::BTreeMap;
use std::path::Path;
use std::process::Command;

#[derive(Debug, Clone, Default)]
pub struct FileDiff {
    pub path: String,
    pub added_lines: Vec<String>,
    pub removed_lines: Vec<String>,
}

#[derive(Debug, Clone, Default)]
pub struct GitDiffSummary {
    pub file_diffs: Vec<FileDiff>,
    pub has_changes: bool,
}

pub fn current_branch(cwd: &Path) -> Option<String> {
    let output = Command::new("git")
        .args(["rev-parse", "--abbrev-ref", "HEAD"])
        .current_dir(cwd)
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let branch = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if branch.is_empty() {
        None
    } else {
        Some(branch)
    }
}

pub fn collect_diff(cwd: &Path) -> GitDiffSummary {
    let mut by_file: BTreeMap<String, FileDiff> = BTreeMap::new();
    let mut has_changes = false;

    // 1. Collect modified + untracked file paths via porcelain status.
    if let Ok(status) = Command::new("git")
        .args(["status", "--porcelain"])
        .current_dir(cwd)
        .output()
    {
        if status.status.success() {
            let text = String::from_utf8_lossy(&status.stdout);
            for line in text.lines() {
                if line.len() > 3 {
                    let raw = line[3..].trim();
                    let file = raw.rsplit(" -> ").next().unwrap_or(raw).to_string();
                    by_file.entry(file.clone()).or_insert_with(|| FileDiff {
                        path: file,
                        added_lines: Vec::new(),
                        removed_lines: Vec::new(),
                    });
                    has_changes = true;
                }
            }
        }
    }

    // 2. Collect unified diff against HEAD (fallback to unstaged diff if no HEAD commit yet)
    //    and associate each added/removed line with its owning file.
    let diff_output = Command::new("git")
        .args(["diff", "HEAD", "--unified=0", "--no-color"])
        .current_dir(cwd)
        .output()
        .ok()
        .filter(|o| o.status.success())
        .or_else(|| {
            Command::new("git")
                .args(["diff", "--unified=0", "--no-color"])
                .current_dir(cwd)
                .output()
                .ok()
                .filter(|o| o.status.success())
        });

    if let Some(out) = diff_output {
        let text = String::from_utf8_lossy(&out.stdout);
        let mut current_file: Option<String> = None;

        for line in text.lines() {
            if let Some(rest) = line.strip_prefix("diff --git ") {
                // Fallback file detection before `+++ b/...` (useful for deleted files where `+++ /dev/null`)
                if let Some(b_part) = rest.split(" b/").nth(1) {
                    current_file = Some(b_part.trim().to_string());
                }
            } else if let Some(rest) = line.strip_prefix("+++ b/") {
                let file = rest.to_string();
                by_file.entry(file.clone()).or_insert_with(|| FileDiff {
                    path: file.clone(),
                    added_lines: Vec::new(),
                    removed_lines: Vec::new(),
                });
                current_file = Some(file);
                has_changes = true;
            } else if line.starts_with("+++ ") || line.starts_with("--- ") {
                continue;
            } else if let Some(added) = line.strip_prefix('+') {
                if let Some(ref f) = current_file {
                    by_file
                        .entry(f.clone())
                        .or_insert_with(|| FileDiff {
                            path: f.clone(),
                            added_lines: Vec::new(),
                            removed_lines: Vec::new(),
                        })
                        .added_lines
                        .push(added.to_string());
                }
                has_changes = true;
            } else if let Some(removed) = line.strip_prefix('-') {
                if let Some(ref f) = current_file {
                    by_file
                        .entry(f.clone())
                        .or_insert_with(|| FileDiff {
                            path: f.clone(),
                            added_lines: Vec::new(),
                            removed_lines: Vec::new(),
                        })
                        .removed_lines
                        .push(removed.to_string());
                }
                has_changes = true;
            }
        }
    }

    GitDiffSummary {
        file_diffs: by_file.into_values().collect(),
        has_changes,
    }
}
