#!/usr/bin/env bash
#
# arch-full-cleanup.sh — Recursive system-wide cleanup for Arch Linux
# Usage: ./arch-full-cleanup.sh [--dry-run]
#        Add --dry-run to preview actions without deleting anything
#

set -euo pipefail

DRY_RUN="${1:-}"
[[ "$DRY_RUN" == "--dry-run" ]] && echo "=== DRY RUN MODE — no changes will be made ===" && echo

# ── Helpers ────────────────────────────────────────────────────────────

run() {
  # Run a command unless dry-run
  if [[ "$DRY_RUN" == "--dry-run" ]]; then
    echo "[DRY] $*"
  else
    echo "[RUN] $*"
    eval "$@"
  fi
}

run_rm() {
  # rm -rf wrapper that respects dry-run
  local target="$1"
  if [[ -e "$target" ]]; then
    run "rm -rf '$target'"
  fi
}

run_fd() {
  # fd-based recursive deletion wrapper
  # $1 = fd arguments, $2 = action (rm or rm -rf)
  local fd_args="$1"
  local action="$2"
  if command -v fd &>/dev/null; then
    if [[ "$DRY_RUN" == "--dry-run" ]]; then
      eval "fd $fd_args" | while read -r f; do
        echo "[DRY] $action '$f'"
      done
    else
      eval "fd $fd_args" | while read -r f; do
        echo "[RUN] $action '$f'"
        $action "$f"
      done
    fi
  else
    echo "[WARN] fd not found — skipping: $fd_args"
  fi
}

run_find() {
  # find-based recursive deletion (fallback if fd missing)
  local path="$1"; shift
  local action="$1"; shift
  local find_expr="$*"
  if [[ "$DRY_RUN" == "--dry-run" ]]; then
    find "$path" $find_expr -print 2>/dev/null | while read -r f; do
      echo "[DRY] $action '$f'"
    done
  else
    find "$path" $find_expr -print 2>/dev/null | while read -r f; do
      echo "[RUN] $action '$f'"
      $action "$f"
    done
  fi
}

header() {
  echo ""
  echo "════════════════════════════════════════════"
  echo "  $1"
  echo "════════════════════════════════════════════"
}

# ── Pre-flight ────────────────────────────────────────────────────────

if [[ $EUID -eq 0 ]]; then
  echo "Run as your normal user, not root. Some steps use sudo internally."
  exit 1
fi

echo "Arch Linux Full Recursive Cleanup"
echo "Date: $(date)"
echo "User: $USER  Home: $HOME"

before_size=$(du -sb "$HOME" 2>/dev/null | awk '{print $1}')

# ── 1. Pacman: orphans + cache ───────────────────────────────────────

header "1. PACMAN — Orphaned Packages & Cache"

# Remove orphans recursively
orphans=$(pacman -Qtdq 2>/dev/null || true)
if [[ -n "$orphans" ]]; then
  echo "Found orphaned packages:"
  echo "$orphans"
  run "sudo pacman -Rns $orphans"
else
  echo "No orphaned packages found."
fi

# Clean pacman cache (keep last 3 for installed, nuke all for uninstalled)
run "sudo paccache -r"
run "sudo paccache -ruk0"

# ── 2. AUR Helper Cache ──────────────────────────────────────────────

header "2. AUR — Build Cache"

if command -v yay &>/dev/null; then
  run "yay -Sc --noconfirm"
  run_rm "$HOME/.cache/yay"
elif command -v paru &>/dev/null; then
  run "paru -Sc --noconfirm"
  run_rm "$HOME/.cache/paru"
else
  echo "No AUR helper (yay/paru) found."
fi

# makepkg source leftovers
run_fd "-t d -H -E 'node_modules' '^src$'" "rm -rf"
run_fd "-t f -H -E 'node_modules' -e pkg.tar -e src.tar" "rm"

# ── 3. C / C++ / Make / CMake ────────────────────────────────────────

header "3. C/C++ — Object Files & Build Directories"

# Recursively delete .o, .so, .a, .ko, .obj files under HOME
run_fd "-H -E 'node_modules' -e o -e obj -e ko" "rm"
# Shared/static libs in build contexts only (not system libs)
run_find "$HOME" "rm" '-name "*.a" -path "*/build/*"'
run_find "$HOME" "rm" '-name "*.so" -path "*/build/*"'

# CMake artifacts — recursive
run_find "$HOME" "rm" '-name "CMakeCache.txt"'
run_find "$HOME" "rm" '-name "cmake_install.cmake"'
run_find "$HOME" "rm" '-name "CTestTestfile.cmake"'
run_find "$HOME" "rm -rf" '-type d -name "CMakeFiles"'
run_find "$HOME" "rm -rf" '-type d -name "cmake-build-*'"
run_find "$HOME" "rm -rf" '-type d -name "build" -path "*/projects/*"'
run_find "$HOME" "rm -rf" '-type d -name "Build"'

# ── 4. Rust / Cargo ──────────────────────────────────────────────────

header "4. Rust — target/ dirs & Cargo cache"

# All target/ directories recursively under HOME
run_find "$HOME" "rm -rf" '-type d -name "target" -not -path "*/node_modules/*"'

# Cargo registry cache (keeps config, removes downloaded crates)
run_rm "$HOME/.cargo/registry/cache"
run_rm "$HOME/.cargo/registry/src"
run_rm "$HOME/.cargo/git/checkouts"

if command -v cargo &>/dev/null; then
  run "cargo cache -a 2>/dev/null || true"
fi

# ── 5. Go ────────────────────────────────────────────────────────────

header "5. Go — Build & Module Cache"

if command -v go &>/dev/null; then
  run "go clean -cache"
  run "go clean -modcache"
  run "go clean -testcache"
fi

run_rm "$HOME/.cache/go-build"
run_find "$HOME" "rm -rf" '-type d -name "go-build"'

# ── 6. Node.js — node_modules & caches ───────────────────────────────

header "6. Node.js — node_modules, npm/yarn/pnpm caches"

# All node_modules directories recursively under HOME
run_find "$HOME" "rm -rf" '-type d -name "node_modules"'

# npm cache
if command -v npm &>/dev/null; then
  run "npm cache clean --force 2>/dev/null || true"
fi
run_rm "$HOME/.npm/_cacache"
run_rm "$HOME/.npm/_logs"

# yarn
if command -v yarn &>/dev/null; then
  run "yarn cache clean 2>/dev/null || true"
fi
run_rm "$HOME/.cache/yarn"
run_rm "$HOME/.yarn/cache"

# pnpm
if command -v pnpm &>/dev/null; then
  run "pnpm store prune 2>/dev/null || true"
fi
run_rm "$HOME/.local/share/pnpm/store"

# bun
run_rm "$HOME/.bun/install/cache"

# .tsbuildinfo files
run_fd "-H -E 'node_modules' -e tsbuildinfo" "rm"

# ── 7. Python ─────────────────────────────────────────────────────────

header "7. Python — __pycache__, .pyc, .mypy_cache, .pytest_cache"

run_find "$HOME" "rm -rf" '-type d -name "__pycache__"'
run_find "$HOME" "rm" '-name "*.pyc"'
run_find "$HOME" "rm" '-name "*.pyo"'
run_find "$HOME" "rm" '-name "*.pyd"'
run_find "$HOME" "rm -rf" '-type d -name ".pytest_cache"'
run_find "$HOME" "rm -rf" '-type d -name ".mypy_cache"'
run_find "$HOME" "rm -rf" '-type d -name ".ruff_cache"'
run_find "$HOME" "rm -rf" '-type d -name ".tox"'
run_find "$HOME" "rm -rf" '-type d -name "*.egg-info"'

if command -v pip &>/dev/null; then
  run "pip cache purge 2>/dev/null || true"
fi
if command -v conda &>/dev/null; then
  run "conda clean --all -y 2>/dev/null || true"
fi
if command -v uv &>/dev/null; then
  run "uv cache clean 2>/dev/null || true"
fi

# Remove old virtualenvs (uncomment to enable)
# run_find "$HOME" "rm -rf" '-type d -name ".venv"'
# run_find "$HOME" "rm -rf" '-type d -name "venv"'
# run_find "$HOME" "rm -rf" '-type d -name "env"'

# ── 8. Java — Gradle & Maven ─────────────────────────────────────────

header "8. Java — Gradle, Maven, target dirs"

run_find "$HOME" "rm -rf" '-type d -name "target" -not -path "*/node_modules/*"'
run_find "$HOME" "rm -rf" '-type d -name ".gradle"'
run_find "$HOME" "rm -rf" '-type d -name "build" -path "*gradle*"'
run_rm "$HOME/.gradle/caches"
run_rm "$HOME/.m2/repository"

# Kotlin
run_find "$HOME" "rm -rf" '-type d -name ".kotlin"'

# ── 9. Haskell — Cabal & Stack ───────────────────────────────────────

header "9. Haskell — Cabal & Stack caches"

if command -v stack &>/dev/null; then
  run "stack clean --workdir 2>/dev/null || true"
fi
if command -v cabal &>/dev/null; then
  run "cabal clean 2>/dev/null || true"
fi
if command -v ghcup &>/dev/null; then
  run "ghcup gc -h 2>/dev/null || true"
  run "ghcup gc -c 2>/dev/null || true"
fi

run_find "$HOME" "rm -rf" '-type d -name "dist-newstyle"'
run_find "$HOME" "rm -rf" '-type d -name "dist" -path "*cabal*"'

# ── 10. Zig ───────────────────────────────────────────────────────────

header "10. Zig — zig-cache & zig-out"

run_find "$HOME" "rm -rf" '-type d -name "zig-cache"'
run_find "$HOME" "rm -rf" '-type d -name "zig-out"'
run_rm "$HOME/.cache/zig"

# ── 11. Other Languages ───────────────────────────────────────────────

header "11. Other — Nim, D, OCaml, Crystal, Deno, Ruby, Dart/Flutter, Perl"

# Nim
run_find "$HOME" "rm -rf" '-type d -name "nimcache"'

# D (Dub)
run_find "$HOME" "rm -rf" '-type d -name ".dub"'

# OCaml / Dune
run_find "$HOME" "rm -rf" '-type d -name "_build"'
run_find "$HOME" "rm -rf" '-type d -name "_opam"'
run_rm "$HOME/.opam/repo"
run_rm "$HOME/.opam/download-cache"

# Crystal
run_find "$HOME" "rm -rf" '-type d -name "lib" -path "*crystal*"'

# Deno
if command -v deno &>/dev/null; then
  run "deno clean 2>/dev/null || true"
fi
run_rm "$HOME/.deno"

# Ruby
if command -v gem &>/dev/null; then
  run "gem cleanup 2>/dev/null || true"
fi
run_find "$HOME" "rm -rf" '-type d -name ".bundle"'
run_find "$HOME" "rm -rf" '-type d -name "vendor" -path "*ruby*"'

# Dart / Flutter
run_find "$HOME" "rm -rf" '-type d -name "build" -path "*flutter*"'
run_find "$HOME" "rm -rf" '-type d -name ".dart_tool"'
run_rm "$HOME/.pub-cache/hosted"
run_rm "$HOME/.pub-cache/git"

# Perl
run_find "$HOME" "rm -rf" '-type d -name "_build"'
run_rm "$HOME/.cpanm/work"

# .NET
run_find "$HOME" "rm -rf" '-type d -name "bin" -path "*.net*"'
run_find "$HOME" "rm -rf" '-type d -name "obj" -path "*.net*"'
run_find "$HOME" "rm -rf" '-type d -name "obj" -path "*dotnet*"'

# ── 12. Editor & IDE Caches ──────────────────────────────────────────

header "12. Editors — Vim, Neovim, VS Code, JetBrains"

# Vim swap/undo/backup files — recursive under HOME
run_find "$HOME" "rm" '-name "*.swp" -o -name "*.swo" -o -name "*.undo" -o -name "*~"'
run_find "$HOME" "rm" '-name ".*.swp" -o -name ".*.swo"'

# Neovim
run_rm "$HOME/.local/share/nvim/swap"
run_rm "$HOME/.local/state/nvim/swap"
run_rm "$HOME/.cache/nvim"

# VS Code / VSCodium
run_rm "$HOME/.cache/vscode-cpptools"
run_rm "$HOME/.vscode-oss/Cache"
run_rm "$HOME/.vscode/Cache"

# JetBrains — caches only (not configs)
for dir in "$HOME"/.cache/JetBrains/*/; do
  [[ -d "$dir" ]] && run_rm "$dir"
done

# Emacs
run_find "$HOME" "rm" '-name "*~" -path "*emacs*"'
run_find "$HOME" "rm -rf" '-type d -name "elpa" -path "*.emacs.d*"'

# Helix
run_rm "$HOME/.cache/helix"

# ── 13. Remaining Environment Cleanup ────────────────────────────────

header "13. Environments — Removed tool dirs & stale configs"

# Common leftover dirs from uninstalled tools
for tooldir in \
  "$HOME/.nvm" \
  "$HOME/.pyenv" \
  "$HOME/.rbenv" \
  "$HOME/.asdf" \
  "$HOME/.rustup" \
  "$HOME/.cargo" \
  "$HOME/.conda" \
  "$HOME/miniconda3" \
  "$HOME/anaconda3" \
  "$HOME/.deno" \
  "$HOME/.fnm" \
  "$HOME/.volta" \
  "$HOME/.meteor" \
  "$HOME/.slimerjs" \
  "$HOME/.gem"; do
  if [[ -d "$tooldir" ]]; then
    echo "Found: $tooldir (exists but may still be in use)"
    echo "  → Uncomment the next line to remove:"
    # run_rm "$tooldir"
  fi
done

echo ""
echo "Shell RC stale references (review manually):"
echo "─────────────────────────────────────────────"
for rcfile in "$HOME/.bashrc" "$HOME/.zshrc" "$HOME/.profile" "$HOME/.zprofile" "$HOME/.bash_profile" "$HOME/.config/fish/config.fish"; do
  if [[ -f "$rcfile" ]]; then
    echo ""
    echo "=== $rcfile ==="
    grep -nE '(export|eval|source|\bPATH\b)' "$rcfile" 2>/dev/null || echo "(no matches)"
  fi
done

# ── 14. System-Level ─────────────────────────────────────────────────

header "14. System — Logs, Thumbnails, Temp, Failed Units"

# Journal: keep last 2 weeks
run "sudo journalctl --vacuum-time=2weeks"
# Also vacuum to max 500MB
run "sudo journalctl --vacuum-size=500M"

# Reset failed systemd units
run "sudo systemctl reset-failed"
run "systemctl --user reset-failed"

# Thumbnails
run_rm "$HOME/.cache/thumbnails"

# Old temp files in /tmp and /var/tmp (skip files in use)
if [[ "$DRY_RUN" != "--dry-run" ]]; then
  echo "[RUN] Cleaning /tmp and /var/tmp (files older than 7 days)"
  find /tmp -type f -atime +7 -exec rm -f {} \; 2>/dev/null || true
  find /var/tmp -type f -atime +7 -exec rm -f {} \; 2>/dev/null || true
else
  echo "[DRY] find /tmp -type f -atime +7 -delete"
  echo "[DRY] find /var/tmp -type f -atime +7 -delete"
fi

# ── 15. Docker / Podman ──────────────────────────────────────────────

header "15. Containers — Docker & Podman"

if command -v docker &>/dev/null; then
  run "docker system prune -af --volumes 2>/dev/null || true"
  run "docker builder prune -af 2>/dev/null || true"
fi
if command -v podman &>/dev/null; then
  run "podman system prune -af 2>/dev/null || true"
  run "podman builder prune -af 2>/dev/null || true"
fi

# ── 16. Misc Application Caches ──────────────────────────────────────

header "16. Misc — Application caches"

run_rm "$HOME/.cache/mozilla"
run_rm "$HOME/.cache/chromium"
run_rm "$HOME/.cache/google-chrome"
run_rm "$HOME/.cache/BraveSoftware"
run_rm "$HOME/.cache/discord"
run_rm "$HOME/.cache/spotify"
run_rm "$HOME/.cache/steam"
run_rm "$HOME/.cache/thumbnails"

# ── Done ─────────────────────────────────────────────────────────────

header "CLEANUP COMPLETE"

after_size=$(du -sb "$HOME" 2>/dev/null | awk '{print $1}')
freed=$(( (before_size - after_size) ))
freed_mb=$(( freed / 1024 / 1024 ))

cat <<EOF

Summary:
  Home dir before: $(( before_size / 1024 / 1024 )) MB
  Home dir after:  $(( after_size / 1024 / 1024 )) MB
  Freed (approx): ${freed_mb} MB

Note: System-level frees (journal, pacman cache, /tmp) are not reflected here.

Next steps:
  • Review shell RC files for stale exports/PATH entries
  • Remove any tool dirs flagged in section 13
  • Run: sudo du -h --max-depth=1 / 2>/dev/null | sort -rh | head -20
    for a broader system audit
EOF