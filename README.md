# system-cleaner

Recursive system cleanup for Linux, written in Rust. Removes distro package
manager caches, language toolchain build artifacts, editor caches, container
images and system logs — in one pass, with a dry-run mode that shows exactly
what would happen before anything is deleted.

Rewrite of the original `cleaner.sh`, which is kept in the repo for reference.

## Install

```bash
cargo build --release
install -Dm755 target/release/system-cleaner ~/.local/bin/system-cleaner
```

Requires Rust (edition 2024).

## Usage

```bash
system-cleaner --dry-run          # preview, changes nothing
system-cleaner                    # live run, asks for confirmation
system-cleaner --yes              # live run, no prompt
```

Run it as your normal user. The tool refuses to start as root — steps that
need elevation call `sudo` themselves.

### Flags

| Flag | Description |
|---|---|
| `-n`, `--dry-run` | Print every action prefixed with `[DRY]`, execute nothing |
| `-y`, `--yes` | Skip the confirmation prompt on a live run (`$HOME` scope only) |
| `--force` | Skip the prompt when `--root` widens the search past `$HOME` |
| `--clean-venvs` | Also remove Python virtualenvs (`.venv`, `venv`, `env`) |
| `--prune-volumes` | Also pass `--volumes` to `docker`/`podman system prune` |
| `--clean-maven-repo` | Also wipe `~/.m2/repository` |
| `--root <PATH>` | Widen the recursive artifact search beyond `$HOME` |
| `--section <ID>` | Run only these sections (repeatable) |
| `--list-sections` | Print section ids and exit |

### Sections

`--section` takes any of these ids; without it, all run in order:

| id | Cleans |
|---|---|
| `pkg` | Orphaned packages and package cache (pacman/apt/dnf/zypper/apk) |
| `aur` | AUR build cache (Arch only) |
| `cpp` | Object files and build directories |
| `rust` | `target/` dirs, `~/.cargo` registry cache |
| `go` | Go build and module cache |
| `node` | `node_modules`, npm/yarn/pnpm/bun caches, `.tsbuildinfo` |
| `python` | `__pycache__`, `.pyc`, `.mypy_cache`, `.pytest_cache`, `.ruff_cache`, `.tox`, `.egg-info`, pip/conda/uv/pixi caches |
| `java` | Gradle, Maven, `target` dirs |
| `haskell` | `dist-newstyle`, `.stack-work`, ghcup garbage collection |
| `zig` | `zig-cache`, `zig-out` |
| `other` | Nim, D, OCaml, Crystal, Deno, Ruby, Dart/Flutter, Perl, .NET |
| `editors` | Vim, Neovim, VS Code, JetBrains, Emacs, Helix (swap/backup files only once 7 days cold) |
| `env` | Orphaned tool dirs and stale shell config (reports only, never deletes) |
| `system` | Journal logs, thumbnails, `/tmp` and `/var/tmp` files untouched for 7 days, failed units |
| `containers` | `docker`/`podman system prune` and builder prune |
| `misc` | Browser and application caches |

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
  `/timeshift`, `/var/lib/docker`, `/var/lib/containers`, `/var/lib/lxc` and
  `/var/lib/machines` are never descended into, matched by exact path so a
  project dir named `run` or `dev` is unaffected. Snapshot and container
  storage roots are on the same filesystem and are full of paths that look
  exactly like build artifacts — an overlay2 layer carries the image's own
  `node_modules`.
- `.git` internals are never descended into.
- Fixed known paths (`~/.cargo/registry`, `~/.cache/...`) always resolve
  against the real `$HOME`, never against `--root`.

## Distro support

Package manager and log/service cleanup is per distro, detected at runtime by
which binary is on `PATH`:

| Distro | Detected via |
|---|---|
| Arch | `pacman` |
| Debian/Ubuntu | `apt-get` |
| Fedora | `dnf` |
| openSUSE | `zypper` |
| Alpine | `apk` |

Each distro owns its own `pkg.rs` (package cleanup) and `init.rs` (logs and
services) under [src/sections/distro/](src/sections/distro/), so a change for
one distro cannot touch another's paths. Unknown distro: those two steps are
skipped, everything else still runs.

## Safety

- **Dry run first.** `--dry-run` prints every removal and command without
  executing any of them.
- **Confirmation.** A live run without `-y` requires typing `yes`.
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
  string). `PATH` edits and `source` lines stay readable.
- **Virtualenvs are opt-in.** Removing them can break a project until
  dependencies are reinstalled, so they need `--clean-venvs`.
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
  | `.venv`, `venv`, `env` | `pyvenv.cfg` *inside* the dir (`--clean-venvs`) |

  `node_modules` is matched by name, except under a `lib/` parent — that is
  npm's global install layout (`~/.nvm/versions/node/*/lib/node_modules`), and
  deleting it uninstalls every globally installed CLI.
- **Matched subtrees are not descended into.** A matched `node_modules` is
  removed whole; nested matches are never visited.
- **Installed-package metadata survives.** An `.egg-info` under
  `site-packages`/`dist-packages` is what pip and importlib read to know a
  package is installed, so only the one in a project root is removed.
- **Nothing depends on the working directory.** Every section works over the
  scan root, so a run cleans the same thing wherever it is launched from.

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

Covers the walker's skip and prune rules, `Ctx`'s dry-run vs live behavior, and
the CLI surface (`--list-sections`, `--root` reporting, no-prompt-on-dry-run).
