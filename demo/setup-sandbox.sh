#!/usr/bin/env bash
# Sourced by demo/demo.tape to prepare an isolated temp git repo for clean recordings.
set -euo pipefail

PP_REPO_ROOT="$(pwd)"
export PP_DEMO_DIR="$(mktemp -d "${TMPDIR:-/tmp}/prompt-patrol-demo.XXXXXX")"
cd "$PP_DEMO_DIR"

git init -q -b feat/showcase
git config user.name "Demo User"
git config user.email "demo@example.com"
mkdir -p src
printf 'export const hello = () => "world";\n' > src/app.ts
cp "$PP_REPO_ROOT/examples/prompt-patrol.config.ts" ./prompt-patrol.config.ts
git add -A
git commit -q -m "chore: init demo workspace"

# Clean short prompt for recordings
export PS1="$ "
