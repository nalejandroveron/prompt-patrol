# Reproducible Demo Recording

[`demo.tape`](./demo.tape) renders a crisp 20-second terminal recording (`demo/demo.gif` and `demo/demo.mp4`) using [Charm VHS](https://github.com/charmbracelet/vhs) against the real `prompt-patrol` binary inside an isolated temporary git repository.

## Prerequisites

```bash
brew install vhs ttyd ffmpeg
```

Make sure `prompt-patrol` is on your `PATH` (for example via `cargo install --path crates/pp-cli`).

## Render

Run from the repository root:

```bash
vhs demo/demo.tape
```

This generates:
- `demo/demo.gif` — embed in [`README.md`](../README.md) with:
  ```markdown
  ![prompt-patrol demo](./demo/demo.gif)
  ```
- `demo/demo.mp4` — upload directly to X, LinkedIn, or Reddit for crisp video playback.

## Dry-Run Without VHS

You can verify every command in the tape works locally without VHS installed:

```bash
bash -c '
  source ./demo/setup-sandbox.sh
  prompt-patrol install
  prompt-patrol simulate --agent codex --event before-tool --tool shell --cmd "npm install zod"
  prompt-patrol simulate --agent antigravity --event before-tool --tool file-read --path ".env.production"
  prompt-patrol simulate --agent claude --event before-tool --tool shell --cmd "rm -rf src/"
  prompt-patrol simulate --apply --agent claude --event after-tool --tool file-edit --path "src/app.ts" >/dev/null
  prompt-patrol simulate --apply --agent codex --event after-tool --tool shell --cmd "pnpm test" >/dev/null
  prompt-patrol simulate --apply --agent antigravity --event after-tool --tool file-edit --path "src/api.ts" >/dev/null
  prompt-patrol simulate --apply --agent opencode --event after-tool --tool shell --cmd "pnpm typecheck" >/dev/null
  prompt-patrol audit --stats
  rm -rf "$PP_DEMO_DIR"
'
```
