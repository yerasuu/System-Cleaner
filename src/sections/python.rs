use crate::ctx::{Ctx, command_exists};
use crate::walk::{find_dirs, find_files, parent_has_marker, path_contains};
use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

/// node_modules holds vendored python fixtures in some packages; whatever is
/// in there goes with the directory itself in the node section.
const SKIP: &[&str] = &["node_modules"];

pub fn run(ctx: &Ctx) {
    // Python never imports a __pycache__ entry whose source is gone (PEP
    // 3147), so the whole directory is always regenerable.
    find_dirs(&ctx.scan_root, SKIP, |_, name| name == "__pycache__").iter().for_each(|d| ctx.remove_dir(d));
    // Outside __pycache__ a .pyc/.pyo may be all there is: sourceless
    // distributions (Ren'Py games, frozen apps in Wine prefixes) ship only
    // bytecode and nothing rebuilds it. Only a legacy Python 2 cache file
    // with its .py beside it goes. `.pyd` is not bytecode at all but a
    // Windows extension module (a DLL), so it is never touched.
    find_files(&ctx.scan_root, SKIP, |p, name| {
        (name.ends_with(".pyc") || name.ends_with(".pyo")) && has_source_beside(p)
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
        // pip.conf can move the cache too; `pip cache dir` knows.
        let mut cache = ctx.tool_paths(&[".cache/pip"], &[("XDG_CACHE_HOME", "pip"), ("PIP_CACHE_DIR", "")]);
        cache.extend(ctx.queried_paths("pip", &["cache", "dir"]));
        ctx.run_cmd_on("pip", &["cache", "purge"], &cache);
    }
    if command_exists("conda") {
        // The usual installs, whole: `pkgs_dirs` in a .condarc can point
        // anywhere below them, and conda has no quick read-only query for
        // it. A conda living elsewhere is only covered through
        // CONDA_PKGS_DIRS / CONDA_PREFIX.
        let pkgs = ctx.tool_paths(
            &[
                ".conda",
                "miniconda3",
                "anaconda3",
                "miniforge3",
                "mambaforge",
                "micromamba",
                ".local/share/conda",
                "/opt/conda",
            ],
            &[("CONDA_PKGS_DIRS", ""), ("CONDA_PREFIX", "")],
        );
        ctx.run_cmd_on("conda", &["clean", "--all", "-y"], &pkgs);
    }
    if command_exists("uv") {
        let cache = ctx.tool_paths(&[".cache/uv"], &[("XDG_CACHE_HOME", "uv"), ("UV_CACHE_DIR", "")]);
        ctx.run_cmd_on("uv", &["cache", "clean"], &cache);
    }

    // Pixi — global rattler cache (conda pkgs, pypi wheels, repodata, etc.)
    // lives at ~/.cache/rattler regardless of project; clear it via pixi's
    // own command (handles all subdirs) plus a direct rm as a fallback for
    // leftovers if pixi itself is missing but the cache dir still exists.
    if command_exists("pixi") {
        let cache = ctx.tool_paths(
            &[".cache/rattler"],
            &[("XDG_CACHE_HOME", "rattler"), ("RATTLER_CACHE_DIR", ""), ("PIXI_CACHE_DIR", "")],
        );
        ctx.run_cmd_on("pixi", &["clean", "cache", "--yes"], &cache);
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
        find_dirs(&ctx.scan_root, SKIP, |_, name| name == ".tox").iter().for_each(|d| ctx.remove_dir(d));
        find_dirs(&ctx.scan_root, SKIP, |p, name| name == ".pixi" && is_pixi_project_env(ctx, p))
            .iter()
            .for_each(|d| ctx.remove_dir(d));
        for dirname in [".venv", "venv", "env"] {
            find_dirs(&ctx.scan_root, SKIP, |p, name| name == dirname && p.join("pyvenv.cfg").is_file())
                .iter()
                .for_each(|d| ctx.remove_dir(d));
        }
    }
}

/// `~/.pixi` is not a project environment but pixi's own installation: the
/// `pixi` binary in `bin/` and every `pixi global install` tool in `envs/`.
/// Only a `.pixi` next to the manifest that would recreate it qualifies —
/// `pixi.toml`, its `pixi.lock`, or a `pyproject.toml` with a `[tool.pixi]`
/// table — and never the one directly in `$HOME`, whatever sits beside it.
fn is_pixi_project_env(ctx: &Ctx, path: &Path) -> bool {
    let Some(project) = path.parent() else {
        return false;
    };
    if project == ctx.home {
        return false;
    }
    if parent_has_marker(path, &["pixi.toml", "pixi.lock"]) {
        return true;
    }
    let pyproject = project.join("pyproject.toml");
    pyproject.is_file() && std::fs::read_to_string(&pyproject).is_ok_and(|text| has_pixi_table(&text))
}

/// A `[tool.pixi]` table or one of its subtables (`[tool.pixi.tasks]`) as a
/// header of its own line. A substring match also took `[tool.pixi-pack]`,
/// some other tool's table, and a `[tool.pixi` inside a string or comment.
fn has_pixi_table(pyproject: &str) -> bool {
    pyproject.lines().map(str::trim_start).any(|line| {
        line.strip_prefix("[tool.pixi").is_some_and(|rest| rest.starts_with(']') || rest.starts_with('.'))
    })
}

/// True when `foo.pyc`/`foo.pyo` has `foo.py` as a regular file beside it.
/// Built from the raw name bytes, dropping the final `c`/`o`:
/// `Path::with_extension` reads a name like `..pyc` differently, and the
/// lossy string the walker matches on would miss a non-UTF-8 name.
fn has_source_beside(path: &Path) -> bool {
    let Some(name) = path.file_name() else {
        return false;
    };
    let Some((_, source)) = name.as_bytes().split_last() else {
        return false;
    };
    path.with_file_name(OsStr::from_bytes(source)).is_file()
}
