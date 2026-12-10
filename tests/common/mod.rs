//! Sandbox shared by the `safety_*` suites.
//!
//! The binary under test deletes files, so nothing here ever lets it see the
//! machine it runs on: every spawn gets a cleared environment, a `HOME` and
//! a working directory inside one `TempDir`, and a `PATH` holding only fake
//! executables that record their arguments. `assert_sandboxed` panics the
//! test (never the program) when that does not hold.

// Each test binary compiles this module and uses a different subset of it.
#![allow(dead_code)]

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::{OsStr, OsString};
use std::io::Write;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{FileTypeExt, MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::sync::atomic::AtomicUsize;
use std::time::{Duration, SystemTime};
use system_cleaner::ctx::Ctx;

pub const DAY: Duration = Duration::from_secs(24 * 3600);

/// Sections whose live run reaches outside `$HOME`/`--root` no matter what
/// the environment says: `system` sweeps the real /tmp and /var/tmp.
const NEVER_LIVE: &[&str] = &["system"];

/// Every section that may run live inside the sandbox.
pub const LIVE_SECTIONS: &[&str] = &[
    "pkg",
    "aur",
    "cpp",
    "rust",
    "go",
    "node",
    "python",
    "java",
    "haskell",
    "zig",
    "other",
    "editors",
    "env",
    "containers",
    "misc",
    "nix",
    "steam",
    "flatpak",
];

/// Opt-in flags that widen what a run removes.
pub const EVERY_OPT_IN: &[&str] = &["--clean-venvs", "--clean-maven-repo", "--prune-volumes"];

/// Builds an argv out of mixed `&str` / `Path` values.
#[macro_export]
macro_rules! argv {
    ($($arg:expr),* $(,)?) => {
        vec![$(::std::ffi::OsStr::new(&$arg).to_os_string()),*]
    };
}

/// Panics unless `path` resolves strictly inside the system temp dir and the
/// real `$HOME` is not at or below it. Returns the canonical path.
pub fn assert_sandboxed(path: &Path) -> PathBuf {
    let tmp = std::env::temp_dir()
        .canonicalize()
        .expect("system temp dir must resolve");
    let real = path
        .canonicalize()
        .unwrap_or_else(|e| panic!("SAFETY: cannot resolve {}: {e}", path.display()));
    assert!(
        real.starts_with(&tmp) && real != tmp,
        "SAFETY: {} is not inside the system temp dir {}",
        real.display(),
        tmp.display()
    );
    if let Some(home) = std::env::var_os("HOME").and_then(|h| PathBuf::from(h).canonicalize().ok()) {
        assert!(
            !home.starts_with(&real),
            "SAFETY: the real $HOME sits inside {}",
            real.display()
        );
    }
    real
}

pub fn running_as_root() -> bool {
    std::fs::metadata("/proc/self").map(|m| m.uid() == 0).unwrap_or(false)
}

/// Writes a `SKIPPED:` line straight to the process's stderr. Not through
/// `eprintln!`: the test harness captures that and shows it only for a
/// failing test, so a test that skipped its checks would pass silently.
pub fn report_skip(location: &str, reason: &str) {
    // Nothing useful to do if stderr itself is gone.
    let _ = writeln!(std::io::stderr(), "SKIPPED: {location}: {reason}");
}

/// Ends the calling test early with a visible `SKIPPED:` line.
#[macro_export]
macro_rules! skip {
    ($reason:expr) => {{
        $crate::common::report_skip(concat!(file!(), ":", line!()), $reason);
        return;
    }};
}

/// `skip!` when running as root, where permission and ownership checks do
/// not bind and the test would prove nothing.
#[macro_export]
macro_rules! skip_if_root {
    ($reason:expr) => {
        if $crate::common::running_as_root() {
            $crate::skip!($reason);
        }
    };
}

/// Options of the binary that take a value. The value is never itself an
/// option, whatever it looks like: `--exclude -n` excludes a path named
/// `-n`, it does not ask for a dry run.
const VALUE_OPTIONS: &[&str] = &["--root", "--exclude", "--section"];

/// `-n`, `-yn`, `-ny`: short flags only, none of which takes a value.
fn is_short_cluster_with_n(arg: &[u8]) -> bool {
    arg.len() > 1 && arg[0] == b'-' && arg[1] != b'-' && arg[1..].contains(&b'n')
}

/// What an argv asks for, read the way the binary's parser reads it.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct ParsedArgv {
    pub dry_run: bool,
    pub sections: Vec<String>,
    pub roots: Vec<OsString>,
}

/// Reads `args` option by option. `-n` counts as a dry run on its own or
/// in a cluster of short flags (`-yn`); anything after a bare `--` is no
/// option at all. A value-taking option consumes the next argument (or its
/// `=value`) whatever that looks like. When in doubt this reads the run as
/// live, which only ever adds checks.
pub fn parse_argv(args: &[OsString]) -> ParsedArgv {
    let mut parsed = ParsedArgv::default();
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        let bytes = arg.as_bytes();
        if arg == "--" {
            break;
        }
        if let Some(option) = VALUE_OPTIONS.iter().find(|option| arg == **option) {
            // A missing value is a usage error the program exits on.
            let Some(value) = iter.next() else { break };
            match *option {
                "--section" => parsed.sections.push(value.to_string_lossy().into_owned()),
                "--root" => parsed.roots.push(value.clone()),
                _ => {}
            }
        } else if let Some(value) = bytes.strip_prefix(b"--section=") {
            parsed.sections.push(String::from_utf8_lossy(value).into_owned());
        } else if let Some(value) = bytes.strip_prefix(b"--root=") {
            parsed.roots.push(OsStr::from_bytes(value).to_os_string());
        } else if arg == "--dry-run" || is_short_cluster_with_n(bytes) {
            parsed.dry_run = true;
        }
    }
    parsed
}

pub fn mkdir(path: impl AsRef<Path>) -> PathBuf {
    std::fs::create_dir_all(path.as_ref()).unwrap();
    path.as_ref().to_path_buf()
}

pub fn write(path: impl AsRef<Path>, content: impl AsRef<[u8]>) -> PathBuf {
    if let Some(parent) = path.as_ref().parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::fs::write(path.as_ref(), content).unwrap();
    path.as_ref().to_path_buf()
}

pub fn symlink(target: impl AsRef<Path>, link: impl AsRef<Path>) -> PathBuf {
    if let Some(parent) = link.as_ref().parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::os::unix::fs::symlink(target.as_ref(), link.as_ref()).unwrap();
    link.as_ref().to_path_buf()
}

pub fn chmod(path: impl AsRef<Path>, mode: u32) {
    std::fs::set_permissions(path.as_ref(), std::fs::Permissions::from_mode(mode)).unwrap();
}

/// True for anything on disk at `path`, a dangling symlink included.
pub fn present(path: impl AsRef<Path>) -> bool {
    std::fs::symlink_metadata(path.as_ref()).is_ok()
}

/// Sets atime and mtime of `path` itself (a symlink is not followed).
pub fn set_times(path: impl AsRef<Path>, at: SystemTime) {
    let path = path.as_ref();
    let meta = std::fs::symlink_metadata(path).unwrap();
    if meta.file_type().is_file() || meta.file_type().is_dir() {
        let times = std::fs::FileTimes::new().set_accessed(at).set_modified(at);
        std::fs::File::open(path).unwrap().set_times(times).unwrap();
        return;
    }
    // std has no lutimes; `touch -h` is the one way to age a link, fifo or
    // socket without a libc dependency.
    let secs = at.duration_since(SystemTime::UNIX_EPOCH).unwrap().as_secs();
    let status = Command::new("touch")
        .args(["-h", "-d", &format!("@{secs}")])
        .arg(path)
        .status()
        .unwrap();
    assert!(status.success(), "touch failed for {}", path.display());
}

/// Sets atime and mtime of a regular file or directory independently.
pub fn set_atime_mtime(path: impl AsRef<Path>, accessed: SystemTime, modified: SystemTime) {
    let times = std::fs::FileTimes::new().set_accessed(accessed).set_modified(modified);
    std::fs::File::open(path.as_ref()).unwrap().set_times(times).unwrap();
}

/// Makes `path` look last touched `age` ago.
pub fn age(path: impl AsRef<Path>, age: Duration) {
    set_times(path, SystemTime::now() - age);
}

/// A `Ctx` for calling library code directly, pinned to a sandboxed home.
/// sudo is preset to "unavailable" so that no code path can reach the real
/// one and prompt for a password.
pub fn ctx(home: &Path, dry_run: bool) -> Ctx {
    let home = assert_sandboxed(home);
    let sudo = OnceLock::new();
    sudo.set(false).unwrap();
    Ctx {
        scan_root: home.clone(),
        home,
        dry_run,
        clean_venvs: false,
        prune_volumes: false,
        clean_maven_repo: false,
        sudo,
        excludes: Vec::new(),
        protected: AtomicUsize::new(0),
        skipped_foreign: AtomicUsize::new(0),
        failures: AtomicUsize::new(0),
    }
}

pub fn count(counter: &AtomicUsize) -> usize {
    counter.load(std::sync::atomic::Ordering::Relaxed)
}

pub struct Run {
    pub code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
}

impl Run {
    fn paths_after(&self, tag: &str) -> Vec<PathBuf> {
        // Split on the tag instead of on lines: a path may hold a newline.
        let mut found = Vec::new();
        for prefix in [format!("{tag} rm -rf '"), format!("{tag} rm '")] {
            for chunk in self.stdout.split(prefix.as_str()).skip(1) {
                if let Some(end) = chunk.find("'\n") {
                    found.push(PathBuf::from(&chunk[..end]));
                }
            }
        }
        found
    }

    /// Paths a dry run announced it would remove.
    pub fn dry_paths(&self) -> Vec<PathBuf> {
        self.paths_after("[DRY]")
    }

    /// Paths a live run announced it removed.
    pub fn run_paths(&self) -> Vec<PathBuf> {
        self.paths_after("[RUN]")
    }

    pub fn all(&self) -> String {
        format!(
            "exit: {:?}\n--- stdout\n{}\n--- stderr\n{}",
            self.code, self.stdout, self.stderr
        )
    }

    pub fn assert_code(&self, expected: i32) -> &Self {
        assert_eq!(self.code, Some(expected), "unexpected exit status\n{}", self.all());
        self
    }
}

/// One isolated world: `home/` is `$HOME`, `outside/` stands for everything
/// that is not the user's home, `bin/` is the whole `PATH`.
pub struct Sandbox {
    _tmp: tempfile::TempDir,
    pub root: PathBuf,
    pub home: PathBuf,
    pub outside: PathBuf,
    pub cwd: PathBuf,
    pub bin: PathBuf,
    log: PathBuf,
}

impl Default for Sandbox {
    fn default() -> Self {
        Self::new()
    }
}

impl Sandbox {
    pub fn new() -> Self {
        let tmp = tempfile::Builder::new().prefix("cleaner-safety-").tempdir().unwrap();
        let root = assert_sandboxed(tmp.path());
        let sandbox = Sandbox {
            home: mkdir(root.join("home")),
            outside: mkdir(root.join("outside")),
            cwd: mkdir(root.join("cwd")),
            bin: mkdir(root.join("bin")),
            log: root.join("calls.log"),
            root,
            _tmp: tmp,
        };
        assert_sandboxed(&sandbox.home);
        sandbox
    }

    pub fn h(&self, rel: &str) -> PathBuf {
        self.home.join(rel)
    }

    pub fn dir(&self, rel: &str) -> PathBuf {
        mkdir(self.home.join(rel))
    }

    pub fn file(&self, rel: &str) -> PathBuf {
        write(self.home.join(rel), format!("content of {rel}\n"))
    }

    pub fn dirs(&self, rels: &[&str]) {
        for rel in rels {
            self.dir(rel);
        }
    }

    pub fn files(&self, rels: &[&str]) {
        for rel in rels {
            self.file(rel);
        }
    }

    /// A fake executable that appends `name arg1 arg2 ...` to the call log.
    pub fn tool(&self, name: &str) -> PathBuf {
        self.tool_with(name, 0, "")
    }

    pub fn tool_with(&self, name: &str, exit: i32, stdout: &str) -> PathBuf {
        let out = stdout.replace('\'', r"'\''");
        self.tool_script(name, &format!("printf '%s' '{out}'\nexit {exit}"))
    }

    /// A fake executable that records its call, then runs `body` (sh).
    pub fn tool_script(&self, name: &str, body: &str) -> PathBuf {
        let quote = |s: &str| s.replace('\'', r"'\''");
        // Builtins only: PATH holds nothing but these fakes.
        let script = format!(
            "#!/bin/sh\n{{ printf '%s' '{name}'; for a in \"$@\"; do printf ' %s' \"$a\"; done; echo; }} >> '{log}'\n{body}\n",
            name = quote(name),
            log = quote(self.log.to_str().unwrap()),
        );
        // Written by a child process, never through a file handle of ours:
        // tests run in parallel threads, and a fork by any of them while we
        // held the script open for writing hands that fd to the child, which
        // makes exec of the script fail with ETXTBSY until it closes.
        let staged = write(self.root.join(format!(".staged-{name}")), script);
        let path = self.bin.join(name);
        let status = Command::new("install").arg("-m").arg("755").arg(&staged).arg(&path).status().unwrap();
        assert!(status.success(), "install failed for {}", path.display());
        std::fs::remove_file(&staged).unwrap();
        path
    }

    pub fn tools(&self, names: &[&str]) {
        for name in names {
            self.tool(name);
        }
    }

    /// Every invocation of a fake executable so far, one line each.
    pub fn calls(&self) -> Vec<String> {
        std::fs::read_to_string(&self.log)
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect()
    }

    pub fn snap(&self) -> Snapshot {
        let mut snapshot = snapshot(&self.root);
        snapshot.remove(Path::new("calls.log"));
        snapshot
    }

    fn base_command(&self) -> Command {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_system-cleaner"));
        cmd.env_clear()
            .env("HOME", &self.home)
            .env("PATH", &self.bin)
            .env("USER", "sandbox")
            .env("LANG", "C")
            .env("TMPDIR", &self.root)
            .env("XDG_CACHE_HOME", self.home.join(".cache"))
            .env("XDG_CONFIG_HOME", self.home.join(".config"))
            .env("XDG_DATA_HOME", self.home.join(".local/share"))
            .env("XDG_STATE_HOME", self.home.join(".local/state"))
            .current_dir(&self.cwd);
        cmd
    }

    fn resolves_inside(&self, path: &OsStr) -> bool {
        let path = self.cwd.join(Path::new(path));
        match path.canonicalize() {
            Ok(real) => real.starts_with(&self.root),
            // Missing: the program rejects it before doing anything.
            Err(_) => true,
        }
    }

    /// The gate every spawn goes through. A run that may delete has to name
    /// its sections, may not name one that reaches outside the sandbox, and
    /// may only point `--root` and `$HOME` inside the sandbox.
    fn guard(&self, args: &[OsString], home: Option<&OsStr>) {
        let is = |arg: &OsString, flag: &str| arg == flag;
        if args
            .iter()
            .any(|a| is(a, "--list-sections") || is(a, "--help") || is(a, "--version"))
        {
            return;
        }
        let home_inside = match home {
            None => true,
            Some(h) => !h.is_empty() && self.resolves_inside(h) && self.cwd.join(Path::new(h)).exists(),
        };
        let parsed = parse_argv(args);
        if parsed.dry_run {
            return;
        }
        assert!(home_inside, "SAFETY: live run with $HOME outside the sandbox: {home:?}");
        for root in &parsed.roots {
            assert!(
                self.resolves_inside(root),
                "SAFETY: live --root outside the sandbox: {root:?}"
            );
        }
        assert!(
            !parsed.sections.is_empty(),
            "SAFETY: a live run must name its sections: {args:?}"
        );
        for section in &parsed.sections {
            assert!(
                !NEVER_LIVE.contains(&section.as_str()),
                "SAFETY: section '{section}' never runs live in tests"
            );
        }
    }

    fn spawn(&self, mut cmd: Command, stdin: Option<&[u8]>) -> Run {
        cmd.stdin(if stdin.is_some() { Stdio::piped() } else { Stdio::null() })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = cmd.spawn().unwrap();
        if let Some(input) = stdin {
            // The program may exit without reading (EPIPE): not an error here.
            let _ = child.stdin.take().unwrap().write_all(input);
        }
        let out = child.wait_with_output().unwrap();
        Run {
            code: out.status.code(),
            stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
        }
    }

    pub fn run<I, S>(&self, args: I) -> Run
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        self.run_stdin(args, None)
    }

    pub fn run_stdin<I, S>(&self, args: I, stdin: Option<&[u8]>) -> Run
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        let args: Vec<OsString> = args.into_iter().map(|a| a.as_ref().to_os_string()).collect();
        self.guard(&args, None);
        let mut cmd = self.base_command();
        cmd.args(&args);
        self.spawn(cmd, stdin)
    }

    /// `run` with extra environment variables on top of the sandbox's own.
    /// `HOME` and `PATH` may not be among them: those are the sandbox.
    pub fn run_with_env<I, S>(&self, env: &[(&str, &OsStr)], args: I) -> Run
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        assert!(
            env.iter().all(|(key, _)| *key != "HOME" && *key != "PATH"),
            "SAFETY: HOME and PATH belong to the sandbox"
        );
        let args: Vec<OsString> = args.into_iter().map(|a| a.as_ref().to_os_string()).collect();
        self.guard(&args, None);
        let mut cmd = self.base_command();
        cmd.envs(env.iter().copied()).args(&args);
        self.spawn(cmd, None)
    }

    /// Dry run (must change nothing), then live run of `sections`, which
    /// must remove exactly `gone` — paths relative to the sandbox root, each
    /// standing for its subtree. Returns the live run for further checks.
    pub fn expect_removed(&self, sections: &[&str], flags: &[&OsStr], gone: &[PathBuf]) -> Run {
        let mut args: Vec<OsString> = flags.iter().map(|flag| flag.to_os_string()).collect();
        for section in sections {
            args.extend(["--section".into(), section.into()]);
        }
        let before = self.snap();
        let dry = self.run(args.iter().cloned().chain(["--dry-run".into()]));
        assert_unchanged(&before, &self.snap());
        assert!(!dry.stdout.contains("[RUN]"), "a dry run printed [RUN]:\n{}", dry.all());

        let live = self.run(args.iter().cloned().chain(["--yes".into()]));
        assert_removed_exactly(&before, &self.snap(), gone);
        live
    }

    /// `expect_removed` over every section that may run live, with every
    /// opt-in flag on: the widest sweep a test can ask for.
    pub fn expect_removed_by_everything(&self, gone: &[PathBuf]) -> Run {
        let flags: Vec<&OsStr> = EVERY_OPT_IN.iter().map(OsStr::new).collect();
        self.expect_removed(LIVE_SECTIONS, &flags, gone)
    }

    /// Runs with `$HOME` replaced (`None` unsets it). Anything that does not
    /// resolve inside the sandbox is only ever allowed as a dry run.
    pub fn run_with_home<I, S>(&self, home: Option<&OsStr>, args: I, stdin: Option<&[u8]>) -> Run
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        let args: Vec<OsString> = args.into_iter().map(|a| a.as_ref().to_os_string()).collect();
        self.guard(&args, Some(home.unwrap_or(OsStr::new(""))));
        let mut cmd = self.base_command();
        match home {
            Some(home) => cmd.env("HOME", home),
            None => cmd.env_remove("HOME"),
        };
        cmd.args(&args);
        self.spawn(cmd, stdin)
    }
}

/// What a path looked like at one instant. `mtime` is compared for
/// everything in a dry run and ignored for directories in a live one, where
/// removing a child legitimately bumps it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Node {
    pub kind: &'static str,
    pub mode: u32,
    pub mtime: (i64, i64),
    pub len: u64,
    pub hash: u64,
    pub target: Option<PathBuf>,
}

pub type Snapshot = BTreeMap<PathBuf, Node>;

fn fnv(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// Every path under `root` (keys relative to it), never following symlinks.
pub fn snapshot(root: &Path) -> Snapshot {
    let mut out = Snapshot::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        // An unreadable directory is recorded by its own node only.
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for entry in entries.flatten() {
            let path = entry.path();
            // Past PATH_MAX a path cannot be named any more, only reached
            // by descent; such entries are left out of both snapshots.
            let Ok(meta) = std::fs::symlink_metadata(&path) else {
                continue;
            };
            let kind = meta.file_type();
            let mut node = Node {
                kind: "other",
                mode: meta.mode() & 0o7777,
                mtime: (meta.mtime(), meta.mtime_nsec()),
                len: 0,
                hash: 0,
                target: None,
            };
            if kind.is_dir() {
                node.kind = "dir";
                stack.push(path.clone());
            } else if kind.is_symlink() {
                node.kind = "symlink";
                node.target = std::fs::read_link(&path).ok();
            } else if kind.is_file() {
                node.kind = "file";
                node.len = meta.len();
                node.hash = std::fs::read(&path).map(|bytes| fnv(&bytes)).unwrap_or(0);
            } else if kind.is_fifo() {
                node.kind = "fifo";
            } else if kind.is_socket() {
                node.kind = "socket";
            }
            out.insert(path.strip_prefix(root).unwrap().to_path_buf(), node);
        }
    }
    out
}

/// A dry run must leave the tree bit-for-bit as it was.
pub fn assert_unchanged(before: &Snapshot, after: &Snapshot) {
    let mut problems = Vec::new();
    for (path, node) in before {
        match after.get(path) {
            None => problems.push(format!("REMOVED  {}", path.display())),
            Some(now) if now != node => problems.push(format!("CHANGED  {}: {node:?} -> {now:?}", path.display())),
            Some(_) => {}
        }
    }
    for path in after.keys().filter(|path| !before.contains_key(*path)) {
        problems.push(format!("CREATED  {}", path.display()));
    }
    assert!(problems.is_empty(), "the tree changed:\n{}", problems.join("\n"));
}

/// The top-most paths that disappeared between two snapshots.
pub fn removed(before: &Snapshot, after: &Snapshot) -> BTreeSet<PathBuf> {
    before
        .keys()
        .filter(|path| !after.contains_key(*path))
        .filter(|path| {
            path.parent()
                .is_none_or(|parent| parent.as_os_str().is_empty() || after.contains_key(parent))
        })
        .cloned()
        .collect()
}

/// A live run must have removed exactly `expected` (paths relative to the
/// snapshot root, each standing for its whole subtree) and left every other
/// path as it was.
pub fn assert_removed_exactly(before: &Snapshot, after: &Snapshot, expected: &[PathBuf]) {
    let gone = removed(before, after);
    let expected: BTreeSet<PathBuf> = expected.iter().cloned().collect();
    let mut problems = Vec::new();
    for path in gone.difference(&expected) {
        problems.push(format!("WRONGLY REMOVED  {}", path.display()));
    }
    for path in expected.difference(&gone) {
        problems.push(format!("NOT REMOVED      {}", path.display()));
    }
    for (path, now) in after {
        match before.get(path) {
            None => problems.push(format!("CREATED          {}", path.display())),
            Some(was) => {
                let same = if was.kind == "dir" {
                    was.kind == now.kind && was.mode == now.mode
                } else {
                    was == now
                };
                if !same {
                    problems.push(format!("CHANGED          {}: {was:?} -> {now:?}", path.display()));
                }
            }
        }
    }
    assert!(
        problems.is_empty(),
        "live run did not remove exactly the expected set:\n{}",
        problems.join("\n")
    );
}

/// `home/<rel>` for each entry: snapshot keys are relative to the sandbox
/// root, fixtures are written relative to `$HOME`.
pub fn in_home(rels: &[&str]) -> Vec<PathBuf> {
    rels.iter().map(|rel| Path::new("home").join(rel)).collect()
}

/// xorshift64*: a deterministic generator, so a failing seed reproduces.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Rng(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1)
    }

    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }

    pub fn below(&mut self, bound: usize) -> usize {
        (self.next() % bound as u64) as usize
    }

    pub fn chance(&mut self, percent: usize) -> bool {
        self.below(100) < percent
    }

    pub fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[self.below(items.len())]
    }
}
