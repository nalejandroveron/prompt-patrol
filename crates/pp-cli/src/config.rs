use crate::sdk;
use anyhow::{Context, Result, anyhow, bail};
use pp_ir::{PolicyIr, SCHEMA_FILE_NAME, policy_ir_schema_json};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const CONFIG_CANDIDATES: &[&str] = &[
    "prompt-patrol.config.ts",
    "prompt-patrol.config.mts",
    "prompt-patrol.config.mjs",
    "prompt-patrol.config.js",
    "prompt-patrol.config.py",
    "prompt-patrol.config.toml",
    "prompt-patrol.config.yaml",
    "prompt-patrol.config.yml",
    "prompt-patrol.config.json",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfigFormat {
    TypeScript,
    Python,
    Toml,
    Json,
    Yaml,
}

impl ConfigFormat {
    pub fn from_path(path: &Path) -> Result<Self> {
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase());
        match ext.as_deref() {
            Some("ts" | "mts" | "mjs" | "js") => Ok(Self::TypeScript),
            Some("py") => Ok(Self::Python),
            Some("toml") => Ok(Self::Toml),
            Some("json") => Ok(Self::Json),
            Some("yaml" | "yml") => Ok(Self::Yaml),
            other => bail!(
                "unsupported config extension {:?} for {} (expected .ts, .mts, .mjs, .js, .py, .toml, .json, .yaml, or .yml)",
                other.unwrap_or(""),
                path.display()
            ),
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::TypeScript => "ts/js",
            Self::Python => "python",
            Self::Toml => "toml",
            Self::Json => "json",
            Self::Yaml => "yaml",
        }
    }
}

#[derive(Debug, Clone)]
pub struct DiscoveredConfig {
    pub project_root: PathBuf,
    pub config_path: Option<PathBuf>,
    pub ir_path: PathBuf,
}

/// Build a `DiscoveredConfig` from an explicit `--config` path (TS/JS, JSON, YAML, or precompiled `policy.ir.json`).
pub fn from_explicit_path(path: &Path, fallback_root: &Path) -> Result<DiscoveredConfig> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| fallback_root.to_path_buf());

    let is_ir_file = path.file_name().and_then(|n| n.to_str()) == Some("policy.ir.json");
    if is_ir_file {
        // If located at `<root>/.prompt-patrol/policy.ir.json`, treat `<root>` as project_root.
        let project_root = if parent.file_name().and_then(|n| n.to_str()) == Some(".prompt-patrol")
        {
            parent
                .parent()
                .map(PathBuf::from)
                .unwrap_or_else(|| parent.clone())
        } else {
            parent
        };
        return Ok(DiscoveredConfig {
            project_root,
            config_path: None,
            ir_path: path.to_path_buf(),
        });
    }

    // Validate extension up front for a clear error message.
    let _ = ConfigFormat::from_path(path)?;

    Ok(DiscoveredConfig {
        project_root: parent.clone(),
        config_path: Some(path.to_path_buf()),
        ir_path: parent.join(".prompt-patrol").join("policy.ir.json"),
    })
}

pub const RUNTIME_GITIGNORE_CONTENT: &str = "\
# Managed by prompt-patrol — regenerated automatically on demand
policy.ir.json
state/
audit.jsonl
";

/// Create `.prompt-patrol/.gitignore` (if missing) so compiled IR caches,
/// runtime state, and audit logs stay untracked without touching the repo's root `.gitignore`.
/// Never overwrites an existing `.prompt-patrol/.gitignore` so user customizations are preserved.
pub fn ensure_runtime_gitignore(dir: &Path) -> Result<()> {
    if dir.file_name().and_then(|n| n.to_str()) != Some(".prompt-patrol") {
        return Ok(());
    }
    fs::create_dir_all(dir)?;
    let gitignore_path = dir.join(".gitignore");
    if !gitignore_path.exists() {
        fs::write(&gitignore_path, RUNTIME_GITIGNORE_CONTENT)?;
    }
    Ok(())
}

/// Write `.prompt-patrol/policy.ir.schema.json` alongside the target IR file (if missing or out of date).
pub fn write_schema_beside_ir(ir_path: &Path) -> Result<PathBuf> {
    let dir = ir_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(dir)?;
    ensure_runtime_gitignore(dir)?;
    let schema_path = dir.join(SCHEMA_FILE_NAME);
    let schema_json = policy_ir_schema_json();
    let needs_write = match fs::read_to_string(&schema_path) {
        Ok(existing) => existing != schema_json,
        Err(_) => true,
    };
    if needs_write {
        fs::write(&schema_path, schema_json)?;
    }
    Ok(schema_path)
}

/// Walk upward from `start_dir` (within the workspace) looking for a prompt-patrol config or precompiled IR.
pub fn discover_config(start_dir: &Path) -> Option<DiscoveredConfig> {
    let mut cur = Some(start_dir);
    while let Some(dir) = cur {
        for name in CONFIG_CANDIDATES {
            let candidate = dir.join(name);
            if candidate.is_file() {
                return Some(DiscoveredConfig {
                    project_root: dir.to_path_buf(),
                    config_path: Some(candidate),
                    ir_path: dir.join(".prompt-patrol").join("policy.ir.json"),
                });
            }
        }
        let ir_only = dir.join(".prompt-patrol").join("policy.ir.json");
        if ir_only.is_file() {
            return Some(DiscoveredConfig {
                project_root: dir.to_path_buf(),
                config_path: None,
                ir_path: ir_only,
            });
        }
        // Stop walking upward once we reach the repository root (.git) so workspace policies never leak across repos.
        if dir.join(".git").exists() {
            break;
        }
        cur = dir.parent();
    }

    None
}

pub fn is_ir_stale(cfg: &DiscoveredConfig) -> bool {
    if !cfg.ir_path.is_file() {
        return true;
    }
    let Some(ref src) = cfg.config_path else {
        return false;
    };
    let Ok(src_meta) = fs::metadata(src) else {
        return false;
    };
    let Ok(ir_meta) = fs::metadata(&cfg.ir_path) else {
        return true;
    };
    match (src_meta.modified(), ir_meta.modified()) {
        (Ok(src_t), Ok(ir_t)) => src_t > ir_t,
        _ => true,
    }
}

const BUN_RUNNER: &str = r#"
import { pathToFileURL } from "node:url";

const target = process.argv[1];
const mod = await import(pathToFileURL(target).href);
const policy = mod?.default ?? mod;
if (!policy || typeof policy !== "object") {
  console.error("Config file must export a default policy created with rules(...)");
  process.exit(1);
}
process.stdout.write(JSON.stringify(policy, null, 2));
"#;

const NODE_RUNNER: &str = r#"
import * as nodeModule from "node:module";
import { pathToFileURL } from "node:url";

const target = process.argv[1];
const sdkEntry = process.argv[2];
const sdkUrl = pathToFileURL(sdkEntry).href;

if (typeof nodeModule.registerHooks === "function") {
  nodeModule.registerHooks({
    resolve(specifier, context, nextResolve) {
      if (specifier === "prompt-patrol") {
        try {
          return nextResolve(specifier, context);
        } catch {
          return { url: sdkUrl, shortCircuit: true };
        }
      }
      return nextResolve(specifier, context);
    },
  });
} else if (typeof nodeModule.register === "function") {
  const loaderSrc = `export async function resolve(specifier, context, nextResolve) {
    if (specifier === "prompt-patrol") {
      try { return await nextResolve(specifier, context); }
      catch { return { url: ${JSON.stringify(sdkUrl)}, shortCircuit: true }; }
    }
    return nextResolve(specifier, context);
  }`;
  nodeModule.register("data:text/javascript," + encodeURIComponent(loaderSrc));
}

const mod = await import(pathToFileURL(target).href);
const policy = mod?.default ?? mod;
if (!policy || typeof policy !== "object") {
  console.error("Config file must export a default policy created with rules(...)");
  process.exit(1);
}
process.stdout.write(JSON.stringify(policy, null, 2));
"#;

/// Locate `bun` or `node` even when invoked by a GUI/IDE agent with a minimal PATH
/// (e.g. `/usr/bin:/bin`) that excludes `~/.bun/bin`, `~/.nvm`, Homebrew, or Volta.
pub fn resolve_runtime_bin(name: &str) -> Option<PathBuf> {
    // 1. Check current PATH first
    if let Ok(path_env) = std::env::var("PATH") {
        for dir in std::env::split_paths(&path_env) {
            let candidate = dir.join(name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }

    // 2. Fallback to well-known macOS/Linux installation paths
    let mut fallbacks: Vec<PathBuf> = Vec::new();
    if let Some(home) = dirs::home_dir() {
        match name {
            "bun" => {
                fallbacks.push(home.join(".bun/bin/bun"));
            }
            "node" => {
                fallbacks.push(home.join(".volta/bin/node"));
                fallbacks.push(home.join(".asdf/shims/node"));
                fallbacks.push(home.join(".fnm/current/bin/node"));
                // Pick the highest versioned node under ~/.nvm/versions/node/*/bin/node
                let nvm_dir = home.join(".nvm/versions/node");
                if let Ok(entries) = fs::read_dir(&nvm_dir) {
                    let mut versions: Vec<PathBuf> = entries
                        .flatten()
                        .map(|e| e.path().join("bin/node"))
                        .filter(|p| p.is_file())
                        .collect();
                    versions.sort();
                    if let Some(latest) = versions.pop() {
                        fallbacks.push(latest);
                    }
                }
            }
            "python3" | "python" => {
                fallbacks.push(home.join(format!(".pyenv/shims/{name}")));
                fallbacks.push(home.join(format!(".local/bin/{name}")));
            }
            _ => {}
        }
    }
    fallbacks.push(PathBuf::from(format!("/opt/homebrew/bin/{name}")));
    fallbacks.push(PathBuf::from(format!("/usr/local/bin/{name}")));
    fallbacks.push(PathBuf::from(format!("/usr/bin/{name}")));

    fallbacks.into_iter().find(|p| p.is_file())
}

pub fn detect_available_python_runtime() -> Option<String> {
    for bin in ["python3", "python"] {
        if let Some(path) = resolve_runtime_bin(bin) {
            if let Ok(out) = Command::new(&path).arg("--version").output() {
                if out.status.success() {
                    let ver = String::from_utf8_lossy(&out.stdout).trim().to_string();
                    let ver = if ver.is_empty() {
                        String::from_utf8_lossy(&out.stderr).trim().to_string()
                    } else {
                        ver
                    };
                    return Some(format!("{ver} [{}]", path.display()));
                }
            }
        }
    }
    None
}

pub fn detect_available_runtimes() -> Vec<String> {
    let mut found = Vec::new();
    for bin in ["bun", "node"] {
        if let Some(path) = resolve_runtime_bin(bin) {
            if let Ok(out) = Command::new(&path).arg("--version").output() {
                if out.status.success() {
                    let ver = String::from_utf8_lossy(&out.stdout).trim().to_string();
                    found.push(format!("{bin} ({ver}) [{}]", path.display()));
                }
            }
        }
    }
    found
}

/// Compile a TS/JS `prompt-patrol.config.ts` into `.prompt-patrol/policy.ir.json` using Bun or Node.
/// Automatically falls back to the embedded `prompt-patrol` SDK so configs compile cleanly
/// in non-JS workspaces with zero `node_modules` installed.
pub fn compile_ts_config(config_path: &Path, ir_path: &Path) -> Result<PolicyIr> {
    let abs_config = fs::canonicalize(config_path)
        .with_context(|| format!("failed to resolve config path {}", config_path.display()))?;
    let embedded = sdk::ensure_materialized_sdk()?;

    let mut errors = Vec::new();
    let config_dir = abs_config.parent().unwrap_or_else(|| Path::new("."));

    let preferred = std::env::var("PROMPT_PATROL_RUNTIME")
        .ok()
        .map(|s| s.trim().to_ascii_lowercase());

    let mut runtimes: Vec<&str> = match preferred.as_deref() {
        Some("bun") => vec!["bun"],
        Some("node") => vec!["node"],
        _ => vec!["bun", "node"],
    };
    runtimes.dedup();

    let mut compiled_json: Option<String> = None;

    for runtime in runtimes {
        let Some(runtime_path) = resolve_runtime_bin(runtime) else {
            errors.push(format!("{runtime}: binary not found in PATH or standard install dirs"));
            continue;
        };
        let mut cmd = Command::new(&runtime_path);
        match runtime {
            "bun" => {
                cmd.args(["--install=disable", "--eval", BUN_RUNNER, "--"])
                    .arg(&abs_config);
                let mut paths = vec![];
                if let Ok(existing) = std::env::var("NODE_PATH") {
                    if !existing.is_empty() {
                        paths.extend(std::env::split_paths(&existing));
                    }
                }
                paths.push(embedded.node_path_dir.clone());
                if let Ok(joined) = std::env::join_paths(paths) {
                    cmd.env("NODE_PATH", joined);
                }
            }
            "node" => {
                cmd.args([
                    "--input-type=module",
                    "--no-warnings",
                    "-e",
                    NODE_RUNNER,
                    "--",
                ])
                .arg(&abs_config)
                .arg(&embedded.entry_file);
            }
            _ => continue,
        }
        cmd.current_dir(config_dir);

        match cmd.output() {
            Ok(out) if out.status.success() => {
                let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
                if !stdout.is_empty() {
                    compiled_json = Some(stdout);
                    break;
                }
                errors.push(format!("{runtime}: produced empty output"));
            }
            Ok(out) => {
                let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
                errors.push(format!(
                    "{runtime} exited {}: {}",
                    out.status.code().unwrap_or(-1),
                    stderr
                ));
            }
            Err(e) => {
                errors.push(format!("{runtime}: {e}"));
            }
        }
    }

    let json_text = compiled_json.ok_or_else(|| {
        anyhow!(
            "failed to compile {} with bun or node:\n  - {}",
            abs_config.display(),
            errors.join("\n  - ")
        )
    })?;

    let mut ir: PolicyIr = serde_json::from_str(&json_text).with_context(|| {
        format!(
            "compiled output from {} is not valid PolicyIr",
            abs_config.display()
        )
    })?;
    ir.validate()
        .map_err(|e| anyhow!("invalid policy IR: {e}"))?;

    write_ir_cache(&mut ir, ir_path)?;

    Ok(ir)
}

const PYTHON_RUNNER: &str = r#"
import importlib.util
import json
import sys

target = sys.argv[1]
spec = importlib.util.spec_from_file_location("prompt_patrol_user_config", target)
if spec is None or spec.loader is None:
    sys.stderr.write(f"Failed to load Python config from {target}\n")
    sys.exit(1)
mod = importlib.util.module_from_spec(spec)
spec.loader.exec_module(mod)

policy = None
for attr in ("policy", "config", "default"):
    if hasattr(mod, attr):
        policy = getattr(mod, attr)
        break

if callable(policy):
    policy = policy()

if not isinstance(policy, dict):
    sys.stderr.write("Python config must define `policy = rules(...)` (or `config` / `default`)\n")
    sys.exit(1)

sys.stdout.write(json.dumps(policy, indent=2))
"#;

/// Compile a Python `prompt-patrol.config.py` into `.prompt-patrol/policy.ir.json`
/// using `python3` / `python` with the embedded `prompt_patrol.py` SDK appended to `PYTHONPATH`.
pub fn compile_python_config(config_path: &Path, ir_path: &Path) -> Result<PolicyIr> {
    let abs_config = fs::canonicalize(config_path)
        .with_context(|| format!("failed to resolve config path {}", config_path.display()))?;
    let embedded = sdk::ensure_materialized_python_sdk()?;
    let config_dir = abs_config.parent().unwrap_or_else(|| Path::new("."));

    let mut errors = Vec::new();
    let mut compiled_json: Option<String> = None;

    for runtime in ["python3", "python"] {
        let Some(runtime_path) = resolve_runtime_bin(runtime) else {
            errors.push(format!(
                "{runtime}: binary not found in PATH or standard install dirs"
            ));
            continue;
        };

        let mut cmd = Command::new(&runtime_path);
        cmd.args(["-B", "-c", PYTHON_RUNNER])
            .arg(&abs_config)
            .current_dir(config_dir);

        // Append embedded SDK dir to PYTHONPATH so local packages win if installed.
        let mut py_paths = Vec::new();
        if let Ok(existing) = std::env::var("PYTHONPATH") {
            if !existing.is_empty() {
                py_paths.extend(std::env::split_paths(&existing));
            }
        }
        py_paths.push(embedded.python_path_dir.clone());
        if let Ok(joined) = std::env::join_paths(py_paths) {
            cmd.env("PYTHONPATH", joined);
        }

        match cmd.output() {
            Ok(out) if out.status.success() => {
                let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
                if !stdout.is_empty() {
                    compiled_json = Some(stdout);
                    break;
                }
                errors.push(format!("{runtime}: produced empty output"));
            }
            Ok(out) => {
                let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
                errors.push(format!(
                    "{runtime} exited {}: {}",
                    out.status.code().unwrap_or(-1),
                    stderr
                ));
            }
            Err(e) => {
                errors.push(format!("{runtime}: {e}"));
            }
        }
    }

    let json_text = compiled_json.ok_or_else(|| {
        anyhow!(
            "failed to compile {} with python3 or python:\n  - {}",
            abs_config.display(),
            errors.join("\n  - ")
        )
    })?;

    let mut ir: PolicyIr = serde_json::from_str(&json_text).with_context(|| {
        format!(
            "compiled output from {} is not valid PolicyIr",
            abs_config.display()
        )
    })?;
    ir.validate()
        .map_err(|e| anyhow!("invalid policy IR: {e}"))?;

    write_ir_cache(&mut ir, ir_path)?;
    Ok(ir)
}

/// Parse a native JSON, YAML, or TOML policy config directly in Rust (no JS/Python runtime required).
pub fn compile_data_config(
    config_path: &Path,
    format: ConfigFormat,
    ir_path: &Path,
) -> Result<PolicyIr> {
    let raw = fs::read_to_string(config_path)
        .with_context(|| format!("failed to read {}", config_path.display()))?;
    let mut ir: PolicyIr = match format {
        ConfigFormat::Json => serde_json::from_str(&raw)
            .with_context(|| format!("invalid JSON policy in {}", config_path.display()))?,
        ConfigFormat::Yaml => serde_yaml_ng::from_str(&raw)
            .with_context(|| format!("invalid YAML policy in {}", config_path.display()))?,
        ConfigFormat::Toml => toml::from_str(&raw)
            .with_context(|| format!("invalid TOML policy in {}", config_path.display()))?,
        ConfigFormat::TypeScript | ConfigFormat::Python => {
            unreachable!("compile_data_config called with scripted format")
        }
    };
    ir.validate()
        .map_err(|e| anyhow!("invalid policy IR in {}: {e}", config_path.display()))?;

    write_ir_cache(&mut ir, ir_path)?;
    Ok(ir)
}

/// Compile or parse any supported config file (`.ts`/`.js`, `.py`, `.toml`, `.json`, `.yaml`/`.yml`) into the IR cache.
pub fn sync_config(config_path: &Path, ir_path: &Path) -> Result<PolicyIr> {
    match ConfigFormat::from_path(config_path)? {
        ConfigFormat::TypeScript => compile_ts_config(config_path, ir_path),
        ConfigFormat::Python => compile_python_config(config_path, ir_path),
        fmt @ (ConfigFormat::Json | ConfigFormat::Yaml | ConfigFormat::Toml) => {
            compile_data_config(config_path, fmt, ir_path)
        }
    }
}

fn write_ir_cache(ir: &mut PolicyIr, ir_path: &Path) -> Result<()> {
    if let Some(parent) = ir_path.parent() {
        fs::create_dir_all(parent)?;
    }
    let _ = write_schema_beside_ir(ir_path)?;
    ir.schema = Some(format!("./{SCHEMA_FILE_NAME}"));
    fs::write(ir_path, format!("{}\n", serde_json::to_string_pretty(ir)?))?;
    Ok(())
}

pub fn load_or_compile_policy(cfg: &DiscoveredConfig) -> Result<PolicyIr> {
    if !is_ir_stale(cfg) {
        let raw = fs::read_to_string(&cfg.ir_path)
            .with_context(|| format!("failed to read {}", cfg.ir_path.display()))?;
        let ir: PolicyIr = serde_json::from_str(&raw)
            .with_context(|| format!("invalid IR JSON in {}", cfg.ir_path.display()))?;
        ir.validate()
            .map_err(|e| anyhow!("invalid policy IR: {e}"))?;
        return Ok(ir);
    }

    match &cfg.config_path {
        Some(src) => sync_config(src, &cfg.ir_path),
        None => bail!("policy IR not found at {}", cfg.ir_path.display()),
    }
}
