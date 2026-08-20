use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

/// Shared state and side-effecting primitives every section uses.
/// Centralizing removal/exec here means dry-run, logging, and error
/// handling only need to be correct in one place.
pub struct Ctx {
    pub home: PathBuf,
    /// Root for recursive artifact search (target/, node_modules/, ...).
    /// Defaults to `home`; `--root` widens it, e.g. to `/` for a whole-system
    /// sweep. Fixed known paths (~/.cargo/..., ~/.cache/...) always resolve
    /// against `home`, never against this — a wider scan_root must never
    /// change where those land.
    pub scan_root: PathBuf,
    pub dry_run: bool,
    pub clean_venvs: bool,
    /// Opt-in for `docker/podman system prune --volumes`. Off by default:
    /// prune removes every volume no running container references, named
    /// ones included, so a stopped project's database volume goes with it.
    pub prune_volumes: bool,
}

impl Ctx {
    pub fn remove_dir(&self, path: &Path) {
        if !path.exists() || !owned_by_us(path) {
            return;
        }
        if self.dry_run {
            println!("[DRY] rm -rf '{}'", path.display());
        } else {
            println!("[RUN] rm -rf '{}'", path.display());
            if let Err(e) = std::fs::remove_dir_all(path) {
                eprintln!("[WARN] failed to remove '{}': {e}", path.display());
            }
        }
    }

    pub fn remove_file(&self, path: &Path) {
        if !path.exists() || !owned_by_us(path) {
            return;
        }
        if self.dry_run {
            println!("[DRY] rm '{}'", path.display());
        } else {
            println!("[RUN] rm '{}'", path.display());
            if let Err(e) = std::fs::remove_file(path) {
                eprintln!("[WARN] failed to remove '{}': {e}", path.display());
            }
        }
    }

    /// Run an external command with args passed as a real argv array — never
    /// through a shell, so there is no quoting/injection surface at all.
    /// Skipped entirely in dry-run.
    pub fn run_cmd(&self, program: &str, args: &[&str]) {
        let display = format!("{program} {}", args.join(" "));
        if self.dry_run {
            println!("[DRY] {display}");
            return;
        }
        println!("[RUN] {display}");
        match Command::new(program).args(args).status() {
            Ok(status) if !status.success() => {
                eprintln!("[WARN] command exited {status}: {display}");
            }
            Err(e) => eprintln!("[WARN] failed to run '{display}': {e}"),
            _ => {}
        }
    }

    /// Read-only query (e.g. `pacman -Qtdq`) — always runs, even in dry-run,
    /// since it mutates nothing and later steps need its output to decide
    /// what to show.
    pub fn query(&self, program: &str, args: &[&str]) -> Option<String> {
        Command::new(program)
            .args(args)
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
    }
}

/// Uid of the running process, read from the owner of `/proc/self` — avoids
/// pulling in libc just for `getuid()`. `None` when /proc is unavailable, in
/// which case ownership checks are skipped rather than blocking every
/// removal.
pub fn current_uid() -> Option<u32> {
    static UID: OnceLock<Option<u32>> = OnceLock::new();
    *UID.get_or_init(|| std::fs::metadata("/proc/self").ok().map(|m| m.uid()))
}

/// True unless the path is demonstrably owned by another user. A wide
/// `--root` (or the /tmp sweep) reaches system-owned trees like
/// /usr/lib/.../__pycache__ that belong to the package manager, not to us —
/// removing them would fail with EPERM and drown the run in warnings, so
/// they are skipped silently instead. Uses `symlink_metadata` so a symlink
/// is judged by its own owner, not its target's.
pub fn owned_by_us(path: &Path) -> bool {
    let Some(uid) = current_uid() else {
        return true;
    };
    std::fs::symlink_metadata(path).map(|m| m.uid() == uid).unwrap_or(false)
}

/// Manual PATH lookup instead of pulling in the `which` crate for one check.
/// The execute bit is part of the test: a plain file named `docker` sitting
/// in PATH is not a runnable docker.
pub fn command_exists(name: &str) -> bool {
    let Some(path_var) = std::env::var_os("PATH") else {
        return false;
    };
    std::env::split_paths(&path_var).any(|dir| {
        std::fs::metadata(dir.join(name)).is_ok_and(|m| m.is_file() && m.mode() & 0o111 != 0)
    })
}

/// True when `path` was last modified at least `age` ago. Used to leave
/// freshly written files (an open editor's swap file, an in-flight download)
/// alone.
pub fn older_than(path: &Path, age: std::time::Duration) -> bool {
    std::fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|modified| std::time::SystemTime::now().duration_since(modified).ok())
        .is_some_and(|elapsed| elapsed >= age)
}

pub fn dir_size(path: &Path) -> u64 {
    if !path.exists() {
        return 0;
    }
    walkdir::WalkDir::new(path)
        .into_iter()
        .filter_map(|e| e.ok())
        .filter_map(|e| e.metadata().ok())
        .filter(|m| m.is_file())
        .map(|m| m.len())
        .sum()
}
