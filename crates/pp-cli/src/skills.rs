use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

pub const SKILLS_LOCK_VERSION: u32 = 1;
pub const SKILLS_LOCK_FILE: &str = "skills.lock.json";

#[derive(Debug, Clone, Copy)]
pub struct SkillDef {
    pub id: &'static str,
    pub dir_name: &'static str,
    pub command_name: &'static str,
    pub version: &'static str,
    pub description: &'static str,
    pub content: &'static str,
}

impl SkillDef {
    pub fn content_hash(&self) -> String {
        fnv1a64_hex(self.content.as_bytes())
    }
}

/// Embedded registry of built-in Prompt Patrol workspace skills.
pub const BUILTIN_SKILLS: &[SkillDef] = &[SkillDef {
    id: "pp-learn",
    dir_name: "pp-learn",
    command_name: "pp:learn",
    version: env!("CARGO_PKG_VERSION"),
    description: "Introspect conversation mistakes and turn them into verified workspace rules",
    content: include_str!(concat!(env!("OUT_DIR"), "/embedded/pp-learn.SKILL.md")),
}];

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillLockEntry {
    pub dir_name: String,
    pub command_name: String,
    pub version: String,
    pub hash: String,
    #[serde(default)]
    pub claude_link: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillsLock {
    #[serde(default = "default_lock_version")]
    pub version: u32,
    #[serde(default)]
    pub skills: BTreeMap<String, SkillLockEntry>,
}

fn default_lock_version() -> u32 {
    SKILLS_LOCK_VERSION
}

impl Default for SkillsLock {
    fn default() -> Self {
        Self {
            version: SKILLS_LOCK_VERSION,
            skills: BTreeMap::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SkillAction {
    Installed,
    Updated,
    UpToDate,
    SkippedCustomized,
    Removed,
    NotPresent,
}

impl SkillAction {
    pub fn as_str(&self) -> &'static str {
        match self {
            SkillAction::Installed => "installed",
            SkillAction::Updated => "updated",
            SkillAction::UpToDate => "up-to-date",
            SkillAction::SkippedCustomized => "customized (skipped; pass --force to overwrite)",
            SkillAction::Removed => "removed",
            SkillAction::NotPresent => "not-present",
        }
    }
}

#[derive(Debug, Clone)]
pub struct SkillReport {
    pub command_name: String,
    pub canonical_path: PathBuf,
    pub claude_path: Option<PathBuf>,
    pub action: SkillAction,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SkillStatus {
    UpToDate,
    Outdated,
    Customized,
    NotInstalled,
}

impl SkillStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            SkillStatus::UpToDate => "up-to-date",
            SkillStatus::Outdated => "outdated (run `prompt-patrol skills update`)",
            SkillStatus::Customized => "customized locally",
            SkillStatus::NotInstalled => "not installed",
        }
    }
}

#[derive(Debug, Clone)]
pub struct SkillStatusRow {
    pub command_name: &'static str,
    pub version: &'static str,
    pub status: SkillStatus,
    pub canonical_path: PathBuf,
    pub claude_linked: bool,
}

/// Stable 64-bit FNV-1a hex digest for content drift detection (zero external deps).
pub fn fnv1a64_hex(bytes: &[u8]) -> String {
    let mut hash: u64 = 0xcbf29ce484222325;
    for &b in bytes {
        hash ^= b as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("{hash:016x}")
}

pub fn lock_path(workspace_root: &Path) -> PathBuf {
    workspace_root
        .join(".prompt-patrol")
        .join(SKILLS_LOCK_FILE)
}

pub fn canonical_skill_dir(workspace_root: &Path, dir_name: &str) -> PathBuf {
    workspace_root.join(".agents").join("skills").join(dir_name)
}

pub fn canonical_skill_file(workspace_root: &Path, dir_name: &str) -> PathBuf {
    canonical_skill_dir(workspace_root, dir_name).join("SKILL.md")
}

pub fn claude_skill_dir(workspace_root: &Path, dir_name: &str) -> PathBuf {
    workspace_root.join(".claude").join("skills").join(dir_name)
}

pub fn load_lock(workspace_root: &Path) -> Option<SkillsLock> {
    let path = lock_path(workspace_root);
    let raw = fs::read_to_string(path).ok()?;
    serde_json::from_str(&raw).ok()
}

fn save_lock(workspace_root: &Path, lock: &SkillsLock) -> Result<()> {
    let path = lock_path(workspace_root);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
        crate::config::ensure_runtime_gitignore(parent)?;
    }
    let json = serde_json::to_string_pretty(lock)?;
    fs::write(path, format!("{json}\n"))?;
    Ok(())
}

fn ensure_claude_link(workspace_root: &Path, skill: &SkillDef) -> Result<PathBuf> {
    let link_dir = claude_skill_dir(workspace_root, skill.dir_name);
    if let Some(parent) = link_dir.parent() {
        fs::create_dir_all(parent)?;
    }

    // Remove stale symlink or directory before linking cleanly.
    if let Ok(meta) = fs::symlink_metadata(&link_dir) {
        if meta.file_type().is_symlink() {
            let _ = fs::remove_file(&link_dir);
        } else if meta.is_dir() {
            // If it's a real directory (e.g. copied fallback on Windows), update SKILL.md in place.
            let target_file = link_dir.join("SKILL.md");
            fs::write(&target_file, skill.content)?;
            return Ok(link_dir);
        } else {
            let _ = fs::remove_file(&link_dir);
        }
    }

    #[cfg(unix)]
    {
        let rel_target = PathBuf::from("../..")
            .join(".agents")
            .join("skills")
            .join(skill.dir_name);
        if std::os::unix::fs::symlink(&rel_target, &link_dir).is_ok() {
            return Ok(link_dir);
        }
    }

    // Fallback when symlinks are unavailable: write a managed copy.
    fs::create_dir_all(&link_dir)?;
    fs::write(link_dir.join("SKILL.md"), skill.content)?;
    Ok(link_dir)
}

fn remove_claude_link(workspace_root: &Path, dir_name: &str) {
    let link_dir = claude_skill_dir(workspace_root, dir_name);
    if let Ok(meta) = fs::symlink_metadata(&link_dir) {
        if meta.file_type().is_symlink() || meta.is_file() {
            let _ = fs::remove_file(&link_dir);
        } else if meta.is_dir() {
            let _ = fs::remove_dir_all(&link_dir);
        }
    }
}

/// Install or update all built-in registry skills in the workspace.
/// Respects user edits unless `force == true`.
pub fn install_skills(
    workspace_root: &Path,
    include_claude: bool,
    force: bool,
) -> Result<Vec<SkillReport>> {
    let mut lock = load_lock(workspace_root).unwrap_or_default();
    let mut reports = Vec::new();

    for skill in BUILTIN_SKILLS {
        let canonical_dir = canonical_skill_dir(workspace_root, skill.dir_name);
        let canonical_file = canonical_skill_file(workspace_root, skill.dir_name);
        let target_hash = skill.content_hash();

        let existing_bytes = fs::read(&canonical_file).ok();
        let existing_hash = existing_bytes.as_deref().map(fnv1a64_hex);
        let locked_entry = lock.skills.get(skill.id).cloned();

        let action = match existing_hash.as_deref() {
            None => {
                fs::create_dir_all(&canonical_dir).with_context(|| {
                    format!("failed to create skill directory {}", canonical_dir.display())
                })?;
                fs::write(&canonical_file, skill.content).with_context(|| {
                    format!("failed to write skill file {}", canonical_file.display())
                })?;
                SkillAction::Installed
            }
            Some(disk_hash) if disk_hash == target_hash => SkillAction::UpToDate,
            Some(disk_hash) => {
                let unmodified = locked_entry
                    .as_ref()
                    .map(|e| e.hash == disk_hash)
                    .unwrap_or(false);
                if force || unmodified {
                    fs::write(&canonical_file, skill.content).with_context(|| {
                        format!("failed to update skill file {}", canonical_file.display())
                    })?;
                    SkillAction::Updated
                } else {
                    SkillAction::SkippedCustomized
                }
            }
        };

        let should_link_claude =
            include_claude || locked_entry.as_ref().map(|e| e.claude_link).unwrap_or(false);

        let claude_path = if should_link_claude && action != SkillAction::SkippedCustomized {
            Some(ensure_claude_link(workspace_root, skill)?)
        } else if should_link_claude && claude_skill_dir(workspace_root, skill.dir_name).exists() {
            Some(claude_skill_dir(workspace_root, skill.dir_name))
        } else {
            None
        };

        if action != SkillAction::SkippedCustomized {
            lock.skills.insert(
                skill.id.to_string(),
                SkillLockEntry {
                    dir_name: skill.dir_name.to_string(),
                    command_name: skill.command_name.to_string(),
                    version: skill.version.to_string(),
                    hash: target_hash,
                    claude_link: should_link_claude,
                },
            );
        }

        reports.push(SkillReport {
            command_name: skill.command_name.to_string(),
            canonical_path: canonical_file,
            claude_path,
            action,
        });
    }

    save_lock(workspace_root, &lock)?;
    Ok(reports)
}

/// Passive/active auto-update for workspaces that already opted into managed skills
/// (i.e. `.prompt-patrol/skills.lock.json` exists).
/// - If `--no-skills` was used (no lockfile), returns empty without installing anything.
/// - Fast path: if every built-in skill is already in the lockfile with matching hash and file on disk,
///   performs zero writes.
/// - Never overwrites locally customized `SKILL.md` files unless `force == true`.
pub fn auto_update_if_enabled(workspace_root: &Path, force: bool) -> Result<Vec<SkillReport>> {
    let Some(lock) = load_lock(workspace_root) else {
        return Ok(Vec::new());
    };

    let mut needs_work = force;
    if !needs_work {
        for skill in BUILTIN_SKILLS {
            let target_hash = skill.content_hash();
            match lock.skills.get(skill.id) {
                Some(entry) if entry.hash == target_hash => {
                    if !canonical_skill_file(workspace_root, skill.dir_name).is_file() {
                        needs_work = true;
                        break;
                    }
                }
                _ => {
                    needs_work = true;
                    break;
                }
            }
        }
    }

    if !needs_work {
        return Ok(Vec::new());
    }

    let include_claude = lock.skills.values().any(|e| e.claude_link)
        || workspace_root.join(".claude").is_dir();

    install_skills(workspace_root, include_claude, force)
}

/// Remove only prompt-patrol-managed skills recorded in `.prompt-patrol/skills.lock.json`.
pub fn uninstall_skills(workspace_root: &Path) -> Result<Vec<SkillReport>> {
    let Some(lock) = load_lock(workspace_root) else {
        return Ok(Vec::new());
    };

    let mut reports = Vec::new();
    for entry in lock.skills.values() {
        let canonical_dir = canonical_skill_dir(workspace_root, &entry.dir_name);
        let canonical_file = canonical_skill_file(workspace_root, &entry.dir_name);
        let mut removed = false;

        if canonical_dir.exists() {
            let _ = fs::remove_dir_all(&canonical_dir);
            removed = true;
        }
        let claude_dir = claude_skill_dir(workspace_root, &entry.dir_name);
        let claude_existed = fs::symlink_metadata(&claude_dir).is_ok();
        if claude_existed {
            remove_claude_link(workspace_root, &entry.dir_name);
            removed = true;
        }

        reports.push(SkillReport {
            command_name: entry.command_name.clone(),
            canonical_path: canonical_file,
            claude_path: if claude_existed { Some(claude_dir) } else { None },
            action: if removed {
                SkillAction::Removed
            } else {
                SkillAction::NotPresent
            },
        });
    }

    let lp = lock_path(workspace_root);
    if lp.is_file() {
        let _ = fs::remove_file(lp);
    }

    Ok(reports)
}

pub fn remove_claude_links_only(workspace_root: &Path) -> Result<()> {
    let Some(mut lock) = load_lock(workspace_root) else {
        return Ok(());
    };
    let mut changed = false;
    for entry in lock.skills.values_mut() {
        if entry.claude_link {
            remove_claude_link(workspace_root, &entry.dir_name);
            entry.claude_link = false;
            changed = true;
        }
    }
    if changed {
        save_lock(workspace_root, &lock)?;
    }
    Ok(())
}

pub fn list_status(workspace_root: &Path) -> Vec<SkillStatusRow> {
    let lock = load_lock(workspace_root);
    BUILTIN_SKILLS
        .iter()
        .map(|skill| {
            let canonical_file = canonical_skill_file(workspace_root, skill.dir_name);
            let claude_linked =
                fs::symlink_metadata(claude_skill_dir(workspace_root, skill.dir_name)).is_ok();
            let target_hash = skill.content_hash();

            let status = match fs::read(&canonical_file).ok() {
                None => SkillStatus::NotInstalled,
                Some(bytes) => {
                    let disk_hash = fnv1a64_hex(&bytes);
                    if disk_hash == target_hash {
                        SkillStatus::UpToDate
                    } else if lock
                        .as_ref()
                        .and_then(|l| l.skills.get(skill.id))
                        .map(|e| e.hash == disk_hash)
                        .unwrap_or(false)
                    {
                        SkillStatus::Outdated
                    } else {
                        SkillStatus::Customized
                    }
                }
            };

            SkillStatusRow {
                command_name: skill.command_name,
                version: skill.version,
                status,
                canonical_path: canonical_file,
                claude_linked,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn install_auto_update_respects_user_customizations_and_uninstalls_cleanly() {
        let ws = tempfile::tempdir().unwrap();

        // 1. Fresh install creates .agents/skills/pp-learn/SKILL.md + .claude/skills/pp-learn link
        let installed = install_skills(ws.path(), true, false).unwrap();
        assert_eq!(installed.len(), 1);
        assert_eq!(installed[0].action, SkillAction::Installed);
        assert!(canonical_skill_file(ws.path(), "pp-learn").is_file());
        assert!(fs::symlink_metadata(claude_skill_dir(ws.path(), "pp-learn")).is_ok());

        // 2. Simulate an older upstream version on disk matching the lockfile -> auto-updates!
        let old_content = "# old upstream pp:learn";
        fs::write(canonical_skill_file(ws.path(), "pp-learn"), old_content).unwrap();
        let mut lock = load_lock(ws.path()).unwrap();
        lock.skills.get_mut("pp-learn").unwrap().hash = fnv1a64_hex(old_content.as_bytes());
        save_lock(ws.path(), &lock).unwrap();

        let updated = auto_update_if_enabled(ws.path(), false).unwrap();
        assert_eq!(updated[0].action, SkillAction::Updated);
        assert_eq!(
            fs::read_to_string(canonical_skill_file(ws.path(), "pp-learn")).unwrap(),
            BUILTIN_SKILLS[0].content
        );

        // 3. Simulate a user customization on disk (hash != lockfile) -> skipped without --force!
        fs::write(
            canonical_skill_file(ws.path(), "pp-learn"),
            "# my custom pp:learn",
        )
        .unwrap();
        // Also change lockfile hash to pretend a new upstream version arrived
        let mut lock = load_lock(ws.path()).unwrap();
        lock.skills.get_mut("pp-learn").unwrap().hash = "0000000000000000".into();
        save_lock(ws.path(), &lock).unwrap();

        let skipped = auto_update_if_enabled(ws.path(), false).unwrap();
        assert_eq!(skipped[0].action, SkillAction::SkippedCustomized);
        assert_eq!(
            fs::read_to_string(canonical_skill_file(ws.path(), "pp-learn")).unwrap(),
            "# my custom pp:learn"
        );

        // 4. With --force, overwrites cleanly
        let forced = auto_update_if_enabled(ws.path(), true).unwrap();
        assert_eq!(forced[0].action, SkillAction::Updated);

        // 5. Uninstall removes only managed skills & lockfile
        fs::create_dir_all(ws.path().join(".agents/skills/user-custom")).unwrap();
        fs::write(
            ws.path().join(".agents/skills/user-custom/SKILL.md"),
            "# keep me",
        )
        .unwrap();
        let removed = uninstall_skills(ws.path()).unwrap();
        assert_eq!(removed[0].action, SkillAction::Removed);
        assert!(!canonical_skill_file(ws.path(), "pp-learn").exists());
        assert!(ws.path().join(".agents/skills/user-custom/SKILL.md").is_file());
    }
}
