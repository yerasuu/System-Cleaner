//! Symlinks and hard links must never carry a removal outside the tree it
//! was meant for: a link is unlinked, never followed.

mod common;

use common::{DAY, Sandbox, age, count, ctx, in_home, mkdir, present, symlink, write};
use std::path::PathBuf;

fn outside(rels: &[&str]) -> Vec<PathBuf> {
    rels.iter().map(|rel| PathBuf::from("outside").join(rel)).collect()
}

#[test]
fn a_symlink_named_like_an_artifact_is_neither_matched_nor_followed() {
    let sb = Sandbox::new();
    for (project, marker, artifact) in [
        ("rs", "Cargo.toml", "target"),
        ("js", "package.json", "node_modules"),
        ("mvn", "pom.xml", "target"),
        ("gr", "build.gradle", "build"),
        ("c", "CMakeLists.txt", "build"),
        ("hs", "stack.yaml", ".stack-work"),
        ("py", "setup.py", "__pycache__"),
        ("py", "setup.py", ".venv"),
        ("z", "build.zig", "zig-out"),
        ("z", "build.zig", ".zig-cache"),
        ("net", "a.csproj", "obj"),
    ] {
        sb.file(&format!("{project}/{marker}"));
        let real = sb.outside.join(project).join(artifact);
        write(real.join("precious.txt"), "keep");
        write(real.join("pyvenv.cfg"), "");
        write(real.join("lib.so"), "");
        symlink(&real, sb.h(&format!("{project}/{artifact}")));
    }
    sb.expect_removed_by_everything(&[]).assert_code(0);
}

#[test]
fn links_inside_a_removed_directory_are_unlinked_not_followed() {
    let sb = Sandbox::new();
    sb.files(&["proj/Cargo.toml", "proj/target/debug/app", "docs/thesis.txt"]);
    write(sb.outside.join("precious/data.db"), "keep");
    write(sb.outside.join("precious.txt"), "keep");
    let target = sb.h("proj/target");
    symlink(sb.outside.join("precious"), target.join("to-outside-dir"));
    symlink(sb.outside.join("precious.txt"), target.join("to-outside-file"));
    symlink(&sb.home, target.join("to-home"));
    symlink(&sb.root, target.join("deep/to-sandbox-root"));
    symlink("../../docs", target.join("relative-to-docs"));
    symlink("../..", target.join("relative-to-home"));
    symlink(sb.h("nowhere"), target.join("dangling"));
    symlink(".", target.join("self"));
    symlink("b", target.join("a"));
    symlink("a", target.join("b"));
    std::fs::hard_link(sb.outside.join("precious.txt"), target.join("hardlink")).unwrap();

    sb.expect_removed(&["rust"], &[], &in_home(&["proj/target"]))
        .assert_code(0);
    assert_eq!(
        std::fs::read_to_string(sb.outside.join("precious.txt")).unwrap(),
        "keep"
    );
}

#[test]
fn symlink_loops_do_not_hang_or_fail_the_run() {
    let sb = Sandbox::new();
    sb.files(&["proj/Cargo.toml", "proj/target/x", "proj/src/main.rs"]);
    symlink(sb.h("proj"), sb.h("proj/src/up"));
    symlink(&sb.home, sb.h("proj/home"));
    symlink("loop", sb.h("loop"));
    symlink("ping", sb.h("pong"));
    symlink("pong", sb.h("ping"));
    symlink("..", sb.h("a/b/c/up"));
    sb.expect_removed_by_everything(&in_home(&["proj/target"]))
        .assert_code(0);
}

#[test]
fn a_fixed_cache_path_that_is_a_symlink_loses_the_link_and_keeps_the_target() {
    let sb = Sandbox::new();
    write(sb.outside.join("moz/places.sqlite"), "keep");
    write(sb.outside.join("file.txt"), "keep");
    symlink(sb.outside.join("moz"), sb.h(".cache/mozilla"));
    symlink(sb.outside.join("file.txt"), sb.h(".cache/chromium"));
    symlink(sb.h("nowhere"), sb.h(".cache/nix"));
    symlink("zig", sb.h(".cache/zig"));
    symlink(sb.outside.join("moz"), sb.h(".config/discord/Cache"));
    sb.dir(".config/discord/GPUCache");
    symlink(sb.outside.join("moz"), sb.h(".cache/JetBrains/linked"));
    sb.expect_removed_by_everything(&in_home(&[
        ".cache/mozilla",
        ".cache/chromium",
        ".cache/nix",
        ".cache/zig",
        ".config/discord/Cache",
        ".config/discord/GPUCache",
        ".cache/JetBrains/linked",
    ]))
    .assert_code(0);
}

#[test]
fn a_relocated_cache_directory_is_cleaned_in_place_and_its_link_kept() {
    let sb = Sandbox::new();
    // ~/.cache moved to another disk and linked back: the caches inside are
    // still caches, the link and everything else on that disk are not.
    write(sb.outside.join("disk/cache/mozilla/c"), "");
    write(sb.outside.join("disk/cache/unknown-app/state"), "keep");
    write(sb.outside.join("disk/documents/thesis.txt"), "keep");
    symlink(sb.outside.join("disk/cache"), sb.h(".cache"));
    sb.expect_removed(&["misc"], &[], &outside(&["disk/cache/mozilla"]))
        .assert_code(0);
}

#[test]
fn flatpak_cache_that_is_a_symlink_is_not_emptied_through() {
    let sb = Sandbox::new();
    // A sandboxed app owns ~/.var/app/<id> and can plant this link itself;
    // following it turns the cleaner into a way out of the sandbox.
    write(sb.h("Documents/thesis.txt"), "keep");
    write(sb.outside.join("data/file.txt"), "keep");
    symlink(sb.h("Documents"), sb.h(".var/app/org.evil.App/cache"));
    symlink(sb.outside.join("data"), sb.h(".var/app/org.evil.Two/cache"));
    symlink("../../../Documents", sb.h(".var/app/org.evil.Three/cache"));
    sb.expect_removed(&["flatpak"], &[], &[]).assert_code(0);
}

#[test]
fn flatpak_cache_entries_that_are_symlinks_are_only_unlinked() {
    let sb = Sandbox::new();
    write(sb.h("Documents/thesis.txt"), "keep");
    symlink(sb.h("Documents"), sb.h(".var/app/org.x.App/cache/link-to-docs"));
    symlink(
        sb.h("Documents/thesis.txt"),
        sb.h(".var/app/org.x.App/cache/link-to-file"),
    );
    sb.expect_removed(
        &["flatpak"],
        &[],
        &in_home(&[
            ".var/app/org.x.App/cache/link-to-docs",
            ".var/app/org.x.App/cache/link-to-file",
        ]),
    )
    .assert_code(0);
}

#[test]
fn aur_cache_entry_that_is_a_symlink_is_not_cleaned_through() {
    let sb = Sandbox::new();
    sb.tools(&["pacman", "yay", "paru"]);
    sb.files(&[
        "Projects/app/src/main.c",
        "Projects/app/release-1.0.pkg.tar.zst",
        "Projects/app/PKGBUILD",
    ]);
    symlink(sb.h("Projects/app"), sb.h(".cache/yay/app"));
    symlink(sb.h("Projects/app"), sb.h(".cache/paru/app"));
    sb.expect_removed(&["aur"], &[], &[]).assert_code(0);
}

#[test]
fn steam_root_reached_through_two_links_is_cleaned_once_and_links_survive() {
    let sb = Sandbox::new();
    let library = sb.outside.join("sdcard/Steam");
    write(library.join("appcache/httpcache/h"), "");
    write(library.join("appcache/librarycache/art.jpg"), "keep");
    write(library.join("logs/old.txt"), "");
    age(library.join("logs/old.txt"), 8 * DAY);
    symlink(&library, sb.h(".local/share/Steam"));
    symlink(&library, sb.h(".steam/debian-installation"));
    let run = sb.expect_removed(
        &["steam"],
        &[],
        &outside(&["sdcard/Steam/appcache/httpcache", "sdcard/Steam/logs/old.txt"]),
    );
    run.assert_code(0);
    assert_eq!(run.run_paths().len(), 2, "{}", run.all());
}

#[test]
fn cold_log_that_is_a_symlink_keeps_its_target() {
    let sb = Sandbox::new();
    let precious = write(sb.outside.join("precious.log"), "keep");
    age(&precious, 30 * DAY);
    symlink(&precious, sb.h(".local/share/Steam/logs/linked.txt"));
    symlink(&precious, sb.h("notes/draft.swp"));
    symlink(&precious, sb.h("notes/backup~"));
    sb.expect_removed(
        &["steam", "editors"],
        &[],
        &in_home(&[".local/share/Steam/logs/linked.txt", "notes/draft.swp", "notes/backup~"]),
    )
    .assert_code(0);
}

#[test]
fn obsolete_extension_list_cannot_name_anything_outside_the_extensions_dir() {
    let sb = Sandbox::new();
    sb.files(&[
        ".vscode/extensions/real.old-1.0.0/package.json",
        ".vscode/extensions/kept.new-2.0.0/package.json",
        ".vscode/argv.json",
        "Documents/thesis.txt",
    ]);
    write(sb.outside.join("ext/precious.txt"), "keep");
    symlink(sb.outside.join("ext"), sb.h(".vscode/extensions/linked"));
    let hostile = format!(
        r#"{{"..":true, ".":true, "":true, "../..":true, "../../Documents":true, "/":true, "{home}":true,
            "{home}/Documents":true, "real.old-1.0.0/../../../Documents":true, "kept.new-2.0.0":false,
            "kept.new-2.0.0":"true", "linked":true, "real.old-1.0.0":true, "missing":true}}"#,
        home = sb.home.display()
    );
    write(sb.h(".vscode/extensions/.obsolete"), hostile);
    sb.expect_removed(
        &["editors"],
        &[],
        &in_home(&[".vscode/extensions/real.old-1.0.0", ".vscode/extensions/linked"]),
    )
    .assert_code(0);
}

#[test]
fn malformed_obsolete_list_removes_nothing() {
    for junk in [
        &b""[..],
        b"{}",
        b"true",
        b"{{{{",
        b":::,,,:true",
        b"\xff\xfe\x00\x01binary",
        b"[\"a.ext-1.0.0\"]",
        b"{\"a.ext-1.0.0\"}",
        b"a.ext-1.0.0",
        b"{\"a.ext-1.0.0\":1}",
        b"{\"a.ext-1.0.0\":false}",
    ] {
        let sb = Sandbox::new();
        sb.file(".vscode/extensions/a.ext-1.0.0/package.json");
        write(sb.h(".vscode/extensions/.obsolete"), junk);
        sb.expect_removed(&["editors"], &[], &[]).assert_code(0);
    }
}

#[test]
fn root_given_as_a_symlink_is_judged_by_where_it_points() {
    let sb = Sandbox::new();
    write(sb.outside.join("oproj/Cargo.toml"), "");
    write(sb.outside.join("oproj/target/x"), "");
    let alias = symlink(&sb.outside, sb.h("looks-local"));
    let before = sb.snap();
    // The link lives in $HOME but the scan would not: -y must not be enough.
    let run = sb.run(argv!["--yes", "--section", "rust", "--root", alias]);
    run.assert_code(3);
    assert!(
        run.stdout
            .contains(&format!("Scan root: {} (widened via --root)", sb.outside.display())),
        "{}",
        run.all()
    );
    common::assert_unchanged(&before, &sb.snap());
}

#[test]
fn remove_dir_on_any_kind_of_link_only_unlinks_it() {
    let sb = Sandbox::new();
    let c = ctx(&sb.home, false);
    let dir = mkdir(sb.outside.join("dir"));
    let file = write(sb.outside.join("dir/file.txt"), "keep");

    let to_dir = symlink(&dir, sb.h("to-dir"));
    let to_file = symlink(&file, sb.h("to-file"));
    let chain = symlink(&to_dir, sb.h("chain"));
    let to_home = symlink(&sb.home, sb.h("to-home"));
    let looped = symlink("looped", sb.h("looped"));
    let dangling = symlink("nowhere", sb.h("dangling"));
    for link in [&chain, &to_dir, &to_file, &to_home, &looped, &dangling] {
        c.remove_dir(link);
        assert!(!present(link), "{} survived", link.display());
    }
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "keep");
    assert!(sb.home.is_dir());
    assert_eq!(count(&c.failures), 0);
}

#[test]
fn remove_dir_through_a_trailing_slash_on_a_link_does_not_empty_the_target() {
    let sb = Sandbox::new();
    let c = ctx(&sb.home, false);
    let file = write(sb.outside.join("dir/file.txt"), "keep");
    let link = symlink(sb.outside.join("dir"), sb.h("link"));
    // "link/" resolves the link in lstat; the removal must still not reach
    // the directory behind it.
    let mut with_slash = link.clone().into_os_string();
    with_slash.push("/");
    c.remove_dir(std::path::Path::new(&with_slash));
    assert!(present(&file), "the link target was emptied");
}

#[test]
fn remove_file_never_removes_a_directory() {
    let sb = Sandbox::new();
    let c = ctx(&sb.home, false);
    let dir = sb.dir("looks-like-a-file.pyc");
    let inner = sb.file("looks-like-a-file.pyc/data.txt");
    c.remove_file(&dir);
    assert!(present(&inner));
    assert_eq!(count(&c.failures), 1, "the refusal must be counted");

    let empty = sb.dir("empty.pyc");
    c.remove_file(&empty);
    assert!(present(&empty), "remove_file must not rmdir");
}

#[test]
fn remove_dir_on_a_regular_file_is_all_or_counted() {
    let sb = Sandbox::new();
    let c = ctx(&sb.home, false);
    let file = sb.file(".cache/nix");
    c.remove_dir(&file);
    assert_eq!(
        present(&file),
        count(&c.failures) == 1,
        "a file that survives must be reported as a failure"
    );
}

#[test]
fn remove_empty_dir_only_ever_removes_an_empty_real_directory() {
    let sb = Sandbox::new();
    let c = ctx(&sb.home, false);
    let full = sb.dir("full");
    sb.file("full/x");
    let empty = sb.dir("empty");
    let file = sb.file("file");
    let link = symlink(sb.dir("target-of-link"), sb.h("link"));
    for path in [&full, &file, &link, &sb.h("missing")] {
        c.remove_empty_dir(path);
    }
    assert!(present(&full) && present(sb.h("full/x")) && present(&file) && present(&link));
    assert!(present(sb.h("target-of-link")));
    c.remove_empty_dir(&empty);
    assert!(!present(&empty));
    assert_eq!(count(&c.failures), 0);

    let dry = ctx(&sb.home, true);
    let again = sb.dir("empty");
    dry.remove_empty_dir(&again);
    assert!(present(&again), "dry run removed an empty directory");
}
