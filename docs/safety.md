# Safety guarantees

What `system-cleaner` will and will not touch, and why. The short version
is in the [README](../README.md#how-it-stays-safe).

## Scanning beyond `$HOME` (`--root`)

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

## Deletion rules

- **Dry run first.** `--dry-run` prints every removal and command without
  executing any of them.
- **Confirmation.** A live run without `-y` requires typing `yes`.
- **`$HOME` must be a real home.** An unset, empty or missing `$HOME` is
  refused, and so is one that resolves to the filesystem root (`HOME=/`,
  `HOME=/tmp/..`, a link to `/`): every `$HOME`-scoped step would then cover
  the whole system, behind nothing more than `-y`. It must also be owned
  by the user running the tool, must not be `/usr`, `/etc`, `/var` or
  `/home`, and must not contain the home directory of any account in
  `/etc/passwd` — the user's own included, so `HOME=/home` fails even where
  the user owns it. No flag overrides this.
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
  line is masked. A quoted name (`export 'PASSWORD'=x`) is judged without
  its quotes, and a `)` closing a subshell around the assignment stays
  visible. Credentials in a URL (`scheme://user:pass@host`) lose the
  password — or the whole userinfo when it is a bare token — whatever the
  variable is called; a quoted value whose URL password may hold a space
  (`"postgres://u:pa ss@host"`) is masked whole. Credentials handed to a
  command lose the secret part too: `-u`/`--user user:pass` (after the
  `:`), `--password`/`--token`/`--secret <value>`, and the value of an
  `Authorization:` header (its `Bearer`/`Basic` scheme stays) or of a
  header named like a secret (`X-Api-Key:`).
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
  | `.pixi` | `pixi.toml`, `pixi.lock` or a `pyproject.toml` with a `[tool.pixi]` or `[tool.pixi.*]` table header line, never `~/.pixi` (`--clean-venvs`) |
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
  stops `go clean -cache` as well as `-modcache`. A location set in a
  tool's own config file is found too: when an `--exclude` is given (and
  only then), the tool is asked where its data is with a read-only query —
  `gem env gempath`, `npm config get cache`, `yarn config get cacheFolder`
  / `yarn cache dir`, `pnpm store path`, `go env GOCACHE GOMODCACHE`, `pip
  cache dir`, `docker info` / `podman info` (storage root) — in a dry run
  too. A query that fails, prints nothing usable or takes over 10 s adds
  nothing and the run goes on with the known places. Version-manager trees
  count as gem's (`~/.rbenv`, `~/.rvm`, `~/.asdf/installs/ruby`,
  `~/.local/share/mise`, `~/.rubies`), whole conda installs as conda's
  (`~/miniconda3`, `~/anaconda3`, `~/micromamba`, `~/.local/share/conda`,
  `/opt/conda`, `CONDA_PREFIX`), `~/.pnpm-store` and `PNPM_HOME` as
  pnpm's, and the XDG dirs as ghcup's under `GHCUP_USE_XDG_DIRS`.
  Covered: npm, yarn, pnpm, go, pip, conda, uv, pixi, gem, deno, ghcup, `cargo cache`, yay/paru,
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
