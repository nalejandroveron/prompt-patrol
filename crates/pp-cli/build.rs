use std::env;
use std::fs;
use std::path::{Path, PathBuf};

/// Embedded assets packaged into the `prompt-patrol` binary.
///
/// Inside a workspace checkout we read directly from the canonical files so local
/// development never goes stale. When compiled from a standalone `.crate` tarball
/// (e.g. via `cargo install prompt-patrol` from crates.io), we fall back to the
/// synced copies under `crates/pp-cli/assets/`.
const ASSETS: &[(&str, &str, &str)] = &[
    (
        "sdk-index.ts",
        "../../packages/prompt-patrol/src/index.ts",
        "assets/sdk-index.ts",
    ),
    (
        "sdk-types.ts",
        "../../packages/prompt-patrol/src/types.ts",
        "assets/sdk-types.ts",
    ),
    (
        "sdk-python.py",
        "../../packages/prompt-patrol-py/prompt_patrol/__init__.py",
        "assets/sdk-python.py",
    ),
    (
        "pp-learn.SKILL.md",
        "../../skills/pp-learn/SKILL.md",
        "assets/pp-learn.SKILL.md",
    ),
];

fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));
    let embedded_dir = out_dir.join("embedded");
    fs::create_dir_all(&embedded_dir).expect("create OUT_DIR/embedded");

    for (out_name, workspace_rel, crate_rel) in ASSETS {
        let workspace_path = manifest_dir.join(workspace_rel);
        let crate_path = manifest_dir.join(crate_rel);

        let src_path = if workspace_path.is_file() {
            emit_rerun(&workspace_path);
            workspace_path
        } else if crate_path.is_file() {
            emit_rerun(&crate_path);
            crate_path
        } else {
            panic!(
                "Missing embedded asset `{out_name}` (checked {} and {}). Run `node scripts/release/sync-crate-assets.mjs`.",
                workspace_path.display(),
                crate_path.display()
            );
        };

        let contents = fs::read(&src_path)
            .unwrap_or_else(|e| panic!("failed to read {}: {e}", src_path.display()));
        let dest = embedded_dir.join(out_name);
        fs::write(&dest, contents)
            .unwrap_or_else(|e| panic!("failed to write {}: {e}", dest.display()));
    }
}

fn emit_rerun(path: &Path) {
    println!("cargo:rerun-if-changed={}", path.display());
}
