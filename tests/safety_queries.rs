//! A tool clearing its own cache is skipped when an `--exclude` touches any
//! place it keeps data. Some of those places are only known to the tool
//! itself (a config file, a version manager): it is asked, read-only, and
//! only when there is an exclude to honour.

mod common;

use common::Sandbox;
use std::ffi::OsStr;
use std::path::Path;
use std::time::{Duration, Instant};

/// section, tool, the query it answers, the clean command it must not run.
const QUERIED: &[(&str, &str, &str, &str)] = &[
    ("other", "gem", "env gempath", "gem cleanup"),
    ("node", "npm", "config get cache", "npm cache clean --force"),
    ("node", "yarn", "config get cacheFolder", "yarn cache clean"),
    ("node", "yarn", "cache dir", "yarn cache clean"),
    ("node", "pnpm", "store path", "pnpm store prune"),
    ("go", "go", "env GOCACHE GOMODCACHE", "go clean -modcache"),
    ("python", "pip", "cache dir", "pip cache purge"),
    ("containers", "docker", "info -f {{.DockerRootDir}}", "docker system prune -af"),
    ("containers", "podman", "info --format {{.Store.GraphRoot}}", "podman system prune -af"),
];

/// A fake `tool` that prints `answer` for exactly `query` and nothing,
/// successfully, for anything else.
fn answering(sb: &Sandbox, tool: &str, query: &str, answer: &str) {
    let quote = |s: &str| s.replace('\'', r"'\''");
    sb.tool_script(
        tool,
        &format!(
            "if [ \"$*\" = '{}' ]; then printf '%s\\n' '{}'; fi",
            quote(query),
            quote(answer)
        ),
    );
}

fn dry(sb: &Sandbox, section: &str, exclude: &Path) -> common::Run {
    let run = sb.run([
        OsStr::new("--dry-run"),
        OsStr::new("--section"),
        OsStr::new(section),
        OsStr::new("--exclude"),
        exclude.as_os_str(),
    ]);
    run.assert_code(0);
    run
}

#[test]
fn a_location_only_the_tool_reports_is_honoured_by_its_clean_command() {
    for (section, tool, query, clean) in QUERIED {
        let sb = Sandbox::new();
        let data = common::mkdir(sb.outside.join(format!("{tool}-data")));
        let keep = common::mkdir(data.join("keep"));
        // The answer the way tools print it: a list, the relevant entry
        // second, noise around it.
        let answer = format!("/nowhere/first\n{}:/nowhere/second\nnot a path", data.display());
        answering(&sb, tool, query, &answer);
        let run = dry(&sb, section, &keep);
        assert!(!run.stdout.contains(&format!("[DRY] {clean}")), "{tool} {query}\n{}", run.all());
        assert!(
            run.stdout.contains(&format!("[SKIP] --exclude covers '{}' — {clean}", data.display())),
            "{tool} {query}\n{}",
            run.all()
        );
        assert!(sb.calls().contains(&format!("{tool} {query}")), "{:?}", sb.calls());
        assert!(
            sb.calls().iter().all(|call| !call.contains("clean") && !call.contains("prune")),
            "a clean command was run: {:?}",
            sb.calls()
        );
    }
}

#[test]
fn a_reported_location_away_from_the_exclude_lets_the_clean_command_run() {
    for (section, tool, query, clean) in QUERIED {
        let sb = Sandbox::new();
        let data = common::mkdir(sb.outside.join("data"));
        let unrelated = common::mkdir(sb.outside.join("unrelated"));
        answering(&sb, tool, query, &data.display().to_string());
        let run = dry(&sb, section, &unrelated);
        assert!(run.stdout.contains(&format!("[DRY] {clean}")), "{tool} {query}\n{}", run.all());
    }
}

#[test]
fn without_an_exclude_no_tool_is_asked_anything() {
    let sb = Sandbox::new();
    sb.tools(&["gem", "npm", "yarn", "pnpm", "go", "pip", "docker", "podman", "conda", "ghcup"]);
    for section in ["other", "node", "go", "python", "containers", "haskell"] {
        sb.run(["--dry-run", "--section", section]).assert_code(0);
    }
    // A dry run runs no clean command either, so any call is a query.
    assert!(sb.calls().is_empty(), "{:?}", sb.calls());
}

#[test]
fn a_failing_garbled_or_silent_query_falls_back_to_the_known_places() {
    let sb = Sandbox::new();
    let unrelated = common::mkdir(sb.outside.join("unrelated"));
    for body in [
        "exit 1",
        "printf 'relative/path\\n'; exit 0",
        "printf '\\377\\376 :: \\n'; exit 0",
        "exit 0",
        "printf '/'; exit 7",
    ] {
        sb.tool_script("gem", body);
        let run = dry(&sb, "other", &unrelated);
        assert!(run.stdout.contains("[DRY] gem cleanup"), "{body}\n{}", run.all());
        assert!(!run.stdout.contains("[SKIP]"), "{body}\n{}", run.all());
    }
}

#[test]
fn a_query_that_never_answers_is_abandoned_and_the_run_goes_on() {
    let sb = Sandbox::new();
    let unrelated = common::mkdir(sb.outside.join("unrelated"));
    // Builtins only: the sandbox PATH has no `sleep`.
    sb.tool_script("docker", "if [ \"$1\" = info ]; then while :; do :; done; fi");
    let started = Instant::now();
    let run = dry(&sb, "containers", &unrelated);
    assert!(started.elapsed() < Duration::from_secs(40), "took {:?}", started.elapsed());
    assert!(run.stdout.contains("[DRY] docker system prune -af"), "{}", run.all());
}

#[test]
fn gem_cleanup_respects_an_exclude_inside_a_version_manager_ruby() {
    for manager in [".rbenv", ".rvm", ".asdf/installs/ruby", ".local/share/mise", ".rubies"] {
        let sb = Sandbox::new();
        // gem reports nothing: the manager's default root alone has to do.
        sb.tool("gem");
        let keep = sb.dir(&format!("{manager}/3.3.0/lib/ruby/gems/keep"));
        let run = dry(&sb, "other", &keep);
        assert!(!run.stdout.contains("[DRY] gem cleanup"), "{manager}\n{}", run.all());
        assert!(run.stdout.contains("— gem cleanup"), "{manager}\n{}", run.all());
    }
}

#[test]
fn whole_conda_installs_count_as_conda_data() {
    for install in ["miniconda3", "anaconda3", "micromamba", ".local/share/conda"] {
        let sb = Sandbox::new();
        sb.tool("conda");
        let keep = sb.dir(&format!("{install}/envs/work"));
        let run = dry(&sb, "python", &keep);
        assert!(!run.stdout.contains("[DRY] conda clean"), "{install}\n{}", run.all());
        assert!(run.stdout.contains("— conda clean --all -y"), "{install}\n{}", run.all());
    }
}

#[test]
fn pnpm_home_and_the_old_store_count_as_pnpm_data() {
    let sb = Sandbox::new();
    sb.tool("pnpm");
    let keep = sb.dir(".pnpm-store/v3/keep");
    let run = dry(&sb, "node", &keep);
    assert!(run.stdout.contains("— pnpm store prune"), "{}", run.all());

    let pnpm_home = common::mkdir(sb.outside.join("pnpm-home"));
    let run = sb.run_with_env(
        &[("PNPM_HOME", pnpm_home.as_os_str())],
        [
            OsStr::new("--dry-run"),
            OsStr::new("--section"),
            OsStr::new("node"),
            OsStr::new("--exclude"),
            pnpm_home.as_os_str(),
        ],
    );
    run.assert_code(0);
    assert!(run.stdout.contains("— pnpm store prune"), "{}", run.all());
}

#[test]
fn ghcup_xdg_dirs_count_only_when_ghcup_uses_them() {
    let sb = Sandbox::new();
    sb.tool("ghcup");
    let keep = sb.dir(".local/share/ghcup/ghc/keep");
    let args = [
        OsStr::new("--dry-run"),
        OsStr::new("--section"),
        OsStr::new("haskell"),
        OsStr::new("--exclude"),
        keep.as_os_str(),
    ];

    let plain = sb.run(args);
    plain.assert_code(0);
    assert!(plain.stdout.contains("[DRY] ghcup gc -h"), "{}", plain.all());

    let xdg = sb.run_with_env(&[("GHCUP_USE_XDG_DIRS", OsStr::new("1"))], args);
    xdg.assert_code(0);
    assert!(!xdg.stdout.contains("[DRY] ghcup"), "{}", xdg.all());
    assert!(xdg.stdout.contains("— ghcup gc -h"), "{}", xdg.all());
}

#[test]
fn a_live_run_never_hands_a_reported_location_to_the_clean_command() {
    let sb = Sandbox::new();
    let data = common::mkdir(sb.outside.join("gems"));
    let keep = common::write(data.join("keep/gem.gemspec"), "spec");
    answering(&sb, "gem", "env gempath", &format!("{}:/nowhere", data.display()));
    let before = sb.snap();
    let run = sb.run([
        OsStr::new("--yes"),
        OsStr::new("--section"),
        OsStr::new("other"),
        OsStr::new("--exclude"),
        keep.as_os_str(),
    ]);
    run.assert_code(0);
    assert_eq!(sb.calls(), ["gem env gempath"], "{}", run.all());
    common::assert_unchanged(&before, &sb.snap());
}
