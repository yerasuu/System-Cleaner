//! Age rules decide between "cold leftover" and "file somebody is using".
//! Boundaries, clocks that disagree, and the file types an age check must
//! never be applied to.
//!
//! Fixtures are aged as the last step and not read afterwards: under
//! relatime a read of a file with an old atime refreshes it, which is the
//! very thing the sweep looks at.

mod common;

use common::{DAY, Sandbox, age, count, ctx, in_home, mkdir, present, set_atime_mtime, set_times, symlink, write};
use std::time::{Duration, SystemTime};
use system_cleaner::ctx::older_than;
use system_cleaner::sections::distro::arch::pkg::stale_partial_downloads;
use system_cleaner::sections::system::clean_old_temp_files;

const HOUR: Duration = Duration::from_secs(3600);
const WEEK: Duration = Duration::from_secs(7 * 24 * 3600);

fn future(by: Duration) -> SystemTime {
    SystemTime::now() + by
}

#[test]
fn older_than_is_true_only_for_a_past_mtime_at_least_that_old() {
    let sb = Sandbox::new();
    let file = sb.file("f");
    for (offset, expected) in [
        (WEEK - HOUR, false),
        (WEEK + HOUR, true),
        (Duration::ZERO, false),
        (400 * DAY, true),
    ] {
        age(&file, offset);
        assert_eq!(older_than(&file, WEEK), expected, "aged {offset:?}");
    }
    age(&file, HOUR);
    assert!(older_than(&file, Duration::ZERO), "any past mtime is older than zero");
    set_times(&file, SystemTime::UNIX_EPOCH);
    assert!(older_than(&file, WEEK));
}

#[test]
fn older_than_treats_future_and_unknowable_mtimes_as_fresh() {
    let sb = Sandbox::new();
    let file = sb.file("f");
    for ahead in [Duration::from_secs(1), HOUR, DAY, 365 * DAY, 100 * 365 * DAY] {
        set_times(&file, future(ahead));
        assert!(!older_than(&file, WEEK), "a file dated {ahead:?} ahead was called old");
        assert!(!older_than(&file, Duration::ZERO), "a future mtime has no age at all");
    }
    assert!(!older_than(&sb.h("missing"), Duration::ZERO));
    assert!(!older_than(&symlink("nowhere", sb.h("dangling")), Duration::ZERO));
    assert!(!older_than(&symlink("loop", sb.h("loop")), Duration::ZERO));
}

#[test]
fn older_than_judges_a_symlink_by_its_target() {
    let sb = Sandbox::new();
    let old = sb.file("old");
    let fresh = sb.file("fresh");
    let to_old = symlink(&old, sb.h("to-old"));
    let to_fresh = symlink(&fresh, sb.h("to-fresh"));
    age(&old, 30 * DAY);
    age(&to_fresh, 30 * DAY);
    assert!(older_than(&to_old, WEEK));
    assert!(!older_than(&to_fresh, WEEK), "an old link to a file in use is not cold");
}

#[test]
fn temp_sweep_removes_only_files_past_the_boundary() {
    let sb = Sandbox::new();
    let tmp = sb.dir("tmp");
    let cases = [
        ("just-under", Some(WEEK - HOUR), true),
        ("just-over", Some(WEEK + HOUR), false),
        ("a-month", Some(30 * DAY), false),
        ("epoch", None, false),
        ("brand-new", Some(Duration::ZERO), true),
    ];
    for (name, offset, _) in cases {
        let file = write(tmp.join(name), "x");
        match offset {
            Some(offset) => age(&file, offset),
            None => set_times(&file, SystemTime::UNIX_EPOCH),
        }
    }
    let c = ctx(&sb.home, false);
    clean_old_temp_files(&c, &tmp);
    for (name, _, survives) in cases {
        assert_eq!(present(tmp.join(name)), survives, "{name}");
    }
    assert!(present(&tmp), "the swept root itself is never removed");
    assert_eq!(count(&c.failures), 0);
}

#[test]
fn temp_sweep_keeps_files_dated_in_the_future() {
    let sb = Sandbox::new();
    let tmp = sb.dir("tmp");
    for (name, ahead) in [
        ("skew-1s", Duration::from_secs(1)),
        ("skew-1d", DAY),
        ("skew-30y", 30 * 365 * DAY),
    ] {
        set_times(write(tmp.join(name), "x"), future(ahead));
        let dir = mkdir(tmp.join(format!("{name}.d")));
        set_times(&dir, future(ahead));
        let link = symlink("nowhere", tmp.join(format!("{name}.lnk")));
        set_times(&link, future(ahead));
    }
    clean_old_temp_files(&ctx(&sb.home, false), &tmp);
    assert_eq!(
        std::fs::read_dir(&tmp).unwrap().count(),
        9,
        "something dated in the future was removed"
    );
}

#[test]
fn temp_sweep_keeps_a_file_that_was_read_or_written_recently() {
    let sb = Sandbox::new();
    let tmp = sb.dir("tmp");
    let long_ago = SystemTime::now() - 30 * DAY;
    let now = SystemTime::now();
    let read_recently = write(tmp.join("read-recently"), "x");
    let written_recently = write(tmp.join("written-recently"), "x");
    let cold = write(tmp.join("cold"), "x");
    let rewritten = write(tmp.join("rewritten"), "x");
    set_atime_mtime(&read_recently, now, long_ago);
    set_atime_mtime(&written_recently, long_ago, now);
    set_atime_mtime(&cold, long_ago, long_ago);
    age(&rewritten, 30 * DAY);
    write(&rewritten, "new content");

    clean_old_temp_files(&ctx(&sb.home, false), &tmp);
    assert!(present(&read_recently), "atime says it is in use");
    assert!(present(&written_recently));
    assert!(present(&rewritten), "a write after it went cold makes it fresh again");
    assert!(!present(&cold));
}

#[test]
fn temp_sweep_leaves_sockets_and_fifos_however_old() {
    let sb = Sandbox::new();
    let tmp = sb.dir("tmp");
    let socket = tmp.join("old.sock");
    let _listener = std::os::unix::net::UnixListener::bind(&socket).unwrap();
    let fifo = tmp.join("old.fifo");
    let have_fifo = std::process::Command::new("mkfifo")
        .arg(&fifo)
        .status()
        .is_ok_and(|s| s.success());
    if !have_fifo {
        eprintln!("SKIP (partial): mkfifo unavailable, only the socket is checked");
    }
    let cold = write(tmp.join("cold"), "x");
    age(&socket, 30 * DAY);
    if have_fifo {
        age(&fifo, 30 * DAY);
    }
    age(&cold, 30 * DAY);

    let c = ctx(&sb.home, false);
    clean_old_temp_files(&c, &tmp);
    assert!(present(&socket), "a socket something may be listening on was removed");
    assert_eq!(present(&fifo), have_fifo, "a fifo was removed");
    assert!(!present(&cold));
    assert_eq!(count(&c.failures), 0);
}

#[test]
fn temp_sweep_unlinks_cold_symlinks_without_touching_their_targets() {
    let sb = Sandbox::new();
    let tmp = sb.dir("tmp");
    let precious = write(sb.outside.join("precious.txt"), "keep");
    let precious_dir = mkdir(sb.outside.join("precious"));
    write(precious_dir.join("data"), "keep");
    let in_use = write(tmp.join("in-use"), "x");
    let links = [
        symlink(&precious, tmp.join("to-file")),
        symlink(&precious_dir, tmp.join("to-dir")),
        symlink(&sb.home, tmp.join("to-home")),
        symlink(&in_use, tmp.join("to-in-use")),
        symlink("nowhere", tmp.join("dangling")),
    ];
    let fresh_link = symlink(&precious_dir, tmp.join("fresh-link"));
    for path in links
        .iter()
        .chain([&precious, &precious_dir, &precious_dir.join("data")])
    {
        age(path, 30 * DAY);
    }

    clean_old_temp_files(&ctx(&sb.home, false), &tmp);
    for link in &links {
        assert!(!present(link), "{} survived", link.display());
    }
    assert!(present(&fresh_link) && present(&in_use));
    assert!(
        present(&precious) && present(precious_dir.join("data")),
        "the sweep followed a link"
    );
    assert!(present(&sb.home));
}

#[test]
fn temp_sweep_removes_a_directory_only_when_cold_and_emptied() {
    let sb = Sandbox::new();
    let tmp = sb.dir("tmp");
    let all = [
        "cold-empty",
        "cold-chain/a/b",
        "cold-with-cold-file/f",
        "cold-with-fresh-file/f",
        "fresh-with-cold-file/f",
        "fresh-empty-lock",
        "cold-with-fresh-subdir/sub",
    ];
    for rel in all {
        if rel.ends_with("/f") {
            write(tmp.join(rel), "x");
        } else {
            mkdir(tmp.join(rel));
        }
    }
    // Deepest first: touching a child would not change the parent, but
    // creating one did, so every cold path is stamped after the tree exists.
    for cold in [
        "cold-empty",
        "cold-chain/a/b",
        "cold-chain/a",
        "cold-chain",
        "cold-with-cold-file/f",
        "cold-with-cold-file",
        "cold-with-fresh-file",
        "fresh-with-cold-file/f",
        "cold-with-fresh-subdir",
    ] {
        age(tmp.join(cold), 30 * DAY);
    }

    let dry = ctx(&sb.home, true);
    clean_old_temp_files(&dry, &tmp);
    for rel in all {
        assert!(present(tmp.join(rel)), "dry run removed {rel}");
    }

    let c = ctx(&sb.home, false);
    clean_old_temp_files(&c, &tmp);
    let left = |rel: &str| present(tmp.join(rel));
    assert!(!left("cold-empty") && !left("cold-chain") && !left("cold-with-cold-file"));
    assert!(
        left("cold-with-fresh-file/f"),
        "a fresh file in a cold directory is kept, with its directory"
    );
    assert!(left("fresh-with-cold-file") && !left("fresh-with-cold-file/f"));
    assert!(
        left("fresh-empty-lock"),
        "a fresh empty directory is somebody's mkdir lock"
    );
    assert!(left("cold-with-fresh-subdir/sub"));
    assert_eq!(count(&c.failures), 0, "a directory that is not empty is not a failure");
}

#[test]
fn temp_sweep_on_a_missing_or_non_directory_root_does_nothing() {
    let sb = Sandbox::new();
    let c = ctx(&sb.home, false);
    clean_old_temp_files(&c, &sb.h("missing"));
    let file = sb.file("plain");
    let dangling = symlink("nowhere", sb.h("dangling"));
    age(&dangling, 30 * DAY);
    clean_old_temp_files(&c, &dangling);
    assert!(present(&dangling), "the root handed to the sweep is not its to remove");
    assert!(present(&file));
    assert_eq!(count(&c.failures), 0);
}

#[test]
fn a_path_owned_by_another_user_is_skipped_and_counted() {
    if common::running_as_root() {
        eprintln!("SKIP: every path is removable as root");
        return;
    }
    let sb = Sandbox::new();
    // Dry run on purpose, and procfs on purpose: root-owned, and not
    // removable by anyone even if both guards were to fail.
    let c = ctx(&sb.home, true);
    let foreign = std::path::Path::new("/proc/1");
    c.remove_dir(foreign);
    c.remove_file(foreign);
    assert_eq!(count(&c.skipped_foreign), 2);
    assert_eq!(count(&c.failures), 0);
}

#[test]
fn partial_downloads_are_stale_only_past_an_hour_and_split_by_type() {
    let sb = Sandbox::new();
    let cache = sb.dir("pkg");
    let outside_dir = mkdir(sb.outside.join("dir"));
    let fixtures: &[(&str, &str, Option<Duration>)] = &[
        ("download-old", "file", Some(2 * HOUR)),
        ("download-59min", "file", Some(59 * Duration::from_secs(60))),
        ("download-new", "file", Some(Duration::ZERO)),
        ("download-olddir", "dir", Some(2 * HOUR)),
        ("download-newdir", "dir", Some(Duration::ZERO)),
        ("download-oldlink", "link", Some(2 * HOUR)),
        ("download-future", "file", None),
        ("linux-6.1.pkg.tar.zst", "file", Some(30 * DAY)),
        ("xdownload-old", "file", Some(30 * DAY)),
        ("Download-old", "file", Some(30 * DAY)),
    ];
    for (name, kind, offset) in fixtures {
        let path = cache.join(name);
        match *kind {
            "dir" => drop(mkdir(&path)),
            "link" => drop(symlink(&outside_dir, &path)),
            _ => drop(write(&path, "x")),
        }
        match offset {
            Some(offset) => age(&path, *offset),
            None => set_times(&path, future(DAY)),
        }
    }
    let (mut files, dirs) = stale_partial_downloads(&cache);
    files.sort();
    let full = |name: &str| cache.join(name).to_string_lossy().into_owned();
    // The link goes to `rm -f`, which unlinks it; never to `rm -rf`.
    assert_eq!(files, [full("download-old"), full("download-oldlink")]);
    assert_eq!(dirs, [full("download-olddir")]);

    assert_eq!(stale_partial_downloads(&sb.h("missing")), (vec![], vec![]));
    assert_eq!(stale_partial_downloads(&sb.file("not-a-dir")), (vec![], vec![]));
}

#[test]
fn editor_swap_files_go_only_once_a_week_cold() {
    let sb = Sandbox::new();
    for (name, offset) in [
        ("under.swp", Some(WEEK - HOUR)),
        ("over.swp", Some(WEEK + HOUR)),
        ("future.swp", None),
    ] {
        let file = sb.file(&format!("doc/{name}"));
        match offset {
            Some(offset) => age(&file, offset),
            None => set_times(&file, future(DAY)),
        }
    }
    sb.expect_removed(&["editors"], &[], &in_home(&["doc/over.swp"]))
        .assert_code(0);
}

#[test]
fn steam_logs_and_flatpak_scoped_dirs_follow_the_same_boundary() {
    let sb = Sandbox::new();
    let steam = ".local/share/Steam";
    let cache = ".var/app/org.x.App/cache";
    for (rel, offset) in [
        (format!("{steam}/logs/under.txt"), Some(WEEK - HOUR)),
        (format!("{steam}/logs/over.txt"), Some(WEEK + HOUR)),
        (format!("{steam}/logs/future.txt"), None),
        (format!("{steam}/dumps/over.dmp"), Some(WEEK + HOUR)),
        (format!("{steam}/dumps/under.dmp"), Some(WEEK - HOUR)),
    ] {
        let file = sb.file(&rel);
        match offset {
            Some(offset) => age(&file, offset),
            None => set_times(&file, future(DAY)),
        }
    }
    for (name, offset) in [
        ("scoped_dirUNDER", Some(WEEK - HOUR)),
        ("scoped_dirOVER", Some(WEEK + HOUR)),
        ("scoped_dirFUTURE", None),
    ] {
        sb.file(&format!("{cache}/{name}/SingletonSocket"));
        let dir = sb.h(&format!("{cache}/{name}"));
        match offset {
            Some(offset) => age(&dir, offset),
            None => set_times(&dir, future(DAY)),
        }
    }
    sb.expect_removed(
        &["steam", "flatpak"],
        &[],
        &in_home(&[
            &format!("{steam}/logs/over.txt"),
            &format!("{steam}/dumps/over.dmp"),
            &format!("{cache}/scoped_dirOVER"),
        ]),
    )
    .assert_code(0);
}
