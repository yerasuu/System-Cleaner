use std::fs;
use system_cleaner::ctx::{command_exists, dir_size, Ctx};
use tempfile::tempdir;

fn ctx(dry_run: bool) -> Ctx {
    Ctx {
        home: std::path::PathBuf::new(),
        scan_root: std::path::PathBuf::new(),
        dry_run,
        clean_venvs: false,
        prune_volumes: false,
        clean_maven_repo: false,
        // Left unresolved: no test runs a privileged command.
        sudo: std::sync::OnceLock::new(),
        excludes: Vec::new(),
        protected: std::sync::atomic::AtomicUsize::new(0),
        skipped_foreign: std::sync::atomic::AtomicUsize::new(0),
        failures: std::sync::atomic::AtomicUsize::new(0),
    }
}

#[test]
fn dry_run_remove_dir_leaves_directory_untouched() {
    let root = tempdir().unwrap();
    let target = root.path().join("target");
    fs::create_dir_all(&target).unwrap();

    ctx(true).remove_dir(&target);

    assert!(target.exists());
}

#[test]
fn live_remove_dir_deletes_directory() {
    let root = tempdir().unwrap();
    let target = root.path().join("target");
    fs::create_dir_all(&target).unwrap();

    ctx(false).remove_dir(&target);

    assert!(!target.exists());
}

#[test]
fn remove_dir_on_missing_path_does_not_error() {
    let missing = std::path::Path::new("/definitely/does/not/exist/xyz");
    ctx(false).remove_dir(missing); // must not panic
}

#[test]
fn dry_run_remove_file_leaves_file_untouched() {
    let root = tempdir().unwrap();
    let file = root.path().join("leftover.pyc");
    fs::write(&file, b"data").unwrap();

    ctx(true).remove_file(&file);

    assert!(file.exists());
}

#[test]
fn live_remove_file_deletes_file() {
    let root = tempdir().unwrap();
    let file = root.path().join("leftover.pyc");
    fs::write(&file, b"data").unwrap();

    ctx(false).remove_file(&file);

    assert!(!file.exists());
}

#[test]
fn dry_run_run_cmd_does_not_execute() {
    let root = tempdir().unwrap();
    let marker = root.path().join("marker");

    // If this actually ran, `marker` would exist afterwards.
    ctx(true).run_cmd("touch", &[marker.to_str().unwrap()]);

    assert!(!marker.exists());
}

#[test]
fn live_run_cmd_executes() {
    let root = tempdir().unwrap();
    let marker = root.path().join("marker");

    ctx(false).run_cmd("touch", &[marker.to_str().unwrap()]);

    assert!(marker.exists());
}

#[test]
fn query_runs_even_in_dry_run_and_returns_trimmed_output() {
    // query is read-only, so it must always execute regardless of dry_run —
    // later steps depend on its output to decide what to show.
    let out = ctx(true).query("echo", &["  hello  "]);
    assert_eq!(out, Some("hello".to_string()));
}

#[test]
fn query_on_failing_command_returns_none() {
    let out = ctx(false).query("false", &[]);
    assert_eq!(out, None);
}

#[test]
fn command_exists_finds_a_real_binary() {
    assert!(command_exists("ls"));
}

#[test]
fn command_exists_rejects_a_fake_binary() {
    assert!(!command_exists("definitely-not-a-real-binary-xyz123"));
}

#[test]
fn dir_size_sums_file_bytes_recursively() {
    let root = tempdir().unwrap();
    fs::write(root.path().join("a.txt"), b"12345").unwrap(); // 5 bytes
    fs::create_dir_all(root.path().join("sub")).unwrap();
    fs::write(root.path().join("sub/b.txt"), b"1234567").unwrap(); // 7 bytes

    assert_eq!(dir_size(root.path()), 12);
}

#[test]
fn dir_size_on_missing_path_is_zero() {
    let missing = std::path::Path::new("/definitely/does/not/exist/xyz");
    assert_eq!(dir_size(missing), 0);
}

#[test]
fn remove_file_skips_paths_owned_by_another_user() {
    // Root-owned and present on every Linux system; a normal user must not
    // even attempt removal (it would only produce an EPERM warning).
    let root_owned = std::path::Path::new("/etc/hostname");
    if !root_owned.exists() {
        return;
    }

    ctx(false).remove_file(root_owned);

    assert!(root_owned.exists());
}

#[test]
fn rc_dump_redacts_secret_assignments() {
    use system_cleaner::sections::environments::mask_secret;

    assert_eq!(
        mask_secret("export ANTHROPIC_API_KEY=sk-ant-123"),
        "export ANTHROPIC_API_KEY=<redacted>"
    );
    assert_eq!(mask_secret("export GH_TOKEN=ghp_abc"), "export GH_TOKEN=<redacted>");
    assert_eq!(mask_secret("export PATH=$PATH:/opt/bin"), "export PATH=$PATH:/opt/bin");
    assert_eq!(mask_secret("eval \"$(direnv hook bash)\""), "eval \"$(direnv hook bash)\"");
}

#[test]
fn older_than_separates_fresh_files_from_cold_ones() {
    use std::time::Duration;
    use system_cleaner::ctx::older_than;

    let dir = tempdir().unwrap();
    let fresh = dir.path().join("session.swp");
    fs::write(&fresh, "swap").unwrap();

    assert!(!older_than(&fresh, Duration::from_secs(7 * 24 * 3600)));
    assert!(older_than(&fresh, Duration::ZERO));
}

#[test]
fn remove_dir_unlinks_a_symlink_without_touching_its_target() {
    let root = tempdir().unwrap();
    let real = root.path().join("real-cache");
    fs::create_dir_all(real.join("payload")).unwrap();
    let link = root.path().join("link-to-cache");
    std::os::unix::fs::symlink(&real, &link).unwrap();

    ctx(false).remove_dir(&link);

    assert!(!link.exists(), "symlink should be gone");
    assert!(real.join("payload").exists(), "target must survive");
}

#[test]
fn remove_file_counts_paths_owned_by_someone_else() {
    let root_owned = std::path::Path::new("/etc/hostname");
    if !root_owned.exists() {
        return;
    }
    let c = ctx(false);
    c.remove_file(root_owned);

    assert_eq!(c.skipped_foreign.load(std::sync::atomic::Ordering::Relaxed), 1);
    assert!(root_owned.exists());
}

#[test]
fn rc_dump_redacts_token_shaped_values() {
    use system_cleaner::sections::environments::mask_secret;

    assert_eq!(mask_secret("export FOO=sk-abc123"), "export FOO=<redacted>");
    assert_eq!(
        mask_secret("export SOMETHING=aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"),
        "export SOMETHING=<redacted>"
    );
    // Path-shaped and variable-referencing values stay readable.
    assert_eq!(mask_secret("export EDITOR=nvim"), "export EDITOR=nvim");
    assert_eq!(mask_secret("export PATH=$PATH:/opt/bin"), "export PATH=$PATH:/opt/bin");
    assert_eq!(
        mask_secret("export XDG_DATA_DIRS=/usr/local/share/applications"),
        "export XDG_DATA_DIRS=/usr/local/share/applications"
    );
}

#[test]
fn remove_dir_unlinks_a_dangling_symlink() {
    let dir = tempfile::tempdir().unwrap();
    let link = dir.path().join("gone");
    std::os::unix::fs::symlink(dir.path().join("never-existed"), &link).unwrap();

    ctx(false).remove_dir(&link);

    assert!(std::fs::symlink_metadata(&link).is_err(), "dangling symlink left behind");
}

#[test]
fn temp_sweep_keeps_fresh_files_and_fresh_empty_dirs() {
    let root = tempdir().unwrap();
    let old_file = root.path().join("old.log");
    let fresh_file = root.path().join("fresh.log");
    let fresh_lock = root.path().join("build.lock");
    fs::write(&old_file, "x").unwrap();
    fs::write(&fresh_file, "x").unwrap();
    // `mkdir` as a mutex: the directory is empty by design and brand new.
    fs::create_dir(&fresh_lock).unwrap();
    let stale_dir = root.path().join("cold");
    fs::create_dir(&stale_dir).unwrap();
    let stale_link = root.path().join("dangling");
    let fresh_link = root.path().join("recent");
    std::os::unix::fs::symlink(root.path().join("nowhere"), &stale_link).unwrap();
    std::os::unix::fs::symlink(root.path().join("nowhere"), &fresh_link).unwrap();

    let month_ago =
        std::time::SystemTime::now() - std::time::Duration::from_secs(30 * 24 * 3600);
    let stamp = filetime(month_ago);
    set_times(&old_file, stamp.clone());
    set_times(&stale_dir, stamp.clone());
    set_times(&stale_link, stamp);

    system_cleaner::sections::system::clean_old_temp_files(&ctx(false), root.path());

    assert!(!old_file.exists(), "cold file survived");
    assert!(fresh_file.exists(), "fresh file removed");
    assert!(fresh_lock.exists(), "fresh empty dir removed — that breaks mkdir locking");
    assert!(!stale_dir.exists(), "cold empty dir survived");
    assert!(fs::symlink_metadata(&stale_link).is_err(), "cold dangling symlink survived");
    assert!(fs::symlink_metadata(&fresh_link).is_ok(), "fresh symlink removed");
}

/// utimensat via `touch -d`: no libc dependency just to age a test fixture.
fn filetime(at: std::time::SystemTime) -> String {
    let secs = at.duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
    format!("@{secs}")
}

fn set_times(path: &std::path::Path, stamp: String) {
    let status = std::process::Command::new("touch")
        .args(["-h", "-d", &stamp])
        .arg(path)
        .status()
        .unwrap();
    assert!(status.success(), "touch failed for {}", path.display());
}

#[test]
fn a_command_that_cannot_run_counts_as_a_failure() {
    let ctx = ctx(false);
    ctx.run_cmd("definitely-not-a-real-binary-xyz", &["--help"]);

    assert_eq!(ctx.failures.load(std::sync::atomic::Ordering::Relaxed), 1);
}

#[test]
fn rc_dump_redacts_every_assignment_on_a_line() {
    use system_cleaner::sections::environments::mask_secret;

    assert_eq!(
        mask_secret("export A=1 API_KEY=hunter2"),
        "export A=1 API_KEY=<redacted>"
    );
    assert_eq!(
        mask_secret("alias k='kubectl --token=hunter2'"),
        "alias k='kubectl --token=<redacted>'"
    );
    // The quotes go with the value they were quoting.
    assert_eq!(
        mask_secret("export GH_TOKEN=\"ghp_abc\" EDITOR=nvim"),
        "export GH_TOKEN=<redacted> EDITOR=nvim"
    );
    // Not an assignment at all — a comparison must survive untouched.
    assert_eq!(mask_secret("[ \"$x\" = \"y\" ] && echo hi"), "[ \"$x\" = \"y\" ] && echo hi");
}

#[test]
fn batched_commands_leave_excluded_paths_out_of_the_argv() {
    let dir = tempdir().unwrap();
    let touched = dir.path().join("touched");
    let protected = dir.path().join("protected");

    let mut ctx = ctx(false);
    ctx.excludes = vec![protected.clone()];
    let paths: Vec<String> =
        [&touched, &protected].iter().map(|p| p.to_string_lossy().into_owned()).collect();
    ctx.run_cmd_batched("touch", &[], &paths);

    assert!(touched.exists(), "unprotected path never reached the command");
    assert!(!protected.exists(), "excluded path was passed to the command");
    assert_eq!(ctx.protected.load(std::sync::atomic::Ordering::Relaxed), 1);
}

#[test]
fn rc_dump_redacts_fish_style_assignments() {
    use system_cleaner::sections::environments::mask_rc_line;

    assert_eq!(
        mask_rc_line("set -gx ANTHROPIC_API_KEY sk-ant-123"),
        "set -gx ANTHROPIC_API_KEY <redacted>"
    );
    assert_eq!(mask_rc_line("set -x GH_TOKEN ghp_abc"), "set -x GH_TOKEN <redacted>");
    // Token-shaped value under an innocent name.
    assert_eq!(mask_rc_line("set -gx FOO sk-abc123"), "set -gx FOO <redacted>");
    assert_eq!(mask_rc_line("set -gx EDITOR nvim"), "set -gx EDITOR nvim");
    assert_eq!(
        mask_rc_line("set -gx PATH $PATH /opt/bin"),
        "set -gx PATH $PATH /opt/bin"
    );
    // POSIX syntax still goes through the assignment scanner.
    assert_eq!(mask_rc_line("export GH_TOKEN=ghp_abc"), "export GH_TOKEN=<redacted>");
}

#[test]
fn partial_downloads_are_split_into_files_and_directories() {
    use system_cleaner::sections::distro::arch::pkg::stale_partial_downloads;

    let cache = tempdir().unwrap();
    // pacman 7 downloads into a directory per transfer; older versions left a
    // plain file. An interrupted transfer can leave either behind.
    let stale_dir = cache.path().join("download-kiASbJ");
    let stale_file = cache.path().join("download-old");
    let fresh_dir = cache.path().join("download-inflight");
    fs::create_dir(&stale_dir).unwrap();
    fs::write(&stale_file, "partial").unwrap();
    fs::create_dir(&fresh_dir).unwrap();
    // A real package must never be in either batch.
    fs::write(cache.path().join("ripgrep-14.1.1-1-x86_64.pkg.tar.zst"), "pkg").unwrap();

    let hours_ago = std::time::SystemTime::now() - std::time::Duration::from_secs(6 * 3600);
    let stamp = filetime(hours_ago);
    set_times(&stale_dir, stamp.clone());
    set_times(&stale_file, stamp);

    let (files, dirs) = stale_partial_downloads(cache.path());

    assert_eq!(files, vec![stale_file.to_string_lossy().into_owned()]);
    assert_eq!(dirs, vec![stale_dir.to_string_lossy().into_owned()]);
}
