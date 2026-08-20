use crate::ctx::{Ctx, command_exists};
use crate::walk::{find_dirs, find_files};

pub fn run(ctx: &Ctx) {
    find_dirs(&ctx.scan_root, &[], |_, name| name == "__pycache__").iter().for_each(|d| ctx.remove_dir(d));
    find_files(&ctx.scan_root, &[], |_, name| {
        name.ends_with(".pyc") || name.ends_with(".pyo") || name.ends_with(".pyd")
    })
    .iter()
    .for_each(|f| ctx.remove_file(f));

    for dirname in [".pytest_cache", ".mypy_cache", ".ruff_cache", ".tox"] {
        find_dirs(&ctx.scan_root, &[], |_, name| name == dirname).iter().for_each(|d| ctx.remove_dir(d));
    }
    find_dirs(&ctx.scan_root, &[], |_, name| name.ends_with(".egg-info"))
        .iter()
        .for_each(|d| ctx.remove_dir(d));

    if command_exists("pip") {
        ctx.run_cmd("pip", &["cache", "purge"]);
    }
    if command_exists("conda") {
        ctx.run_cmd("conda", &["clean", "--all", "-y"]);
    }
    if command_exists("uv") {
        ctx.run_cmd("uv", &["cache", "clean"]);
    }

    // Pixi — global rattler cache (conda pkgs, pypi wheels, repodata, etc.)
    // lives at ~/.cache/rattler regardless of project; clear it via pixi's
    // own command (handles all subdirs) plus a direct rm as a fallback for
    // leftovers if pixi itself is missing but the cache dir still exists.
    if command_exists("pixi") {
        ctx.run_cmd("pixi", &["clean", "cache", "--yes"]);
    }
    ctx.remove_dir(&ctx.home.join(".cache/rattler"));

    // Per-project ".pixi" dirs (local env, like node_modules) — safe to
    // remove entirely, `pixi install` rebuilds it from pixi.toml/pixi.lock.
    find_dirs(&ctx.scan_root, &[], |_, name| name == ".pixi").iter().for_each(|d| ctx.remove_dir(d));

    // Virtualenvs are opt-in (--clean-venvs) — unlike caches, wiping these
    // can break a project until `pip install -r requirements.txt` reruns.
    // "env" and "venv" are ordinary directory names; the pyvenv.cfg every
    // virtualenv carries is what makes one identifiable, so require it
    // rather than trusting the name.
    if ctx.clean_venvs {
        for dirname in [".venv", "venv", "env"] {
            find_dirs(&ctx.scan_root, &[], |p, name| name == dirname && p.join("pyvenv.cfg").is_file())
                .iter()
                .for_each(|d| ctx.remove_dir(d));
        }
    }
}
