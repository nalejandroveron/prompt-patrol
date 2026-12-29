class PromptPatrol < Formula
  desc "Cross-agent hook router and Policy IR engine for Claude Code, Codex CLI, Antigravity, and OpenCode"
  homepage "https://github.com/nalejandroveron/prompt-patrol"
  version "0.2.0"
  license "MIT"

  on_macos do
    if Hardware::CPU.arm?
      url "https://github.com/nalejandroveron/prompt-patrol/releases/download/v0.2.0/prompt-patrol-v0.2.0-aarch64-apple-darwin.tar.gz"
      sha256 "f59d896dc345858da7a741e9cb132da351d6a1eb96d2cdadcd3a0f0ad5639720"
    else
      url "https://github.com/nalejandroveron/prompt-patrol/releases/download/v0.2.0/prompt-patrol-v0.2.0-x86_64-apple-darwin.tar.gz"
      sha256 "255e12880c9e5847955bb2ff3a18e9df5dd9fd628f9d16d7a306cf8d168c9c96"
    end
  end

  on_linux do
    if Hardware::CPU.arm? && Hardware::CPU.is_64_bit?
      url "https://github.com/nalejandroveron/prompt-patrol/releases/download/v0.2.0/prompt-patrol-v0.2.0-aarch64-unknown-linux-gnu.tar.gz"
      sha256 "ff7b248c81a11c466b8c7b435ab924326fcbd220fa0c2383fd88d7a3ea24a69e"
    else
      url "https://github.com/nalejandroveron/prompt-patrol/releases/download/v0.2.0/prompt-patrol-v0.2.0-x86_64-unknown-linux-gnu.tar.gz"
      sha256 "dd89de61819da0c4455b69bc5c70fedf8f0a341dac3ed46ac083d112999aafb7"
    end
  end

  def install
    bin.install "prompt-patrol"
  end

  test do
    assert_match "prompt-patrol", shell_output("#{bin}/prompt-patrol --version")
  end
end
