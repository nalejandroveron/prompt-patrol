{
  description = "Cross-agent hook router and Policy IR engine for Claude Code, Codex CLI, Antigravity, and OpenCode";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
  };

  outputs = { self, nixpkgs }:
    let
      systems = [
        "x86_64-linux"
        "aarch64-linux"
        "x86_64-darwin"
        "aarch64-darwin"
      ];
      forAllSystems = f:
        nixpkgs.lib.genAttrs systems (system: f nixpkgs.legacyPackages.${system});
      cargoToml = builtins.fromTOML (builtins.readFile ./Cargo.toml);
      version = cargoToml.workspace.package.version;
    in
    {
      packages = forAllSystems (pkgs:
        let
          prompt-patrol = pkgs.rustPlatform.buildRustPackage {
            pname = "prompt-patrol";
            inherit version;

            src = ./.;

            cargoLock = {
              lockFile = ./Cargo.lock;
            };

            cargoBuildFlags = [ "-p" "prompt-patrol" "--bin" "prompt-patrol" ];

            # End-to-end tests invoke external tools (git, python3, bun); skip in pure Nix sandbox.
            doCheck = false;

            meta = with pkgs.lib; {
              description = "Cross-agent hook router and Policy IR engine for Claude Code, Codex CLI, Antigravity, and OpenCode";
              homepage = "https://github.com/nalejandroveron/prompt-patrol";
              license = licenses.mit;
              mainProgram = "prompt-patrol";
            };
          };
        in
        {
          default = prompt-patrol;
          inherit prompt-patrol;
        });

      apps = forAllSystems (pkgs: {
        default = {
          type = "app";
          program = "${self.packages.${pkgs.stdenv.hostPlatform.system}.prompt-patrol}/bin/prompt-patrol";
        };
      });

      devShells = forAllSystems (pkgs: {
        default = pkgs.mkShell {
          inputsFrom = [ self.packages.${pkgs.stdenv.hostPlatform.system}.prompt-patrol ];
          packages = with pkgs; [
            rustc
            cargo
            clippy
            rustfmt
          ];
        };
      });
    };
}
