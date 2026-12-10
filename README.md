# system-cleaner

Published on crates.io as `tamdae-system-cleaner`; the installed command is
`system-cleaner`.

Recursive system cleanup for Linux, written in Rust. Removes distro package
manager caches, language toolchain build artifacts, editor caches, container
images and system logs — in one pass, with a dry-run mode that shows exactly
what would happen before anything is deleted.

Rewrite of the original `cleaner.sh`, which is kept in the
[GitHub repository](https://github.com/yerasuu/System-Cleaner) for reference.

## Install

```bash
cargo install tamdae-system-cleaner
```

Or, to download the prebuilt static x86_64 binary instead of compiling
(needs [cargo-binstall](https://github.com/cargo-bins/cargo-binstall)):

```bash
cargo binstall tamdae-system-cleaner
```

Other architectures fall back to building from source.

Or from source:

```bash
cargo build --release
install -Dm755 target/release/system-cleaner ~/.local/bin/system-cleaner
```

Requires Rust 1.85 or newer (edition 2024).

## Usage

```bash
system-cleaner --dry-run          # preview, changes nothing
system-cleaner                    # live run, asks for confirmation
system-cleaner --yes              # live run, no prompt
```

Run it as your normal user. The tool refuses to start as root — steps that
need elevation call `sudo` themselves. Credentials are asked for once, the
first time a privileged step comes up, so a run that needs no root never
prompts; if sudo is unavailable those steps print `[SKIP]` and the rest of
the run continues.

### Flags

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

### Sections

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

## `--root`

By default the recursive search for build artifacts is rooted at `$HOME`.
`--root /` widens it to a whole-system sweep. Guarantees that hold regardless
of what is passed:

- The walk stays on one filesystem — no external drives, network shares or
  tmpfs mounts. `$HOME` is the one exception: with `/home` on its own
  partition, `--root /` would otherwise stop at the mount boundary and miss
  it entirely, so it is walked as a second root.
- A `--root` that does not exist is an error, not an empty run.
- `-y` does not cover a widened root. That needs `--force`, so an unattended
  script cannot wander past `$HOME` by inheriting a `-y` from somewhere.
- `/proc`, `/sys`, `/dev`, `/run`, `/lost+found`, `/boot`, `/.snapshots`,
  `/timeshift`, `/nix`, `/mnt`, `/media`, `/var/lib/docker`,
  `/var/lib/containers`, `/var/lib/lxc`, `/var/lib/machines`,
  `/var/lib/flatpak`, `/var/lib/libvirt` and `/var/lib/snapd` are never
  descended into, matched by exact path so a project dir named `run` or `dev`
  is unaffected. Snapshot and container storage roots are on the same
  filesystem and are full of paths that look exactly like build artifacts —
  an overlay2 layer carries the image's own `node_modules`.
- `.git`, `.snapshots` and `timeshift-btrfs` are never descended into, by
  name and at any depth: snapper puts a `.snapshots` directory in every
  subvolume, so `/home/.snapshots` holds a full copy of yesterday's projects
  and a plain `$HOME` run would walk straight into it.
- Fixed known paths (`~/.cargo/registry`, `~/.cache/...`) always resolve
  against the real `$HOME`, never against `--root`.
- No external tool is ever handed the scan root. Delegating the rust sweep to
  `cargo clean-recursive` used to void every guarantee above — it walked
  `/proc` on a `--root /` run — so the recursive search is always this tool's
  own indexed walk.

## Distro support

Package manager and log/service cleanup is per distro. Detection reads
`/etc/os-release` first — `ID`, then `ID_LIKE`, so unlisted derivatives still
resolve — and only trusts the answer when that distro's package manager is
actually installed. Without a usable os-release it falls back to probing
`PATH`:

| Distro | os-release `ID` / `ID_LIKE` | Package manager |
|---|---|---|
| Arch | `arch`, `cachyos`, `manjaro`, `endeavouros`, `artix`, `garuda` | `pacman` |
| Debian/Ubuntu | `debian`, `ubuntu`, `linuxmint`, `pop`, `devuan` | `apt-get` |
| Fedora | `fedora`, `rhel`, `centos`, `rocky`, `almalinux`, `nobara` | `dnf` |
| openSUSE | `opensuse*`, `sles`, `suse` | `zypper` |
| Alpine | `alpine`, `postmarketos` | `apk` |
| SteamOS | `steamos` | none — detected by `steamos-readonly` |

Optional binaries are checked before use rather than failed into: `paccache`
ships in `pacman-contrib`, and `journalctl`/`systemctl` are absent on a
non-systemd install.

SteamOS declares `ID_LIKE=arch` but is matched before Arch, and its `pacman`
is never touched: the root filesystem is a read-only image that every OS
update replaces, so orphan removal needs `steamos-readonly disable` and
whatever it frees comes back with the next update. The journal is on the
writable `/var` and is still vacuumed.

Each distro owns its own `pkg.rs` (package cleanup) and `init.rs` (logs and
services) under [src/sections/distro/](src/sections/distro/), so a change for
one distro cannot touch another's paths. Unknown distro: those two steps are
skipped, everything else still runs.

## Safety

- **Dry run first.** `--dry-run` prints every removal and command without
  executing any of them.
- **Confirmation.** A live run without `-y` requires typing `yes`.
- **`$HOME` must be a real home.** An unset, empty or missing `$HOME` is
  refused, and so is one that resolves to the filesystem root (`HOME=/`,
  `HOME=/tmp/..`, a link to `/`): every `$HOME`-scoped step would then cover
  the whole system, behind nothing more than `-y`. No flag overrides this.
- **No shell.** External commands are executed with a real argv array, never
  through a shell — no quoting or injection surface.
- **Container volumes are opt-in.** `docker system prune` removes every
  volume no running container references — named ones included — so
  `--volumes` is only passed with `--prune-volumes`. Images and build cache
  are always pruned; those rebuild, volume data does not.
- **Home-level tool config is out of scope.** `~/.gradle` (holds
  `gradle.properties` credentials) and `~/.bundle` (private gem sources) are
  never removed wholesale — only their cache subdirs and project-local
  counterparts.
- **Secrets are redacted.** The `env` section's shell-RC dump masks the value
  of any assignment whose name looks like a key, token, secret or password —
  and any value shaped like one (`sk-…`, `ghp_…`, `AKIA…`, or a long opaque
  string). Every assignment on a line is checked, including ones nested in a
  quoted value, and fish's `set -gx NAME value` form as well as `NAME=value`.
  A value is read as the shell reads it — escapes (`\"`, `\ `), adjacent
  quoted parts (`'a'b`), `$'...'`, `$(...)` and backticks — and a line is
  split into statements first, so `set -gx PATH x; set -gx API_KEY v` masks
  the second one; when a quote or substitution never closes, the rest of the
  line is masked. Credentials in a URL (`scheme://user:pass@host`) lose the
  password — or the whole userinfo when it is a bare token — whatever the
  variable is called.
  `PATH` edits and `source` lines stay readable. The files read are
  `.bashrc`, `.bash_profile`, `.bash_aliases`, `.zshrc`, `.zshenv`,
  `.zprofile`, `.profile`, `config.fish` and `~/.config/fish/conf.d/*.fish`.
- **Environments are opt-in.** A virtualenv, a `.tox` tree, a `.pixi` dir, an
  `_opam` switch and Dart's `.dart_tool` all look like caches and are not:
  restoring one costs a download and a rebuild, and `_opam` recompiles a
  whole toolchain. They go only with `--clean-venvs`.
- **Orphaned tool dirs are reported, not removed.** The `env` section prints
  what looks stale and leaves the decision to you.
- **Other users' files are never touched.** Anything not owned by your uid is
  skipped — a wide `--root` walks into system trees like
  `/usr/lib/.../__pycache__` that belong to the package manager, not to you.
  The count is reported at the end, since the usual cause is a `node_modules`
  left root-owned by a container and it would otherwise look like the run did
  nothing.
- **Symlinks are unlinked, never followed.** Removing `~/.cache/foo` when it
  is a link drops the link and leaves the target alone.
- **The local Maven repo is opt-in.** `~/.m2/repository` also holds artifacts
  installed with `mvn install`, which exist in no remote repo, so it takes
  `--clean-maven-repo`.
- **Generic directory names need a project marker.** `target`, `build`, `bin`,
  `obj`, `lib`, `vendor`, `dist` and `_build` are only treated as build output
  when the file that would have produced them sits next to them, so source
  dirs that merely share the name — kernel headers ship two called `target` —
  are left alone:

  | Directory | Required next to it |
  |---|---|
  | `target` | `Cargo.toml` (rust), `pom.xml` / `build.xml` (java) |
  | `build`, `Build` | `CMakeLists.txt`, `meson.build`, `Makefile`, `configure.ac`, `CMakePresets.json` |
  | `build` (gradle) | `build.gradle[.kts]`, `settings.gradle[.kts]` |
  | `build` (flutter) | `pubspec.yaml` |
  | `bin`, `obj` | `*.csproj`, `*.fsproj`, `*.vbproj`, `*.sln` |
  | `lib` | `shard.yml` (crystal shards) |
  | `vendor` | `Gemfile` |
  | `dist` | `*.cabal` |
  | `_build` | `Build.PL`, `dune-project`, `dune` |
  | `.gradle` | `build.gradle[.kts]`, `settings.gradle[.kts]` |
  | `.bundle` | `Gemfile` |
  | `.kotlin` | `build.gradle[.kts]`, `settings.gradle[.kts]` |
  | `.venv`, `venv`, `env` | `pyvenv.cfg` *inside* the dir (`--clean-venvs`) |
  | `.pixi` | `pixi.toml`, `pixi.lock` or a `pyproject.toml` with `[tool.pixi]`, never `~/.pixi` (`--clean-venvs`) |
  | `.tox`, `_opam`, `.dart_tool` | nothing — unique names, but `--clean-venvs` gates them |

  | `node_modules` | `package.json`, `deno.json[c]`, `bun.lockb` or `pnpm-workspace.yaml` |
  | `vendor/bundle` | `Gemfile` two levels up |
  | `*.o`, `*.ko` | a build marker next to it, or a configured `build/` dir above it |
  | `*.a`, `*.so` | a configured `build/` dir above it |
  | `*.pyc`, `*.pyo` (outside `__pycache__`) | the same-named `.py` next to it; `*.pyd` is never removed |

  `node_modules` needs more than a manifest, because installed software
  vendors its own dependencies complete with one. Two extra rules apply: a
  `lib/` or `global/` parent means a package manager's global install prefix
  (`~/.nvm/versions/node/*/lib/node_modules`, `~/.config/yarn/global`), where
  deleting it uninstalls every globally installed CLI; and `.config`,
  `.local`, `.cache`, `.var`, `.vscode*` and `snap` are skipped outright,
  since a `node_modules` in there belongs to a VS Code extension or an
  Electron app and no `npm install` brings it back.

  A `build/` dir above a file counts as configured when the build system's
  own file sits in it (`Makefile`, `build.ninja`, `CMakeCache.txt`) or next
  to it (the `build` row above, or autotools' `configure`). Only directories
  below the scan root are considered, so a `$HOME` or `--root` that itself
  lives under some `.../build/` does not turn everything into build output,
  and a game's `build/libgame.so` with no build system around it stays.

  Object files need the same treatment: source trees ship pregenerated ones
  that no build step recreates — the `ring` crate keeps hand-written assembly
  as `.o` under `~/.cargo/registry/src/ring-*/pregenerated`.
  Bytecode likewise: a sourceless distribution (a Ren'Py game, a frozen
  Python app in a Wine prefix) ships only `.pyc`/`.pyo` files and nothing
  can rebuild them, and a `.pyd` is a Windows extension module, not
  bytecode at all. `__pycache__` always goes, since Python ignores its
  entries once the source is gone.
- **Matched subtrees are not descended into.** A matched `node_modules` is
  removed whole; nested matches are never visited.
- **Installed-package metadata survives.** An `.egg-info` under
  `site-packages`/`dist-packages` is what pip and importlib read to know a
  package is installed, so only the one in a project root is removed.
- **Nothing depends on the working directory.** Every section works over the
  scan root, so a run cleans the same thing wherever it is launched from.
- **`--exclude` is absolute.** Nothing at or below an excluded path is
  removed, and neither is any directory that contains one — an `rm -rf` on
  the parent would take the protected tree with it. It covers the batched
  `sudo rm` calls too (pacman's partial downloads, Alpine's rotated logs).
  The count of paths it saved is reported at the end. A tool clearing its
  own cache decides for itself what to delete, so it cannot be filtered
  path by path: instead, when an exclude sits at, below or above any of the
  places that tool keeps its data, the command is not run at all and a
  `[SKIP] --exclude covers '<path>' — <command>` line says so (in a dry run
  too). Every place a tool is known to use counts, default and relocated
  (`GOCACHE`, `GOMODCACHE`/`GOPATH`, `PIP_CACHE_DIR`, `UV_CACHE_DIR`,
  `npm_config_cache`, `CARGO_HOME`, `XDG_*_HOME`, ...), so excluding `~/go`
  stops `go clean -cache` as well as `-modcache`. Covered: npm, yarn, pnpm,
  go, pip, conda, uv, pixi, gem, deno, ghcup, `cargo cache`, yay/paru,
  docker and podman (rootful and rootless storage), flatpak, nix, journald
  and the distro package caches (`/var/cache/{pacman/pkg,apt,dnf,zypp,apk}`).
  Commands with no path of their own — package autoremove, `systemctl
  reset-failed` — are unaffected.
- **Toolchains are not caches.** `~/.deno` holds the deno binary and every
  `deno install` script, `vendor/` next to a Gemfile holds checked-in Rails
  source: only their rebuildable parts (`~/.deno/gen`, `vendor/bundle`) go.
- **Recent Nix generations survive.** Only profile generations older than 14
  days are deleted before the store is collected, so a rollback target from
  the last two weeks is always left. It runs as your user, so it covers your
  own profiles (home-manager included), not root's.
- **Empty temp directories need to be cold too.** A fresh empty directory in
  `/tmp` is `mkdir`-based locking, not garbage, so the 7-day rule covers
  directories and not just files.

Everything else is deleted permanently. There is no undo.

## Performance

The scan root is walked **once** and every section queries the recorded
entries in memory — a run used to traverse the tree around forty times, which
`--root /` turned into an afternoon. The index is held for the life of the
process, so a very wide root trades memory for that single pass.

`--dry-run` also skips the two full `$HOME` size scans, since it has nothing
to measure.

## Architecture

```
src/
  main.rs              CLI parsing, confirmation, section dispatch
  ctx.rs               Ctx: dry-run-aware remove/exec primitives + helpers
  walk.rs              filesystem walking with skip/prune rules
  sections/
    mod.rs             section registry (id, title, run fn)
    <section>.rs       one file per cleanup area
    distro/<name>/     pkg.rs + init.rs per distro
```

Every side effect goes through [ctx.rs](src/ctx.rs) — `remove_dir`,
`remove_file`, `run_cmd`, `query` — so dry-run, logging and error handling are
correct in exactly one place. Sections share nothing but `Ctx`.

Adding a section: write `src/sections/<name>.rs` with a `pub fn run(ctx: &Ctx)`,
declare the module and add one `Section { id, title, run }` entry in
[src/sections/mod.rs](src/sections/mod.rs).

## Tests

```bash
cargo test
```

Covers the walker's skip and prune rules, `Ctx`'s dry-run vs live behavior,
the marker rules that decide what counts as build output, `--exclude`
(removals and the tools' own clean commands), the scope guards on `$HOME`
and `--root`, sourceless bytecode and unmarked `build/` dirs, secret
masking in the rc dump, the failure exit status, and the CLI surface
(`--list-sections`, `--root` reporting, no-prompt-on-dry-run).

The tests never touch the real `$HOME`: every `$HOME` and `--root` they
use is a fresh directory under the system temp dir. The `safety_*` suites
run the binary with a cleared environment and a `PATH` holding only fake
tools that record their arguments, so no real `sudo`, package manager,
`docker` or `podman` is ever run; the older `cli_tests` keep the real
`PATH` but only ever run `--dry-run`, which runs no cleaning command (only
read-only queries such as `pacman -Qtdq`). The
harness in
[tests/common/mod.rs](tests/common/mod.rs) refuses a live run that names no
section, names `system` (which sweeps the real `/tmp`), or points `$HOME` or
`--root` outside the sandbox; anything that must look outside it (`HOME=/`)
only ever runs as a dry run. One host-dependent walk over the real
filesystem is `#[ignore]`d and runs on demand only.
