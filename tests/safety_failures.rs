//! Things go wrong mid-run: permissions, tools that fail, paths that vanish
//! or change type under the tool. A failure must be reported and counted,
//! must not stop the steps after it, and must never widen what is removed.

mod common;

use common::{Sandbox, assert_removed_exactly, chmod, count, ctx, in_home, mkdir, present, symlink, write};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use system_cleaner::walk::find_dirs;

/// Restores modes on drop, so a failing assertion still leaves a tree the
/// TempDir can delete.
struct Locked(Vec<(std::path::PathBuf, u32)>);

impl Locked {
    fn new() -> Self {
        Locked(Vec::new())
    }

    fn lock(&mut self, path: impl AsRef<Path>, mode: u32) {
        chmod(path.as_ref(), mode);
        self.0.push((path.as_ref().to_path_buf(), 0o755));
    }

    fn unlock(&mut self) {
        for (path, mode) in self.0.drain(..).rev() {
            if present(&path) {
                chmod(&path, mode);
            }
        }
    }
}

impl Drop for Locked {
    fn drop(&mut self) {
        self.unlock();
    }
}

fn skip_as_root() -> bool {
    if common::running_as_root() {
        eprintln!("SKIP: permission bits do not bind root");
    }
    common::running_as_root()
}

fn warn_lines(stderr: &str) -> usize {
    stderr.lines().filter(|line| line.starts_with("[WARN]")).count()
}

#[test]
fn an_undeletable_target_is_counted_and_the_other_steps_still_run() {
    if skip_as_root() {
        return;
    }
    let sb = Sandbox::new();
    sb.files(&[
        "a-stuck/Cargo.toml",
        "a-stuck/target/locked/artifact",
        "a-stuck/target/free/artifact",
        "b-fine/Cargo.toml",
        "b-fine/target/x",
        "z/zig-out/x",
        ".cargo/registry/cache/c",
    ]);
    let mut locked = Locked::new();
    locked.lock(sb.h("a-stuck/target/locked"), 0o555);
    let before = sb.snap();

    let run = sb.run(["--yes", "--section", "rust", "--section", "zig"]);
    let after = sb.snap();
    locked.unlock();

    run.assert_code(1);
    assert_eq!(warn_lines(&run.stderr), 1, "{}", run.all());
    assert!(run.stdout.contains("Failed: 1 step(s)"), "{}", run.all());
    assert!(
        run.stdout.contains("CLEANUP COMPLETE"),
        "the run must finish:\n{}",
        run.all()
    );
    assert!(
        present(sb.h("a-stuck/target/locked/artifact")),
        "the locked file cannot have gone"
    );
    // What could be removed inside the stuck target is; nothing else differs.
    assert_removed_exactly(
        &before,
        &after,
        &in_home(&[
            "a-stuck/target/free",
            "b-fine/target",
            "z/zig-out",
            ".cargo/registry/cache",
        ]),
    );
}

#[test]
fn a_read_only_parent_fails_the_removal_without_touching_siblings() {
    if skip_as_root() {
        return;
    }
    let sb = Sandbox::new();
    sb.files(&[
        "ro/Cargo.toml",
        "ro/src/main.rs",
        "ro/target/x",
        "rw/Cargo.toml",
        "rw/target/x",
        ".cache/mozilla/c",
        ".cache/keep/c",
    ]);
    let mut locked = Locked::new();
    locked.lock(sb.h("ro"), 0o555);
    locked.lock(sb.h(".cache"), 0o555);

    let run = sb.run(["--yes", "--section", "rust", "--section", "misc"]);
    locked.unlock();

    run.assert_code(1);
    assert_eq!(warn_lines(&run.stderr), 2, "{}", run.all());
    assert!(run.stdout.contains("Failed: 2 step(s)"), "{}", run.all());
    assert!(run.stderr.contains("2 step(s) failed"), "{}", run.all());
    assert!(present(sb.h("ro/target")) && present(sb.h("ro/Cargo.toml")) && present(sb.h("ro/src/main.rs")));
    assert!(present(sb.h(".cache/mozilla")) && present(sb.h(".cache/keep/c")));
    assert!(!present(sb.h("rw/target")), "an unrelated project was not cleaned");
}

#[test]
fn unreadable_subtrees_are_skipped_silently_and_left_intact() {
    if skip_as_root() {
        return;
    }
    let sb = Sandbox::new();
    sb.files(&[
        "sealed/Cargo.toml",
        "sealed/target/x",
        "sealed/node_modules/x",
        "open/Cargo.toml",
        "open/target/x",
        "noexec/inner/Cargo.toml",
        "noexec/inner/target/x",
    ]);
    let mut locked = Locked::new();
    locked.lock(sb.h("sealed"), 0o000);
    // Listable but not enterable: names are visible, nothing can be stat'ed.
    locked.lock(sb.h("noexec"), 0o644);

    let run = sb.run([
        "--yes",
        "--section",
        "rust",
        "--section",
        "node",
        "--section",
        "python",
        "--section",
        "cpp",
    ]);
    locked.unlock();

    run.assert_code(0);
    assert_eq!(warn_lines(&run.stderr), 0, "{}", run.all());
    assert!(present(sb.h("sealed/target/x")) && present(sb.h("sealed/node_modules/x")));
    assert!(present(sb.h("noexec/inner/target/x")));
    assert!(!present(sb.h("open/target")));
}

#[test]
fn an_unreadable_target_directory_is_a_counted_failure_not_a_crash() {
    if skip_as_root() {
        return;
    }
    let sb = Sandbox::new();
    sb.files(&["p/Cargo.toml", "p/target/x", "q/Cargo.toml", "q/target/x"]);
    let mut locked = Locked::new();
    locked.lock(sb.h("p/target"), 0o000);
    let run = sb.run(["--yes", "--section", "rust"]);
    locked.unlock();
    run.assert_code(1);
    assert_eq!(warn_lines(&run.stderr), 1, "{}", run.all());
    assert!(present(sb.h("p/target/x")));
    assert!(!present(sb.h("q/target")));
}

#[test]
fn read_only_files_inside_a_writable_artifact_are_removed_normally() {
    let sb = Sandbox::new();
    sb.files(&["p/Cargo.toml", "p/target/readonly.rlib", "p/target/sub/also"]);
    chmod(sb.h("p/target/readonly.rlib"), 0o444);
    chmod(sb.h("p/target/sub/also"), 0o000);
    sb.expect_removed(&["rust"], &[], &in_home(&["p/target"]))
        .assert_code(0);
}

#[test]
fn an_immutable_file_is_reported_and_survives() {
    let sb = Sandbox::new();
    sb.files(&["p/Cargo.toml", "p/target/pinned", "q/Cargo.toml", "q/target/x"]);
    let pinned = sb.h("p/target/pinned");
    let set = std::process::Command::new("chattr").arg("+i").arg(&pinned).output();
    if !set.is_ok_and(|out| out.status.success()) {
        eprintln!("SKIP: chattr +i needs CAP_LINUX_IMMUTABLE and a filesystem that supports it");
        return;
    }
    let run = sb.run(["--yes", "--section", "rust"]);
    let survived = present(&pinned);
    let _ = std::process::Command::new("chattr").arg("-i").arg(&pinned).status();
    run.assert_code(1);
    assert!(survived);
    assert!(!present(sb.h("q/target")));
}

#[test]
fn failed_count_always_equals_the_number_of_warnings() {
    if skip_as_root() {
        return;
    }
    let sb = Sandbox::new();
    sb.tool_with("go", 1, "");
    sb.tool_with("npm", 2, "");
    sb.tool("yarn");
    sb.files(&[
        "a/Cargo.toml",
        "a/target/locked/x",
        "b/package.json",
        "b/node_modules/locked/x",
        "c/zig-out/locked/x",
    ]);
    let mut locked = Locked::new();
    for rel in ["a/target/locked", "b/node_modules/locked", "c/zig-out/locked"] {
        locked.lock(sb.h(rel), 0o555);
    }
    let run = sb.run([
        "--yes",
        "--section",
        "rust",
        "--section",
        "go",
        "--section",
        "node",
        "--section",
        "zig",
    ]);
    locked.unlock();
    run.assert_code(1);
    // 3 stuck trees, 3 failing `go clean`, 1 failing `npm cache clean`.
    assert_eq!(warn_lines(&run.stderr), 7, "{}", run.all());
    assert!(run.stdout.contains("Failed: 7 step(s)"), "{}", run.all());
    assert!(
        sb.calls().contains(&"yarn cache clean".to_string()),
        "steps after a failure must still run"
    );
}

#[test]
fn a_failing_tool_does_not_stop_the_removals_of_its_own_section() {
    let sb = Sandbox::new();
    sb.tool_with("npm", 1, "");
    sb.tool_with("yarn", 0, "");
    sb.tool_with("pnpm", 127, "");
    sb.files(&[
        "app/package.json",
        "app/node_modules/x",
        ".npm/_cacache/c",
        ".cache/yarn/c",
        ".local/share/pnpm/store/s",
    ]);
    let run = sb.expect_removed(
        &["node"],
        &[],
        &in_home(&[
            "app/node_modules",
            ".npm/_cacache",
            ".cache/yarn",
            ".local/share/pnpm/store",
        ]),
    );
    run.assert_code(1);
    assert_eq!(warn_lines(&run.stderr), 2, "{}", run.all());
    assert_eq!(
        sb.calls(),
        ["npm cache clean --force", "yarn cache clean", "pnpm store prune"]
    );
}

#[test]
fn things_on_path_that_cannot_run_are_not_tools() {
    let sb = Sandbox::new();
    // Present by name only: no execute bit, a directory, a dangling link.
    write(sb.bin.join("npm"), "#!/bin/sh\nexit 0\n");
    mkdir(sb.bin.join("yarn"));
    symlink("nowhere", sb.bin.join("pnpm"));
    sb.files(&["app/package.json", "app/node_modules/x"]);
    let run = sb.expect_removed(&["node"], &[], &in_home(&["app/node_modules"]));
    run.assert_code(0);
    assert!(
        !run.stdout.contains("[RUN] npm") && !run.stdout.contains("[RUN] yarn") && !run.stdout.contains("[RUN] pnpm")
    );
}

#[test]
fn a_tool_that_dies_or_cannot_be_executed_is_a_counted_failure() {
    let sb = Sandbox::new();
    // Executable bit set, but nothing the kernel can run.
    chmod(write(sb.bin.join("go"), [0u8, 1, 2, 3]), 0o755);
    chmod(write(sb.bin.join("npm"), "#!/bin/sh\nkill -9 $$\n"), 0o755);
    chmod(write(sb.bin.join("yarn"), "#!/nonexistent/interpreter\n"), 0o755);
    sb.file(".cache/go-build/c");
    let run = sb.run(["--yes", "--section", "go", "--section", "node"]);
    run.assert_code(1);
    assert_eq!(warn_lines(&run.stderr), 5, "{}", run.all());
    assert!(
        !present(sb.h(".cache/go-build")),
        "the removal after the broken tool must still happen"
    );
}

#[test]
fn paths_that_vanish_before_removal_are_not_failures() {
    let sb = Sandbox::new();
    sb.files(&["a/target/x", "b/target/x", "file.pyc"]);
    let c = ctx(&sb.home, false);
    let hits = find_dirs(&sb.home, &[], |_, name| name == "target");
    assert_eq!(hits.len(), 2);
    // Gone between the walk and the removal, as when two cleaners overlap.
    std::fs::remove_dir_all(sb.h("a")).unwrap();
    std::fs::remove_file(sb.h("file.pyc")).unwrap();
    for hit in &hits {
        c.remove_dir(hit);
    }
    c.remove_file(&sb.h("file.pyc"));
    c.remove_empty_dir(&sb.h("a"));
    assert!(!present(sb.h("b/target")));
    assert_eq!(count(&c.failures), 0);
    assert_eq!(count(&c.skipped_foreign), 0, "a missing path is not somebody else's");
}

/// Runs `work` on a second thread a fixed number of times while the caller
/// keeps calling `during`; the fixed count is what bounds the test.
fn race(rounds: u32, work: impl Fn(u32) + Send + 'static, during: impl Fn()) {
    let done = Arc::new(AtomicBool::new(false));
    let worker = {
        let done = Arc::clone(&done);
        std::thread::spawn(move || {
            (0..rounds).for_each(&work);
            done.store(true, Ordering::Relaxed);
        })
    };
    while !done.load(Ordering::Relaxed) {
        during();
    }
    worker.join().unwrap();
}

#[test]
fn a_directory_being_refilled_during_removal_never_costs_a_sibling() {
    let sb = Sandbox::new();
    let busy = sb.dir(".cache/browser");
    let sibling = sb.file(".cache/other/state.db");
    let c = ctx(&sb.home, false);
    let refill = {
        let busy = busy.clone();
        move |n: u32| {
            let _ = std::fs::create_dir_all(busy.join("sub"));
            let _ = std::fs::write(busy.join("sub").join(format!("new{}", n % 64)), "x");
        }
    };
    race(5_000, refill, || c.remove_dir(&busy));
    c.remove_dir(&busy);

    assert!(!present(&busy), "with the writer stopped the directory must go");
    assert!(present(&sibling));
}

#[test]
fn a_directory_swapped_for_a_symlink_mid_removal_never_empties_the_link_target() {
    let sb = Sandbox::new();
    let precious = mkdir(sb.outside.join("precious"));
    for i in 0..20 {
        write(precious.join(format!("doc{i}.txt")), "keep");
    }
    let victim = sb.h("proj/target");
    mkdir(sb.h("proj"));
    let c = ctx(&sb.home, false);
    let swap = {
        let (victim, precious) = (victim.clone(), precious.clone());
        move |_| {
            // Alternate between a real directory and a link out of the
            // tree, as an attacker racing the type check would.
            let _ = std::fs::remove_file(&victim);
            let _ = std::fs::create_dir(&victim);
            let _ = std::fs::write(victim.join("artifact"), "x");
            let _ = std::fs::remove_dir_all(&victim);
            let _ = std::os::unix::fs::symlink(&precious, &victim);
        }
    };
    race(5_000, swap, || c.remove_dir(&victim));

    let left = std::fs::read_dir(&precious).unwrap().count();
    assert_eq!(left, 20, "files behind the symlink were removed");
}

#[test]
fn two_removals_of_the_same_tree_at_once_both_end_cleanly() {
    let sb = Sandbox::new();
    let tree = sb.dir("proj/target");
    for d in 0..30 {
        for f in 0..30 {
            write(tree.join(format!("d{d}/f{f}")), "x");
        }
    }
    let keep = sb.file("proj/src/main.rs");
    let other = {
        let tree = tree.clone();
        std::thread::spawn(move || {
            for _ in 0..50 {
                if std::fs::remove_dir_all(&tree).is_ok() || !tree.exists() {
                    break;
                }
            }
        })
    };
    let c = ctx(&sb.home, false);
    c.remove_dir(&tree);
    other.join().unwrap();
    c.remove_dir(&tree);
    assert!(!present(&tree));
    assert!(present(&keep));
    assert!(count(&c.failures) <= 1);
}

#[test]
fn dir_size_tolerates_unreadable_dangling_and_missing_entries() {
    let sb = Sandbox::new();
    write(sb.h("d/a"), "12345");
    write(sb.h("d/sealed/b"), "123");
    symlink("nowhere", sb.h("d/dangling"));
    symlink(sb.h("d/a"), sb.h("d/link-not-counted-twice"));
    let mut locked = Locked::new();
    if !common::running_as_root() {
        locked.lock(sb.h("d/sealed"), 0o000);
    }
    let size = system_cleaner::ctx::dir_size(&sb.h("d"));
    locked.unlock();
    assert!(size == 5 || (common::running_as_root() && size == 8), "got {size}");
    assert_eq!(system_cleaner::ctx::dir_size(&sb.h("missing")), 0);
}

#[test]
fn a_command_that_fails_does_not_fail_the_dry_run() {
    let sb = Sandbox::new();
    sb.tool_with("go", 1, "");
    sb.tool_with("docker", 1, "");
    let run = sb.run(["--dry-run", "--section", "go", "--section", "containers"]);
    run.assert_code(0);
    assert!(sb.calls().is_empty(), "{:?}", sb.calls());
}
