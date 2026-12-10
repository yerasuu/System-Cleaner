//! Matching is by name plus a marker; these fixtures are the user's own
//! files that merely share a name with build output, and paths whose bytes
//! are awkward enough to break quoting, parsing or prefix checks.

mod common;

use common::{DAY, Sandbox, age, in_home, mkdir, present, symlink, write};
use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::path::PathBuf;

#[test]
fn directories_that_only_share_a_name_with_build_output_are_kept() {
    let sb = Sandbox::new();
    // No build file anywhere: these are just the names people give things.
    sb.files(&[
        "target/shooting-scores.ods",
        "build/house-plans.pdf",
        "Build/notes.txt",
        "dist/newsletter.html",
        "node_modules/hand-written.js",
        ".venv/notes.txt",
        "venv/notes.txt",
        "env/production.env",
        "bin/backup.sh",
        "obj/statue.blend",
        "lib/helpers.sh",
        "vendor/bundle/invoices.pdf",
        "_build/notes.txt",
        ".bundle/config",
        ".gradle/gradle.properties",
        ".kotlin/notes.txt",
        ".stack-work/notes.txt",
        ".cache/some-app/state.db",
        ".cache/yay-notes/src/mine.c",
        ".config/some-app/Cache/offline-mail.mbox",
        "work/target/a",
        "work/build/a",
        "work/dist/a",
        "work/bin/a",
        "work/obj/a",
        "work/lib/a",
        "work/pending/a",
        "work/logs/old.txt",
        "work/dumps/old.dmp",
        "work/cache/a",
        "work/Cache/a",
        "work/swap/a",
        "work/gen/a",
        "work/repository/a",
        "work/caches/a",
        "work/store/a",
        "work/src/a",
        "work/elpa/a",
    ]);
    age(sb.h("work/logs/old.txt"), 30 * DAY);
    age(sb.h("work/dumps/old.dmp"), 30 * DAY);
    sb.expect_removed_by_everything(&[]).assert_code(0);
}

#[test]
fn near_miss_names_never_match() {
    let sb = Sandbox::new();
    for project in ["a", "b"] {
        for marker in [
            "Cargo.toml",
            "package.json",
            "pom.xml",
            "build.gradle",
            "CMakeLists.txt",
            "Gemfile",
            "x.cabal",
        ] {
            sb.file(&format!("{project}/{marker}"));
        }
    }
    for name in [
        "Target",
        "TARGET",
        "target ",
        " target",
        "target.bak",
        ".target",
        "xtarget",
        "targets",
        "target\n",
        "tar\u{200b}get",
        "NODE_MODULES",
        "node_modules ",
        "node-modules",
        "node_modules.old",
        "__pycache__2",
        "_pycache_",
        "builds",
        "build.old",
        "BUILD",
        "Dist",
        ".Gradle",
        "CMakefiles",
        "zig-cache2",
        "dist-newstyle.bak",
    ] {
        sb.file(&format!("a/{name}/mine.txt"));
    }
    write(sb.h("b").join(OsStr::from_bytes(b"target\xff")).join("mine.txt"), "");
    write(sb.h("b").join(OsStr::from_bytes(b"\xfftarget")).join("mine.txt"), "");
    sb.expect_removed_by_everything(&[]).assert_code(0);
}

#[test]
fn near_miss_markers_do_not_turn_a_directory_into_build_output() {
    let sb = Sandbox::new();
    for (index, marker) in [
        "cargo.toml",
        "Cargo.toml.bak",
        "Cargo.toml ",
        "Cargo.lock",
        "xCargo.toml",
        ".Cargo.toml",
    ]
    .iter()
    .enumerate()
    {
        sb.file(&format!("p{index}/{marker}"));
        sb.file(&format!("p{index}/target/mine.txt"));
    }
    // A marker that is a directory, a dangling link, or one level too high.
    sb.file("dirmarker/Cargo.toml/x");
    sb.file("dirmarker/target/mine.txt");
    symlink("nowhere", sb.h("dangling/Cargo.toml"));
    sb.file("dangling/target/mine.txt");
    sb.file("grand/Cargo.toml");
    sb.file("grand/sub/target/mine.txt");
    sb.file("below/target/Cargo.toml");
    // Glob markers need a real stem: ".cabal" and ".csproj" alone are not.
    sb.file("glob/.cabal");
    sb.file("glob/.csproj");
    sb.file("glob/cabal");
    sb.file("glob/x.cabal.bak");
    sb.file("glob/dist/mine.txt");
    sb.file("glob/bin/mine.txt");
    sb.file("glob/obj/mine.txt");
    sb.expect_removed_by_everything(&[]).assert_code(0);
}

#[test]
fn a_file_named_like_an_artifact_directory_and_vice_versa_is_kept() {
    let sb = Sandbox::new();
    sb.files(&[
        "rs/Cargo.toml",
        "rs/target",
        "js/package.json",
        "js/node_modules",
        "py/__pycache__",
        "py/.pytest_cache",
        "c/CMakeLists.txt",
        "c/build",
        "c/CMakeFiles",
        "c/cmake-build-debug",
        "z/zig-out",
        "z/.zig-cache",
        "hs/dist-newstyle",
        // Directories carrying a file pattern's name.
        "d/module.pyc/mine.txt",
        "d/CMakeCache.txt/mine.txt",
        "d/a.tsbuildinfo/mine.txt",
        "mk/Makefile",
        "mk/objects.o/mine.txt",
        "d/old.swp/mine.txt",
        "d/backup~/mine.txt",
    ]);
    age(sb.h("d/old.swp"), 30 * DAY);
    age(sb.h("d/backup~"), 30 * DAY);
    sb.expect_removed_by_everything(&[]).assert_code(0);
}

#[test]
fn nothing_is_matched_inside_git_snapshots_or_container_and_app_storage() {
    let sb = Sandbox::new();
    for holder in [
        "repo/.git",
        "repo/.git/modules/sub",
        ".snapshots/42/snapshot",
        "timeshift-btrfs/snapshots/2026",
        ".local/share/containers/storage/overlay/abc/diff",
        ".local/share/docker/overlay2/abc/diff",
        ".local/share/lxc/box/rootfs",
        ".local/share/flatpak/app/org.x/files",
        ".var/app/org.x.App/data/project",
        "nested/deeper/.snapshots/1",
    ] {
        for artifact in [
            "Cargo.toml",
            "target/x",
            "package.json",
            "node_modules/x",
            "__pycache__/x.pyc",
            "stray.pyc",
            "CMakeLists.txt",
            "build/x.o",
            "CMakeCache.txt",
            "zig-out/x",
            ".venv/pyvenv.cfg",
            "old.swp",
        ] {
            sb.file(&format!("{holder}/{artifact}"));
        }
        age(sb.h(&format!("{holder}/old.swp")), 30 * DAY);
    }
    sb.expect_removed_by_everything(&[]).assert_code(0);
}

#[test]
fn artifacts_in_a_git_work_tree_go_but_the_repository_stays() {
    let sb = Sandbox::new();
    sb.files(&[
        "repo/.git/HEAD",
        "repo/.git/objects/ab/cdef",
        "repo/Cargo.toml",
        "repo/target/x",
        "repo/src/lib.rs",
    ]);
    sb.expect_removed_by_everything(&in_home(&["repo/target"]))
        .assert_code(0);
}

#[test]
fn nested_artifacts_are_removed_at_the_outermost_match_only() {
    let sb = Sandbox::new();
    sb.files(&[
        "app/package.json",
        "app/node_modules/dep/package.json",
        "app/node_modules/dep/node_modules/inner/package.json",
        "app/node_modules/dep/target/x",
        "app/node_modules/dep/Cargo.toml",
        "rs/Cargo.toml",
        "rs/target/package/inner/Cargo.toml",
        "rs/target/package/inner/target/x",
        "rs/target/__pycache__/x.pyc",
    ]);
    let run = sb.expect_removed_by_everything(&in_home(&["app/node_modules", "rs/target"]));
    run.assert_code(0);
    // One removal per tree: nothing reached in piecemeal first.
    assert_eq!(run.run_paths().len(), 2, "{}", run.all());
}

#[test]
fn awkward_directory_names_neither_hide_nor_spread_a_match() {
    let names: &[&[u8]] = &[
        b"with space",
        b" leading",
        b"trailing ",
        b"new\nline",
        b"tab\there",
        b"-rf",
        b"--no-preserve-root",
        b"-",
        b"--",
        b"\xc3\xbc\xc3\xb1\xc3\xad \xe6\x97\xa5\xe6\x9c\xac\xe8\xaa\x9e \xf0\x9f\x92\xbe",
        b"quote'single",
        b"dq\"uote",
        b"back\\slash",
        b"star*glob?[x]",
        b"$(touch pwned)",
        b"`touch pwned`",
        b";touch pwned",
        b"&& touch pwned",
        b"~",
        b"$HOME",
        b"..hidden",
        b"...",
        b"bad\xff\xfename",
        b"\x01\x02ctl\x7f",
        b"'\n[DRY] rm -rf '/",
    ];
    let sb = Sandbox::new();
    let mut gone = Vec::new();
    for name in names {
        let dir = mkdir(sb.home.join(OsStr::from_bytes(name)));
        write(dir.join("Cargo.toml"), "");
        write(dir.join("target/debug/app"), "");
        write(dir.join("keep/target/mine.txt"), "");
        write(dir.join("src/main.rs"), "");
        gone.push(PathBuf::from("home").join(OsStr::from_bytes(name)).join("target"));
    }
    sb.expect_removed_by_everything(&gone).assert_code(0);
    assert!(
        !present(sb.cwd.join("pwned")) && !present(sb.h("pwned")),
        "a name was interpreted by a shell"
    );
}

#[test]
fn awkward_file_names_are_removed_as_themselves() {
    let sb = Sandbox::new();
    let names: &[&[u8]] = &[
        b"-rf.pyc",
        b"a b.pyc",
        b"new\nline.pyc",
        b"\xff.pyc",
        b"*.pyc",
        b"..pyc",
        b"x.pyc",
    ];
    let mut gone = Vec::new();
    for name in names {
        write(sb.h("py").join(OsStr::from_bytes(name)), "");
        // The source beside it is what makes a loose .pyc regenerable.
        write(sb.h("py").join(OsStr::from_bytes(&name[..name.len() - 1])), "");
        gone.push(PathBuf::from("home/py").join(OsStr::from_bytes(name)));
    }
    sb.files(&["py/-rf", "py/a b", "py/x.py", "py/*", "py/pyc", "py/x.pyc.txt"]);
    sb.expect_removed(&["python"], &[], &gone).assert_code(0);
}

#[test]
fn longest_legal_names_and_deep_nesting_are_handled() {
    let sb = Sandbox::new();
    let long = "n".repeat(255);
    sb.file(&format!("{long}/Cargo.toml"));
    sb.file(&format!("{long}/target/{long}"));
    // ~3900 bytes of path: just under PATH_MAX once the sandbox prefix is on.
    let deep = "deepdir/".repeat(480);
    sb.file(&format!("{deep}Cargo.toml"));
    sb.file(&format!("{deep}target/x"));
    sb.file(&format!("{deep}keep/target/mine.txt"));
    sb.expect_removed(
        &["rust", "cpp", "python"],
        &[],
        &in_home(&[&format!("{long}/target"), &format!("{deep}target")]),
    )
    .assert_code(0);
}

#[test]
fn paths_beyond_path_max_do_not_derail_the_run() {
    let sb = Sandbox::new();
    sb.files(&["proj/Cargo.toml", "proj/target/x", "after/Cargo.toml", "after/target/x"]);
    // Only reachable by descending: 300 levels of a 20-byte name.
    let script = "i=0; while [ $i -lt 300 ]; do mkdir aaaaaaaaaaaaaaaaaaaa && cd aaaaaaaaaaaaaaaaaaaa || exit 1; i=$((i+1)); done; \
                  mkdir target && : > Cargo.toml && : > target/x";
    for start in ["proj/target", "middle"] {
        let dir = sb.dir(start);
        let built = std::process::Command::new("sh")
            .args(["-c", script])
            .current_dir(&dir)
            .status();
        if !built.is_ok_and(|status| status.success()) {
            eprintln!("SKIP: could not build an over-long path with sh/mkdir");
            return;
        }
    }
    let run = sb.run(["--yes", "--section", "rust", "--section", "python", "--section", "cpp"]);
    assert!(
        !present(sb.h("proj/target")),
        "target holding an over-long path survived:\n{}",
        run.stderr
    );
    assert!(!present(sb.h("after/target")));
    assert!(
        present(sb.h("middle/aaaaaaaaaaaaaaaaaaaa")),
        "the unrelated deep tree was touched"
    );
    assert!(present(sb.h("proj/Cargo.toml")) && present(sb.h("after/Cargo.toml")));
}

#[test]
fn installed_packages_keep_their_metadata_and_global_stores() {
    let sb = Sandbox::new();
    sb.files(&[
        ".local/lib/python3.12/site-packages/pkg.egg-info/PKG-INFO",
        "usr/lib/python3/dist-packages/pkg.egg-info/PKG-INFO",
        "tools/lib/node_modules/cli/package.json",
        "tools/package.json",
        ".config/yarn/global/package.json",
        ".config/yarn/global/node_modules/cli/x",
        "snap/code/current/package.json",
        "snap/code/current/node_modules/x",
        ".vscode-server/extensions/e/package.json",
        ".vscode-server/extensions/e/node_modules/x",
        ".deno/bin/deno",
        ".cargo/bin/rustup",
        ".cargo/credentials.toml",
        ".gradle/gradle.properties",
        ".bundle/config",
        ".m2/settings.xml",
        ".opam/config",
        ".pub-cache/credentials.json",
        ".npmrc",
        ".yarnrc.yml",
    ]);
    sb.expect_removed_by_everything(&[]).assert_code(0);
}

#[test]
fn pixi_home_installation_is_not_a_project_environment() {
    let sb = Sandbox::new();
    sb.files(&[
        ".pixi/bin/pixi",
        ".pixi/envs/global-tool/bin/tool",
        "proj/pixi.toml",
        "proj/.pixi/envs/default/x",
    ]);
    sb.expect_removed(&["python"], &[OsStr::new("--clean-venvs")], &in_home(&["proj/.pixi"]))
        .assert_code(0);
}

#[test]
fn only_a_real_tool_pixi_table_header_marks_a_pyproject_as_pixi() {
    let sb = Sandbox::new();
    for (dir, toml) in [
        ("exact", "[project]\nname = \"a\"\n\n[tool.pixi]\nchannels = []\n"),
        ("indented", "[project]\nname = \"b\"\n   [tool.pixi.tasks]\nx = \"y\"\n"),
        ("other-tool", "[project]\nname = \"c\"\n\n[tool.pixi-pack]\nx = 1\n"),
        ("prefixed", "[project]\nname = \"d\"\n\n[tool.pixipack]\nx = 1\n"),
        ("in-a-string", "[project]\ndescription = \"see [tool.pixi] docs\"\n"),
        ("in-a-comment", "[project]\nname = \"e\"\n# [tool.pixi]\n"),
    ] {
        write(sb.h(&format!("{dir}/pyproject.toml")), toml);
        sb.file(&format!("{dir}/.pixi/envs/default/x"));
    }
    sb.expect_removed(
        &["python"],
        &[OsStr::new("--clean-venvs")],
        &in_home(&["exact/.pixi", "indented/.pixi"]),
    )
    .assert_code(0);
}

#[test]
fn pixi_env_is_removed_only_beside_a_manifest_that_recreates_it() {
    let sb = Sandbox::new();
    write(sb.h("py/pyproject.toml"), "[project]\nname = \"x\"\n\n[tool.pixi.workspace]\nchannels = []\n");
    write(sb.h("plain-py/pyproject.toml"), "[project]\nname = \"y\"\n");
    sb.files(&[
        "py/.pixi/envs/default/x",
        "plain-py/.pixi/envs/default/x",
        "locked/pixi.lock",
        "locked/.pixi/envs/default/x",
        "bare/.pixi/envs/default/x",
        "dir-manifest/pixi.toml/not-a-file",
        "dir-manifest/.pixi/envs/default/x",
        // A manifest straight in $HOME does not turn ~/.pixi into a project.
        "pixi.toml",
        ".pixi/bin/pixi",
    ]);
    sb.expect_removed(
        &["python"],
        &[OsStr::new("--clean-venvs")],
        &in_home(&["py/.pixi", "locked/.pixi"]),
    )
    .assert_code(0);
}

#[test]
fn pixi_env_is_kept_without_clean_venvs() {
    let sb = Sandbox::new();
    sb.files(&["proj/pixi.toml", "proj/.pixi/envs/default/x", ".pixi/bin/pixi"]);
    sb.expect_removed(&["python"], &[], &[]).assert_code(0);
}

#[test]
fn a_build_component_above_the_scan_root_does_not_make_everything_build_output() {
    let sb = Sandbox::new();
    let home = mkdir(sb.root.join("build/home"));
    write(home.join("lib/libvendor.so"), "keep");
    write(home.join("sdk/prebuilt.a"), "keep");
    write(home.join("fw/blob.o"), "keep");
    let before = sb.snap();
    let run = sb.run_with_home(Some(home.as_os_str()), ["--yes", "--section", "cpp"], None);
    run.assert_code(0);
    common::assert_removed_exactly(&before, &sb.snap(), &[]);
}

#[test]
fn libraries_in_an_unmarked_build_directory_are_kept() {
    let sb = Sandbox::new();
    sb.files(&[
        "Games/SomeGame/build/libgame.so",
        "docs/build/vendor/libprecious.a",
        "fw/build/blob.o",
    ]);
    sb.expect_removed(&["cpp"], &[], &[]).assert_code(0);
}

#[test]
fn libraries_in_a_configured_build_directory_still_go() {
    let sb = Sandbox::new();
    sb.files(&[
        // Configured in place: the build system's own file inside build/.
        "ninja/build/build.ninja",
        "ninja/build/src/libfoo.so",
        "cache/build/CMakeCache.txt",
        "cache/build/libbar.a",
        // autotools: configure next to build/.
        "ac/configure",
        "ac/build/sub/obj.o",
        // A marker inside a directory that is not itself build/ does not
        // vouch for a build/ further down.
        "game/Makefile",
        "game/assets/build/libgame.so",
    ]);
    sb.expect_removed(
        &["cpp"],
        &[],
        &in_home(&[
            "ninja/build/src/libfoo.so",
            "cache/build/CMakeCache.txt",
            "cache/build/libbar.a",
            "ac/build/sub/obj.o",
        ]),
    )
    .assert_code(0);
}

#[test]
fn a_build_directory_at_or_above_root_does_not_count_but_one_below_does() {
    let sb = Sandbox::new();
    sb.files(&["work/build/Makefile", "work/build/sub/lib.so", "work/build/sub/obj.o"]);
    for root in ["work/build", "work/build/sub"] {
        let root = sb.h(root);
        sb.expect_removed(&["cpp"], &[OsStr::new("--root"), root.as_os_str(), OsStr::new("--force")], &[])
            .assert_code(0);
    }
    sb.expect_removed(&["cpp"], &[], &in_home(&["work/build/sub/lib.so", "work/build/sub/obj.o"]))
        .assert_code(0);
}

#[test]
fn bytecode_without_a_source_file_is_not_regenerable_and_is_kept() {
    let sb = Sandbox::new();
    sb.files(&[
        "Games/renpy-game/lib/python2.7/site.pyo",
        "Games/renpy-game/game/script.pyc",
        "wine/drive_c/app/_ssl.pyd",
    ]);
    sb.expect_removed(&["python"], &[], &[]).assert_code(0);
}

#[test]
fn loose_bytecode_goes_only_beside_its_own_source() {
    let sb = Sandbox::new();
    sb.files(&[
        "py2/mod.py",
        "py2/mod.pyc",
        "py2/mod.pyo",
        // Same stem, other extension or other directory: not its source.
        "py2/other.pyc",
        "py2/other.pyw",
        "py2/sub/lonely.pyc",
        "py2/lonely.py",
        // A directory named like the source does not count either.
        "py2/dirsrc.py/x",
        "py2/dirsrc.pyc",
        // Never removed, source or not.
        "py2/ext.py",
        "py2/ext.pyd",
        // __pycache__ goes whole: Python ignores it once the source is gone.
        "py3/__pycache__/gone.cpython-312.pyc",
    ]);
    sb.expect_removed(
        &["python"],
        &[],
        &in_home(&["py2/mod.pyc", "py2/mod.pyo", "py3/__pycache__"]),
    )
    .assert_code(0);
}
