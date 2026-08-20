use std::fs;
use system_cleaner::walk::{find_dirs, find_files, path_contains, parent_has_marker};
use tempfile::tempdir;

#[test]
fn find_dirs_matches_nested_target() {
    let root = tempdir().unwrap();
    let target = root.path().join("project/target");
    fs::create_dir_all(&target).unwrap();

    let hits = find_dirs(root.path(), &[], |_, name| name == "target");
    assert_eq!(hits, vec![target]);
}

#[test]
fn find_dirs_does_not_descend_into_a_matched_dir() {
    // A "target" dir containing another dir also named "target" — once the
    // outer one matches, its subtree must not be walked (it's about to be
    // deleted whole), so the inner one is never reported separately.
    let root = tempdir().unwrap();
    let outer = root.path().join("target");
    let inner = outer.join("target");
    fs::create_dir_all(&inner).unwrap();

    let hits = find_dirs(root.path(), &[], |_, name| name == "target");
    assert_eq!(hits, vec![outer]);
}

#[test]
fn find_dirs_honors_caller_skip_list() {
    let root = tempdir().unwrap();
    fs::create_dir_all(root.path().join("node_modules/pkg/target")).unwrap();
    fs::create_dir_all(root.path().join("real/target")).unwrap();

    let hits = find_dirs(root.path(), &["node_modules"], |_, name| name == "target");
    assert_eq!(hits, vec![root.path().join("real/target")]);
}

#[test]
fn find_dirs_always_skips_dot_git_even_without_explicit_skip() {
    let root = tempdir().unwrap();
    fs::create_dir_all(root.path().join(".git/target")).unwrap();
    fs::create_dir_all(root.path().join("real/target")).unwrap();

    let hits = find_dirs(root.path(), &[], |_, name| name == "target");
    assert_eq!(hits, vec![root.path().join("real/target")]);
}

#[test]
fn find_dirs_matches_by_name_only_not_absolute_path() {
    // A project dir literally named "dev" or "run" must never be treated
    // like the system paths /dev or /run — matching is name-only here, the
    // absolute-path skip list lives in walk_collect and only fires on an
    // exact match against real system paths, never a look-alike name.
    let root = tempdir().unwrap();
    let dev_dir = root.path().join("dev");
    fs::create_dir_all(&dev_dir).unwrap();

    let hits = find_dirs(root.path(), &[], |_, name| name == "dev");
    assert_eq!(hits, vec![dev_dir]);
}

#[test]
fn find_dirs_on_missing_root_returns_empty() {
    let missing = std::path::Path::new("/definitely/does/not/exist/xyz");
    assert!(find_dirs(missing, &[], |_, _| true).is_empty());
}

#[test]
fn find_files_matches_by_predicate() {
    let root = tempdir().unwrap();
    fs::create_dir_all(root.path().join("src")).unwrap();
    fs::write(root.path().join("src/main.o"), b"").unwrap();
    fs::write(root.path().join("src/main.rs"), b"").unwrap();

    let hits = find_files(root.path(), &[], |_, name| name.ends_with(".o"));
    assert_eq!(hits, vec![root.path().join("src/main.o")]);
}

#[test]
fn find_files_does_not_match_directories() {
    let root = tempdir().unwrap();
    fs::create_dir_all(root.path().join("build.o")).unwrap(); // dir, not file

    let hits = find_files(root.path(), &[], |_, name| name.ends_with(".o"));
    assert!(hits.is_empty());
}

#[test]
fn path_contains_checks_substring_of_full_path() {
    let p = std::path::Path::new("/home/user/projects/crystal/lib");
    assert!(path_contains(p, "crystal"));
    assert!(!path_contains(p, "haskell"));
}

#[test]
fn parent_has_marker_matches_a_plain_file_name() {
    let root = tempdir().unwrap();
    let target = root.path().join("proj/target");
    fs::create_dir_all(&target).unwrap();
    fs::write(root.path().join("proj/Cargo.toml"), "[package]\n").unwrap();

    assert!(parent_has_marker(&target, &["Cargo.toml"]));
    assert!(!parent_has_marker(&target, &["pom.xml"]));
}

#[test]
fn parent_has_marker_matches_an_extension_glob() {
    let root = tempdir().unwrap();
    let bin = root.path().join("app/bin");
    fs::create_dir_all(&bin).unwrap();
    fs::write(root.path().join("app/App.csproj"), "").unwrap();

    assert!(parent_has_marker(&bin, &["*.csproj", "*.sln"]));
    assert!(!parent_has_marker(&bin, &["*.fsproj"]));
}

#[test]
fn parent_has_marker_ignores_a_bare_extension_as_a_file_name() {
    let root = tempdir().unwrap();
    let dist = root.path().join("pkg/dist");
    fs::create_dir_all(&dist).unwrap();
    // A file literally named ".cabal" is not a cabal project file.
    fs::write(root.path().join("pkg/.cabal"), "").unwrap();

    assert!(!parent_has_marker(&dist, &["*.cabal"]));
}

#[test]
fn parent_has_marker_is_false_when_the_marker_is_a_directory() {
    let root = tempdir().unwrap();
    let build = root.path().join("proj/build");
    fs::create_dir_all(&build).unwrap();
    fs::create_dir_all(root.path().join("proj/Makefile")).unwrap();

    assert!(!parent_has_marker(&build, &["Makefile"]));
}

#[test]
fn find_dirs_never_descends_into_a_btrfs_snapshot() {
    let root = tempdir().unwrap();
    // snapper keeps a .snapshots dir per subvolume, holding a full copy of
    // everything below it — including every target/ that ever existed.
    fs::create_dir_all(root.path().join(".snapshots/1/snapshot/proj/target")).unwrap();
    fs::create_dir_all(root.path().join("proj/target")).unwrap();

    let hits = find_dirs(root.path(), &[], |_, name| name == "target");

    assert_eq!(hits, vec![root.path().join("proj/target")]);
}

#[test]
fn find_dirs_never_descends_into_rootless_container_storage() {
    let root = tempdir().unwrap();
    // Rootless podman keeps image layers here, and a layer carries the
    // image's own build artifacts — deleting one corrupts the image.
    let layer = root.path().join(".local/share/containers/storage/overlay/abc/diff/app");
    fs::create_dir_all(layer.join("target")).unwrap();
    fs::write(layer.join("Cargo.toml"), "[package]\n").unwrap();
    // Flatpak per-app data is the same kind of tree.
    fs::create_dir_all(root.path().join(".var/app/com.example.App/cache/target")).unwrap();
    fs::create_dir_all(root.path().join("proj/target")).unwrap();

    let hits = find_dirs(root.path(), &[], |_, name| name == "target");

    assert_eq!(hits, vec![root.path().join("proj/target")]);
}
