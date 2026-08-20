use crate::ctx::{Ctx, command_exists};
use crate::walk::{find_dirs, find_files, path_contains};

/// node_modules holds vendored python fixtures in some packages; whatever is
/// in there goes with the directory itself in the node section.
const SKIP: &[&str] = &["node_modules"];

pub fn run(ctx: &Ctx) {
    find_dirs(&ctx.scan_root, SKIP, |_, name| name == "__pycache__").iter().for_each(|d| ctx.remove_dir(d));
    find_files(&ctx.scan_root, SKIP, |_, name| {
        name.ends_with(".pyc") || name.ends_with(".pyo") || name.ends_with(".pyd")
    })
    .iter()
    .for_each(|f| ctx.remove_file(f));

    for dirname in [".pytest_cache", ".mypy_cache", ".ruff_cache"] {
        find_dirs(&ctx.scan_root, SKIP, |_, name| name == dirname).iter().for_each(|d| ctx.remove_dir(d));
    }
    // An .egg-info under site-packages/dist-packages is the metadata pip and
    // importlib read to know a package is installed — deleting it silently
    // uninstalls editable installs. Only the one a build leaves in the
    // project root is regenerable.
    find_dirs(&ctx.scan_root, SKIP, |p, name| {
        name.ends_with(".egg-info")
            && !path_contains(p, "site-packages")
            && !path_contains(p, "dist-packages")
    })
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

    // Environments are opt-in (--clean-venvs) — unlike caches, wiping one
    // breaks the project until its dependencies are downloaded and rebuilt.
    // ".tox" and ".pixi" are exactly that: whole interpreter environments,
    // not caches, so they belong behind the same flag as a virtualenv.
    //
    // "env" and "venv" are ordinary directory names; the pyvenv.cfg every
    // virtualenv carries is what makes one identifiable, so require it
    // rather than trusting the name.
    if ctx.clean_venvs {
        for dirname in [".tox", ".pixi"] {
            find_dirs(&ctx.scan_root, SKIP, |_, name| name == dirname)
                .iter()
                .for_each(|d| ctx.remove_dir(d));
        }
        for dirname in [".venv", "venv", "env"] {
            find_dirs(&ctx.scan_root, SKIP, |p, name| name == dirname && p.join("pyvenv.cfg").is_file())
                .iter()
                .for_each(|d| ctx.remove_dir(d));
        }
    }
}
