//! The indexed walk and the predicates built on it: what it must never
//! return (the root, a symlink as a directory, anything behind a skip) and
//! the trees it has to survive.

mod common;

use common::{Sandbox, chmod, count, ctx, mkdir, present, symlink, write};
use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use system_cleaner::walk::{find_dirs, find_files, parent_has_marker, path_contains};

fn set(paths: Vec<PathBuf>) -> BTreeSet<PathBuf> {
    paths.into_iter().collect()
}

fn named(name: &'static str) -> impl Fn(&Path, &str) -> bool {
    move |_, candidate| candidate == name
}

#[test]
fn the_root_itself_is_never_a_match_whatever_it_is_called() {
    let sb = Sandbox::new();
    let root = sb.dir("proj/target");
    sb.file("proj/Cargo.toml");
    sb.file("proj/target/debug/app");
    assert!(find_dirs(&root, &[], named("target")).is_empty());
    assert!(
        find_dirs(&root, &[], |_, _| true)
            .iter()
            .all(|hit| hit != &root && hit.starts_with(&root))
    );
}

#[test]
fn symlinks_are_never_directories_and_never_descended() {
    let sb = Sandbox::new();
    let root = sb.dir("scan");
    write(sb.outside.join("elsewhere/target/x"), "");
    symlink(sb.outside.join("elsewhere"), root.join("link"));
    symlink(sb.outside.join("elsewhere/target"), root.join("target"));
    symlink(&root, root.join("self"));
    symlink("..", root.join("up"));
    mkdir(root.join("real/target"));

    assert_eq!(find_dirs(&root, &[], named("target")), [root.join("real/target")]);
    let all_dirs = find_dirs(&root, &[], |_, _| false);
    assert!(all_dirs.is_empty());
    for hit in find_files(&root, &[], |_, _| true) {
        let through_link = hit != root.join("link") && hit.starts_with(root.join("link"));
        assert!(hit.starts_with(&root) && !through_link, "{}", hit.display());
    }
    // A link shows up once, as a non-directory entry, so that callers which
    // unlink stale links can see it.
    assert_eq!(find_files(&root, &[], named("target")), [root.join("target")]);
}

#[test]
fn a_matched_directory_prunes_its_subtree_but_not_lookalike_siblings() {
    let sb = Sandbox::new();
    let root = sb.dir("scan");
    for rel in [
        "a/target/deep/target",
        "a/target2/target",
        "a/target-extra/x",
        "a/targe/target",
        "b/target",
    ] {
        mkdir(root.join(rel));
    }
    write(root.join("a/target/deep/file.o"), "");
    let hits = set(find_dirs(&root, &[], named("target")));
    let expected = ["a/target", "a/target2/target", "a/targe/target", "b/target"].map(|rel| root.join(rel));
    assert_eq!(hits, expected.into_iter().collect());
    // Files are separate queries: a matched dir does not hide them there.
    assert_eq!(find_files(&root, &[], |_, name| name.ends_with(".o")).len(), 1);
}

#[test]
fn skip_names_apply_below_the_root_only_and_by_whole_component() {
    let sb = Sandbox::new();
    // The root's own path holds a skipped name: that must not blank the scan.
    let root = sb.dir("node_modules/app/.git/checkout");
    for rel in [
        "src/target",
        "node_modules/dep/target",
        "x/node_modules/y/target",
        "node_modules2/target",
        "xnode_modules/target",
    ] {
        mkdir(root.join(rel));
    }
    let hits = set(find_dirs(&root, &["node_modules"], named("target")));
    let expected = ["src/target", "node_modules2/target", "xnode_modules/target"].map(|rel| root.join(rel));
    assert_eq!(hits, expected.into_iter().collect());
    assert!(
        find_dirs(&root, &["node_modules"], named("node_modules")).is_empty(),
        "a skipped name is not a match either"
    );
}

#[test]
fn version_control_and_snapshot_trees_are_invisible_to_every_query() {
    let sb = Sandbox::new();
    let root = sb.dir("scan");
    for holder in [
        ".git",
        "deep/.git",
        ".snapshots",
        "timeshift-btrfs",
        ".local/share/containers",
        ".var/app",
        "x/.local/share/docker",
    ] {
        write(root.join(holder).join("target/file.pyc"), "");
    }
    write(root.join("visible/target/file.pyc"), "");
    assert_eq!(find_dirs(&root, &[], named("target")), [root.join("visible/target")]);
    assert_eq!(
        find_files(&root, &[], |_, name| name.ends_with(".pyc")),
        [root.join("visible/target/file.pyc")]
    );
    for hidden in [".git", ".snapshots", "timeshift-btrfs", "containers", "app"] {
        assert!(
            find_dirs(&root, &[], named(hidden)).is_empty(),
            "{hidden} itself must not be offered for removal"
        );
    }
}

#[test]
fn a_wide_and_a_deep_tree_are_indexed_completely() {
    let sb = Sandbox::new();
    let root = sb.dir("scan");
    for i in 0..3000 {
        let dir = mkdir(root.join(format!("wide/p{i:04}")));
        if i % 10 == 0 {
            write(dir.join("Cargo.toml"), "");
            mkdir(dir.join("target"));
        } else if i % 10 == 1 {
            mkdir(dir.join("target"));
        }
    }
    let mut deep = root.join("deep");
    for _ in 0..400 {
        deep.push("d");
    }
    mkdir(deep.join("target"));
    write(deep.join("Cargo.toml"), "");

    let hits = find_dirs(&root, &[], |p, name| {
        name == "target" && parent_has_marker(p, &["Cargo.toml"])
    });
    assert_eq!(hits.len(), 301);
    assert_eq!(set(hits.clone()).len(), 301, "no path is reported twice");
    assert!(hits.contains(&deep.join("target")));
}

#[test]
fn unreadable_and_unenterable_directories_do_not_end_the_walk() {
    if common::running_as_root() {
        eprintln!("SKIP: permission bits do not bind root");
        return;
    }
    let sb = Sandbox::new();
    let root = sb.dir("scan");
    for rel in ["a-sealed/target", "b-noexec/target", "c-open/target", "z-open/target"] {
        mkdir(root.join(rel));
    }
    chmod(root.join("a-sealed"), 0o000);
    chmod(root.join("b-noexec"), 0o600);
    let hits = set(find_dirs(&root, &[], named("target")));
    chmod(root.join("a-sealed"), 0o755);
    chmod(root.join("b-noexec"), 0o755);
    assert!(hits.contains(&root.join("c-open/target")) && hits.contains(&root.join("z-open/target")));
    assert!(!hits.contains(&root.join("a-sealed/target")));
}

#[test]
fn roots_that_are_not_directories_yield_nothing() {
    let sb = Sandbox::new();
    let file = sb.file("plain");
    let dangling = symlink("nowhere", sb.h("dangling"));
    let looped = symlink("looped", sb.h("looped"));
    for root in [file, dangling, looped, sb.h("missing"), PathBuf::new()] {
        assert!(find_dirs(&root, &[], |_, _| true).is_empty(), "{}", root.display());
        assert!(find_files(&root, &[], |_, _| true).is_empty(), "{}", root.display());
    }
}

#[test]
fn names_that_are_not_utf8_are_walked_and_never_equal_a_plain_name() {
    let sb = Sandbox::new();
    let root = sb.dir("scan");
    let odd = root.join(OsStr::from_bytes(b"target\xff"));
    mkdir(odd.join("target"));
    mkdir(root.join(OsStr::from_bytes(b"node_modules\xff")).join("target"));
    write(root.join(OsStr::from_bytes(b"\xff\xfe.pyc")), "");
    let hits = set(find_dirs(&root, &["node_modules"], named("target")));
    assert_eq!(hits.len(), 2, "{hits:?}");
    assert!(
        !hits.contains(&odd),
        "a lossy name must not compare equal to the real one"
    );
    // The returned path is the real one, byte for byte, so removing it
    // cannot land on a different file.
    let pyc = find_files(&root, &[], |_, name| name.ends_with(".pyc"));
    assert_eq!(pyc.len(), 1);
    assert!(present(&pyc[0]));
}

#[test]
fn an_indexed_directory_replaced_by_a_link_before_removal_is_only_unlinked() {
    let sb = Sandbox::new();
    let root = sb.dir("scan");
    let target = mkdir(root.join("proj/target"));
    let precious = write(sb.outside.join("precious/data"), "keep");
    let hits = find_dirs(&root, &[], named("target"));
    assert_eq!(hits.as_slice(), std::slice::from_ref(&target));

    std::fs::remove_dir(&target).unwrap();
    symlink(sb.outside.join("precious"), &target);
    let c = ctx(&sb.home, false);
    for hit in &hits {
        c.remove_dir(hit);
    }
    assert!(!present(&target));
    assert!(present(&precious), "the stale index entry was followed out of the tree");
    assert_eq!(count(&c.failures), 0);
}

#[test]
fn path_contains_is_a_plain_case_sensitive_substring_test() {
    assert!(path_contains(Path::new("/home/u/proj/build/x.o"), "/build/"));
    assert!(!path_contains(Path::new("/home/u/proj/Build/x.o"), "/build/"));
    assert!(
        !path_contains(Path::new("/home/u/proj/build"), "/build/"),
        "the directory itself has no trailing slash"
    );
    assert!(!path_contains(Path::new("/home/u/rebuild/x.o"), "/build/"));
    assert!(!path_contains(Path::new("/home/u/build2/x.o"), "/build/"));
    assert!(path_contains(Path::new("/a/site-packages/x"), "site-packages"));
    assert!(path_contains(Path::new("anything"), ""));
    assert!(!path_contains(Path::new(""), "x"));
    let odd = Path::new(OsStr::from_bytes(b"/a/\xff/build/x.o"));
    assert!(path_contains(odd, "/build/"));
}

#[test]
fn parent_has_marker_needs_a_real_file_directly_beside_the_path() {
    let sb = Sandbox::new();
    let proj = sb.dir("proj");
    let target = proj.join("target");
    assert!(!parent_has_marker(&target, &["Cargo.toml"]));
    assert!(!parent_has_marker(&target, &[]));

    mkdir(proj.join("Cargo.toml"));
    assert!(
        !parent_has_marker(&target, &["Cargo.toml"]),
        "a directory is not a build file"
    );
    std::fs::remove_dir(proj.join("Cargo.toml")).unwrap();
    symlink("nowhere", proj.join("Cargo.toml"));
    assert!(
        !parent_has_marker(&target, &["Cargo.toml"]),
        "a dangling link is not a build file"
    );
    std::fs::remove_file(proj.join("Cargo.toml")).unwrap();

    write(proj.join("sub/Cargo.toml"), "");
    write(sb.h("Cargo.toml"), "");
    assert!(
        !parent_has_marker(&target, &["Cargo.toml"]),
        "markers above or below the parent do not count"
    );

    write(proj.join("pom.xml"), "");
    assert!(parent_has_marker(&target, &["Cargo.toml", "pom.xml"]));
    assert!(!parent_has_marker(
        &target,
        &["Cargo.toml", "POM.XML", "pom.xm", "om.xml"]
    ));
    // The path itself need not exist: only its parent is inspected.
    assert!(parent_has_marker(&proj.join("does-not-exist"), &["pom.xml"]));
    assert!(!parent_has_marker(Path::new("/"), &["pom.xml"]));
    assert!(!parent_has_marker(&sb.h("missing/dir/target"), &["pom.xml", "*.cabal"]));
}

#[test]
fn glob_markers_match_an_extension_with_a_stem_only() {
    let sb = Sandbox::new();
    let proj = sb.dir("proj");
    let dist = proj.join("dist");
    for decoy in [".cabal", "cabal", "x.cabal.bak", "x.cabalx", "xcabal", "X.CABAL"] {
        write(proj.join(decoy), "");
    }
    assert!(!parent_has_marker(&dist, &["*.cabal"]));
    write(proj.join("pkg.cabal"), "");
    assert!(parent_has_marker(&dist, &["*.cabal"]));
    assert!(parent_has_marker(&dist, &["*.sln", "*.cabal"]));
    assert!(!parent_has_marker(&dist, &["*.sln", "*.csproj"]));
}

#[test]
fn glob_markers_require_a_regular_file_like_plain_markers_do() {
    let sb = Sandbox::new();
    let proj = sb.dir("proj");
    mkdir(proj.join("archive.csproj"));
    symlink("nowhere", proj.join("old.sln"));
    assert!(!parent_has_marker(&proj.join("bin"), &["*.csproj", "*.sln"]));
}

#[test]
#[ignore = "walks the real filesystem (dry run, sandboxed HOME and PATH): slow and host-dependent, run on demand"]
fn a_whole_system_dry_run_announces_only_paths_we_own_outside_the_system_skips() {
    let sb = Sandbox::new();
    let uid = std::fs::metadata(&sb.home).unwrap().uid();
    let run = sb.run([
        "--dry-run",
        "--root",
        "/",
        "--section",
        "rust",
        "--section",
        "node",
        "--section",
        "python",
        "--section",
        "cpp",
    ]);
    run.assert_code(0);
    let skips = [
        "/proc",
        "/sys",
        "/dev",
        "/run",
        "/boot",
        "/mnt",
        "/media",
        "/nix",
        "/var/lib/docker",
        "/var/lib/flatpak",
    ];
    for path in run.dry_paths() {
        assert!(
            !skips.iter().any(|skip| path.starts_with(skip)),
            "announced inside a system skip: {}",
            path.display()
        );
        if let Ok(meta) = std::fs::symlink_metadata(&path) {
            assert_eq!(
                meta.uid(),
                uid,
                "announced a path owned by someone else: {}",
                path.display()
            );
        }
    }
}
