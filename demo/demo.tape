# prompt-patrol hero demo — render with: vhs demo/demo.tape
# Outputs both GIF (for GitHub README) and MP4 (for X / social posts).

Output demo/demo.gif
Output demo/demo.mp4

Set Shell "bash"
Set FontFamily "JetBrains Mono"
Set FontSize 16
Set Width 1200
Set Height 720
Set Padding 24
Set Framerate 30
Set TypingSpeed 35ms
Set Theme "Catppuccin Mocha"
Set WindowBar Colorful

# Set up a clean temporary sandbox repo with examples/prompt-patrol.config.ts off-camera
Hide
Type "source ./demo/setup-sandbox.sh"
Enter
Sleep 1.5s
Type "clear"
Enter
Show

# 1. One command wires hooks for all 4 agents + /pp:learn skill + compiles IR
Type "# 1. Wire hooks for Claude Code, Codex, Antigravity & OpenCode in one command"
Enter
Sleep 400ms
Type "prompt-patrol install"
Enter
Sleep 2.6s

# 2. Silent command rewrite (no wasted LLM turn)
Hide
Type "clear"
Enter
Show
Type "# 2. Rewrite `npm` -> `pnpm` silently before execution (Codex wire format)"
Enter
Sleep 400ms
Type `prompt-patrol simulate --agent codex --event before-tool --tool shell --cmd "npm install zod"`
Enter
Sleep 2.8s

# 3. Same policy, different agent wire format (Antigravity blocks .env reads)
Type "# 3. Same policy blocks `.env` access on Antigravity"
Enter
Sleep 400ms
Type `prompt-patrol simulate --agent antigravity --event before-tool --tool file-read --path ".env.production"`
Enter
Sleep 2.6s

# 4. Destructive shell blocked across every agent
Hide
Type "clear"
Enter
Show
Type "# 4. Destructive shell blocked across every agent (Claude Code)"
Enter
Sleep 400ms
Type `prompt-patrol simulate --agent claude --event before-tool --tool shell --cmd "rm -rf src/"`
Enter
Sleep 2.6s

# 5. Unified cross-agent audit log
Hide
Type `prompt-patrol simulate --apply --agent claude --event after-tool --tool file-edit --path "src/app.ts" >/dev/null`
Enter
Type `prompt-patrol simulate --apply --agent codex --event after-tool --tool shell --cmd "pnpm test" >/dev/null`
Enter
Type `prompt-patrol simulate --apply --agent antigravity --event after-tool --tool file-edit --path "src/api.ts" >/dev/null`
Enter
Type `prompt-patrol simulate --apply --agent opencode --event after-tool --tool shell --cmd "pnpm typecheck" >/dev/null`
Enter
Sleep 800ms
Type "clear"
Enter
Show

Type "# 5. One unified audit trail across all 4 coding agents"
Enter
Sleep 400ms
Type "prompt-patrol audit --stats"
Enter
Sleep 3.2s

# Clean up temp sandbox off-camera
Hide
Type `cd - >/dev/null && rm -rf "$PP_DEMO_DIR"`
Enter
Show
