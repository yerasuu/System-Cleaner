//! Scope guards and the command line: what `$HOME` and `--root` may be, when
//! the confirmation prompt is required and what it accepts, exit statuses,
//! and argument errors that must stop the run before anything is removed.

mod common;

use common::{Sandbox, assert_removed_exactly, assert_unchanged, in_home, present, symlink, write};
use std::ffi::OsStr;
use std::os::unix::fs::MetadataExt;

fn rust_project(sb: &Sandbox) {
    sb.files(&[
        "proj/Cargo.toml",
        "proj/src/main.rs",
        "proj/target/debug/app",
        ".cache/mozilla/c",
    ]);
}

#[test]
fn unset_home_is_refused_before_anything_runs() {
    let sb = Sandbox::new();
    let run = sb.run_with_home(None, ["--dry-run", "--section", "misc"], None);
    run.assert_code(1);
    assert!(run.stderr.contains("$HOME is not set"), "{}", run.all());
    assert!(run.dry_paths().is_empty(), "{}", run.all());
}

#[test]
fn empty_home_is_refused_instead_of_resolving_against_the_working_directory() {
    let sb = Sandbox::new();
    // With HOME="" every fixed path (`$HOME/.cache/mozilla`, ...) becomes
    // relative, i.e. relative to wherever the tool was started.
    write(sb.cwd.join(".cache/mozilla/c"), "x");
    let run = sb.run_with_home(Some(OsStr::new("")), ["--dry-run", "--section", "misc"], None);
    assert!(
        run.dry_paths().is_empty(),
        "removals planned relative to the cwd:\n{}",
        run.all()
    );
    assert_ne!(run.code, Some(0), "{}", run.all());
}

#[test]
fn a_home_that_does_not_exist_is_refused() {
    let sb = Sandbox::new();
    write(sb.cwd.join("ghost/.cache/mozilla/c"), "x");
    std::fs::rename(sb.cwd.join("ghost"), sb.cwd.join("ghost-later")).unwrap();
    // Unresolvable, so it stays the relative string it was given as — and
    // would start matching the moment a directory of that name appears.
    let run = sb.run_with_home(Some(OsStr::new("ghost")), ["--dry-run", "--section", "misc"], None);
    assert_ne!(run.code, Some(0), "{}", run.all());
}

#[test]
fn home_pointing_at_the_filesystem_root_is_refused() {
    let sb = Sandbox::new();
    // Dry run, and a section that does nothing with an empty PATH: this must
    // stay inert even if the guard regresses.
    let run = sb.run_with_home(Some(OsStr::new("/")), ["--dry-run", "--section", "containers"], None);
    run.assert_code(1);
    assert!(run.stderr.contains("filesystem root"), "{}", run.all());
    assert!(!run.stdout.contains("[DRY]"), "{}", run.all());
}

#[test]
fn every_spelling_of_the_filesystem_root_as_home_is_refused() {
    let sb = Sandbox::new();
    let alias = symlink("/", sb.root.join("slash"));
    for home in [
        OsStr::new("//"),
        OsStr::new("/."),
        OsStr::new("/tmp/.."),
        OsStr::new("../../../../../../../../../../../../../../.."),
        alias.as_os_str(),
    ] {
        // --yes as well: the refusal must come before the prompt logic, and
        // the run is still dry so a regression stays inert.
        let run = sb.run_with_home(Some(home), ["--dry-run", "--yes", "--section", "containers"], None);
        run.assert_code(1);
        assert!(run.stderr.contains("filesystem root"), "{home:?}: {}", run.all());
    }
}

#[test]
fn a_home_owned_by_someone_else_or_holding_other_homes_is_refused() {
    let sb = Sandbox::new();
    // Dry runs with every flag that skips a prompt: the refusal comes first
    // and no flag overrides it. /usr is root's; /home holds every user's.
    for home in ["/usr", "/home", "/etc", "/var"] {
        let run = sb.run_with_home(
            Some(OsStr::new(home)),
            ["--dry-run", "--yes", "--force", "--section", "containers"],
            None,
        );
        run.assert_code(1);
        assert!(run.stderr.contains("refusing to run"), "{home}: {}", run.all());
        assert!(!run.stdout.contains("[DRY]"), "{home}: {}", run.all());
    }
}

#[test]
fn home_refusal_rules() {
    use system_cleaner::home::refusal;
    let sb = Sandbox::new();
    let me = system_cleaner::ctx::current_uid();
    let uid = std::fs::metadata(&sb.home).unwrap().uid();
    assert_eq!(me, Some(uid));

    // The sandbox home: ours, and nobody else's home is inside it.
    let passwd = format!(
        "root:x:0:0::/root:/bin/sh\nnobody:x:65534:65534::/:/bin/false\nme:x:{uid}:{uid}::{}:/bin/sh\n\
         broken line\nrel:x:5:5::relative/home:/bin/sh\n::::::\n",
        sb.home.display()
    );
    assert_eq!(refusal(&sb.home, me, &passwd), None);
    assert_eq!(refusal(&sb.home, me, ""), None);

    // Containing another account's home, or the invoking user's own.
    let nested = sb.dir("users/other");
    let passwd = format!("{passwd}other:x:1001:1001::{}:/bin/sh\n", nested.display());
    let reason = refusal(&sb.home, me, &passwd).expect("holds another user's home");
    assert!(reason.contains("'other'"), "{reason}");
    assert_eq!(refusal(&nested, me, &passwd), None, "the home itself is fine");
    let mine = format!("me:x:{uid}:{uid}::{}:/bin/sh\n", sb.h("real/me").display());
    assert!(refusal(&sb.home, me, &mine).is_some(), "a strict ancestor of my own passwd home");

    // Ownership: unknown uid, or another owner.
    assert!(refusal(&sb.home, None, "").is_some());
    assert!(refusal(&sb.home, Some(uid.wrapping_add(1)), "").unwrap().contains("owned by uid"));

    // System dirs, even with the ownership check satisfied.
    for dir in ["/usr", "/etc", "/var", "/home"] {
        let path = std::path::Path::new(dir);
        let Ok(owner) = std::fs::metadata(path).map(|m| m.uid()) else { continue };
        let reason = refusal(&path.canonicalize().unwrap(), Some(owner), "").expect(dir);
        assert!(reason.contains("system directory"), "{dir}: {reason}");
    }
}

#[test]
fn relative_home_is_resolved_and_never_used_relative_to_the_cwd() {
    let sb = Sandbox::new();
    rust_project(&sb);
    write(sb.cwd.join(".cache/mozilla/c"), "x");
    let before = sb.snap();

    let dry = sb.run_with_home(Some(OsStr::new("../home")), ["--dry-run", "--section", "misc"], None);
    dry.assert_code(0);
    assert_eq!(dry.dry_paths(), [sb.h(".cache/mozilla")]);

    let live = sb.run_with_home(Some(OsStr::new("../home")), ["--yes", "--section", "misc"], None);
    live.assert_code(0);
    assert_removed_exactly(&before, &sb.snap(), &in_home(&[".cache/mozilla"]));
}

#[test]
fn symlinked_home_is_canonical_and_not_treated_as_a_widened_root() {
    let sb = Sandbox::new();
    rust_project(&sb);
    let alias = symlink(&sb.home, sb.root.join("home-alias"));
    let before = sb.snap();

    let dry = sb.run_with_home(Some(alias.as_os_str()), ["--dry-run", "--section", "rust"], None);
    dry.assert_code(0);
    assert!(!dry.stdout.contains("Scan root:"), "{}", dry.all());
    assert_eq!(dry.dry_paths(), [sb.h("proj/target")]);

    // `--root` given through the alias, or with `..` in it, is still $HOME.
    for root in [alias.clone(), sb.h("proj/..")] {
        let dry = sb.run(argv!["--dry-run", "--section", "rust", "--root", root]);
        assert!(!dry.stdout.contains("Scan root:"), "{}", dry.all());
    }

    let live = sb.run_with_home(Some(alias.as_os_str()), ["--yes", "--section", "rust"], None);
    live.assert_code(0);
    assert_removed_exactly(&before, &sb.snap(), &in_home(&["proj/target"]));
    assert!(present(&alias), "the alias itself must survive");
}

#[test]
fn root_other_than_home_needs_force_and_yes_alone_only_gets_the_prompt() {
    let sb = Sandbox::new();
    rust_project(&sb);
    write(sb.outside.join("oproj/Cargo.toml"), "");
    write(sb.outside.join("oproj/target/x"), "");
    let before = sb.snap();

    // Wider, sideways and narrower are all "not exactly $HOME".
    for root in [sb.root.clone(), sb.outside.clone(), sb.h("proj")] {
        let run = sb.run(argv!["--yes", "--section", "rust", "--root", root]);
        run.assert_code(3);
        assert!(run.stdout.contains("Type 'yes' to continue"), "{}", run.all());
        assert!(run.stdout.contains("Aborted."), "{}", run.all());
        assert_unchanged(&before, &sb.snap());
    }

    let run = sb.run(argv!["--force", "--section", "rust", "--root", sb.outside]);
    run.assert_code(0);
    assert!(!run.stdout.contains("Type 'yes'"), "{}", run.all());
    // The registry cache is a fixed path: it stays tied to $HOME.
    assert_removed_exactly(&before, &sb.snap(), &[std::path::PathBuf::from("outside/oproj/target")]);
}

#[test]
fn widened_root_can_still_be_confirmed_by_typing_yes() {
    let sb = Sandbox::new();
    write(sb.outside.join("oproj/Cargo.toml"), "");
    write(sb.outside.join("oproj/target/x"), "");
    let before = sb.snap();
    let run = sb.run_stdin(argv!["--section", "rust", "--root", sb.outside], Some(b"yes\n"));
    run.assert_code(0);
    assert!(
        run.stdout.contains("(--root)"),
        "the prompt must name the widened root:\n{}",
        run.all()
    );
    assert_removed_exactly(&before, &sb.snap(), &[std::path::PathBuf::from("outside/oproj/target")]);
}

#[test]
fn root_must_be_an_existing_directory() {
    let sb = Sandbox::new();
    rust_project(&sb);
    let file = sb.file("plain.txt");
    let dangling = symlink(sb.h("nowhere"), sb.h("dangling"));
    let looped = symlink(sb.h("loop"), sb.h("loop"));
    let before = sb.snap();
    for root in [file, dangling, looped, sb.h("missing")] {
        let run = sb.run(argv!["--yes", "--force", "--section", "rust", "--root", root]);
        run.assert_code(2);
        assert!(run.stderr.contains("is not a directory"), "{}", run.all());
        assert_unchanged(&before, &sb.snap());
    }
}

#[test]
fn only_an_exact_yes_on_the_first_line_confirms() {
    let sb = Sandbox::new();
    rust_project(&sb);
    let before = sb.snap();
    let huge = vec![b'y'; 1 << 20];
    let refusals: &[&[u8]] = &[
        b"",
        b"\n",
        b"no\n",
        b"y\n",
        b"Y\n",
        b"YES\n",
        b"Yes\n",
        b"yess\n",
        b"yes please\n",
        b"yes yes\n",
        b"'yes'\n",
        b"no\nyes\n",
        b"\nyes\n",
        b"yes\0\n",
        b"\xff\xfeyes\n",
        b"\xc3\x28\n",
        &huge,
    ];
    for input in refusals {
        let run = sb.run_stdin(["--section", "rust"], Some(input));
        assert_eq!(
            run.code,
            Some(3),
            "input {:?} was accepted\n{}",
            String::from_utf8_lossy(&input[..input.len().min(40)]),
            run.all()
        );
        assert!(run.stdout.contains("Aborted."), "{}", run.all());
        assert!(run.run_paths().is_empty(), "{}", run.all());
        assert_unchanged(&before, &sb.snap());
    }
}

#[test]
fn closed_stdin_aborts_with_status_3() {
    let sb = Sandbox::new();
    rust_project(&sb);
    let before = sb.snap();
    let run = sb.run(["--section", "rust"]);
    run.assert_code(3);
    assert_unchanged(&before, &sb.snap());
}

#[test]
fn yes_typed_at_the_prompt_runs_with_or_without_surrounding_whitespace() {
    for input in [&b"yes\n"[..], b"yes", b"  yes \t\r\n", b"yes\nno\n"] {
        let sb = Sandbox::new();
        rust_project(&sb);
        let before = sb.snap();
        let run = sb.run_stdin(["--section", "rust"], Some(input));
        run.assert_code(0);
        assert!(
            run.stdout.contains("PERMANENTLY"),
            "the prompt must say what it is about to do:\n{}",
            run.all()
        );
        assert_removed_exactly(&before, &sb.snap(), &in_home(&["proj/target"]));
    }
}

#[test]
fn force_alone_does_not_skip_the_prompt_for_a_plain_home_run() {
    let sb = Sandbox::new();
    rust_project(&sb);
    let before = sb.snap();
    let run = sb.run(["--force", "--section", "rust"]);
    run.assert_code(3);
    assert_unchanged(&before, &sb.snap());
}

#[test]
fn argument_errors_exit_2_and_remove_nothing() {
    let sb = Sandbox::new();
    rust_project(&sb);
    let before = sb.snap();
    let cases: &[&[&str]] = &[
        &["--yes", "--section", "rust", "--no-such-flag"],
        &["--yes", "--section", "rust", "stray-positional"],
        &["--yes", "--section", "rust", "--section"],
        &["--yes", "--section", "rust", "--root"],
        &["--yes", "--section", "rust", "--exclude"],
        &["--yes", "--yes", "--section", "rust"],
        &["--yes", "--section", "rust", "--root", ".", "--root", "."],
        &["--yes", "--section", "rust", "--section", "rustt"],
        &["--yes", "--section", "Rust"],
        &["--yes", "--section", "rust,node"],
        &["--yes", "--section", " rust"],
        &["--yes", "--section", ""],
        &["--yes", "--section", "rust", "--exclude", ""],
        &["--yes", "--force", "--section", "rust", "--root", ""],
        &["--yes", "--section", "rust", "--exclude", "does/not/exist"],
        &[
            "--yes",
            "--section",
            "rust",
            "--exclude",
            "../home/proj",
            "--exclude",
            "../home/typo",
        ],
        &["--yes", "--section", "rust", "--dry-run=false"],
        &["--yes=true", "--section", "rust"],
        &["-x", "--section", "rust"],
    ];
    for args in cases {
        let run = sb.run(*args);
        assert_eq!(run.code, Some(2), "{args:?}\n{}", run.all());
        assert!(run.run_paths().is_empty(), "{args:?}\n{}", run.all());
        assert_unchanged(&before, &sb.snap());
    }
}

#[test]
fn a_dangling_exclude_is_an_error_not_a_silent_no_op() {
    let sb = Sandbox::new();
    rust_project(&sb);
    let dangling = symlink(sb.h("gone"), sb.h("keep-link"));
    let before = sb.snap();
    let run = sb.run(argv!["--yes", "--section", "rust", "--exclude", dangling]);
    run.assert_code(2);
    assert!(run.stderr.contains("--exclude"), "{}", run.all());
    assert_unchanged(&before, &sb.snap());
}

#[test]
fn exit_status_is_0_on_success_and_1_when_a_step_fails() {
    let sb = Sandbox::new();
    rust_project(&sb);
    sb.run(["--yes", "--section", "rust"]).assert_code(0);

    sb.tool_with("go", 7, "");
    let run = sb.run(["--yes", "--section", "go"]);
    run.assert_code(1);
    assert!(run.stderr.contains("[WARN] command exited"), "{}", run.all());
    assert!(run.stdout.contains("Failed: 3 step(s)"), "{}", run.all());
    assert!(run.stderr.contains("3 step(s) failed"), "{}", run.all());
}

#[test]
fn listed_sections_match_the_registry_and_each_id_is_accepted() {
    let sb = Sandbox::new();
    let listed = sb.run(["--list-sections"]);
    listed.assert_code(0);
    let registry = system_cleaner::sections::all();
    let lines: Vec<&str> = listed.stdout.lines().collect();
    assert_eq!(lines.len(), registry.len());

    let mut seen = std::collections::BTreeSet::new();
    for (index, (line, section)) in lines.iter().zip(&registry).enumerate() {
        let (id, title) = line.split_once(char::is_whitespace).unwrap();
        assert_eq!(id, section.id);
        assert_eq!(title.trim(), section.title);
        assert!(seen.insert(id), "duplicate section id {id}");
        assert!(
            id.chars().all(|c| c.is_ascii_lowercase()),
            "id '{id}' would be awkward to type"
        );
        assert!(
            section.title.starts_with(&format!("{}. ", index + 1)),
            "title out of sequence: {}",
            section.title
        );

        let run = sb.run(["--dry-run", "--section", id]);
        run.assert_code(0);
        assert!(run.stdout.contains(section.title), "{}", run.all());
        let headers = registry.iter().filter(|other| run.stdout.contains(other.title)).count();
        assert_eq!(headers, 1, "--section {id} ran other sections too:\n{}", run.all());
    }
}

#[test]
fn list_sections_is_inert_whatever_else_is_on_the_command_line() {
    let sb = Sandbox::new();
    rust_project(&sb);
    let before = sb.snap();
    let plain = sb.run(["--list-sections"]).stdout;
    for args in [
        vec!["--list-sections", "--yes"],
        vec![
            "--yes",
            "--force",
            "--clean-venvs",
            "--prune-volumes",
            "--list-sections",
        ],
        vec!["--list-sections", "--section", "rustt"],
        vec!["--list-sections", "--exclude", "missing"],
    ] {
        let run = sb.run(args);
        run.assert_code(0);
        assert_eq!(run.stdout, plain);
        assert_unchanged(&before, &sb.snap());
    }
    let no_home = sb.run_with_home(None, ["--list-sections"], None);
    no_home.assert_code(0);
    assert_eq!(no_home.stdout, plain);
    assert!(sb.calls().is_empty());
}

#[test]
fn help_and_version_exit_cleanly_without_running() {
    let sb = Sandbox::new();
    rust_project(&sb);
    let before = sb.snap();
    let help = sb.run(["--help"]);
    help.assert_code(0);
    for flag in [
        "--dry-run",
        "--yes",
        "--root",
        "--exclude",
        "--force",
        "--section",
        "--prune-volumes",
    ] {
        assert!(help.stdout.contains(flag), "--help does not document {flag}");
    }
    let version = sb.run(["--version"]);
    version.assert_code(0);
    assert_eq!(
        version.stdout.trim(),
        format!("system-cleaner {}", env!("CARGO_PKG_VERSION"))
    );
    assert_unchanged(&before, &sb.snap());
}

#[test]
fn repeating_a_section_runs_it_once() {
    let sb = Sandbox::new();
    sb.tool("go");
    let run = sb.run(["--yes", "--section", "go", "--section", "zig", "--section", "go"]);
    run.assert_code(0);
    assert_eq!(run.stdout.matches("5. Go").count(), 1, "{}", run.all());
    assert_eq!(sb.calls().len(), 3, "{:?}", sb.calls());
}

#[test]
fn output_is_stable_between_two_identical_dry_runs() {
    let sb = Sandbox::new();
    rust_project(&sb);
    sb.files(&[
        "a/Cargo.toml",
        "a/target/x",
        "b/Cargo.toml",
        "b/target/x",
        "c/package.json",
        "c/node_modules/x",
    ]);
    let strip = |out: String| {
        out.lines()
            .filter(|l| !l.starts_with("Date: "))
            .collect::<Vec<_>>()
            .join("\n")
    };
    let args = [
        "--dry-run",
        "--section",
        "rust",
        "--section",
        "node",
        "--section",
        "misc",
    ];
    let first = sb.run(args);
    let second = sb.run(args);
    assert_eq!(strip(first.stdout), strip(second.stdout));
    assert_eq!(first.stderr, second.stderr);
}

#[test]
fn summary_reports_protected_and_failed_counts() {
    let sb = Sandbox::new();
    rust_project(&sb);
    let run = sb.run(argv!["--yes", "--section", "rust", "--exclude", sb.h("proj")]);
    run.assert_code(0);
    assert!(
        run.stdout
            .contains(&format!("Protected: {} (--exclude)", sb.h("proj").display())),
        "{}",
        run.all()
    );
    assert!(
        run.stdout.contains("Protected: 1 path(s) left alone by --exclude"),
        "{}",
        run.all()
    );
    assert!(present(sb.h("proj/target/debug/app")));
}

#[test]
fn the_uid_the_ownership_guard_uses_is_the_one_that_owns_our_files() {
    let sb = Sandbox::new();
    let file = sb.file("mine.txt");
    let owner = std::fs::metadata(&file).unwrap().uid();
    assert_eq!(system_cleaner::ctx::current_uid(), Some(owner));
    assert!(system_cleaner::ctx::owned_by_us(&file));
    assert!(
        !system_cleaner::ctx::owned_by_us(&sb.h("missing")),
        "a missing path must not count as ours"
    );
    if common::running_as_root() {
        common::report_skip(concat!(file!(), ":", line!()), "the foreign-owner part: root owns /");
    } else {
        assert!(!system_cleaner::ctx::owned_by_us(std::path::Path::new("/")));
    }
}

#[test]
fn the_sandbox_guard_reads_a_dash_n_value_as_a_value_not_a_dry_run() {
    use common::parse_argv;
    let os = |args: &[&str]| args.iter().map(std::ffi::OsString::from).collect::<Vec<_>>();
    for live in [
        &["--yes", "--exclude", "-n"][..],
        &["--root", "-n", "--yes"],
        &["--section", "-n"],
        &["--exclude=-n"],
        &["--", "-n"],
        &["--yes"],
    ] {
        assert!(!parse_argv(&os(live)).dry_run, "{live:?} read as a dry run");
    }
    for dry in [&["-n"][..], &["-yn"], &["--exclude", "x", "--dry-run"], &["--section", "rust", "-n"]] {
        assert!(parse_argv(&os(dry)).dry_run, "{dry:?} not read as a dry run");
    }
    let parsed = parse_argv(&os(&[
        "--section", "-n", "--section=go", "--root", "a", "--root=b", "--exclude", "--root",
    ]));
    assert_eq!(parsed.sections, ["-n", "go"]);
    assert_eq!(parsed.roots, ["a", "b"]);
}

#[test]
#[should_panic(expected = "SAFETY: live --root outside the sandbox")]
fn an_exclude_named_dash_n_does_not_exempt_a_live_run_from_the_guard() {
    let sb = Sandbox::new();
    // Stopped by the guard before anything is spawned.
    let _ = sb.run(["--yes", "--exclude", "-n", "--root", "/", "--section", "rust"]);
}
