use std::path::{Path, PathBuf};
use walkdir::WalkDir;

/// Directories we never bother descending into regardless of what a
/// section is looking for — they're either irrelevant (.git internals)
/// or explicitly excluded by the caller (e.g. "node_modules").
const ALWAYS_SKIP: &[&str] = &[".git"];

/// Absolute paths never descended into, no matter the scan root — pseudo
/// filesystems and recovery dirs where "find a dir named X" has no business
/// looking. Matched by exact path, not by name, so a real project directory
/// that happens to be called "run" or "dev" is never caught by accident.
/// Snapshot and container-storage roots are listed too: they sit on the same
/// filesystem (so `same_file_system` does not exclude them) and are full of
/// paths that look exactly like build artifacts — an overlay2 layer holds the
/// image's own node_modules, a snapper snapshot holds yesterday's copy of
/// everything.
const SYSTEM_SKIP_PATHS: &[&str] = &[
    "/proc",
    "/sys",
    "/dev",
    "/run",
    "/lost+found",
    "/boot",
    "/.snapshots",
    "/timeshift",
    "/var/lib/docker",
    "/var/lib/containers",
    "/var/lib/lxc",
    "/var/lib/machines",
];

/// Walk `root` collecting entries where `is_dir` matches the entry type and
/// `pred(path, file_name)` returns true. Once an entry matches, its subtree
/// is not descended into (it's about to be deleted whole, so nested matches
/// would be redundant and — for huge trees like node_modules — wasteful to
/// even visit).
fn walk_collect(
    root: &Path,
    skip: &[&str],
    is_dir: bool,
    pred: impl Fn(&Path, &str) -> bool,
) -> Vec<PathBuf> {
    if !root.exists() {
        return Vec::new();
    }
    let mut hits = Vec::new();
    // Never cross onto another mounted filesystem — keeps a wide `--root`
    // (e.g. "/") off external drives, network shares, and tmpfs mounts.
    let mut it = WalkDir::new(root).same_file_system(true).into_iter();
    while let Some(entry) = it.next() {
        let entry = match entry {
            Ok(e) => e,
            Err(_) => continue,
        };
        if entry.depth() == 0 {
            continue; // never match the root itself
        }
        let entry_is_dir = entry.file_type().is_dir();
        let fname = entry.file_name().to_string_lossy().into_owned();

        if entry_is_dir && SYSTEM_SKIP_PATHS.contains(&entry.path().to_string_lossy().as_ref()) {
            it.skip_current_dir();
            continue;
        }
        if entry_is_dir && (ALWAYS_SKIP.contains(&fname.as_str()) || skip.contains(&fname.as_str()))
        {
            it.skip_current_dir();
            continue;
        }
        if entry_is_dir != is_dir {
            continue;
        }
        if pred(entry.path(), &fname) {
            hits.push(entry.path().to_path_buf());
            if entry_is_dir {
                it.skip_current_dir();
            }
        }
    }
    hits
}

/// Find directories matching `pred(full_path, dir_name)`, pruning descent
/// into anything in `skip` (in addition to `.git`).
pub fn find_dirs(root: &Path, skip: &[&str], pred: impl Fn(&Path, &str) -> bool) -> Vec<PathBuf> {
    walk_collect(root, skip, true, pred)
}

/// Find files matching `pred(full_path, file_name)`, pruning descent into
/// anything in `skip`.
pub fn find_files(root: &Path, skip: &[&str], pred: impl Fn(&Path, &str) -> bool) -> Vec<PathBuf> {
    walk_collect(root, skip, false, pred)
}

/// True if any path component's string form contains `needle` — the Rust
/// equivalent of find's `-path "*needle*"` heuristic used by the original
/// script to scope generic names (like "build") to specific ecosystems.
pub fn path_contains(path: &Path, needle: &str) -> bool {
    path.to_string_lossy().contains(needle)
}

/// True if `path`'s parent directory holds any of `markers` as a file.
///
/// Generic directory names — target, build, lib, bin, vendor, dist — are
/// everywhere on a Linux system, so matching on the name alone is unsafe as
/// soon as `--root` widens past $HOME (kernel headers alone ship two dirs
/// named "target"). Requiring the build file that would have produced the
/// directory scopes each match to a real project.
///
/// A marker of the form `*.ext` matches any file with that extension.
pub fn parent_has_marker(path: &Path, markers: &[&str]) -> bool {
    let Some(parent) = path.parent() else {
        return false;
    };
    let (globs, names): (Vec<&&str>, Vec<&&str>) =
        markers.iter().partition(|m| m.starts_with("*."));

    if names.iter().any(|name| parent.join(name).is_file()) {
        return true;
    }
    if globs.is_empty() {
        return false;
    }
    let Ok(entries) = std::fs::read_dir(parent) else {
        return false;
    };
    entries.filter_map(|e| e.ok()).any(|e| {
        let name = e.file_name().to_string_lossy().into_owned();
        globs.iter().any(|g| name.ends_with(&g[1..]) && name.len() > g.len() - 1)
    })
}
