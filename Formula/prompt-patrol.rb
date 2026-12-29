class PromptPatrol < Formula
  desc "Cross-agent hook router and Policy IR engine for Claude Code, Codex CLI, Antigravity, and OpenCode"
  homepage "https://github.com/nalejandroveron/prompt-patrol"
  version "0.1.0"
  license "MIT"

  on_macos do
    if Hardware::CPU.arm?
      url "https://github.com/nalejandroveron/prompt-patrol/releases/download/v0.1.0/prompt-patrol-v0.1.0-aarch64-apple-darwin.tar.gz"
      sha256 "3b56e0b7544d2eca40fe00e2775cab0d7a72367d3dab41199c1bcc4cbd94cf47"
    else
      url "https://github.com/nalejandroveron/prompt-patrol/releases/download/v0.1.0/prompt-patrol-v0.1.0-x86_64-apple-darwin.tar.gz"
      sha256 "808dd8945feb7679e5d046f74a86f6f440f38445ed081f7bf3d4e3c8a962c128"
    end
  end

  on_linux do
    if Hardware::CPU.arm? && Hardware::CPU.is_64_bit?
      url "https://github.com/nalejandroveron/prompt-patrol/releases/download/v0.1.0/prompt-patrol-v0.1.0-aarch64-unknown-linux-gnu.tar.gz"
      sha256 "28523efa6aee61b4c643a288ec2b3c4c7b29cdd03750845702d15e19c6cd9b51"
    else
      url "https://github.com/nalejandroveron/prompt-patrol/releases/download/v0.1.0/prompt-patrol-v0.1.0-x86_64-unknown-linux-gnu.tar.gz"
      sha256 "8cb807c0744c0c87b4d4d55218ce2801c0cdddc675134adc0c911d8b532c9732"
    end
  end

  def install
    bin.install "prompt-patrol"
  end

  test do
    assert_match "prompt-patrol", shell_output("#{bin}/prompt-patrol --version")
  end
end
