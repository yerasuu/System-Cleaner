# Development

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
only ever runs as a dry run. It reads the argv the way the binary does, so
`--exclude -n` is an exclude, not a dry run. A test that cannot check what
it is for (as root, or without `chattr`) prints a `SKIPPED:` line that
shows even in a passing run, rather than passing silently. One host-dependent walk over the real
filesystem is `#[ignore]`d and runs on demand only.
