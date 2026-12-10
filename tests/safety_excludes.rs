//! `--exclude` is the one promise a user makes the tool keep by name: the
//! path survives however it was spelled and whichever section would have
//! reached it.

mod common;

use common::{DAY, Sandbox, age, count, ctx, in_home, present, symlink, write};
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

fn two_projects(sb: &Sandbox) {
    sb.files(&[
        "proj/Cargo.toml",
        "proj/target/debug/app",
        "proj/target/keep.txt",
        "proj2/Cargo.toml",
        "proj2/target/x",
        ".cargo/registry/cache/c",
    ]);
}

/// Runs the rust section with the given `--exclude` values and expects
/// `proj/target` to survive while its unprotected neighbours go.
fn expect_proj_protected(sb: &Sandbox, excludes: &[OsString]) {
    let mut flags: Vec<&OsStr> = Vec::new();
    for exclude in excludes {
        flags.extend([OsStr::new("--exclude"), exclude.as_os_str()]);
    }
    let run = sb.expect_removed(&["rust"], &flags, &in_home(&["proj2/target", ".cargo/registry/cache"]));
    run.assert_code(0);
    assert!(run.stdout.contains("left alone by --exclude"), "{}", run.all());
    assert!(
        !run.dry_paths()
            .iter()
            .chain(&run.run_paths())
            .any(|p| p.starts_with(sb.h("proj"))),
        "{}",
        run.all()
    );
}

#[test]
fn exclude_at_above_and_below_the_artifact_all_protect_it() {
    for rel in [
        "proj/target",
        "proj",
        "proj/target/keep.txt",
        "proj/target/debug",
        "proj/target/debug/app",
    ] {
        let sb = Sandbox::new();
        two_projects(&sb);
        expect_proj_protected(&sb, &[sb.h(rel).into_os_string()]);
    }
}

#[test]
fn exclude_spelled_with_slashes_dots_and_relative_parts_still_protects() {
    for spelling in [
        "{home}/proj/",
        "{home}/proj/.",
        "{home}/proj/./target/",
        "{home}/proj/target/..",
        "{home}//proj///target",
        "{home}/proj2/../proj/target/debug/..",
        "../home/proj",
        "./../home/proj/target/keep.txt",
        "../cwd/../home/proj/",
    ] {
        let sb = Sandbox::new();
        two_projects(&sb);
        expect_proj_protected(&sb, &[spelling.replace("{home}", sb.home.to_str().unwrap()).into()]);
    }
}

#[test]
fn exclude_given_through_a_symlink_protects_the_real_path() {
    let sb = Sandbox::new();
    two_projects(&sb);
    let alias = symlink(sb.h("proj"), sb.outside.join("alias"));
    expect_proj_protected(&sb, &[alias.into_os_string()]);

    let sb = Sandbox::new();
    two_projects(&sb);
    let alias = symlink("proj/target", sb.h("alias-in-home"));
    expect_proj_protected(&sb, &[alias.into_os_string()]);
}

#[test]
fn exclude_does_not_leak_onto_a_sibling_sharing_its_name_prefix() {
    let sb = Sandbox::new();
    sb.files(&[
        "proj/Cargo.toml",
        "proj/target/x",
        "proj-old/Cargo.toml",
        "proj-old/target/x",
        "pro/Cargo.toml",
        "pro/target/x",
    ]);
    sb.expect_removed(
        &["rust"],
        &[OsStr::new("--exclude"), sb.h("proj").as_os_str()],
        &in_home(&["proj-old/target", "pro/target"]),
    )
    .assert_code(0);
}

#[test]
fn excluding_home_or_the_filesystem_root_protects_everything() {
    for exclude in ["{home}", "/", "{home}/..", "."] {
        let sb = Sandbox::new();
        two_projects(&sb);
        sb.files(&[
            ".cache/mozilla/c",
            "app/package.json",
            "app/node_modules/x",
            "py/__pycache__/x.pyc",
        ]);
        let exclude = exclude.replace("{home}", sb.home.to_str().unwrap());
        // "." is the working directory, which holds nothing: only the two
        // spellings of an ancestor may protect.
        let gone = if exclude == "." {
            in_home(&[
                "proj/target",
                "proj2/target",
                ".cargo/registry/cache",
                ".cache/mozilla",
                "app/node_modules",
                "py/__pycache__",
            ])
        } else {
            vec![]
        };
        sb.expect_removed(
            common::LIVE_SECTIONS,
            &[OsStr::new("--exclude"), OsStr::new(&exclude)],
            &gone,
        )
        .assert_code(0);
    }
}

#[test]
fn several_excludes_each_hold_and_repeats_are_harmless() {
    let sb = Sandbox::new();
    two_projects(&sb);
    sb.files(&[
        "app/package.json",
        "app/node_modules/x",
        "app/tsconfig.tsbuildinfo",
        "py/__pycache__/x.pyc",
        "py/stray.pyc",
    ]);
    let (target, info, pyc) = (
        sb.h("proj/target"),
        sb.h("app/tsconfig.tsbuildinfo"),
        sb.h("py/stray.pyc"),
    );
    let flags: Vec<&OsStr> = [&target, &info, &pyc, &target, &info]
        .into_iter()
        .flat_map(|path| [OsStr::new("--exclude"), path.as_os_str()])
        .collect();
    sb.expect_removed(
        &["rust", "node", "python"],
        &flags,
        &in_home(&[
            "proj2/target",
            ".cargo/registry/cache",
            "app/node_modules",
            "py/__pycache__",
        ]),
    )
    .assert_code(0);
}

#[test]
fn exclude_holds_in_every_section_that_removes_by_fixed_path() {
    let sb = Sandbox::new();
    sb.files(&[
        ".cache/mozilla/c",
        ".cache/chromium/c",
        ".config/discord/GPUCache/g",
        ".config/discord/Cache/c",
        ".var/app/org.x.App/cache/shaders/s",
        ".var/app/org.y.App/cache/shaders/s",
        ".local/share/Steam/logs/old.txt",
        ".local/share/Steam/appcache/httpcache/h",
        ".vscode/extensions/old.ext-1.0.0/package.json",
        ".cache/JetBrains/Idea/c",
        ".gradle/caches/c",
        ".npm/_cacache/c",
        ".cache/go-build/c",
        ".cache/zig/c",
        ".cache/nix/c",
    ]);
    write(sb.h(".vscode/extensions/.obsolete"), r#"{"old.ext-1.0.0":true}"#);
    age(sb.h(".local/share/Steam/logs/old.txt"), 8 * DAY);
    let keep = [
        ".cache/mozilla",
        ".config/discord",
        ".var/app/org.x.App",
        ".local/share/Steam/logs/old.txt",
        ".vscode/extensions/old.ext-1.0.0/package.json",
        ".cache/JetBrains",
        ".gradle",
        ".npm/_cacache/c",
        ".cache/go-build",
    ];
    let paths: Vec<PathBuf> = keep.iter().map(|rel| sb.h(rel)).collect();
    let flags: Vec<&OsStr> = paths
        .iter()
        .flat_map(|path| [OsStr::new("--exclude"), path.as_os_str()])
        .collect();
    sb.expect_removed(
        common::LIVE_SECTIONS,
        &flags,
        &in_home(&[
            ".cache/chromium",
            ".var/app/org.y.App/cache/shaders",
            ".local/share/Steam/appcache/httpcache",
            ".cache/zig",
            ".cache/nix",
        ]),
    )
    .assert_code(0);
}

#[test]
fn exclude_inside_a_relocated_cache_holds_whichever_side_names_it() {
    // ~/.cache is a link to another disk. The removal path is spelled
    // through the link, the canonical exclude through the disk.
    for spelling in [
        "{home}/.cache/mozilla",
        "{outside}/disk/cache/mozilla",
        "{home}/.cache",
        "{outside}/disk",
    ] {
        let sb = Sandbox::new();
        write(sb.outside.join("disk/cache/mozilla/places.sqlite"), "keep");
        write(sb.outside.join("disk/cache/nix/c"), "keep");
        symlink(sb.outside.join("disk/cache"), sb.h(".cache"));
        let exclude = spelling
            .replace("{home}", sb.home.to_str().unwrap())
            .replace("{outside}", sb.outside.to_str().unwrap());
        let gone = if spelling.ends_with("mozilla") {
            vec![PathBuf::from("outside/disk/cache/nix")]
        } else {
            vec![]
        };
        let run = sb.expect_removed(
            &["misc", "nix"],
            &[OsStr::new("--exclude"), OsStr::new(&exclude)],
            &gone,
        );
        run.assert_code(0);
    }
}

#[test]
fn excluded_object_file_survives_the_per_file_passes() {
    let sb = Sandbox::new();
    sb.files(&["c/CMakeLists.txt", "c/build/keep.o", "c/build/other.o", "c/build/lib.a"]);
    let keep = sb.h("c/build/keep.o");
    // The directory holding the protected file stays; what else is in it is
    // still generated output and goes one file at a time.
    sb.expect_removed(
        &["cpp"],
        &[OsStr::new("--exclude"), keep.as_os_str()],
        &in_home(&["c/build/other.o", "c/build/lib.a"]),
    )
    .assert_code(0);
}

#[test]
fn excluded_paths_are_not_announced_by_a_dry_run() {
    let sb = Sandbox::new();
    two_projects(&sb);
    let run = sb.run(argv!["--dry-run", "--section", "rust", "--exclude", sb.h("proj")]);
    run.assert_code(0);
    assert_eq!(run.dry_paths(), [sb.h("proj2/target"), sb.h(".cargo/registry/cache")]);
    assert!(
        run.stdout.contains("Protected: 1 path(s) left alone by --exclude"),
        "{}",
        run.all()
    );
}

#[test]
fn exclude_with_odd_bytes_in_its_name_still_protects() {
    use std::os::unix::ffi::OsStrExt;
    for name in [
        &b"-keep"[..],
        b"two words",
        b"new\nline",
        b"caf\xc3\xa9",
        b"bad\xff\xfebytes",
        b"'quoted'",
    ] {
        let sb = Sandbox::new();
        let dir = sb.home.join(OsStr::from_bytes(name));
        write(dir.join("Cargo.toml"), "");
        write(dir.join("target/x"), "");
        sb.files(&["plain/Cargo.toml", "plain/target/x"]);
        sb.expect_removed(
            &["rust"],
            &[OsStr::new("--exclude"), dir.as_os_str()],
            &in_home(&["plain/target"]),
        )
        .assert_code(0);
    }
}

#[test]
fn excluded_cache_is_not_handed_to_the_tool_that_owns_it() {
    let sb = Sandbox::new();
    sb.tools(&["npm", "go"]);
    sb.files(&[".npm/_cacache/c", "go/pkg/mod/m"]);
    let (npm, go) = (sb.h(".npm"), sb.h("go"));
    let run = sb.run(argv![
        "--yes",
        "--section",
        "node",
        "--section",
        "go",
        "--exclude",
        npm,
        "--exclude",
        go
    ]);
    run.assert_code(0);
    // Only the read-only location queries an exclude brings along.
    assert_eq!(
        sb.calls(),
        ["npm config get cache", "go env GOCACHE GOMODCACHE"],
        "tools were run over excluded caches"
    );
}

#[test]
fn an_exclude_below_or_above_a_tool_cache_skips_the_tool_and_says_so() {
    let sb = Sandbox::new();
    sb.tools(&["npm", "go", "pip", "uv", "podman", "docker"]);
    sb.files(&[
        ".npm/_cacache/index/keep",
        "go/pkg/mod/cache/keep",
        ".cache/pip/http/x",
        ".local/share/containers/storage/keep",
    ]);
    // Below the npm cache, below the module cache, and above the pip and
    // uv caches (~/.cache holds both); podman's storage exactly.
    let excludes = [
        sb.h(".npm/_cacache/index"),
        sb.h("go/pkg/mod/cache"),
        sb.h(".cache"),
        sb.h(".local/share/containers"),
    ];
    let mut args = argv!["--yes"];
    for section in ["node", "go", "python", "containers"] {
        args.extend(argv!["--section", section]);
    }
    for exclude in &excludes {
        args.extend(argv!["--exclude", exclude]);
    }
    let run = sb.run(&args);
    run.assert_code(0);
    // go's build cache lives under the excluded ~/.cache as well, so every
    // go command is skipped; docker's storage is not excluded and it runs.
    assert_eq!(
        sb.calls(),
        [
            "npm config get cache",
            "go env GOCACHE GOMODCACHE",
            "pip cache dir",
            "docker info -f {{.DockerRootDir}}",
            "docker system prune -af",
            "docker builder prune -af",
            "podman info --format {{.Store.GraphRoot}}",
        ],
        "{}",
        run.all()
    );
    for skipped in [
        "npm cache clean --force",
        "go clean -cache",
        "go clean -modcache",
        "go clean -testcache",
        "pip cache purge",
        "uv cache clean",
        "podman system prune -af",
        "podman builder prune -af",
    ] {
        assert!(
            run.stdout.contains(&format!("— {skipped}\n")) && run.stdout.contains("[SKIP] --exclude covers"),
            "no [SKIP] for {skipped}:\n{}",
            run.all()
        );
    }
}

#[test]
fn a_skipped_tool_is_announced_in_the_dry_run_and_never_as_dry() {
    let sb = Sandbox::new();
    sb.tool("npm");
    sb.files(&[".npm/_cacache/c"]);
    let npm = sb.h(".npm");
    let run = sb.run(argv!["--dry-run", "--section", "node", "--exclude", npm]);
    run.assert_code(0);
    assert!(!run.stdout.contains("[DRY] npm"), "{}", run.all());
    assert!(
        run.stdout.contains(&format!("[SKIP] --exclude covers '{}' — npm cache clean --force", sb.h(".npm/_cacache").display())),
        "{}",
        run.all()
    );
    assert_eq!(sb.calls(), ["npm config get cache"]);
}

#[test]
fn an_unrelated_exclude_does_not_stop_a_tool_from_cleaning_its_cache() {
    let sb = Sandbox::new();
    sb.tools(&["npm", "go"]);
    sb.files(&["proj/keep", ".npm/_logs/l"]);
    let (proj, logs) = (sb.h("proj"), sb.h(".npm/_logs"));
    let run = sb.run(argv![
        "--yes", "--section", "node", "--section", "go", "--exclude", proj, "--exclude", logs
    ]);
    run.assert_code(0);
    assert_eq!(
        sb.calls(),
        [
            "npm config get cache",
            "npm cache clean --force",
            "go env GOCACHE GOMODCACHE",
            "go clean -cache",
            "go clean -modcache",
            "go clean -testcache"
        ]
    );
    assert!(present(sb.h(".npm/_logs/l")));
}

#[test]
fn run_cmd_on_counts_a_skipped_command_as_protected_and_runs_the_rest() {
    let sb = Sandbox::new();
    let recorder = sb.tool("recorder");
    let recorder = recorder.to_str().unwrap();
    let mut c = ctx(&sb.home, false);
    c.excludes = vec![sb.h("cache/keep")];
    c.run_cmd_on(recorder, &["one"], &[sb.h("cache")]);
    c.run_cmd_on(recorder, &["two"], &[sb.h("other"), sb.h("cache/keep/deeper")]);
    c.run_cmd_on(recorder, &["three"], &[sb.h("other")]);
    c.run_cmd_on(recorder, &["four"], &[]);
    assert_eq!(sb.calls(), ["recorder three", "recorder four"]);
    assert_eq!(count(&c.protected), 2);
    assert_eq!(count(&c.failures), 0);
}

#[test]
fn is_protected_covers_the_path_its_ancestors_and_its_descendants_only() {
    let sb = Sandbox::new();
    let mut c = ctx(&sb.home, true);
    c.excludes = vec![sb.h("a/b")];
    for protected in ["a/b", "a/b/c", "a/b/c/d.txt", "a", ""] {
        assert!(c.is_protected(&sb.h(protected)), "{protected} should be protected");
    }
    assert!(c.is_protected(Path::new("/")), "an ancestor of an exclude is protected");
    for free in ["a/bb", "a/b2/c", "a/c", "b", "a.b", "ab"] {
        assert!(!c.is_protected(&sb.h(free)), "{free} should not be protected");
    }
    c.excludes.clear();
    assert!(!c.is_protected(&sb.h("a/b")), "no excludes, nothing protected");
}

#[test]
fn excluded_paths_survive_the_temp_sweep_and_keep_their_directories() {
    let sb = Sandbox::new();
    let tmp = sb.dir("tmp");
    for rel in ["tmp/keep/deep/old.dat", "tmp/gone/deep/old.dat", "tmp/old.txt"] {
        age(sb.file(rel), 30 * DAY);
    }
    for rel in ["tmp/keep/deep", "tmp/keep", "tmp/gone/deep", "tmp/gone"] {
        age(sb.h(rel), 30 * DAY);
    }
    let mut c = ctx(&sb.home, false);
    c.excludes = vec![sb.h("tmp/keep/deep/old.dat")];
    system_cleaner::sections::system::clean_old_temp_files(&c, &tmp);

    assert!(present(sb.h("tmp/keep/deep/old.dat")));
    assert!(!present(sb.h("tmp/gone")) && !present(sb.h("tmp/old.txt")));
    assert!(count(&c.protected) >= 1);
    assert_eq!(count(&c.failures), 0);
}

#[test]
fn batched_command_never_receives_a_protected_path() {
    let sb = Sandbox::new();
    let recorder = sb.tool("recorder");
    let mut c = ctx(&sb.home, false);
    c.excludes = vec![sb.h("logs/keep")];
    let paths: Vec<String> = ["logs/a.gz", "logs/keep/b.gz", "logs/keep", "logs", "other/c.gz"]
        .iter()
        .map(|rel| sb.h(rel).to_string_lossy().into_owned())
        .collect();
    c.run_cmd_batched(recorder.to_str().unwrap(), &["rm", "-f"], &paths);
    assert_eq!(sb.calls(), [format!("recorder rm -f {} {}", paths[0], paths[4])]);
    assert_eq!(count(&c.protected), 3);
}
