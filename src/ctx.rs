use std::io::Read;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

/// Upper bound on paths handed to a single external command. Well under
/// ARG_MAX, and it keeps a `sudo rm` on a log directory with thousands of
/// rotated files from failing wholesale with E2BIG.
const MAX_ARGS_PER_CALL: usize = 128;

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
    /// Opt-in for removing language environments (virtualenvs, .tox, .pixi,
    /// _opam, .dart_tool). They look like caches and are not: restoring one
    /// takes a download and a rebuild.
    pub clean_venvs: bool,
    /// Opt-in for `docker/podman system prune --volumes`. Off by default:
    /// prune removes every volume no running container references, named
    /// ones included, so a stopped project's database volume goes with it.
    pub prune_volumes: bool,
    /// Whether sudo can be used, resolved on the first privileged step and
    /// remembered. Lazy on purpose: a run that never needs root — `--section
    /// misc` — must not ask for a password, and a run that does should ask
    /// exactly once rather than at each of two dozen call sites.
    pub sudo: OnceLock<bool>,
    /// Opt-in for wiping ~/.m2/repository, which also holds locally
    /// installed artifacts that exist in no remote repository.
    pub clean_maven_repo: bool,
    /// Paths the user protected with `--exclude`, canonicalized. Nothing at
    /// or below one of these is ever removed, and neither is any ancestor of
    /// one — an `rm -rf` on the parent would take the protected tree along.
    pub excludes: Vec<PathBuf>,
    /// Paths left alone because `--exclude` covers them.
    pub protected: AtomicUsize,
    /// Paths left alone because another user owns them. Counted so the run
    /// can say so at the end instead of silently freeing nothing — a
    /// node_modules created by a root-running container is the usual case.
    pub skipped_foreign: AtomicUsize,
    /// Removals that errored and commands that exited non-zero. Drives the
    /// process exit status: a run that warned its way through four hundred
    /// failures used to be indistinguishable from a clean one to anything
    /// calling this from a script.
    pub failures: AtomicUsize,
}

impl Ctx {
    /// True when `--exclude` covers `path`, either because it sits inside a
    /// protected tree or because it contains one.
    ///
    /// Excludes are canonical, a removal path need not be: `~/.cache` linked
    /// to another disk makes `~/.cache/mozilla` and the canonical exclude
    /// two spellings of one directory. The path is therefore also compared
    /// with its parent resolved, and fully resolved, so that neither a
    /// symlinked ancestor nor a protected link target slips through.
    pub fn is_protected(&self, path: &Path) -> bool {
        if self.excludes.is_empty() {
            return false;
        }
        let covered = |p: &Path| self.excludes.iter().any(|ex| p.starts_with(ex) || ex.starts_with(p));
        let through_parent = || {
            let parent = path.parent()?.canonicalize().ok()?;
            Some(parent.join(path.file_name()?))
        };
        covered(path)
            || through_parent().is_some_and(|real| covered(&real))
            || path.canonicalize().is_ok_and(|real| covered(&real))
    }

    fn protect(&self, path: &Path) -> bool {
        if self.is_protected(path) {
            self.protected.fetch_add(1, Ordering::Relaxed);
            return true;
        }
        false
    }

    pub fn remove_dir(&self, path: &Path) {
        // Drops a trailing slash or `/.`: with one, lstat resolves a symlink
        // and reports the directory behind it, and remove_dir_all then
        // empties that directory before failing on the link itself.
        let path = &path.components().collect::<PathBuf>();
        // symlink_metadata, not `exists()`: the latter follows the link, so a
        // dangling symlink reported as missing and was left behind forever.
        let Ok(metadata) = std::fs::symlink_metadata(path) else {
            return;
        };
        if self.protect(path) {
            return;
        }
        if !owned_by_us(path) {
            self.skipped_foreign.fetch_add(1, Ordering::Relaxed);
            return;
        }
        // A symlink to a directory is not a directory: remove_dir_all fails
        // on it with ENOTDIR. Unlink the link and leave the target alone.
        if metadata.file_type().is_symlink() {
            self.remove_file(path);
            return;
        }
        if self.dry_run {
            println!("[DRY] rm -rf '{}'", path.display());
        } else {
            println!("[RUN] rm -rf '{}'", path.display());
            if let Err(e) = remove_dir_all_retrying(path) {
                eprintln!("[WARN] failed to remove '{}': {e}", path.display());
                self.failures.fetch_add(1, Ordering::Relaxed);
            }
        }
    }

    pub fn remove_file(&self, path: &Path) {
        if std::fs::symlink_metadata(path).is_err() {
            return;
        }
        if self.protect(path) {
            return;
        }
        if !owned_by_us(path) {
            self.skipped_foreign.fetch_add(1, Ordering::Relaxed);
            return;
        }
        if self.dry_run {
            println!("[DRY] rm '{}'", path.display());
        } else {
            println!("[RUN] rm '{}'", path.display());
            if let Err(e) = std::fs::remove_file(path) {
                eprintln!("[WARN] failed to remove '{}': {e}", path.display());
                self.failures.fetch_add(1, Ordering::Relaxed);
            }
        }
    }

    fn sudo_usable(&self) -> bool {
        *self.sudo.get_or_init(sudo_available)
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
        if program == "sudo" && !self.sudo_usable() {
            println!("[SKIP] no sudo credentials — {display}");
            return;
        }
        println!("[RUN] {display}");
        match Command::new(program).args(args).status() {
            Ok(status) if !status.success() => {
                eprintln!("[WARN] command exited {status}: {display}");
                self.failures.fetch_add(1, Ordering::Relaxed);
            }
            Err(e) => {
                eprintln!("[WARN] failed to run '{display}': {e}");
                self.failures.fetch_add(1, Ordering::Relaxed);
            }
            _ => {}
        }
    }

    /// `run_cmd` for a command that deletes inside `targets` — a tool
    /// clearing its own cache (`npm cache clean`, `go clean -modcache`,
    /// `docker system prune`). The tool decides for itself what to remove
    /// there, so `--exclude` cannot be applied path by path: when any target
    /// is protected (at, below or above an exclude, by the same rule as
    /// `remove_dir`) the whole command is skipped with a `[SKIP]` line and
    /// counted as protected. Dry run or not, so the preview says so too.
    pub fn run_cmd_on(&self, program: &str, args: &[&str], targets: &[PathBuf]) {
        if let Some(covered) = targets.iter().find(|target| self.is_protected(target)) {
            println!(
                "[SKIP] --exclude covers '{}' — {program} {}",
                covered.display(),
                args.join(" ")
            );
            self.protected.fetch_add(1, Ordering::Relaxed);
            return;
        }
        self.run_cmd(program, args);
    }

    /// The places a tool keeps the data its own clean command deletes, for
    /// `run_cmd_on`. `defaults` are relative to `$HOME` unless absolute;
    /// `env` pairs a variable that relocates the data with the subpath
    /// below it (`("XDG_CACHE_HOME", "pip")`, `("GOMODCACHE", "")`). A
    /// variable may hold a list (`GOPATH`, `GEM_PATH` split on `:`,
    /// `CONDA_PKGS_DIRS` on `,`); every absolute entry counts. Default and
    /// relocated paths are both listed: a target too many only makes the
    /// command skip more often, a target too few would let it run over an
    /// excluded cache.
    pub fn tool_paths(&self, defaults: &[&str], env: &[(&str, &str)]) -> Vec<PathBuf> {
        let mut paths: Vec<PathBuf> = defaults.iter().map(|rel| self.home.join(rel)).collect();
        for (var, sub) in env {
            let Some(value) = std::env::var_os(var) else {
                continue;
            };
            let value = value.to_string_lossy().into_owned();
            for entry in value.split([':', ',']) {
                let base = Path::new(entry);
                if base.is_absolute() {
                    paths.push(if sub.is_empty() { base.to_path_buf() } else { base.join(sub) });
                }
            }
        }
        paths
    }

    /// The data locations a tool reports for itself (`gem env gempath`,
    /// `go env GOCACHE GOMODCACHE`), for `run_cmd_on` targets alongside
    /// `tool_paths`. Those catch a location set through an env var; one set
    /// in the tool's own config file, or by a version manager, only the tool
    /// knows.
    ///
    /// Asked only when an `--exclude` is present: without one `run_cmd_on`
    /// skips nothing, and a run should not start a dozen tools for nothing.
    /// Every line of output, and every `:`-separated entry of it, that is an
    /// absolute path counts; anything else is ignored. A tool that fails,
    /// hangs past `QUERY_TIMEOUT` or prints nothing adds nothing — the
    /// defaults still apply, and the run goes on.
    pub fn queried_paths(&self, program: &str, args: &[&str]) -> Vec<PathBuf> {
        if self.excludes.is_empty() {
            return Vec::new();
        }
        let Some(output) = query_bounded(program, args) else {
            return Vec::new();
        };
        output
            .lines()
            .flat_map(|line| std::iter::once(line).chain(line.split(':')))
            .map(|entry| Path::new(entry.trim()))
            .filter(|path| path.is_absolute())
            .map(Path::to_path_buf)
            .collect()
    }

    /// Run `program` once per chunk of `paths`, each chunk preceded by
    /// `fixed` (e.g. `["rm", "-f"]` for a sudo call). A single invocation
    /// with thousands of paths would hit ARG_MAX and fail entirely.
    pub fn run_cmd_batched(&self, program: &str, fixed: &[&str], paths: &[String]) {
        // These paths are handed to an external `rm` instead of going through
        // `remove_file`, so `--exclude` has to be applied here too — the
        // command would happily delete a protected path.
        let allowed: Vec<&str> = paths
            .iter()
            .filter(|path| !self.protect(Path::new(path.as_str())))
            .map(|path| path.as_str())
            .collect();
        for chunk in allowed.chunks(MAX_ARGS_PER_CALL) {
            let mut args: Vec<&str> = fixed.to_vec();
            args.extend(chunk);
            self.run_cmd(program, &args);
        }
    }

    /// Remove `path` only if it is an empty directory — `remove_dir` fails
    /// rather than recursing, which is the point.
    pub fn remove_empty_dir(&self, path: &Path) {
        if self.protect(path) {
            return;
        }
        if !owned_by_us(path) {
            return;
        }
        if self.dry_run {
            // Nothing was deleted, so every directory still looks non-empty;
            // reporting them all would be noise.
            return;
        }
        if std::fs::remove_dir(path).is_ok() {
            println!("[RUN] rmdir '{}'", path.display());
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

/// Longest a `queried_paths` tool may take. `docker info` against a daemon
/// that accepts the connection and never answers would otherwise hold the
/// whole run.
const QUERY_TIMEOUT: Duration = Duration::from_secs(10);

/// More than any path list a tool prints; a runaway output is cut here
/// rather than read into memory.
const QUERY_MAX_OUTPUT: u64 = 1 << 20;

/// `program args` with stdin and stderr closed off, its stdout if it exits
/// 0 within `QUERY_TIMEOUT`. A tool still running then is killed. The
/// output is read on its own thread, so neither a full pipe nor a
/// grandchild holding stdout open can stall the wait.
fn query_bounded(program: &str, args: &[&str]) -> Option<String> {
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let stdout = child.stdout.take()?;
    let (sender, receiver) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut buffer = Vec::new();
        let read = stdout.take(QUERY_MAX_OUTPUT).read_to_end(&mut buffer).map(|_| buffer);
        // The receiver is gone once the query timed out; nothing to tell.
        let _ = sender.send(read);
    });
    let deadline = Instant::now() + QUERY_TIMEOUT;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(10)),
            _ => {
                // Best effort: a child that is already gone cannot be killed.
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    };
    if !status.success() {
        return None;
    }
    let remaining = deadline.saturating_duration_since(Instant::now());
    let bytes = receiver.recv_timeout(remaining).ok()?.ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// Asks sudo for credentials once, up front, instead of letting each of the
/// two dozen privileged steps prompt on its own. A run with no terminal (a
/// cron job started with `-y`) would otherwise sit through sudo's password
/// timeout that many times over, and every one of them would then count as a
/// failed step.
///
/// `sudo -n -v` first, since a cached credential or a NOPASSWD rule needs no
/// prompt at all; only if that fails is the user asked.
fn sudo_available() -> bool {
    if !command_exists("sudo") {
        return false;
    }
    if Command::new("sudo").args(["-n", "-v"]).status().is_ok_and(|s| s.success()) {
        return true;
    }
    println!();
    println!("Some steps need root (package cache, journal, /var/log).");
    let granted = Command::new("sudo").arg("-v").status().is_ok_and(|s| s.success());
    if !granted {
        println!("No sudo credentials — every privileged step will be skipped.");
    }
    granted
}

/// Uid of the running process, read from the owner of `/proc/self` — avoids
/// pulling in libc just for `getuid()`. `None` when /proc is unavailable, in
/// which case ownership checks are skipped rather than blocking every
/// removal.
pub fn current_uid() -> Option<u32> {
    static UID: OnceLock<Option<u32>> = OnceLock::new();
    *UID.get_or_init(|| {
        std::fs::metadata("/proc/self").ok().map(|m| m.uid()).or_else(|| {
            // No /proc (minimal container): fall back to `id -u` rather than
            // giving up, since a None here disables the ownership guard for
            // the whole run.
            Command::new("id")
                .arg("-u")
                .output()
                .ok()
                .filter(|o| o.status.success())
                .and_then(|o| String::from_utf8_lossy(&o.stdout).trim().parse().ok())
        })
    })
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

/// `remove_dir_all`, retried while the directory keeps coming back non-empty.
/// A running app (a browser's cache dir, say) can recreate files between the
/// walk that empties a directory and the rmdir that follows, which fails the
/// whole removal with ENOTEMPTY although a second pass finishes it.
fn remove_dir_all_retrying(path: &Path) -> std::io::Result<()> {
    let mut attempts = 0;
    loop {
        match std::fs::remove_dir_all(path) {
            Err(e) if e.kind() == std::io::ErrorKind::DirectoryNotEmpty && attempts < 3 => {
                attempts += 1;
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            other => return other,
        }
    }
}
