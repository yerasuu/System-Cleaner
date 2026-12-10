use std::process::Command;

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_system-cleaner")
}

#[test]
fn list_sections_prints_known_ids() {
    let out = Command::new(bin()).arg("--list-sections").output().unwrap();
    assert!(out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout);
    for id in ["pkg", "aur", "rust", "editors", "system", "nix"] {
        assert!(stdout.contains(id), "missing section id '{id}' in:\n{stdout}");
    }
}

#[test]
fn dry_run_with_widened_root_reports_it_and_does_not_prompt() {
    let home = tempfile::tempdir().unwrap();
    let out = Command::new(bin())
        .args(["--dry-run", "--root", "/", "--section", "zig"])
        .env("HOME", home.path())
        .output()
        .unwrap();

    assert!(out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("DRY RUN MODE"));
    assert!(stdout.contains("Scan root: / (widened via --root)"));
    assert!(stdout.contains("CLEANUP COMPLETE"));
}

#[test]
fn dry_run_without_root_flag_omits_scan_root_line() {
    let home = tempfile::tempdir().unwrap();
    let out = Command::new(bin())
        .args(["--dry-run", "--section", "zig"])
        .env("HOME", home.path())
        .output()
        .unwrap();

    assert!(out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(!stdout.contains("Scan root:"));
}

#[test]
fn rust_section_only_matches_target_dirs_next_to_a_cargo_toml() {
    let home = tempfile::tempdir().unwrap();
    let scan = tempfile::tempdir().unwrap();

    let project = scan.path().join("project");
    std::fs::create_dir_all(project.join("target")).unwrap();
    std::fs::write(project.join("Cargo.toml"), "[package]\n").unwrap();

    // Mirrors /usr/lib/modules/*/build/include/target — a source dir that
    // happens to be named "target" and must never be touched.
    let kernel_headers = scan.path().join("modules/build/include/target");
    std::fs::create_dir_all(&kernel_headers).unwrap();

    let out = Command::new(bin())
        .args(["--dry-run", "--section", "rust", "--root"])
        .arg(scan.path())
        .env("HOME", home.path())
        // Empty PATH so the run can't take the `cargo clean-recursive`
        // branch on machines where that binary happens to be installed.
        .env("PATH", "")
        .output()
        .unwrap();

    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains(project.join("target").to_str().unwrap()),
        "cargo project target/ not matched in:\n{stdout}"
    );
    assert!(
        !stdout.contains(kernel_headers.to_str().unwrap()),
        "matched a 'target' dir with no sibling Cargo.toml in:\n{stdout}"
    );
}

#[test]
fn unknown_section_id_fails_instead_of_running_nothing() {
    let home = tempfile::tempdir().unwrap();
    let out = Command::new(bin())
        .args(["--dry-run", "--section", "rustt"])
        .env("HOME", home.path())
        .output()
        .unwrap();

    assert_eq!(out.status.code(), Some(2));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("rustt"), "error should name the bad id:\n{stderr}");
}

#[test]
fn node_section_skips_the_global_install_prefix() {
    let home = tempfile::tempdir().unwrap();
    let scan = tempfile::tempdir().unwrap();

    let project = scan.path().join("app/node_modules");
    std::fs::create_dir_all(&project).unwrap();
    std::fs::write(scan.path().join("app/package.json"), "{}").unwrap();
    // nvm/npm global layout: <prefix>/lib/node_modules holds every globally
    // installed CLI, so it must survive. npm itself is one of them, with its
    // own package.json and node_modules: removing that inner node_modules
    // left node without a working npm.
    let global = scan.path().join("versions/node/v20/lib/node_modules");
    std::fs::create_dir_all(global.join("npm/node_modules/abbrev")).unwrap();
    std::fs::write(global.join("npm/package.json"), "{}").unwrap();

    let out = Command::new(bin())
        .args(["--dry-run", "--section", "node", "--root"])
        .arg(scan.path())
        .env("HOME", home.path())
        .env("PATH", "")
        .output()
        .unwrap();

    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains(project.to_str().unwrap()), "project node_modules missed:\n{stdout}");
    assert!(!stdout.contains(global.to_str().unwrap()), "global node_modules matched:\n{stdout}");
}

#[test]
fn container_volumes_are_not_pruned_without_the_flag() {
    let home = tempfile::tempdir().unwrap();
    let without = Command::new(bin())
        .args(["--dry-run", "--section", "containers"])
        .env("HOME", home.path())
        .output()
        .unwrap();
    assert!(!String::from_utf8_lossy(&without.stdout).contains("--volumes"));

    let with = Command::new(bin())
        .args(["--dry-run", "--section", "containers", "--prune-volumes"])
        .env("HOME", home.path())
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&with.stdout);
    // Only asserted when a container runtime is actually installed; the
    // section prints nothing at all otherwise.
    if stdout.contains("system prune") {
        assert!(stdout.contains("--volumes"), "flag ignored:\n{stdout}");
    }
}

#[test]
fn widened_root_still_prompts_even_with_yes() {
    let home = tempfile::tempdir().unwrap();
    let scan = tempfile::tempdir().unwrap();

    let out = Command::new(bin())
        .args(["--yes", "--section", "rust", "--root"])
        .arg(scan.path())
        .env("HOME", home.path())
        .env("PATH", "")
        .stdin(std::process::Stdio::null())
        .output()
        .unwrap();

    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("Type 'yes' to continue"), "no prompt shown:\n{stdout}");
    assert!(stdout.contains("Aborted."), "empty stdin should abort:\n{stdout}");
    // 3, not 1: declining is not the same as a run that failed.
    assert_eq!(out.status.code(), Some(3));
}

#[test]
fn missing_root_directory_is_an_error() {
    let home = tempfile::tempdir().unwrap();
    let out = Command::new(bin())
        .args(["--dry-run", "--root", "/definitely/not/here/xyz"])
        .env("HOME", home.path())
        .output()
        .unwrap();

    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("not a directory"));
}

#[test]
fn dry_run_skips_the_home_size_scans() {
    let home = tempfile::tempdir().unwrap();
    let out = Command::new(bin())
        .args(["--dry-run", "--section", "misc"])
        .env("HOME", home.path())
        .output()
        .unwrap();

    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("dry run — nothing was deleted"), "{stdout}");
    assert!(!stdout.contains("Home dir before"), "sizes measured in dry run:\n{stdout}");
}

#[test]
fn python_section_keeps_egg_info_under_site_packages() {
    let home = tempfile::tempdir().unwrap();
    let scan = tempfile::tempdir().unwrap();

    let project = scan.path().join("proj/mypkg.egg-info");
    std::fs::create_dir_all(&project).unwrap();
    // Installed-package metadata: removing it uninstalls the package as far
    // as pip and importlib are concerned.
    let installed = scan.path().join("venv/lib/python3.13/site-packages/mypkg.egg-info");
    std::fs::create_dir_all(&installed).unwrap();

    let out = Command::new(bin())
        .args(["--dry-run", "--section", "python", "--root"])
        .arg(scan.path())
        .env("HOME", home.path())
        .env("PATH", "")
        .output()
        .unwrap();

    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains(project.to_str().unwrap()), "project egg-info missed:\n{stdout}");
    assert!(!stdout.contains(installed.to_str().unwrap()), "site-packages egg-info matched:\n{stdout}");
}

#[test]
fn node_section_keeps_pnpm_and_yarn_global_stores() {
    let home = tempfile::tempdir().unwrap();
    let scan = tempfile::tempdir().unwrap();

    let project = scan.path().join("app/node_modules");
    let pnpm = scan.path().join("share/pnpm/global/5/node_modules");
    let yarn = scan.path().join("config/yarn/global/node_modules");
    for dir in [&project, &pnpm, &yarn] {
        std::fs::create_dir_all(dir).unwrap();
    }
    std::fs::write(scan.path().join("app/package.json"), "{}").unwrap();
    // Yarn's global dir carries a package.json of its own, so the marker
    // check alone would not save it.
    std::fs::write(scan.path().join("config/yarn/global/package.json"), "{}").unwrap();

    let out = Command::new(bin())
        .args(["--dry-run", "--section", "node", "--root"])
        .arg(scan.path())
        .env("HOME", home.path())
        .env("PATH", "")
        .output()
        .unwrap();

    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains(project.to_str().unwrap()), "project missed:\n{stdout}");
    assert!(!stdout.contains(pnpm.to_str().unwrap()), "pnpm global matched:\n{stdout}");
    assert!(!stdout.contains(yarn.to_str().unwrap()), "yarn global matched:\n{stdout}");
}

#[test]
fn root_is_canonicalized_before_use() {
    let home = tempfile::tempdir().unwrap();
    let scan = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(scan.path().join("sub")).unwrap();

    let out = Command::new(bin())
        .args(["--dry-run", "--section", "misc", "--root"])
        .arg(scan.path().join("sub/.."))
        .env("HOME", home.path())
        .output()
        .unwrap();

    assert!(out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout);
    let canonical = scan.path().canonicalize().unwrap();
    assert!(
        stdout.contains(&format!("Scan root: {}", canonical.display())),
        "root not canonicalized:\n{stdout}"
    );
}

#[test]
fn node_section_keeps_dependencies_vendored_by_installed_apps() {
    let home = tempfile::tempdir().unwrap();
    let scan = tempfile::tempdir().unwrap();

    let project = scan.path().join("app/node_modules");
    // A VS Code extension and an Electron app ship their dependencies inside
    // their own data dir, complete with a package.json — nothing reinstalls
    // those short of reinstalling the application.
    let extension = scan.path().join(".vscode/extensions/some.ext-1.0.0/node_modules");
    let electron = scan.path().join(".config/discord/modules/mod-1/node_modules");
    // No manifest beside it at all: vendored payload, not a project.
    let unmarked = scan.path().join("payload/node_modules");
    for dir in [&project, &extension, &electron, &unmarked] {
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(dir.parent().unwrap().join("package.json"), "{}").unwrap();
    }
    std::fs::remove_file(unmarked.parent().unwrap().join("package.json")).unwrap();

    let out = Command::new(bin())
        .args(["--dry-run", "--section", "node", "--root"])
        .arg(scan.path())
        .env("HOME", home.path())
        .env("PATH", "")
        .output()
        .unwrap();

    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains(project.to_str().unwrap()), "project missed:\n{stdout}");
    for kept in [&extension, &electron, &unmarked] {
        assert!(!stdout.contains(kept.to_str().unwrap()), "matched {}: \n{stdout}", kept.display());
    }
}

#[test]
fn cpp_section_keeps_object_files_shipped_inside_a_source_tree() {
    let home = tempfile::tempdir().unwrap();
    let scan = tempfile::tempdir().unwrap();

    // Mirrors ~/.cargo/registry/src/ring-*/pregenerated: hand-written
    // assembly distributed as .o, which no build step regenerates.
    let vendored = scan.path().join("registry/ring-0.17.14/pregenerated/aesni.o");
    std::fs::create_dir_all(vendored.parent().unwrap()).unwrap();
    std::fs::write(&vendored, "").unwrap();

    let made = scan.path().join("proj/main.o");
    std::fs::create_dir_all(made.parent().unwrap()).unwrap();
    std::fs::write(&made, "").unwrap();
    std::fs::write(scan.path().join("proj/Makefile"), "all:\n").unwrap();

    // A build/ dir counts once a build system configured it; the name alone
    // does not (a game ships its libraries in one).
    let in_build = scan.path().join("other/build/sub/lib.o");
    std::fs::create_dir_all(in_build.parent().unwrap()).unwrap();
    std::fs::write(&in_build, "").unwrap();
    std::fs::write(scan.path().join("other/build/build.ninja"), "").unwrap();

    let out = Command::new(bin())
        .args(["--dry-run", "--section", "cpp", "--root"])
        .arg(scan.path())
        .env("HOME", home.path())
        .env("PATH", "")
        .output()
        .unwrap();

    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains(made.to_str().unwrap()), "object beside a Makefile missed:\n{stdout}");
    assert!(stdout.contains(in_build.to_str().unwrap()), "object under build/ missed:\n{stdout}");
    assert!(
        !stdout.contains(vendored.to_str().unwrap()),
        "vendored object matched:\n{stdout}"
    );
}

#[test]
fn ruby_section_keeps_checked_in_vendor_source() {
    let home = tempfile::tempdir().unwrap();
    let scan = tempfile::tempdir().unwrap();

    let project = scan.path().join("app");
    std::fs::create_dir_all(project.join("vendor/bundle/ruby")).unwrap();
    // A Rails app tracks these in git; only vendor/bundle is rebuildable.
    std::fs::create_dir_all(project.join("vendor/assets")).unwrap();
    std::fs::write(project.join("Gemfile"), "source 'https://rubygems.org'\n").unwrap();

    let out = Command::new(bin())
        .args(["--dry-run", "--section", "other", "--root"])
        .arg(scan.path())
        .env("HOME", home.path())
        .env("PATH", "")
        .output()
        .unwrap();

    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains(project.join("vendor/bundle").to_str().unwrap()),
        "vendor/bundle missed:\n{stdout}"
    );
    assert!(
        !stdout.contains(project.join("vendor/assets").to_str().unwrap()),
        "vendor/assets matched:\n{stdout}"
    );
    assert!(
        !stdout.contains(&format!("rm -rf '{}'", project.join("vendor").display())),
        "whole vendor dir matched:\n{stdout}"
    );
}

#[test]
fn excluded_paths_are_never_removed() {
    let home = tempfile::tempdir().unwrap();
    let scan = tempfile::tempdir().unwrap();

    for project in ["keep", "clean"] {
        let dir = scan.path().join(project);
        std::fs::create_dir_all(dir.join("target")).unwrap();
        std::fs::write(dir.join("Cargo.toml"), "[package]\n").unwrap();
    }
    let protected = scan.path().join("keep/target");

    let out = Command::new(bin())
        .args(["--dry-run", "--section", "rust", "--root"])
        .arg(scan.path())
        .arg("--exclude")
        .arg(&protected)
        .env("HOME", home.path())
        .env("PATH", "")
        .output()
        .unwrap();

    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains(scan.path().join("clean/target").to_str().unwrap()),
        "unprotected target missed:\n{stdout}"
    );
    assert!(
        !stdout.contains(&format!("rm -rf '{}'", protected.display())),
        "excluded target matched:\n{stdout}"
    );
}

#[test]
fn excluding_a_path_also_protects_the_directory_holding_it() {
    let home = tempfile::tempdir().unwrap();
    let scan = tempfile::tempdir().unwrap();

    let project = scan.path().join("proj");
    std::fs::create_dir_all(project.join("target/debug")).unwrap();
    std::fs::write(project.join("Cargo.toml"), "[package]\n").unwrap();

    let out = Command::new(bin())
        .args(["--dry-run", "--section", "rust", "--root"])
        .arg(scan.path())
        .arg("--exclude")
        .arg(project.join("target/debug"))
        .env("HOME", home.path())
        .env("PATH", "")
        .output()
        .unwrap();

    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        !stdout.contains(&format!("rm -rf '{}'", project.join("target").display())),
        "removing the parent would take the excluded path with it:\n{stdout}"
    );
}

#[test]
fn a_failing_step_makes_the_run_exit_non_zero() {
    let home = tempfile::tempdir().unwrap();
    let bin_dir = tempfile::tempdir().unwrap();
    // A ghcup that fails, so the haskell section's cache purge errors out
    // without anything real being touched.
    let fake = bin_dir.path().join("ghcup");
    std::fs::write(&fake, "#!/bin/sh\nexit 1\n").unwrap();
    std::fs::set_permissions(&fake, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();

    let out = Command::new(bin())
        .args(["--yes", "--section", "haskell"])
        .env("HOME", home.path())
        .env("PATH", bin_dir.path())
        .output()
        .unwrap();

    assert_eq!(out.status.code(), Some(1), "stdout:\n{}", String::from_utf8_lossy(&out.stdout));
    assert!(String::from_utf8_lossy(&out.stderr).contains("step(s) failed"));
    assert!(String::from_utf8_lossy(&out.stdout).contains("Failed: 2 step(s)"));
}

#[test]
fn sections_run_in_the_order_they_were_given() {
    let home = tempfile::tempdir().unwrap();
    let out = Command::new(bin())
        .args(["--dry-run", "--section", "misc", "--section", "zig", "--section", "misc"])
        .env("HOME", home.path())
        .output()
        .unwrap();

    let stdout = String::from_utf8_lossy(&out.stdout);
    let misc = stdout.find("16. Misc").unwrap();
    let zig = stdout.find("10. Zig").unwrap();
    assert!(misc < zig, "registry order won over the given order:\n{stdout}");
    assert_eq!(stdout.matches("16. Misc").count(), 1, "duplicate id ran twice:\n{stdout}");
}

#[test]
fn arch_cache_trim_is_skipped_without_pacman_contrib() {
    let home = tempfile::tempdir().unwrap();
    let bin_dir = tempfile::tempdir().unwrap();
    // Only pacman on PATH, no paccache — and no matching os-release tool
    // either, so detection falls back to this probe on any host distro.
    let pacman = bin_dir.path().join("pacman");
    std::fs::write(&pacman, "#!/bin/sh\nexit 0\n").unwrap();
    std::fs::set_permissions(&pacman, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();

    let out = Command::new(bin())
        .args(["--dry-run", "--section", "pkg"])
        .env("HOME", home.path())
        .env("PATH", bin_dir.path())
        .output()
        .unwrap();

    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("paccache not installed"), "cache trim not gated:\n{stdout}");
    assert!(!stdout.contains("paccache -r"), "paccache invoked anyway:\n{stdout}");
}

#[test]
fn the_run_header_carries_a_timestamp_without_shelling_out() {
    let home = tempfile::tempdir().unwrap();
    let out = Command::new(bin())
        .args(["--dry-run", "--section", "misc"])
        .env("HOME", home.path())
        // No `date` reachable: the header must still be dated.
        .env("PATH", "")
        .output()
        .unwrap();

    let stdout = String::from_utf8_lossy(&out.stdout);
    let line = stdout.lines().find(|l| l.starts_with("Date: ")).expect("no Date line");
    let stamp = line.trim_start_matches("Date: ");
    assert!(stamp.ends_with(" UTC"), "not a UTC stamp: {stamp}");
    // YYYY-MM-DD HH:MM:SS UTC
    assert_eq!(stamp.len(), 23, "unexpected format: {stamp}");
    assert!(stamp.starts_with("20"), "implausible year: {stamp}");
}

#[test]
fn an_exclude_that_matches_nothing_is_an_error() {
    let home = tempfile::tempdir().unwrap();
    let out = Command::new(bin())
        .args(["--dry-run", "--section", "misc", "--exclude"])
        .arg(home.path().join("Projcets/keep"))
        .env("HOME", home.path())
        .output()
        .unwrap();

    assert_eq!(out.status.code(), Some(2));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("Projcets/keep"), "error should name the path:\n{stderr}");
    assert!(stderr.contains("protects nothing"), "error should say why:\n{stderr}");
}

#[test]
fn protected_paths_are_listed_before_the_confirmation_prompt() {
    let home = tempfile::tempdir().unwrap();
    let keep = home.path().join("keep");
    std::fs::create_dir(&keep).unwrap();

    let out = Command::new(bin())
        .args(["--section", "misc", "--exclude"])
        .arg(&keep)
        .env("HOME", home.path())
        .env("PATH", "")
        .stdin(std::process::Stdio::null())
        .output()
        .unwrap();

    let stdout = String::from_utf8_lossy(&out.stdout);
    let listed = stdout.find("Protected:").expect("no Protected line");
    let prompt = stdout.find("Type 'yes' to continue").expect("no prompt");
    assert!(listed < prompt, "prompt came first — nothing to decide on:\n{stdout}");
}

#[test]
fn zig_section_matches_the_dotted_cache_name() {
    let home = tempfile::tempdir().unwrap();
    let scan = tempfile::tempdir().unwrap();
    // Zig 0.12+ writes .zig-cache; older projects carry the undotted name.
    let modern = scan.path().join("new/.zig-cache");
    let legacy = scan.path().join("old/zig-cache");
    std::fs::create_dir_all(&modern).unwrap();
    std::fs::create_dir_all(&legacy).unwrap();

    let out = Command::new(bin())
        .args(["--dry-run", "--section", "zig", "--root"])
        .arg(scan.path())
        .env("HOME", home.path())
        .env("PATH", "")
        .output()
        .unwrap();

    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains(modern.to_str().unwrap()), ".zig-cache missed:\n{stdout}");
    assert!(stdout.contains(legacy.to_str().unwrap()), "zig-cache missed:\n{stdout}");
}

#[test]
fn language_environments_need_the_opt_in_flag() {
    let home = tempfile::tempdir().unwrap();
    let scan = tempfile::tempdir().unwrap();

    let tox = scan.path().join("proj/.tox");
    let opam = scan.path().join("proj/_opam");
    std::fs::create_dir_all(&tox).unwrap();
    std::fs::create_dir_all(&opam).unwrap();

    let run = |extra: &[&str]| {
        let mut cmd = Command::new(bin());
        cmd.args(["--dry-run", "--section", "python", "--section", "other", "--root"])
            .arg(scan.path())
            .args(extra)
            .env("HOME", home.path())
            .env("PATH", "");
        String::from_utf8_lossy(&cmd.output().unwrap().stdout).into_owned()
    };

    let without = run(&[]);
    assert!(!without.contains(tox.to_str().unwrap()), ".tox matched without the flag:\n{without}");
    assert!(!without.contains(opam.to_str().unwrap()), "_opam matched without the flag:\n{without}");

    let with = run(&["--clean-venvs"]);
    assert!(with.contains(tox.to_str().unwrap()), ".tox missed with the flag:\n{with}");
    assert!(with.contains(opam.to_str().unwrap()), "_opam missed with the flag:\n{with}");
}

#[test]
fn env_section_reads_zshenv_and_fish_conf_d() {
    let home = tempfile::tempdir().unwrap();
    std::fs::write(home.path().join(".zshenv"), "export GH_TOKEN=ghp_secret\n").unwrap();
    let conf_d = home.path().join(".config/fish/conf.d");
    std::fs::create_dir_all(&conf_d).unwrap();
    std::fs::write(conf_d.join("10-paths.fish"), "set -gx OPENAI_API_KEY sk-secret\n").unwrap();

    let out = Command::new(bin())
        .args(["--dry-run", "--section", "env"])
        .env("HOME", home.path())
        .env("PATH", "")
        .output()
        .unwrap();

    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains(".zshenv"), "zshenv not read:\n{stdout}");
    assert!(stdout.contains("10-paths.fish"), "fish conf.d not read:\n{stdout}");
    assert!(!stdout.contains("ghp_secret"), "zsh secret printed:\n{stdout}");
    assert!(!stdout.contains("sk-secret"), "fish secret printed:\n{stdout}");
    assert_eq!(stdout.matches("<redacted>").count(), 2, "both should be masked:\n{stdout}");
}

#[test]
fn privileged_steps_are_skipped_when_sudo_is_unavailable() {
    let home = tempfile::tempdir().unwrap();
    let bin_dir = tempfile::tempdir().unwrap();
    // A sudo that always refuses, and an apk so the run resolves to Alpine —
    // whose package step is a single privileged command and nothing else.
    for (name, body) in [("sudo", "exit 1\n"), ("apk", "exit 0\n")] {
        let path = bin_dir.path().join(name);
        std::fs::write(&path, format!("#!/bin/sh\n{body}")).unwrap();
        std::fs::set_permissions(&path, std::os::unix::fs::PermissionsExt::from_mode(0o755))
            .unwrap();
    }

    let out = Command::new(bin())
        .args(["--yes", "--section", "pkg"])
        .env("HOME", home.path())
        .env("PATH", bin_dir.path())
        .stdin(std::process::Stdio::null())
        .output()
        .unwrap();

    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("[SKIP] no sudo credentials"), "step not skipped:\n{stdout}");
    // A skip is not a failure: nothing was attempted.
    assert_eq!(out.status.code(), Some(0), "stdout:\n{stdout}");
}

#[test]
fn rust_targets_are_found_by_the_indexed_walk_not_by_delegating() {
    let home = tempfile::tempdir().unwrap();
    let scan = tempfile::tempdir().unwrap();
    let bin_dir = tempfile::tempdir().unwrap();
    // cargo-clean-recursive walks whatever root it is handed with none of
    // this tool's skip rules — it read /proc/<pid>/task/<pid>/net on a
    // `--root /` run. Its presence must not change what happens.
    for name in ["cargo", "cargo-clean-recursive"] {
        let path = bin_dir.path().join(name);
        std::fs::write(&path, "#!/bin/sh\nexit 0\n").unwrap();
        std::fs::set_permissions(&path, std::os::unix::fs::PermissionsExt::from_mode(0o755))
            .unwrap();
    }

    let project = scan.path().join("proj");
    std::fs::create_dir_all(project.join("target")).unwrap();
    std::fs::write(project.join("Cargo.toml"), "[package]\n").unwrap();

    let out = Command::new(bin())
        .args(["--dry-run", "--section", "rust", "--root"])
        .arg(scan.path())
        .env("HOME", home.path())
        .env("PATH", bin_dir.path())
        .output()
        .unwrap();

    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(!stdout.contains("clean-recursive"), "delegated the walk:\n{stdout}");
    assert!(
        stdout.contains(project.join("target").to_str().unwrap()),
        "target missed:\n{stdout}"
    );
}

#[test]
fn misc_section_clears_electron_caches_but_not_their_data() {
    let home = tempfile::tempdir().unwrap();
    let electron = home.path().join(".config/discord");
    for dir in ["GPUCache", "Cache", "Code Cache", "Local Storage"] {
        std::fs::create_dir_all(electron.join(dir)).unwrap();
    }
    // A `Cache` with no GPUCache beside it is not known to be Chromium's.
    let other = home.path().join(".config/someapp/Cache");
    std::fs::create_dir_all(&other).unwrap();
    let pending = home.path().join(".cache/bruno-updater/pending");
    std::fs::create_dir_all(&pending).unwrap();

    let out = Command::new(bin())
        .args(["--dry-run", "--section", "misc"])
        .env("HOME", home.path())
        .output()
        .unwrap();

    let stdout = String::from_utf8_lossy(&out.stdout);
    for dir in ["GPUCache", "Cache", "Code Cache"] {
        let path = electron.join(dir);
        assert!(stdout.contains(&format!("'{}'", path.display())), "{dir} missed:\n{stdout}");
    }
    assert!(!stdout.contains("Local Storage"), "app data removed:\n{stdout}");
    assert!(!stdout.contains(other.to_str().unwrap()), "non-Chromium Cache removed:\n{stdout}");
    assert!(stdout.contains(pending.to_str().unwrap()), "updater download missed:\n{stdout}");
}

#[test]
fn steam_section_keeps_the_client_login() {
    let home = tempfile::tempdir().unwrap();
    let htmlcache = home.path().join(".local/share/Steam/config/htmlcache");
    for dir in ["Default/Cache", "Default/IndexedDB"] {
        std::fs::create_dir_all(htmlcache.join(dir)).unwrap();
    }
    std::fs::write(htmlcache.join("Default/Cookies"), "").unwrap();

    let out = Command::new(bin())
        .args(["--dry-run", "--section", "steam"])
        .env("HOME", home.path())
        .output()
        .unwrap();

    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("Default/Cache'"), "CEF cache missed:\n{stdout}");
    assert!(!stdout.contains("IndexedDB"), "CEF storage removed:\n{stdout}");
    assert!(!stdout.contains("Cookies"), "Steam login removed:\n{stdout}");
    assert!(!stdout.contains("htmlcache'"), "whole CEF profile removed:\n{stdout}");
}

#[test]
fn flatpak_section_leaves_the_apps_tmp_alone() {
    let home = tempfile::tempdir().unwrap();
    let cache = home.path().join(".var/app/com.brave.Browser/cache");
    for dir in ["BraveSoftware", "tmp"] {
        std::fs::create_dir_all(cache.join(dir)).unwrap();
    }

    let out = Command::new(bin())
        .args(["--dry-run", "--section", "flatpak"])
        .env("HOME", home.path())
        .env("PATH", "")
        .output()
        .unwrap();

    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains(cache.join("BraveSoftware").to_str().unwrap()), "cache missed:\n{stdout}");
    assert!(!stdout.contains(cache.join("tmp").to_str().unwrap()), "app /tmp removed:\n{stdout}");
    assert!(!stdout.contains(&format!("'{}'", cache.display())), "cache dir itself removed:\n{stdout}");
}

#[test]
fn editors_section_removes_only_extensions_vscode_marked_obsolete() {
    let home = tempfile::tempdir().unwrap();
    let extensions = home.path().join(".vscode/extensions");
    for dir in ["pub.ext-1.0.0", "pub.ext-1.1.0"] {
        std::fs::create_dir_all(extensions.join(dir)).unwrap();
    }
    let outside = home.path().join("keep");
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::write(extensions.join(".obsolete"), r#"{"pub.ext-1.0.0":true,"../../keep":true}"#).unwrap();

    let out = Command::new(bin())
        .args(["--dry-run", "--section", "editors"])
        .env("HOME", home.path())
        .output()
        .unwrap();

    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("pub.ext-1.0.0"), "obsolete version kept:\n{stdout}");
    assert!(!stdout.contains("pub.ext-1.1.0"), "current version removed:\n{stdout}");
    assert!(!stdout.contains("keep"), "escaped the extensions dir:\n{stdout}");
}

#[test]
fn obsolete_extension_still_running_is_left_alone() {
    let home = tempfile::tempdir().unwrap();
    let extensions = home.path().join(".vscode/extensions");
    let running = extensions.join("pub.ext-1.0.0");
    std::fs::create_dir_all(&running).unwrap();
    std::fs::write(extensions.join(".obsolete"), r#"{"pub.ext-1.0.0":true}"#).unwrap();
    // A window opened before the update keeps its extension host running out
    // of the old directory; the path on the command line is what gives it away.
    // The trailing `:` keeps sh from exec-ing sleep and dropping that argument.
    let mut host = Command::new("sh").args(["-c", "sleep 30; :"]).arg(&running).spawn().unwrap();

    let out = Command::new(bin())
        .args(["--dry-run", "--section", "editors"])
        .env("HOME", home.path())
        .output()
        .unwrap();
    host.kill().unwrap();
    host.wait().unwrap();

    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("still running"), "not reported:\n{stdout}");
    assert!(!stdout.contains("[DRY] rm -rf"), "running extension removed:\n{stdout}");
}

#[test]
fn env_section_reports_prefixes_of_uninstalled_games_only() {
    let home = tempfile::tempdir().unwrap();
    let steamapps = home.path().join(".local/share/Steam/steamapps");
    for id in ["111", "222", "3000000000"] {
        std::fs::create_dir_all(steamapps.join("compatdata").join(id)).unwrap();
    }
    std::fs::write(steamapps.join("appmanifest_222.acf"), "").unwrap();
    let library = home.path().join(".local/share/Steam");
    let unmounted = home.path().join("sdcard");
    std::fs::write(
        steamapps.join("libraryfolders.vdf"),
        format!("\"0\"\n{{\n\t\t\"path\"\t\t\"{}\"\n\t\t\"path\"\t\t\"{}\"\n}}\n", library.display(), unmounted.display()),
    )
    .unwrap();

    let out = Command::new(bin())
        .args(["--dry-run", "--section", "env"])
        .env("HOME", home.path())
        .env("PATH", "")
        .output()
        .unwrap();

    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("compatdata/111 "), "orphan prefix not reported:\n{stdout}");
    assert!(!stdout.contains("compatdata/222"), "installed game reported:\n{stdout}");
    // Non-Steam shortcut ids never have a manifest.
    assert!(!stdout.contains("3000000000"), "shortcut prefix reported:\n{stdout}");
    assert!(stdout.contains(unmounted.to_str().unwrap()), "unmounted library not flagged:\n{stdout}");
    assert!(!stdout.contains("[DRY]"), "a report removed something:\n{stdout}");
}
