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
  # rm -rf wrapper that respects dry-run (no eval — direct rm)
  local target="$1"
  if [[ -e "$target" ]]; then
    if [[ "$DRY_RUN" == "--dry-run" ]]; then
      echo "[DRY] rm -rf '$target'"
    else
      echo "[RUN] rm -rf '$target'"
      rm -rf -- "$target"
    fi
  fi
}

run_fd() {
  # fd-based recursive deletion wrapper
  # $1 = fd flags+pattern, $2 = action (rm or rm -rf), $3 = search path (default: $HOME)
  # -I disables .gitignore/hidden-ignore filtering so build artifacts inside
  # git repos aren't silently skipped.
  local fd_args="$1"
  local action="$2"
  local search_path="${3:-$HOME}"
  if command -v fd &>/dev/null; then
    if [[ "$DRY_RUN" == "--dry-run" ]]; then
      eval "fd -I $fd_args '$search_path'" | while read -r f; do
        echo "[DRY] $action '$f'"
      done
    else
      eval "fd -I $fd_args '$search_path'" | while read -r f; do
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

if [[ "$DRY_RUN" != "--dry-run" ]]; then
  echo
  echo "This will PERMANENTLY delete caches, build artifacts, node_modules,"
  echo "target/ dirs, and prune docker/podman across your entire \$HOME."
  read -r -p "Type 'yes' to continue: " confirm
  if [[ "$confirm" != "yes" ]]; then
    echo "Aborted."
    exit 1
  fi
fi

before_size=$(du -sb "$HOME" 2>/dev/null | awk '{print $1}')
before_size="${before_size:-0}"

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

# makepkg source leftovers — scoped to AUR helper cache only.
# NOTE: this used to match any dir named "src" anywhere under $HOME, which
# would delete real project source trees ("src" is an extremely common
# directory name). Confined to ~/.cache/yay and ~/.cache/paru, the only
# places makepkg actually extracts sources/builds packages.
for cache_dir in "$HOME/.cache/yay" "$HOME/.cache/paru"; do
  run_find "$cache_dir" "rm -rf" '-mindepth 2 -maxdepth 2 -type d -name "src"'
  run_find "$cache_dir" "rm" '-type f \( -name "*.pkg.tar.*" -o -name "*.src.tar.*" \)'
done

# ── 3. C / C++ / Make / CMake ────────────────────────────────────────

header "3. C/C++ — Object Files & Build Directories"

# Recursively delete .o, .so, .a, .ko, .obj files under HOME
run_fd "-H -E 'node_modules' -e o -e obj -e ko ." "rm" "$HOME"
# Shared/static libs in build contexts only (not system libs)
run_find "$HOME" "rm" '-name "*.a" -path "*/build/*"'
run_find "$HOME" "rm" '-name "*.so" -path "*/build/*"'

# CMake artifacts — recursive
run_find "$HOME" "rm" '-name "CMakeCache.txt"'
run_find "$HOME" "rm" '-name "cmake_install.cmake"'
run_find "$HOME" "rm" '-name "CTestTestfile.cmake"'
run_find "$HOME" "rm -rf" '-type d -name "CMakeFiles"'
run_find "$HOME" "rm -rf" '-type d -name "cmake-build-*"'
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
run_fd "-H -E 'node_modules' -e tsbuildinfo ." "rm" "$HOME"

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

# Dirs paired with the command that owns them — only flagged when that
# command is NOT on PATH (i.e. genuinely orphaned, not just idle).
# Previously this flagged .cargo/.gem/.rustup etc. even when the tool is
# actively installed and used elsewhere in this script.
declare -A tool_cmds=(
  ["$HOME/.nvm"]="nvm"
  ["$HOME/.pyenv"]="pyenv"
  ["$HOME/.rbenv"]="rbenv"
  ["$HOME/.asdf"]="asdf"
  ["$HOME/.rustup"]="rustup"
  ["$HOME/.cargo"]="cargo"
  ["$HOME/.conda"]="conda"
  ["$HOME/.deno"]="deno"
  ["$HOME/.fnm"]="fnm"
  ["$HOME/.volta"]="volta"
  ["$HOME/.gem"]="gem"
)
for tooldir in "${!tool_cmds[@]}"; do
  cmd="${tool_cmds[$tooldir]}"
  if [[ -d "$tooldir" ]] && ! command -v "$cmd" &>/dev/null; then
    echo "Found: $tooldir (command '$cmd' not on PATH — likely uninstalled)"
    echo "  → Uncomment the next line to remove:"
    # run_rm "$tooldir"
  fi
done

# Dirs with no single owning command — always manual review.
for tooldir in "$HOME/miniconda3" "$HOME/anaconda3" "$HOME/.meteor" "$HOME/.slimerjs"; do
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
after_size="${after_size:-0}"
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