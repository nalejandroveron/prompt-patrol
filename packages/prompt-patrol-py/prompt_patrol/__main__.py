"""Allow invoking the bundled Prompt Patrol CLI via `python -m prompt_patrol`."""

from __future__ import annotations

import os
import shutil
import subprocess
import sys
import sysconfig
from pathlib import Path


def find_prompt_patrol_bin() -> str:
    """Locate the native `prompt-patrol` binary installed alongside this package."""
    exe = "prompt-patrol.exe" if sys.platform == "win32" else "prompt-patrol"
    scripts_dir = sysconfig.get_path("scripts")
    if scripts_dir:
        candidate = Path(scripts_dir) / exe
        if candidate.is_file():
            return str(candidate)

    # Fallback next to the active Python executable (e.g. virtualenv bin/Scripts)
    sibling = Path(sys.executable).resolve().parent / exe
    if sibling.is_file():
        return str(sibling)

    on_path = shutil.which(exe)
    if on_path:
        return on_path

    raise FileNotFoundError(
        f"Could not find the `{exe}` binary. Reinstall `prompt-patrol` or install via Homebrew / cargo."
    )


def main() -> int:
    binary = find_prompt_patrol_bin()
    if sys.platform != "win32":
        os.execv(binary, [binary, *sys.argv[1:]])
    return subprocess.call([binary, *sys.argv[1:]])


if __name__ == "__main__":
    raise SystemExit(main())
