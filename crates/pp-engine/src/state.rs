use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct SessionState {
    pub stop_retries: u32,
}

fn state_file_path(root: &Path, session_id: &str) -> PathBuf {
    let safe_id: String = session_id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let filename = if safe_id.is_empty() {
        "default.json".to_string()
    } else {
        format!("{safe_id}.json")
    };
    root.join(".prompt-patrol").join("state").join(filename)
}

pub fn load_state(root: &Path, session_id: &str) -> SessionState {
    let path = state_file_path(root, session_id);
    fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save_state(root: &Path, session_id: &str, state: &SessionState) {
    let path = state_file_path(root, session_id);
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string_pretty(state) {
        let _ = fs::write(path, json);
    }
}
