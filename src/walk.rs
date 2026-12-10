use std::collections::HashMap;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use walkdir::WalkDir;

/// Directories we never bother descending into regardless of what a
/// section is looking for — they're either irrelevant (.git internals)
/// or explicitly excluded by the caller (e.g. "node_modules").
///
/// Snapshots are matched by name, not only at the `/.snapshots` path below:
/// snapper creates a `.snapshots` directory inside *every* subvolume, so a
/// plain `$HOME` walk reaches `/home/.snapshots` and finds a full copy of
/// yesterday's projects in it. Read-only snapshots would only produce a wall
/// of EROFS warnings; a writable one would actually lose the history.
const ALWAYS_SKIP: &[&str] = &[".git", ".snapshots", "timeshift-btrfs"];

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
    "/var/lib/flatpak",
    "/var/lib/libvirt",
    "/var/lib/snapd",
    // Read-only by design and enormous: a `--root /` walk would spend its
    // time indexing millions of store paths it can never remove.
    "/nix",
    // Removable media and manual mounts. `same_file_system` covers the
    // common case, but a bind mount from the same filesystem would not be.
    "/mnt",
    "/media",
];

/// The same storage, rootless. Podman and Docker keep per-user image layers
/// under $HOME, and a flatpak app's data tree is the same kind of place: full
/// of paths that look like build artifacts but belong to an installed image
/// or application. Matched as a path suffix, since $HOME is wherever the user
/// happens to live.
const HOME_SKIP_SUFFIXES: &[&str] = &[
    ".local/share/containers",
    ".local/share/docker",
    ".local/share/lxc",
    ".local/share/flatpak",
    ".var/app",
];

/// Every path under a scanned root, in depth-first pre-order, paired with
/// whether it is a directory.
type Entries = &'static [(PathBuf, bool)];

/// One traversal per root, reused by every section.
///
/// Sections ask for a dozen different things (target/, node_modules/,
/// __pycache__/, *.pyc, ...) and each `find_*` call used to walk the whole
/// tree again — around forty full traversals of `--root` per run. The tree is
/// walked once per root instead and every later query filters the recorded
/// entries in memory. The index is intentionally leaked: it lives until the
/// process exits anyway, and handing out `&'static` slices keeps the query
/// helpers free of lifetimes.
fn index_for(root: &Path) -> Entries {
    static INDEXES: OnceLock<Mutex<HashMap<PathBuf, Entries>>> = OnceLock::new();
    let cache = INDEXES.get_or_init(|| Mutex::new(HashMap::new()));

    let mut guard = cache.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(entries) = guard.get(root) {
        return entries;
    }
    let entries: Entries = Box::leak(build_index(root).into_boxed_slice());
    guard.insert(root.to_path_buf(), entries);
    entries
}

fn build_index(root: &Path) -> Vec<(PathBuf, bool)> {
    if !root.exists() {
        return Vec::new();
    }
    let mut entries = walk_one(root);

    // `same_file_system` keeps a wide root off external drives and network
    // shares, but it also stops at an ordinary mount boundary: with /home on
    // its own partition, `--root /` would never reach it. Walk that root too
    // when it sits inside the requested one on a different device.
    if let Some(extra) = extra_root() {
        let crosses_mount = device_of(extra) != device_of(root);
        if extra != root && extra.starts_with(root) && crosses_mount {
            entries.extend(walk_one(extra));
        }
    }
    entries
}

fn walk_one(root: &Path) -> Vec<(PathBuf, bool)> {
    let mut entries = Vec::new();
    // Never cross onto another mounted filesystem — keeps a wide `--root`
    // (e.g. "/") off external drives, network shares, and tmpfs mounts.
    let mut it = WalkDir::new(root).same_file_system(true).into_iter();
    while let Some(entry) = it.next() {
        let Ok(entry) = entry else { continue };
        if entry.depth() == 0 {
            continue; // never match the root itself
        }
        let is_dir = entry.file_type().is_dir();
        if is_dir {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy();
            if SYSTEM_SKIP_PATHS.contains(&path.to_string_lossy().as_ref())
                || ALWAYS_SKIP.contains(&name.as_ref())
                || HOME_SKIP_SUFFIXES.iter().any(|suffix| path.ends_with(suffix))
            {
                it.skip_current_dir();
                continue;
            }
        }
        entries.push((entry.path().to_path_buf(), is_dir));
    }
    entries
}

fn device_of(path: &Path) -> Option<u64> {
    std::fs::metadata(path).ok().map(|m| m.dev())
}

/// An additional root to index alongside a requested one when the two are on
/// different filesystems — set to $HOME by main, so a `--root /` run still
/// covers a separately mounted /home.
fn extra_root() -> Option<&'static Path> {
    EXTRA_ROOT.get().map(|p| p.as_path())
}

static EXTRA_ROOT: OnceLock<PathBuf> = OnceLock::new();

pub fn set_extra_root(path: PathBuf) {
    let _ = EXTRA_ROOT.set(path);
}

/// Filter the indexed entries for `root`, keeping those where the entry type
/// matches `is_dir` and `pred(path, file_name)` holds.
///
/// `skip` names directories the caller does not want to look inside; an entry
/// is dropped when any component below the root matches. A matching directory
/// also excludes everything beneath it — it is about to be deleted whole, so
/// nested matches would be redundant.
fn collect(
    root: &Path,
    skip: &[&str],
    is_dir: bool,
    pred: impl Fn(&Path, &str) -> bool,
) -> Vec<PathBuf> {
    let mut hits: Vec<PathBuf> = Vec::new();
    // The index is depth-first pre-order, so a matched directory's subtree is
    // contiguous: one active prefix is enough to skip it, and it clears as
    // soon as an entry outside it shows up. Keeping a list of every pruned
    // prefix instead would make this quadratic on a wide root.
    let mut pruned: Option<&Path> = None;

    for (path, entry_is_dir) in index_for(root) {
        if let Some(prefix) = pruned {
            if path.starts_with(prefix) {
                continue;
            }
            pruned = None;
        }
        if !skip.is_empty() && has_skipped_component(path, root, skip) {
            continue;
        }
        if *entry_is_dir != is_dir {
            continue;
        }
        let Some(name) = path.file_name().map(|n| n.to_string_lossy()) else {
            continue;
        };
        if pred(path, &name) {
            if *entry_is_dir {
                pruned = Some(path.as_path());
            }
            hits.push(path.clone());
        }
    }
    hits
}

fn has_skipped_component(path: &Path, root: &Path, skip: &[&str]) -> bool {
    let relative = path.strip_prefix(root).unwrap_or(path);
    // `to_str` borrows where `to_string_lossy` would allocate — this runs for
    // every component of every indexed entry.
    relative.components().any(|c| c.as_os_str().to_str().is_some_and(|s| skip.contains(&s)))
}

/// Find directories matching `pred(full_path, dir_name)`, ignoring anything
/// inside a directory named in `skip` (in addition to `.git`).
pub fn find_dirs(root: &Path, skip: &[&str], pred: impl Fn(&Path, &str) -> bool) -> Vec<PathBuf> {
    collect(root, skip, true, pred)
}

/// Find files matching `pred(full_path, file_name)`, ignoring anything inside
/// a directory named in `skip`.
pub fn find_files(root: &Path, skip: &[&str], pred: impl Fn(&Path, &str) -> bool) -> Vec<PathBuf> {
    collect(root, skip, false, pred)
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
        // `is_file` like the plain names above: a directory or a dangling
        // link that happens to end in ".csproj" is not a project file.
        globs.iter().any(|g| name.ends_with(&g[1..]) && name.len() > g.len() - 1) && e.path().is_file()
    })
}
