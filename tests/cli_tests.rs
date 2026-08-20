use std::process::Command;

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_system-cleaner")
}

#[test]
fn list_sections_prints_known_ids() {
    let out = Command::new(bin()).arg("--list-sections").output().unwrap();
    assert!(out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout);
    for id in ["pkg", "aur", "rust", "editors", "system"] {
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
