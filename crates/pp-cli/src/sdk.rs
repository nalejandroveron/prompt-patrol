use anyhow::{Context, Result};
use std::collections::hash_map::DefaultHasher;
use std::fs;
use std::hash::{Hash, Hasher};
use std::path::PathBuf;

/// Embedded TypeScript SDK sources compiled straight from `packages/prompt-patrol`
/// (copied via `build.rs` so both workspace builds and standalone `.crate` builds work).
const SDK_INDEX_TS: &str = include_str!(concat!(env!("OUT_DIR"), "/embedded/sdk-index.ts"));
const SDK_TYPES_TS: &str = include_str!(concat!(env!("OUT_DIR"), "/embedded/sdk-types.ts"));
const SDK_PACKAGE_JSON: &str = r#"{
  "name": "prompt-patrol",
  "type": "module",
  "exports": {
    ".": "./index.ts"
  }
}
"#;

/// Embedded Python SDK compiled straight from `packages/prompt-patrol-py`
/// so `prompt-patrol.config.py` works in any Python repo with zero `pip install`.
const SDK_PYTHON_PY: &str = include_str!(concat!(env!("OUT_DIR"), "/embedded/sdk-python.py"));

#[derive(Debug, Clone)]
pub struct MaterializedSdk {
    /// Directory containing `prompt-patrol/` (used as fallback `NODE_PATH` for Bun).
    pub node_path_dir: PathBuf,
    /// Direct path to `prompt-patrol/index.ts` (used by Node `module.registerHooks`).
    pub entry_file: PathBuf,
    pub fingerprint: String,
}

#[derive(Debug, Clone)]
pub struct MaterializedPythonSdk {
    /// Directory containing `prompt_patrol.py` (appended to `PYTHONPATH`).
    pub python_path_dir: PathBuf,
    /// Direct path to `prompt_patrol.py`.
    pub entry_file: PathBuf,
    pub fingerprint: String,
}

fn sdk_fingerprint() -> String {
    let mut hasher = DefaultHasher::new();
    env!("CARGO_PKG_VERSION").hash(&mut hasher);
    SDK_INDEX_TS.hash(&mut hasher);
    SDK_TYPES_TS.hash(&mut hasher);
    format!("v{}-{:016x}", env!("CARGO_PKG_VERSION"), hasher.finish())
}

fn python_sdk_fingerprint() -> String {
    let mut hasher = DefaultHasher::new();
    env!("CARGO_PKG_VERSION").hash(&mut hasher);
    SDK_PYTHON_PY.hash(&mut hasher);
    format!("py-v{}-{:016x}", env!("CARGO_PKG_VERSION"), hasher.finish())
}

fn sdk_base_dir() -> PathBuf {
    if let Ok(override_dir) = std::env::var("PROMPT_PATROL_SDK_DIR") {
        if !override_dir.trim().is_empty() {
            return PathBuf::from(override_dir);
        }
    }
    if let Some(cache) = dirs::cache_dir() {
        return cache.join("prompt-patrol").join("sdk");
    }
    if let Some(home) = dirs::home_dir() {
        return home.join(".prompt-patrol").join("sdk");
    }
    std::env::temp_dir().join("prompt-patrol-sdk")
}

/// Ensure the embedded TypeScript SDK files exist on disk under:
///   `<sdk_base>/<fingerprint>/prompt-patrol/{package.json,index.ts,types.ts}`
pub fn ensure_materialized_sdk() -> Result<MaterializedSdk> {
    let fingerprint = sdk_fingerprint();
    let node_path_dir = sdk_base_dir().join(&fingerprint);
    let pkg_dir = node_path_dir.join("prompt-patrol");
    let entry_file = pkg_dir.join("index.ts");
    let types_file = pkg_dir.join("types.ts");
    let pkg_file = pkg_dir.join("package.json");

    if entry_file.is_file() && types_file.is_file() && pkg_file.is_file() {
        return Ok(MaterializedSdk {
            node_path_dir,
            entry_file,
            fingerprint,
        });
    }

    fs::create_dir_all(&pkg_dir)
        .with_context(|| format!("failed to create embedded SDK dir {}", pkg_dir.display()))?;

    write_atomic(&types_file, SDK_TYPES_TS)?;
    write_atomic(&entry_file, SDK_INDEX_TS)?;
    write_atomic(&pkg_file, SDK_PACKAGE_JSON)?;

    Ok(MaterializedSdk {
        node_path_dir,
        entry_file,
        fingerprint,
    })
}

/// Ensure the embedded Python SDK exists on disk under:
///   `<sdk_base>/<py-fingerprint>/prompt_patrol.py`
pub fn ensure_materialized_python_sdk() -> Result<MaterializedPythonSdk> {
    let fingerprint = python_sdk_fingerprint();
    let python_path_dir = sdk_base_dir().join(&fingerprint);
    let entry_file = python_path_dir.join("prompt_patrol.py");

    if entry_file.is_file() {
        return Ok(MaterializedPythonSdk {
            python_path_dir,
            entry_file,
            fingerprint,
        });
    }

    fs::create_dir_all(&python_path_dir).with_context(|| {
        format!(
            "failed to create embedded Python SDK dir {}",
            python_path_dir.display()
        )
    })?;

    write_atomic(&entry_file, SDK_PYTHON_PY)?;

    Ok(MaterializedPythonSdk {
        python_path_dir,
        entry_file,
        fingerprint,
    })
}

fn write_atomic(path: &PathBuf, content: &str) -> Result<()> {
    let tmp = path.with_extension(format!("tmp.{}", std::process::id()));
    fs::write(&tmp, content)
        .with_context(|| format!("failed to write temporary SDK file {}", tmp.display()))?;
    fs::rename(&tmp, path).with_context(|| format!("failed to place SDK file {}", path.display()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;

    #[test]
    fn crate_assets_match_workspace_sources() {
        let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let Some(workspace_root) = manifest_dir.parent().and_then(|p| p.parent()) else {
            return;
        };
        if !workspace_root.join("Cargo.toml").is_file() {
            return;
        }

        let pairs = [
            ("packages/prompt-patrol/src/index.ts", "assets/sdk-index.ts"),
            ("packages/prompt-patrol/src/types.ts", "assets/sdk-types.ts"),
            (
                "packages/prompt-patrol-py/prompt_patrol/__init__.py",
                "assets/sdk-python.py",
            ),
            ("skills/pp-learn/SKILL.md", "assets/pp-learn.SKILL.md"),
        ];

        for (ws_rel, asset_rel) in pairs {
            let ws_path = workspace_root.join(ws_rel);
            let asset_path = manifest_dir.join(asset_rel);
            let ws_bytes = fs::read(&ws_path)
                .unwrap_or_else(|e| panic!("failed to read {}: {e}", ws_path.display()));
            let asset_bytes = fs::read(&asset_path).unwrap_or_else(|e| {
                panic!(
                    "missing crate asset {} ({e}). Run `node scripts/release/sync-crate-assets.mjs`.",
                    asset_path.display()
                )
            });
            assert_eq!(
                ws_bytes, asset_bytes,
                "crate asset `{asset_rel}` is out of sync with `{ws_rel}`. Run `node scripts/release/sync-crate-assets.mjs`."
            );
        }
    }
}
