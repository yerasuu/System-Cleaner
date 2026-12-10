# system-cleaner

[![crates.io](https://img.shields.io/crates/v/tamdae-system-cleaner)](https://crates.io/crates/tamdae-system-cleaner)
[![CI](https://github.com/yerasuu/System-Cleaner/actions/workflows/ci.yml/badge.svg)](https://github.com/yerasuu/System-Cleaner/actions/workflows/ci.yml)
[![License: AGPL v3](https://img.shields.io/badge/license-AGPL--3.0--or--later-blue)](LICENSE)

Free disk space on Linux in one command. `system-cleaner` clears package
manager caches, build artifacts, editor and browser caches, container images
and old logs, and shows you exactly what it would delete **before** it deletes
anything.

```console
$ system-cleaner --dry-run --section node
=== DRY RUN MODE — no changes will be made ===
...
[DRY] rm -rf '/home/you/projects/web/node_modules'
[DRY] npm cache clean --force
```

> The crate is published as `tamdae-system-cleaner`. The command you run is
> `system-cleaner`.

## Why use it

- **Preview first.** `--dry-run` prints every action and runs none of them.
- **Careful by design.** It only removes things that can be rebuilt or
  re-downloaded, and leaves your sources, settings, credentials and
  virtualenvs alone unless you ask otherwise.
- **One pass.** It walks your home directory once and covers about twenty
  ecosystems: Rust, Node, Python, Go, Java, C/C++, Haskell, Zig, Nix, Flatpak,
  Steam, Docker and more.
- **Works across distros.** Arch, Debian/Ubuntu, Fedora, openSUSE, Alpine and
  SteamOS.
- **Single static binary**, no runtime dependencies.

## Install

```bash
cargo binstall tamdae-system-cleaner   # prebuilt static x86_64 binary
cargo install tamdae-system-cleaner    # or build from source
```

[cargo-binstall](https://github.com/cargo-bins/cargo-binstall) downloads the
prebuilt binary; other architectures fall back to building from source, which
needs Rust 1.85 or newer. You can also grab the binary and its `.sha256` from
the [releases page](https://github.com/yerasuu/System-Cleaner/releases).

## Quick start

```bash
system-cleaner --dry-run                         # 1. see what would happen
system-cleaner                                   # 2. run it, asks you to type "yes"
system-cleaner --dry-run --section rust --section node   # only some areas
```

Run it as your normal user, never as root. Steps that need elevation call
`sudo` themselves and ask for your password once, only when needed. Without
`sudo`, those steps print `[SKIP]` and the rest carries on.

## How it stays safe

- Nothing is deleted without `--yes` or typing `yes` at the prompt.
- Directories like `target`, `build` or `dist` are only removed when the
  project file that creates them (for example `Cargo.toml`) sits next to them.
- Symlinks are unlinked, never followed. Files owned by other users are
  skipped.
- `--exclude PATH` protects a path, everything below it and the tools that
  would clean it.
- Virtualenvs, Maven's local repository and Docker volumes are opt-in.
- The tool refuses to start when `$HOME` is empty, `/`, a system directory,
  owned by someone else or a parent of other users' homes.
- The test suite runs only inside temporary directories and never touches your
  real home.

Deletion is permanent and there is no undo, so read the dry run. The full list
of rules is in [docs/safety.md](docs/safety.md).

## Options

| Flag | Description |
|---|---|
| `-n`, `--dry-run` | Print every action prefixed with `[DRY]`, execute nothing |
| `-y`, `--yes` | Skip the confirmation prompt on a live run (`$HOME` scope only) |
| `--force` | Skip the prompt when `--root` widens the search past `$HOME` |
| `--clean-venvs` | Also remove language environments: virtualenvs, `.tox`, a project's `.pixi` (never `~/.pixi`, pixi's own install), `_opam`, `.dart_tool` |
| `--prune-volumes` | Also pass `--volumes` to `docker`/`podman system prune` |
| `--clean-maven-repo` | Also wipe `~/.m2/repository` |
| `--root <PATH>` | Widen the recursive artifact search beyond `$HOME` |
| `--exclude <PATH>` | Never remove anything at or below this path (repeatable); a tool's own clean command (`npm cache clean`, `go clean`, `docker system prune`, ...) is skipped with a `[SKIP]` line when it would work inside an excluded path |
| `--section <ID>` | Run only these sections (repeatable) |
| `--list-sections` | Print section ids and exit |

Exit status: `0` on a clean run, `1` when a step failed (every failure is a
`[WARN]` line and the count is repeated at the end), `2` on bad arguments,
`3` when the confirmation prompt was declined.

Exit status: `0` success, `1` a step failed (each failure is a `[WARN]` line,
counted at the end), `2` bad arguments, `3` you declined the prompt.

## Sections

`--section` takes any of these ids; without it, all run in order:

| id | Cleans |
|---|---|
| `pkg` | Orphaned packages and package cache (pacman/apt/dnf/zypper/apk; skipped on SteamOS) |
| `aur` | AUR build cache (Arch only) |
| `cpp` | Object files and build directories |
| `rust` | `target/` dirs, `~/.cargo` registry cache |
| `go` | Go build and module cache (`go clean`, `~/.cache/go-build`) |
| `node` | `node_modules`, npm/yarn/pnpm/bun caches, `.tsbuildinfo` |
| `python` | `__pycache__`, a loose `.pyc`/`.pyo` beside its `.py`, `.mypy_cache`, `.pytest_cache`, `.ruff_cache`, `.egg-info`, pip/conda/uv/pixi caches |
| `java` | Gradle, Maven, `target` dirs |
| `haskell` | `dist-newstyle`, `.stack-work`, ghcup garbage collection |
| `zig` | `.zig-cache` (and the pre-0.12 `zig-cache`), `zig-out` |
| `other` | Nim, D, OCaml, Crystal, Deno, Ruby, Dart/Flutter, Perl, .NET |
| `editors` | Vim, Neovim, VS Code, JetBrains, Emacs, Helix (swap/backup files only once 7 days cold); VS Code's `CachedExtensionVSIXs` and `CachedData`, extension versions listed in `extensions/.obsolete`, unless a running process still uses them |
| `env` | Orphaned tool dirs, stale shell config, the Trash, Proton prefixes of uninstalled games (flagging unmounted libraries), non-default rustup toolchains and nvm node versions, with sizes (reports only, never deletes) |
| `system` | Journal logs, thumbnails, `/tmp` and `/var/tmp` files, symlinks and empty dirs untouched for 7 days, failed units |
| `containers` | `docker`/`podman system prune` and builder prune |
| `misc` | Browser and application caches, Electron apps' Chromium caches in `~/.config/<app>` (only where `GPUCache` marks a Chromium profile; cookies and storage stay), staged electron-updater downloads, winetricks |
| `steam` | Steam client's CEF caches (`config/htmlcache`, never its cookies or storage), `appcache/httpcache`, logs and crash dumps older than 7 days |
| `flatpak` | Each app's `~/.var/app/<id>/cache` (except `tmp`, the app's `/tmp`), `flatpak uninstall --unused` with flatpak's own prompt |
| `nix` | `nix-collect-garbage --delete-older-than 14d`, `~/.cache/nix` |

Sections run in the order given, and a repeated id runs once.

Example — Rust and Node only, preview first:

```bash
system-cleaner --dry-run --section rust --section node
```

Sections run in the order given and a repeated id runs once.

## More documentation

- [Safety guarantees](docs/safety.md): what is and is not removed, `--root`
  rules, `--exclude` behaviour, secret redaction.
- [Distro support](docs/distros.md): detection and per-distro behaviour.
- [Development](docs/development.md): architecture, adding a section, tests.

## History

`system-cleaner` is a Rust rewrite of an earlier shell script, `cleaner.sh`,
which stays in the [GitHub repository](https://github.com/yerasuu/System-Cleaner)
for reference.

## License

[AGPL-3.0-or-later](LICENSE).
