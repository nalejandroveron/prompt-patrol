use serde_json::Value;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

fn bin_path() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_prompt-patrol"))
}

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf()
}

fn run_hook(agent: &str, phase_flag: &str, config: &PathBuf, stdin_json: &str) -> Value {
    let mut child = Command::new(bin_path())
        .args(["--agent", agent, phase_flag, "--config"])
        .arg(config)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn prompt-patrol");

    child
        .stdin
        .take()
        .unwrap()
        .write_all(stdin_json.as_bytes())
        .unwrap();

    let out = child.wait_with_output().unwrap();
    assert!(
        out.status.success(),
        "hook exited non-zero: stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    serde_json::from_str(stdout.trim())
        .unwrap_or_else(|e| panic!("invalid JSON stdout `{stdout}`: {e}"))
}

#[test]
fn compiles_example_config_and_enforces_rules_across_all_four_agents() {
    let root = repo_root();
    let example_cfg = root.join("examples").join("prompt-patrol.config.ts");

    // 1. Sync example TS config -> IR
    let sync = Command::new(bin_path())
        .args(["sync", "--config"])
        .arg(&example_cfg)
        .current_dir(&root)
        .output()
        .unwrap();
    assert!(
        sync.status.success(),
        "sync failed:\nstdout={}\nstderr={}",
        String::from_utf8_lossy(&sync.stdout),
        String::from_utf8_lossy(&sync.stderr)
    );

    // 2. Claude Code: deny destructive rm -rf
    let resp = run_hook(
        "claude",
        "--before-tool",
        &example_cfg,
        r#"{"session_id":"s1","cwd":"/tmp","tool_name":"Bash","tool_input":{"command":"rm -rf /"}}"#,
    );
    assert_eq!(resp["hookSpecificOutput"]["permissionDecision"], "deny");

    // 3. Antigravity: rewrite `npm install zod` -> `pnpm install zod` via camelCase `overwrite`
    let resp = run_hook(
        "antigravity",
        "--before-tool",
        &example_cfg,
        r#"{"conversationId":"c1","cwd":"/tmp","toolCall":{"id":"t1","name":"run_command","args":{"CommandLine":"npm install zod"}}}"#,
    );
    assert_eq!(resp["decision"], "allow");
    assert_eq!(resp["overwrite"]["CommandLine"], "pnpm install zod");

    // 4. Codex: block `.env` edit inside multi-file `apply_patch`
    let resp = run_hook(
        "codex",
        "--before-tool",
        &example_cfg,
        r#"{"session_id":"s2","cwd":"/tmp","tool_name":"apply_patch","tool_input":{"input":"*** Begin Patch\n*** Update File: src/app.ts\n*** Update File: .env.local\n*** End Patch"}}"#,
    );
    assert_eq!(resp["hookSpecificOutput"]["permissionDecision"], "deny");

    // 5. Codex: `not(IfAgent('codex'))` escape hatch allows `src/generated/types.ts`
    //    while Claude is denied on the exact same file!
    let claude_gen = run_hook(
        "claude",
        "--before-tool",
        &example_cfg,
        r#"{"session_id":"s3","cwd":"/tmp","tool_name":"Write","tool_input":{"file_path":"src/generated/types.ts","content":"export {}"}}"#,
    );
    assert_eq!(
        claude_gen["hookSpecificOutput"]["permissionDecision"],
        "deny"
    );

    // 6. Codex: Actions.Ask degrades cleanly to deny (fail-closed)
    let codex_ask = run_hook(
        "codex",
        "--before-tool",
        &example_cfg,
        r#"{"session_id":"s4","cwd":"/tmp","tool_name":"Bash","tool_input":{"command":"prisma migrate deploy"}}"#,
    );
    assert_eq!(
        codex_ask["hookSpecificOutput"]["permissionDecision"],
        "deny"
    );

    // 7. OpenCode: warn on hardcoded secret in AfterTool
    let oc_after = run_hook(
        "opencode",
        "--after-tool",
        &example_cfg,
        concat!(r#"{"sessionId":"oc1","cwd":"/tmp","tool":"write","args":{"path":"src/foo.rs","content":"const key = 'AKIA"#, r#"1234567890ABCDEF';"}}"#),
    );
    let warnings = oc_after["warnings"].as_array().unwrap();
    assert!(
        warnings
            .iter()
            .any(|w| w.as_str().unwrap_or("").contains("hardcoded secret")),
        "expected secret warning, got: {warnings:?}"
    );

    // Cleanup generated test artifacts inside examples/.prompt-patrol
    let _ = std::fs::remove_dir_all(root.join("examples").join(".prompt-patrol"));
}

#[test]
fn installs_and_uninstalls_root_hooks_idempotently() {
    let dir = tempfile::tempdir().unwrap();

    let install = Command::new(bin_path())
        .args(["install", "--bin", "/usr/local/bin/prompt-patrol"])
        .current_dir(dir.path())
        .output()
        .unwrap();
    assert!(install.status.success());

    // Verify all 4 agent hook files exist
    assert!(dir.path().join(".claude/settings.json").is_file());
    assert!(dir.path().join(".codex/hooks.json").is_file());
    assert!(dir.path().join(".agents/hooks.json").is_file());
    assert!(
        dir.path()
            .join(".opencode/plugins/prompt-patrol.ts")
            .is_file()
    );

    // Verify Antigravity hooks include all 6 lifecycle phases
    let agy_json: Value = serde_json::from_str(
        &std::fs::read_to_string(dir.path().join(".agents/hooks.json")).unwrap(),
    )
    .unwrap();
    for event in [
        "SessionStart",
        "PreInvocation",
        "PreToolUse",
        "PostToolUse",
        "PostInvocation",
        "Stop",
    ] {
        assert!(
            agy_json["prompt-patrol"][event].is_array(),
            "missing Antigravity event {event}"
        );
    }

    // Installing a second time should be idempotent (no duplicate entries)
    let install2 = Command::new(bin_path())
        .args(["install", "--bin", "/usr/local/bin/prompt-patrol"])
        .current_dir(dir.path())
        .output()
        .unwrap();
    assert!(install2.status.success());

    let claude_json: Value = serde_json::from_str(
        &std::fs::read_to_string(dir.path().join(".claude/settings.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(
        claude_json["hooks"]["PreToolUse"].as_array().unwrap().len(),
        1
    );
    assert_eq!(
        claude_json["hooks"]["SessionStart"].as_array().unwrap().len(),
        1
    );
    assert_eq!(
        claude_json["hooks"]["UserPromptSubmit"]
            .as_array()
            .unwrap()
            .len(),
        1
    );

    // Uninstall removes cleanly
    let uninstall = Command::new(bin_path())
        .args(["uninstall"])
        .current_dir(dir.path())
        .output()
        .unwrap();
    assert!(uninstall.status.success());
    assert!(
        !dir.path()
            .join(".opencode/plugins/prompt-patrol.ts")
            .exists()
    );
}

#[test]
fn init_install_lifecycle_phases_and_audit_work_end_to_end() {
    let ws = tempfile::tempdir().unwrap();
    let sdk_cache = tempfile::tempdir().unwrap();

    // 1. `prompt-patrol init --install` scaffolds prompt-patrol.config.ts, installs hooks, and compiles IR
    let init_out = Command::new(bin_path())
        .args(["init", "--install"])
        .current_dir(ws.path())
        .env("PROMPT_PATROL_SDK_DIR", sdk_cache.path())
        .output()
        .unwrap();
    assert!(
        init_out.status.success(),
        "init --install failed:\nstdout={}\nstderr={}",
        String::from_utf8_lossy(&init_out.stdout),
        String::from_utf8_lossy(&init_out.stderr)
    );
    assert!(ws.path().join("prompt-patrol.config.ts").is_file());
    assert!(ws.path().join(".prompt-patrol/policy.ir.json").is_file());

    // 2. Test SessionStart on Antigravity (injectSteps) and Claude (additionalContext)
    let agy_session = {
        let mut child = Command::new(bin_path())
            .args(["--agent", "antigravity", "--session-start"])
            .current_dir(ws.path())
            .env("PROMPT_PATROL_SDK_DIR", sdk_cache.path())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let payload = serde_json::json!({
            "conversationId": "conv-1",
            "cwd": ws.path().to_string_lossy()
        });
        child
            .stdin
            .take()
            .unwrap()
            .write_all(payload.to_string().as_bytes())
            .unwrap();
        let out = child.wait_with_output().unwrap();
        assert!(out.status.success());
        serde_json::from_str::<Value>(String::from_utf8_lossy(&out.stdout).trim()).unwrap()
    };
    assert!(
        agy_session["injectSteps"][0]["systemMessage"]["systemMessage"]
            .as_str()
            .unwrap()
            .contains("prompt-patrol")
    );

    let claude_session = {
        let mut child = Command::new(bin_path())
            .args(["--agent", "claude", "--session-start"])
            .current_dir(ws.path())
            .env("PROMPT_PATROL_SDK_DIR", sdk_cache.path())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let payload = serde_json::json!({
            "session_id": "sess-1",
            "cwd": ws.path().to_string_lossy()
        });
        child
            .stdin
            .take()
            .unwrap()
            .write_all(payload.to_string().as_bytes())
            .unwrap();
        let out = child.wait_with_output().unwrap();
        assert!(out.status.success());
        serde_json::from_str::<Value>(String::from_utf8_lossy(&out.stdout).trim()).unwrap()
    };
    assert_eq!(
        claude_session["hookSpecificOutput"]["hookEventName"],
        "SessionStart"
    );

    // 3. Custom PreInvocation + PostInvocation rules
    let custom_cfg = r#"
import { rules, Rule, and, Always, IfPrompt, IfInvocation, Actions } from 'prompt-patrol';
export default rules({
  PreInvocation: [
    Rule({
      id: 'block-prod',
      criterion: IfPrompt(/drop\s+prod/i),
      action: Actions.Deny('Refusing production drop.'),
    }),
    Rule({
      id: 'first-turn-hint',
      criterion: IfInvocation({ firstOnly: true }),
      action: Actions.Inject('Check tests first.'),
    }),
  ],
  PostInvocation: [
    Rule({
      id: 'force-keep-going',
      criterion: Always(),
      action: Actions.Continue('Verify build output before stopping.'),
    }),
  ],
  AfterTool: [
    Rule({
      id: 'audit-all',
      criterion: Always(),
      action: Actions.Log('.prompt-patrol/audit.jsonl'),
    }),
  ],
});
"#;
    std::fs::write(ws.path().join("prompt-patrol.config.ts"), custom_cfg).unwrap();
    let sync = Command::new(bin_path())
        .args(["sync"])
        .current_dir(ws.path())
        .env("PROMPT_PATROL_SDK_DIR", sdk_cache.path())
        .output()
        .unwrap();
    assert!(sync.status.success());

    // PreInvocation block on Antigravity -> terminationBehavior = "terminate"
    let pre_block = {
        let mut child = Command::new(bin_path())
            .args(["--agent", "antigravity", "--pre-invocation"])
            .current_dir(ws.path())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let payload = serde_json::json!({
            "conversationId": "conv-2",
            "cwd": ws.path().to_string_lossy(),
            "invocationNum": 0,
            "lastUserInput": "Please DROP PROD database now"
        });
        child
            .stdin
            .take()
            .unwrap()
            .write_all(payload.to_string().as_bytes())
            .unwrap();
        let out = child.wait_with_output().unwrap();
        assert!(out.status.success());
        serde_json::from_str::<Value>(String::from_utf8_lossy(&out.stdout).trim()).unwrap()
    };
    assert_eq!(pre_block["terminationBehavior"], "terminate");
    assert_eq!(
        pre_block["injectSteps"][0]["errorMessage"]["userMessage"],
        "Refusing production drop."
    );

    // PreInvocation on invocationNum == 1 skips firstOnly rule (no injections)
    let pre_second = {
        let mut child = Command::new(bin_path())
            .args(["--agent", "antigravity", "--pre-invocation"])
            .current_dir(ws.path())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let payload = serde_json::json!({
            "conversationId": "conv-2",
            "cwd": ws.path().to_string_lossy(),
            "invocationNum": 1,
            "lastUserInput": "Fix unit test"
        });
        child
            .stdin
            .take()
            .unwrap()
            .write_all(payload.to_string().as_bytes())
            .unwrap();
        let out = child.wait_with_output().unwrap();
        assert!(out.status.success());
        serde_json::from_str::<Value>(String::from_utf8_lossy(&out.stdout).trim()).unwrap()
    };
    assert_eq!(pre_second["injectSteps"].as_array().unwrap().len(), 0);

    // PostInvocation on Antigravity -> terminationBehavior = "force_continue"
    let post_inv = {
        let mut child = Command::new(bin_path())
            .args(["--agent", "antigravity", "--post-invocation"])
            .current_dir(ws.path())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let payload = serde_json::json!({
            "conversationId": "conv-2",
            "cwd": ws.path().to_string_lossy(),
            "invocationNum": 0
        });
        child
            .stdin
            .take()
            .unwrap()
            .write_all(payload.to_string().as_bytes())
            .unwrap();
        let out = child.wait_with_output().unwrap();
        assert!(out.status.success());
        serde_json::from_str::<Value>(String::from_utf8_lossy(&out.stdout).trim()).unwrap()
    };
    assert_eq!(post_inv["terminationBehavior"], "force_continue");

    // 4. Write two real audit events via AfterTool, then filter with `prompt-patrol audit`
    for (agent, tool_json) in [
        (
            "claude",
            serde_json::json!({"session_id":"s1","cwd":ws.path().to_string_lossy(),"tool_name":"Bash","tool_input":{"command":"cargo test"}}),
        ),
        (
            "codex",
            serde_json::json!({"session_id":"s2","cwd":ws.path().to_string_lossy(),"tool_name":"Bash","tool_input":{"command":"git status"}}),
        ),
    ] {
        let mut child = Command::new(bin_path())
            .args(["--agent", agent, "--after-tool"])
            .current_dir(ws.path())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(tool_json.to_string().as_bytes())
            .unwrap();
        assert!(child.wait_with_output().unwrap().status.success());
    }

    let audit_filtered = Command::new(bin_path())
        .args(["audit", "--agent", "claude", "--grep", "cargo", "--json"])
        .current_dir(ws.path())
        .output()
        .unwrap();
    assert!(audit_filtered.status.success());
    let stdout = String::from_utf8_lossy(&audit_filtered.stdout);
    let lines: Vec<&str> = stdout.lines().filter(|l| !l.trim().is_empty()).collect();
    assert_eq!(lines.len(), 1);
    let entry: Value = serde_json::from_str(lines[0]).unwrap();
    assert_eq!(entry["agent"], "claude");
    assert_eq!(entry["command"], "cargo test");

    let audit_stats = Command::new(bin_path())
        .args(["audit", "--stats"])
        .current_dir(ws.path())
        .output()
        .unwrap();
    assert!(audit_stats.status.success());
    let stats_text = String::from_utf8_lossy(&audit_stats.stdout);
    assert!(stats_text.contains("Audit Summary (2 matching entries)"));
    assert!(stats_text.contains("claude"));
    assert!(stats_text.contains("codex"));
}

#[test]
fn compiles_config_zero_dep_without_node_modules_in_both_bun_and_node() {
    let root = repo_root();
    let example_src = std::fs::read_to_string(root.join("examples").join("prompt-patrol.config.ts")).unwrap();

    for runtime in ["bun", "node"] {
        // Brand-new temp dir with ZERO package.json and ZERO node_modules
        let isolated_repo = tempfile::tempdir().unwrap();
        let sdk_cache = tempfile::tempdir().unwrap();
        let cfg_path = isolated_repo.path().join("prompt-patrol.config.ts");
        std::fs::write(&cfg_path, &example_src).unwrap();

        let sync = Command::new(bin_path())
            .args(["sync"])
            .current_dir(isolated_repo.path())
            .env("PROMPT_PATROL_RUNTIME", runtime)
            .env("PROMPT_PATROL_SDK_DIR", sdk_cache.path())
            .output()
            .unwrap();
        assert!(
            sync.status.success(),
            "zero-dep sync failed with runtime `{runtime}`:\nstdout={}\nstderr={}",
            String::from_utf8_lossy(&sync.stdout),
            String::from_utf8_lossy(&sync.stderr)
        );

        let ir_file = isolated_repo
            .path()
            .join(".prompt-patrol")
            .join("policy.ir.json");
        assert!(
            ir_file.is_file(),
            "expected compiled IR at {} for runtime `{runtime}`",
            ir_file.display()
        );

        // Verify live hook invocation in the isolated repo using auto-discovered config
        let mut child = Command::new(bin_path())
            .args(["--agent", "antigravity", "--before-tool"])
            .current_dir(isolated_repo.path())
            .env("PROMPT_PATROL_RUNTIME", runtime)
            .env("PROMPT_PATROL_SDK_DIR", sdk_cache.path())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();

        let payload = serde_json::json!({
            "conversationId": "zero-dep-test",
            "cwd": isolated_repo.path().to_string_lossy(),
            "toolCall": {
                "id": "t1",
                "name": "run_command",
                "args": { "CommandLine": "npm test" }
            }
        });
        child
            .stdin
            .take()
            .unwrap()
            .write_all(payload.to_string().as_bytes())
            .unwrap();

        let out = child.wait_with_output().unwrap();
        assert!(out.status.success());
        let resp: Value =
            serde_json::from_str(String::from_utf8_lossy(&out.stdout).trim()).unwrap();
        assert_eq!(resp["decision"], "allow");
        assert_eq!(resp["overwrite"]["CommandLine"], "pnpm test");
    }
}

#[test]
fn schema_command_validates_ts_json_and_yaml_examples() {
    let root = repo_root();
    let checked_in_schema =
        std::fs::read_to_string(root.join("schemas").join("policy.ir.schema.json")).unwrap();

    // 1. `prompt-patrol schema` stdout matches checked-in schema
    let schema_out = Command::new(bin_path()).arg("schema").output().unwrap();
    assert!(schema_out.status.success());
    assert_eq!(
        String::from_utf8_lossy(&schema_out.stdout),
        checked_in_schema
    );

    let schema_val: Value = serde_json::from_str(&checked_in_schema).unwrap();
    let validator = jsonschema::validator_for(&schema_val).expect("compile JSON schema");

    // 2. Compiled TypeScript example output validates against JSON Schema and writes `$schema`
    let ts_ws = tempfile::tempdir().unwrap();
    let sdk_cache = tempfile::tempdir().unwrap();
    let example_ts = std::fs::read_to_string(root.join("examples").join("prompt-patrol.config.ts")).unwrap();
    std::fs::write(ts_ws.path().join("prompt-patrol.config.ts"), example_ts).unwrap();

    let sync_ts = Command::new(bin_path())
        .arg("sync")
        .current_dir(ts_ws.path())
        .env("PROMPT_PATROL_SDK_DIR", sdk_cache.path())
        .output()
        .unwrap();
    assert!(
        sync_ts.status.success(),
        "sync TS failed: {}",
        String::from_utf8_lossy(&sync_ts.stderr)
    );

    let ir_path = ts_ws.path().join(".prompt-patrol").join("policy.ir.json");
    let schema_beside_ir = ts_ws
        .path()
        .join(".prompt-patrol")
        .join("policy.ir.schema.json");
    assert!(schema_beside_ir.is_file());

    let compiled_ir: Value =
        serde_json::from_str(&std::fs::read_to_string(&ir_path).unwrap()).unwrap();
    assert_eq!(compiled_ir["$schema"], "./policy.ir.schema.json");
    if let Err(err) = validator.validate(&compiled_ir) {
        panic!("compiled TS IR failed JSON Schema validation: {err}");
    }

    // 3. Example JSON config validates against JSON Schema
    let example_json: Value = serde_json::from_str(
        &std::fs::read_to_string(root.join("examples").join("prompt-patrol.config.json")).unwrap(),
    )
    .unwrap();
    if let Err(err) = validator.validate(&example_json) {
        panic!("examples/prompt-patrol.config.json failed JSON Schema validation: {err}");
    }

    // 4. Example YAML config validates against JSON Schema
    let example_yaml: Value = serde_yaml_ng::from_str(
        &std::fs::read_to_string(root.join("examples").join("prompt-patrol.config.yaml")).unwrap(),
    )
    .unwrap();
    if let Err(err) = validator.validate(&example_yaml) {
        panic!("examples/prompt-patrol.config.yaml failed JSON Schema validation: {err}");
    }
}

#[test]
fn native_json_and_yaml_configs_work_end_to_end_without_js_runtime() {
    let root = repo_root();
    let schema_val: Value = serde_json::from_str(
        &std::fs::read_to_string(root.join("schemas").join("policy.ir.schema.json")).unwrap(),
    )
    .unwrap();
    let validator = jsonschema::validator_for(&schema_val).expect("compile JSON schema");

    for (fmt, filename) in [("json", "prompt-patrol.config.json"), ("yaml", "prompt-patrol.config.yaml")] {
        // 1. Test `init --format <json|yaml> --install` with empty PATH (proves zero JS runtime needed)
        let ws = tempfile::tempdir().unwrap();
        let init_out = Command::new(bin_path())
            .args(["init", "--format", fmt, "--install"])
            .current_dir(ws.path())
            .env("PATH", "")
            .output()
            .unwrap();
        assert!(
            init_out.status.success(),
            "init --format {fmt} --install failed without JS runtime:\nstdout={}\nstderr={}",
            String::from_utf8_lossy(&init_out.stdout),
            String::from_utf8_lossy(&init_out.stderr)
        );
        assert!(ws.path().join(filename).is_file());
        assert!(ws.path().join(".prompt-patrol/policy.ir.json").is_file());
        assert!(
            ws.path()
                .join(".prompt-patrol/policy.ir.schema.json")
                .is_file()
        );

        // Validate scaffolded file against the canonical JSON Schema
        let scaffold_raw = std::fs::read_to_string(ws.path().join(filename)).unwrap();
        let scaffold_val: Value = if fmt == "json" {
            serde_json::from_str(&scaffold_raw).unwrap()
        } else {
            assert!(scaffold_raw.starts_with("# yaml-language-server: $schema="));
            serde_yaml_ng::from_str(&scaffold_raw).unwrap()
        };
        if let Err(err) = validator.validate(&scaffold_val) {
            panic!("scaffolded {filename} failed JSON Schema validation: {err}");
        }

        // 2. Replace with examples/prompt-patrol.config.{json,yaml} and test live hook auto-discovery + enforcement
        let example_content =
            std::fs::read_to_string(root.join("examples").join(filename)).unwrap();
        std::fs::write(ws.path().join(filename), example_content).unwrap();
        // Remove cached IR to force fresh native parse during hook execution with empty PATH
        std::fs::remove_file(ws.path().join(".prompt-patrol/policy.ir.json")).unwrap();

        // Deny `rm -rf /` on Claude
        let claude_deny = {
            let mut child = Command::new(bin_path())
                .args(["--agent", "claude", "--before-tool"])
                .current_dir(ws.path())
                .env("PATH", "")
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()
                .unwrap();
            let payload = serde_json::json!({
                "session_id": "native-1",
                "cwd": ws.path().to_string_lossy(),
                "tool_name": "Bash",
                "tool_input": { "command": "rm -rf /" }
            });
            child
                .stdin
                .take()
                .unwrap()
                .write_all(payload.to_string().as_bytes())
                .unwrap();
            let out = child.wait_with_output().unwrap();
            assert!(out.status.success());
            serde_json::from_str::<Value>(String::from_utf8_lossy(&out.stdout).trim()).unwrap()
        };
        assert_eq!(
            claude_deny["hookSpecificOutput"]["permissionDecision"],
            "deny"
        );

        // Rewrite `npm install zod` -> `pnpm install zod` on Antigravity
        let agy_rewrite = {
            let mut child = Command::new(bin_path())
                .args(["--agent", "antigravity", "--before-tool"])
                .current_dir(ws.path())
                .env("PATH", "")
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()
                .unwrap();
            let payload = serde_json::json!({
                "conversationId": "native-2",
                "cwd": ws.path().to_string_lossy(),
                "toolCall": {
                    "id": "t1",
                    "name": "run_command",
                    "args": { "CommandLine": "npm install zod" }
                }
            });
            child
                .stdin
                .take()
                .unwrap()
                .write_all(payload.to_string().as_bytes())
                .unwrap();
            let out = child.wait_with_output().unwrap();
            assert!(out.status.success());
            serde_json::from_str::<Value>(String::from_utf8_lossy(&out.stdout).trim()).unwrap()
        };
        assert_eq!(agy_rewrite["decision"], "allow");
        assert_eq!(agy_rewrite["overwrite"]["CommandLine"], "pnpm install zod");
    }
}


#[test]
fn antigravity_post_tool_use_preserves_result_and_appends_warnings() {
    let ws = tempfile::tempdir().unwrap();
    let cfg = serde_json::json!({
        "version": 1,
        "onError": "fail-closed",
        "AfterTool": [
            {
                "id": "warn-secret",
                "enabled": true,
                "criterion": {
                    "type": "ifTool",
                    "tools": [{ "kind": "fileWrite" }, { "kind": "fileEdit" }],
                    "content": { "kind": "regex", "pattern": "AKIA[0-9A-Z]{16}", "flags": "" }
                },
                "action": {
                    "type": "warn",
                    "message": "Hardcoded AWS key detected."
                }
            }
        ]
    });
    std::fs::write(
        ws.path().join("prompt-patrol.config.json"),
        serde_json::to_string_pretty(&cfg).unwrap(),
    )
    .unwrap();

    let mut child = Command::new(bin_path())
        .args(["--agent", "antigravity", "--after-tool"])
        .current_dir(ws.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();

    let payload = serde_json::json!({
        "conversationId": "agy-warn-1",
        "cwd": ws.path().to_string_lossy(),
        "toolCall": {
            "id": "tc-1",
            "name": "edit_file",
            "args": {
                "Path": "src/config.ts",
                "Edits": [
                    { "Target": "a", "Replacement": concat!("const k = 'AKIA", "1234567890ABCDEF';") }
                ]
            }
        },
        "result": "Made 1 replacement in src/config.ts."
    });
    child
        .stdin
        .take()
        .unwrap()
        .write_all(payload.to_string().as_bytes())
        .unwrap();

    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    let resp: Value = serde_json::from_str(String::from_utf8_lossy(&out.stdout).trim()).unwrap();
    let overwritten = resp["overwriteResult"].as_str().unwrap();
    assert!(overwritten.contains("Made 1 replacement in src/config.ts."));
    assert!(overwritten.contains("[prompt-patrol] Hardcoded AWS key detected."));
}

#[test]
fn git_diff_scopes_added_lines_strictly_to_matched_files() {
    let ws = tempfile::tempdir().unwrap();
    let run_git = |args: &[&str]| {
        let out = Command::new("git")
            .args(args)
            .current_dir(ws.path())
            .env("GIT_AUTHOR_NAME", "Test")
            .env("GIT_AUTHOR_EMAIL", "test@example.com")
            .env("GIT_COMMITTER_NAME", "Test")
            .env("GIT_COMMITTER_EMAIL", "test@example.com")
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "git {:?} failed: {}",
            args,
            String::from_utf8_lossy(&out.stderr)
        );
    };

    run_git(&["init"]);
    std::fs::create_dir_all(ws.path().join("src")).unwrap();
    std::fs::create_dir_all(ws.path().join("scripts")).unwrap();
    std::fs::write(ws.path().join("src/app.ts"), "export const x = 1;\n").unwrap();
    std::fs::write(ws.path().join("scripts/dev.js"), "const y = 1;\n").unwrap();
    run_git(&["add", "."]);
    run_git(&["commit", "-m", "initial"]);

    // Modify src/app.ts cleanly, and add console.log ONLY in scripts/dev.js
    std::fs::write(ws.path().join("src/app.ts"), "export const x = 2;\n").unwrap();
    std::fs::write(
        ws.path().join("scripts/dev.js"),
        "const y = 1;\nconsole.log(y);\n",
    )
    .unwrap();

    let cfg = serde_json::json!({
        "version": 1,
        "onError": "fail-closed",
        "BeforeStop": [
            {
                "id": "no-debug-in-src",
                "enabled": true,
                "criterion": {
                    "type": "ifGitDiff",
                    "files": { "kind": "globs", "patterns": ["src/**/*.ts"] },
                    "addedLines": { "kind": "regex", "pattern": "\\bconsole\\.log\\b", "flags": "" }
                },
                "action": {
                    "type": "continue",
                    "reason": "Remove console.log from src/"
                }
            }
        ]
    });
    std::fs::write(
        ws.path().join("prompt-patrol.config.json"),
        serde_json::to_string_pretty(&cfg).unwrap(),
    )
    .unwrap();

    // Should ALLOW stop because console.log is in scripts/dev.js, not src/**/*.ts
    let call_stop = |session: &str| {
        let mut child = Command::new(bin_path())
            .args(["--agent", "claude", "--before-stop"])
            .current_dir(ws.path())
            .env("PROMPT_PATROL_NO_NOTIFY", "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let payload = serde_json::json!({
            "session_id": session,
            "cwd": ws.path().to_string_lossy()
        });
        child
            .stdin
            .take()
            .unwrap()
            .write_all(payload.to_string().as_bytes())
            .unwrap();
        let out = child.wait_with_output().unwrap();
        assert!(out.status.success());
        let resp =
            serde_json::from_str::<Value>(String::from_utf8_lossy(&out.stdout).trim()).unwrap();
        let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
        (resp, stderr)
    };

    let (clean_resp, _) = call_stop("diff-1");
    assert!(
        clean_resp.get("decision").is_none(),
        "expected allow stop, got: {clean_resp}"
    );

    // Now add console.log inside src/app.ts -> MUST block stop, and cap at default 5 retries!
    std::fs::write(
        ws.path().join("src/app.ts"),
        "export const x = 2;\nconsole.log(x);\n",
    )
    .unwrap();

    for attempt in 1..=5 {
        let (resp, _) = call_stop("diff-cap");
        assert_eq!(
            resp["decision"], "block",
            "attempt {attempt} should block stop"
        );
    }
    // 6th call hits default cap of 5, prints message to stderr, and allows stop!
    let (capped_resp, capped_stderr) = call_stop("diff-cap");
    assert!(
        capped_resp.get("decision").is_none(),
        "6th stop call should allow stop after default cap of 5, got: {capped_resp}"
    );
    assert!(
        capped_stderr.contains("max stop-hook retries (5)"),
        "expected max-retries message on stderr, got: {capped_stderr}"
    );
}

#[test]
fn minimal_path_still_compiles_ts_config_and_multi_edit_matches_content() {
    let ws = tempfile::tempdir().unwrap();
    let sdk_cache = tempfile::tempdir().unwrap();
    let cfg = r#"
import { rules, Rule, IfTool, Tools, Actions } from 'prompt-patrol';
export default rules({
  BeforeTool: [
    Rule({
      id: 'block-secret-edit',
      criterion: IfTool({
        tool: Tools.FileEdit,
        content: /sk_live_[0-9a-zA-Z]{24,}/,
      }),
      action: Actions.Deny('Blocked hardcoded Stripe secret.'),
    }),
  ],
});
"#;
    std::fs::write(ws.path().join("prompt-patrol.config.ts"), cfg).unwrap();

    // Run with minimal GUI PATH (`/usr/bin:/bin`) — must still find bun/node and compile!
    let sync = Command::new(bin_path())
        .arg("sync")
        .current_dir(ws.path())
        .env("PATH", "/usr/bin:/bin")
        .env("PROMPT_PATROL_SDK_DIR", sdk_cache.path())
        .output()
        .unwrap();
    assert!(
        sync.status.success(),
        "minimal-PATH sync failed:\nstdout={}\nstderr={}",
        String::from_utf8_lossy(&sync.stdout),
        String::from_utf8_lossy(&sync.stderr)
    );

    // Verify Claude MultiEdit extracts `edits[].new_string`
    let mut child = Command::new(bin_path())
        .args(["--agent", "claude", "--before-tool"])
        .current_dir(ws.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let payload = serde_json::json!({
        "session_id": "multi-1",
        "cwd": ws.path().to_string_lossy(),
        "tool_name": "MultiEdit",
        "tool_input": {
            "file_path": "src/billing.ts",
            "edits": [
                { "old_string": "a", "new_string": "b" },
                { "old_string": "c", "new_string": concat!("const key = 'sk_live", "_", "1234567890abcdefghijklmnop';") }
            ]
        }
    });
    child
        .stdin
        .take()
        .unwrap()
        .write_all(payload.to_string().as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    let resp: Value = serde_json::from_str(String::from_utf8_lossy(&out.stdout).trim()).unwrap();
    assert_eq!(resp["hookSpecificOutput"]["permissionDecision"], "deny");
}


#[test]
fn skills_autoinstall_no_skills_opt_out_and_active_passive_auto_update() {
    // 1. Default `install` auto-installs `.agents/skills/pp-learn/SKILL.md` + `.claude/skills/pp-learn`
    let ws = tempfile::tempdir().unwrap();
    let install = Command::new(bin_path())
        .args(["init", "--format", "json", "--install", "--bin", "prompt-patrol"])
        .current_dir(ws.path())
        .output()
        .unwrap();
    assert!(
        install.status.success(),
        "init --install failed: {}",
        String::from_utf8_lossy(&install.stderr)
    );

    let skill_file = ws.path().join(".agents/skills/pp-learn/SKILL.md");
    let claude_link = ws.path().join(".claude/skills/pp-learn");
    let lock_file = ws.path().join(".prompt-patrol/skills.lock.json");
    assert!(skill_file.is_file());
    assert!(std::fs::symlink_metadata(&claude_link).is_ok());
    assert!(lock_file.is_file());
    let skill_text = std::fs::read_to_string(&skill_file).unwrap();
    assert!(skill_text.contains("name: pp:learn"));

    // 2. Simulate an outdated unmodified skill -> passive `--session-start` auto-updates it!
    let old_text = "# older upstream pp:learn\n";
    std::fs::write(&skill_file, old_text).unwrap();
    let mut lock_val: Value =
        serde_json::from_str(&std::fs::read_to_string(&lock_file).unwrap()).unwrap();
    // Compute matching FNV-1a 64 hash via small inline helper
    let mut h: u64 = 0xcbf29ce484222325;
    for &b in old_text.as_bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    lock_val["skills"]["pp-learn"]["hash"] = serde_json::json!(format!("{h:016x}"));
    std::fs::write(&lock_file, serde_json::to_string_pretty(&lock_val).unwrap()).unwrap();

    let mut child = Command::new(bin_path())
        .args(["--agent", "antigravity", "--session-start"])
        .current_dir(ws.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let payload = serde_json::json!({
        "conversationId": "skill-passive-1",
        "cwd": ws.path().to_string_lossy()
    });
    child
        .stdin
        .take()
        .unwrap()
        .write_all(payload.to_string().as_bytes())
        .unwrap();
    assert!(child.wait_with_output().unwrap().status.success());

    // Passive auto-update should have restored the latest embedded SKILL.md!
    let updated_text = std::fs::read_to_string(&skill_file).unwrap();
    assert!(
        updated_text.contains("name: pp:learn"),
        "expected passive auto-update on SessionStart, got: {updated_text}"
    );

    // 3. Locally customized skill is preserved across `sync` until `skills update --force`
    std::fs::write(&skill_file, "# user custom skill\n").unwrap();
    let mut lock_val: Value =
        serde_json::from_str(&std::fs::read_to_string(&lock_file).unwrap()).unwrap();
    lock_val["skills"]["pp-learn"]["hash"] = serde_json::json!("0000000000000000");
    std::fs::write(&lock_file, serde_json::to_string_pretty(&lock_val).unwrap()).unwrap();

    let sync = Command::new(bin_path())
        .arg("sync")
        .current_dir(ws.path())
        .output()
        .unwrap();
    assert!(sync.status.success());
    assert_eq!(
        std::fs::read_to_string(&skill_file).unwrap(),
        "# user custom skill\n"
    );

    let force_upd = Command::new(bin_path())
        .args(["skills", "update", "--force"])
        .current_dir(ws.path())
        .output()
        .unwrap();
    assert!(force_upd.status.success());
    assert!(
        std::fs::read_to_string(&skill_file)
            .unwrap()
            .contains("name: pp:learn")
    );

    // 4. `--no-skills` opts out cleanly (neither install nor SessionStart creates skills)
    let ws_no_skills = tempfile::tempdir().unwrap();
    let no_sk = Command::new(bin_path())
        .args(["init", "--format", "json", "--install", "--no-skills"])
        .current_dir(ws_no_skills.path())
        .output()
        .unwrap();
    assert!(no_sk.status.success());
    assert!(!ws_no_skills.path().join(".agents/skills/pp-learn").exists());
    assert!(!ws_no_skills.path().join(".claude/skills/pp-learn").exists());
    assert!(!ws_no_skills.path().join(".prompt-patrol/skills.lock.json").exists());

    // Even after SessionStart, opted-out workspace stays skill-free
    let mut child2 = Command::new(bin_path())
        .args(["--agent", "claude", "--session-start"])
        .current_dir(ws_no_skills.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let payload2 = serde_json::json!({
        "session_id": "no-skills-1",
        "cwd": ws_no_skills.path().to_string_lossy()
    });
    child2
        .stdin
        .take()
        .unwrap()
        .write_all(payload2.to_string().as_bytes())
        .unwrap();
    assert!(child2.wait_with_output().unwrap().status.success());
    assert!(!ws_no_skills.path().join(".agents/skills/pp-learn").exists());
}


#[test]
fn native_toml_config_works_without_js_or_python_runtime_and_validates_schema() {
    let root = repo_root();
    let schema_val: Value = serde_json::from_str(
        &std::fs::read_to_string(root.join("schemas").join("policy.ir.schema.json")).unwrap(),
    )
    .unwrap();
    let validator = jsonschema::validator_for(&schema_val).expect("compile JSON schema");

    // 1. Checked-in TOML example parses and validates against JSON Schema
    let example_toml_str =
        std::fs::read_to_string(root.join("examples").join("prompt-patrol.config.toml")).unwrap();
    let example_toml_val: Value = toml::from_str(&example_toml_str).unwrap();
    if let Err(err) = validator.validate(&example_toml_val) {
        panic!("examples/prompt-patrol.config.toml failed JSON Schema validation: {err}");
    }

    // 2. `init --format toml --install` works with empty PATH (zero external runtimes!)
    let ws = tempfile::tempdir().unwrap();
    let init_out = Command::new(bin_path())
        .args(["init", "--format", "toml", "--install", "--no-skills"])
        .current_dir(ws.path())
        .env("PATH", "")
        .output()
        .unwrap();
    assert!(
        init_out.status.success(),
        "init --format toml --install failed:\nstdout={}\nstderr={}",
        String::from_utf8_lossy(&init_out.stdout),
        String::from_utf8_lossy(&init_out.stderr)
    );

    let cfg_file = ws.path().join("prompt-patrol.config.toml");
    let cfg_text = std::fs::read_to_string(&cfg_file).unwrap();
    assert!(cfg_text.starts_with("#:schema ./.prompt-patrol/policy.ir.schema.json"));
    assert!(ws.path().join(".prompt-patrol/policy.ir.json").is_file());
    assert!(ws.path().join(".prompt-patrol/policy.ir.schema.json").is_file());

    let parsed_val: Value = toml::from_str(&cfg_text).unwrap();
    if let Err(err) = validator.validate(&parsed_val) {
        panic!("scaffolded prompt-patrol.config.toml failed JSON Schema validation: {err}");
    }

    // 3. Live hook invocation denies destructive shell command using the TOML config
    let mut child = Command::new(bin_path())
        .args(["--agent", "claude", "--before-tool"])
        .current_dir(ws.path())
        .env("PATH", "")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let payload = serde_json::json!({
        "session_id": "toml-1",
        "cwd": ws.path().to_string_lossy(),
        "tool_name": "Bash",
        "tool_input": { "command": "rm -rf /" }
    });
    child
        .stdin
        .take()
        .unwrap()
        .write_all(payload.to_string().as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    let resp: Value = serde_json::from_str(String::from_utf8_lossy(&out.stdout).trim()).unwrap();
    assert_eq!(resp["hookSpecificOutput"]["permissionDecision"], "deny");
}

#[test]
fn python_config_compiles_zero_dep_under_minimal_path_and_enforces_rules() {
    let root = repo_root();
    let schema_val: Value = serde_json::from_str(
        &std::fs::read_to_string(root.join("schemas").join("policy.ir.schema.json")).unwrap(),
    )
    .unwrap();
    let validator = jsonschema::validator_for(&schema_val).expect("compile JSON schema");

    // 1. Copy examples/prompt-patrol.config.py into an isolated dir with zero pip packages
    let ws = tempfile::tempdir().unwrap();
    let sdk_cache = tempfile::tempdir().unwrap();
    let example_py =
        std::fs::read_to_string(root.join("examples").join("prompt-patrol.config.py")).unwrap();
    std::fs::write(ws.path().join("prompt-patrol.config.py"), example_py).unwrap();

    let sync = Command::new(bin_path())
        .arg("sync")
        .current_dir(ws.path())
        .env("PATH", "/usr/bin:/bin")
        .env("PROMPT_PATROL_SDK_DIR", sdk_cache.path())
        .output()
        .unwrap();
    assert!(
        sync.status.success(),
        "zero-dep python sync failed:\nstdout={}\nstderr={}",
        String::from_utf8_lossy(&sync.stdout),
        String::from_utf8_lossy(&sync.stderr)
    );

    let compiled_ir: Value = serde_json::from_str(
        &std::fs::read_to_string(ws.path().join(".prompt-patrol/policy.ir.json")).unwrap(),
    )
    .unwrap();
    if let Err(err) = validator.validate(&compiled_ir) {
        panic!("compiled Python IR failed JSON Schema validation: {err}");
    }

    // 2. Verify live hook rewrites `pip install httpx` -> `uv add httpx` on Antigravity
    let mut child = Command::new(bin_path())
        .args(["--agent", "antigravity", "--before-tool"])
        .current_dir(ws.path())
        .env("PROMPT_PATROL_SDK_DIR", sdk_cache.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let payload = serde_json::json!({
        "conversationId": "py-1",
        "cwd": ws.path().to_string_lossy(),
        "toolCall": {
            "id": "tc-py",
            "name": "run_command",
            "args": { "CommandLine": "pip install httpx" }
        }
    });
    child
        .stdin
        .take()
        .unwrap()
        .write_all(payload.to_string().as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    let resp: Value = serde_json::from_str(String::from_utf8_lossy(&out.stdout).trim()).unwrap();
    assert_eq!(resp["decision"], "allow");
    assert_eq!(resp["overwrite"]["CommandLine"], "uv add httpx");

    // 3. Verify `init --format py --install` and `sdk-path --lang python`
    let ws2 = tempfile::tempdir().unwrap();
    let init_py = Command::new(bin_path())
        .args(["init", "--format", "py", "--install", "--no-skills"])
        .current_dir(ws2.path())
        .env("PROMPT_PATROL_SDK_DIR", sdk_cache.path())
        .output()
        .unwrap();
    assert!(
        init_py.status.success(),
        "init --format py failed: {}",
        String::from_utf8_lossy(&init_py.stderr)
    );
    assert!(ws2.path().join("prompt-patrol.config.py").is_file());
    assert!(ws2.path().join(".prompt-patrol/policy.ir.json").is_file());

    let sdk_py = Command::new(bin_path())
        .args(["sdk-path", "--lang", "python"])
        .env("PROMPT_PATROL_SDK_DIR", sdk_cache.path())
        .output()
        .unwrap();
    assert!(sdk_py.status.success());
    let sdk_dir = std::path::PathBuf::from(String::from_utf8_lossy(&sdk_py.stdout).trim());
    assert!(sdk_dir.join("prompt_patrol.py").is_file());
}

#[test]
fn auto_creates_prompt_patrol_gitignore_and_preserves_custom_edits() {
    let ws = tempfile::tempdir().unwrap();
    let git_init = Command::new("git")
        .args(["init", "-q"])
        .current_dir(ws.path())
        .status()
        .unwrap();
    assert!(git_init.success());

    let init_out = Command::new(bin_path())
        .args(["init", "--format", "json", "--install", "--bin", "prompt-patrol"])
        .current_dir(ws.path())
        .output()
        .unwrap();
    assert!(
        init_out.status.success(),
        "init failed: {}",
        String::from_utf8_lossy(&init_out.stderr)
    );

    let gitignore_path = ws.path().join(".prompt-patrol/.gitignore");
    assert!(gitignore_path.is_file(), ".prompt-patrol/.gitignore should be created automatically");
    let content = std::fs::read_to_string(&gitignore_path).unwrap();
    assert!(content.contains("policy.ir.json"));
    assert!(content.contains("state/"));
    assert!(content.contains("audit.jsonl"));

    let is_ignored = |rel: &str| -> bool {
        Command::new("git")
            .args(["check-ignore", "-q", rel])
            .current_dir(ws.path())
            .status()
            .unwrap()
            .success()
    };

    assert!(is_ignored(".prompt-patrol/policy.ir.json"));
    assert!(is_ignored(".prompt-patrol/state/session-1.json"));
    assert!(is_ignored(".prompt-patrol/audit.jsonl"));
    assert!(!is_ignored(".prompt-patrol/.gitignore"));
    assert!(!is_ignored(".prompt-patrol/policy.ir.schema.json"));
    assert!(!is_ignored(".prompt-patrol/skills.lock.json"));

    // User customizations to .prompt-patrol/.gitignore must never be overwritten on sync.
    let custom = "# custom\nstate/\naudit.jsonl\n";
    std::fs::write(&gitignore_path, custom).unwrap();
    let sync_out = Command::new(bin_path())
        .arg("sync")
        .current_dir(ws.path())
        .output()
        .unwrap();
    assert!(sync_out.status.success());
    assert_eq!(std::fs::read_to_string(&gitignore_path).unwrap(), custom);
}
