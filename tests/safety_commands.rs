//! External cleaners (docker, package managers, sudo, ...) are never run
//! for real: `PATH` holds fakes that record their argv. What is checked is
//! the exact command line, that nothing runs in a dry run, and which tools
//! a host is taken to have.

mod common;

use common::Sandbox;
use system_cleaner::sections::distro::{Distro, from_id_fields};

fn live(sb: &Sandbox, sections: &[&str], flags: &[&str]) -> common::Run {
    let args = flags
        .iter()
        .copied()
        .chain(sections.iter().flat_map(|section| ["--section", section]));
    sb.run(args.chain(["--yes"]))
}

#[test]
fn every_tool_gets_exactly_its_documented_arguments() {
    let cases: &[(&str, &[&str], &[&str])] = &[
        (
            "containers",
            &["docker"],
            &["docker system prune -af", "docker builder prune -af"],
        ),
        (
            "containers",
            &["podman"],
            &["podman system prune -af", "podman builder prune -af"],
        ),
        (
            "containers",
            &["docker", "podman"],
            &[
                "docker system prune -af",
                "docker builder prune -af",
                "podman system prune -af",
                "podman builder prune -af",
            ],
        ),
        ("containers", &[], &[]),
        (
            "go",
            &["go"],
            &["go clean -cache", "go clean -modcache", "go clean -testcache"],
        ),
        (
            "node",
            &["npm", "yarn", "pnpm"],
            &["npm cache clean --force", "yarn cache clean", "pnpm store prune"],
        ),
        ("node", &["pnpm"], &["pnpm store prune"]),
        (
            "python",
            &["pip", "conda", "uv", "pixi"],
            &[
                "pip cache purge",
                "conda clean --all -y",
                "uv cache clean",
                "pixi clean cache --yes",
            ],
        ),
        ("haskell", &["ghcup", "stack", "cabal"], &["ghcup gc -h", "ghcup gc -c"]),
        (
            "other",
            &["deno", "gem", "dart", "opam", "nimble", "dub"],
            &["deno clean", "gem cleanup"],
        ),
        (
            "nix",
            &["nix-collect-garbage", "sudo", "nix"],
            &["nix-collect-garbage --delete-older-than 14d"],
        ),
        ("flatpak", &["flatpak"], &["flatpak uninstall --unused"]),
        ("rust", &["cargo"], &[]),
        ("rust", &["cargo-cache"], &["cargo cache -a"]),
        (
            "rust",
            &["cargo", "cargo-cache", "cargo-clean-recursive", "rustup"],
            &["cargo cache -a"],
        ),
        ("env", &["rustup"], &["rustup toolchain list"]),
        ("zig", &["zig"], &[]),
        ("java", &["mvn", "gradle"], &[]),
        ("cpp", &["make", "cmake", "ninja"], &[]),
        ("editors", &["code", "nvim", "vim", "emacs"], &[]),
        ("misc", &["discord", "firefox"], &[]),
        ("steam", &["steam"], &[]),
    ];
    for (section, tools, expected) in cases {
        let sb = Sandbox::new();
        sb.tools(tools);
        let dry = sb.run(["--dry-run", "--section", section]);
        dry.assert_code(0);
        let queries: Vec<String> = sb.calls();
        assert!(
            queries.iter().all(|call| call == "rustup toolchain list"),
            "{section}: dry run executed {queries:?}"
        );

        let sb = Sandbox::new();
        sb.tools(tools);
        // `cargo cache` is dispatched by cargo itself, so the fake has to
        // exist for the call to be recorded.
        if tools.contains(&"cargo-cache") {
            sb.tool("cargo");
        }
        let run = live(&sb, &[section], &[]);
        run.assert_code(0);
        assert_eq!(sb.calls(), *expected, "{section} with {tools:?}\n{}", run.all());
        for call in sb.calls() {
            assert!(
                !call.contains(sb.root.to_str().unwrap()),
                "{section}: a path was handed to a tool: {call}"
            );
        }
    }
}

#[test]
fn volumes_are_pruned_only_with_the_flag_and_only_by_system_prune() {
    let sb = Sandbox::new();
    sb.tools(&["docker", "podman"]);
    for flags in [&[][..], &["--clean-venvs", "--clean-maven-repo", "--force"]] {
        live(&sb, &["containers"], flags).assert_code(0);
    }
    assert!(
        !sb.calls().iter().any(|call| call.contains("volume")),
        "{:?}",
        sb.calls()
    );

    let sb = Sandbox::new();
    sb.tools(&["docker", "podman"]);
    let dry = sb.run(["--dry-run", "--prune-volumes", "--section", "containers"]);
    assert!(
        dry.stdout.contains("[DRY] docker system prune -af --volumes"),
        "{}",
        dry.all()
    );
    assert!(sb.calls().is_empty());
    live(&sb, &["containers"], &["--prune-volumes"]).assert_code(0);
    assert_eq!(
        sb.calls(),
        [
            "docker system prune -af --volumes",
            "docker builder prune -af",
            "podman system prune -af --volumes",
            "podman builder prune -af"
        ]
    );
}

#[test]
fn package_manager_steps_go_through_sudo_with_fixed_arguments() {
    let cases: &[(&str, &[&str])] = &[
        (
            "apt-get",
            &[
                "sudo apt-get autoremove --purge -y",
                "sudo apt-get clean",
                "sudo apt-get autoclean",
            ],
        ),
        ("dnf", &["sudo dnf autoremove -y", "sudo dnf clean all"]),
        ("zypper", &["sudo zypper clean --all"]),
        ("apk", &["sudo apk cache clean"]),
    ];
    for (manager, expected) in cases {
        let sb = Sandbox::new();
        sb.tools(&["sudo", manager]);
        let run = live(&sb, &["pkg"], &[]);
        run.assert_code(0);
        // One credential check for the whole run, then the steps; the
        // manager is never invoked directly.
        let mut calls = sb.calls();
        assert_eq!(calls.remove(0), "sudo -n -v", "{}", run.all());
        assert_eq!(calls, *expected, "{manager}\n{}", run.all());
    }
}

#[test]
fn without_sudo_every_privileged_step_is_skipped_and_nothing_is_run() {
    let sb = Sandbox::new();
    sb.tool("apt-get");
    let run = live(&sb, &["pkg"], &[]);
    run.assert_code(0);
    assert_eq!(
        run.stdout.matches("[SKIP] no sudo credentials").count(),
        3,
        "{}",
        run.all()
    );
    assert!(sb.calls().is_empty(), "{:?}", sb.calls());
    assert!(!run.stdout.contains("[RUN]"), "{}", run.all());
}

#[test]
fn refused_sudo_is_asked_once_then_every_step_is_skipped() {
    let sb = Sandbox::new();
    sb.tool("apt-get");
    sb.tool_with("sudo", 1, "");
    let run = live(&sb, &["pkg"], &[]);
    run.assert_code(0);
    assert_eq!(
        sb.calls(),
        ["sudo -n -v", "sudo -v"],
        "credentials are asked for once, not per step"
    );
    assert_eq!(
        run.stdout.matches("[SKIP] no sudo credentials").count(),
        3,
        "{}",
        run.all()
    );
}

#[test]
fn sudo_granted_at_the_prompt_is_remembered_for_the_run() {
    let sb = Sandbox::new();
    sb.tool("apt-get");
    sb.tool_script("sudo", "[ \"$1\" = \"-n\" ] && exit 1\nexit 0");
    let run = live(&sb, &["pkg"], &[]);
    run.assert_code(0);
    assert_eq!(
        sb.calls(),
        [
            "sudo -n -v",
            "sudo -v",
            "sudo apt-get autoremove --purge -y",
            "sudo apt-get clean",
            "sudo apt-get autoclean"
        ]
    );
}

#[test]
fn a_run_with_no_privileged_step_never_touches_sudo() {
    let sb = Sandbox::new();
    sb.tools(&["sudo", "docker", "go", "npm", "flatpak", "nix-collect-garbage"]);
    let sections: Vec<&str> = common::LIVE_SECTIONS.iter().copied().filter(|s| *s != "pkg").collect();
    live(&sb, &sections, &[]).assert_code(0);
    assert!(
        !sb.calls().iter().any(|call| call.starts_with("sudo")),
        "{:?}",
        sb.calls()
    );
}

#[test]
fn steamos_leaves_the_package_manager_alone() {
    let sb = Sandbox::new();
    sb.tools(&["steamos-readonly", "pacman", "sudo", "paccache", "yay"]);
    let run = live(&sb, &["pkg"], &[]);
    run.assert_code(0);
    assert!(run.stdout.contains("immutable image"), "{}", run.all());
    assert!(sb.calls().is_empty(), "{:?}", sb.calls());
}

#[test]
fn no_known_package_manager_means_no_package_step_at_all() {
    let sb = Sandbox::new();
    sb.tools(&["sudo", "rpm", "dpkg", "emerge", "xbps-remove", "brew"]);
    let run = live(&sb, &["pkg", "aur"], &[]);
    run.assert_code(0);
    assert!(
        run.stdout.contains("No supported package manager found"),
        "{}",
        run.all()
    );
    assert!(run.stdout.contains("Not on Arch"), "{}", run.all());
    assert!(sb.calls().is_empty(), "{:?}", sb.calls());
}

#[test]
fn arch_orphans_are_removed_by_argv_and_never_with_noconfirm() {
    let sb = Sandbox::new();
    sb.tool("sudo");
    sb.tool_with("pacman", 0, "orphan-a\nlib32-orphan-b\n");
    // Dry run only: the live step also lists the host's pacman cache.
    let run = sb.run(["--dry-run", "--section", "pkg"]);
    run.assert_code(0);
    assert!(
        run.stdout.contains("[DRY] sudo pacman -Rns orphan-a lib32-orphan-b\n"),
        "{}",
        run.all()
    );
    assert!(
        !run.stdout.contains("--noconfirm"),
        "pacman's own prompt is the last check:\n{}",
        run.all()
    );
    assert!(run.stdout.contains("paccache not installed"), "{}", run.all());
    assert_eq!(sb.calls(), ["pacman -Qtdq"], "one query, shown once");
}

#[test]
fn arch_with_no_orphans_plans_no_removal() {
    for (exit, stdout) in [(1, ""), (0, ""), (0, "\n\n"), (1, "error: no database")] {
        let sb = Sandbox::new();
        sb.tool("sudo");
        sb.tool_with("pacman", exit, stdout);
        let run = sb.run(["--dry-run", "--section", "pkg"]);
        run.assert_code(0);
        assert!(
            !run.stdout.contains("pacman -Rns"),
            "exit {exit}, output {stdout:?}\n{}",
            run.all()
        );
        assert!(run.stdout.contains("No orphaned packages found."), "{}", run.all());
    }
}

#[test]
fn log_cleanup_commands_are_planned_only_when_their_tools_exist() {
    let sb = Sandbox::new();
    sb.tools(&["apt-get", "sudo", "journalctl", "systemctl"]);
    // Dry run only: live, this section sweeps the host's /tmp.
    let run = sb.run(["--dry-run", "--section", "system"]);
    run.assert_code(0);
    for planned in [
        "[DRY] sudo journalctl --vacuum-time=2weeks\n",
        "[DRY] sudo journalctl --vacuum-size=500M\n",
        "[DRY] sudo systemctl reset-failed\n",
        "[DRY] systemctl --user reset-failed\n",
    ] {
        assert!(run.stdout.contains(planned), "missing {planned:?}\n{}", run.all());
    }
    assert!(sb.calls().is_empty(), "{:?}", sb.calls());

    let sb = Sandbox::new();
    sb.tools(&["apt-get", "sudo"]);
    let run = sb.run(["--dry-run", "--section", "system"]);
    assert!(run.stdout.contains("journalctl not available"), "{}", run.all());
    assert!(!run.stdout.contains("[DRY] sudo"), "{}", run.all());
}

#[test]
fn os_release_ids_map_to_a_family_by_exact_token_only() {
    for (id, like, expected) in [
        ("arch", "", Some(Distro::Arch)),
        ("cachyos", "arch", Some(Distro::Arch)),
        ("steamos", "arch", Some(Distro::SteamOs)),
        ("ubuntu", "debian", Some(Distro::Debian)),
        ("neon", "ubuntu debian", Some(Distro::Debian)),
        ("bazzite", "fedora", Some(Distro::Fedora)),
        ("something", "rhel centos fedora", Some(Distro::Fedora)),
        ("opensuse-tumbleweed", "opensuse suse", Some(Distro::Suse)),
        ("alpine", "", Some(Distro::Alpine)),
        ("unknown", "also-unknown\tsuse\nalpine", Some(Distro::Suse)),
        // ID is the distro's own answer and wins over what it resembles.
        ("arch", "debian", Some(Distro::Arch)),
        ("fedora", "arch debian", Some(Distro::Fedora)),
    ] {
        assert_eq!(from_id_fields(id, like), expected, "ID={id:?} ID_LIKE={like:?}");
    }
}

#[test]
fn odd_or_hostile_os_release_values_map_to_no_distro() {
    let long = "arch".repeat(100_000);
    for (id, like) in [
        ("", ""),
        (" ", " \t\n"),
        ("ARCH", "DEBIAN"),
        ("Arch Linux", ""),
        ("arch linux", ""),
        ("arch\n", ""),
        (" arch", ""),
        ("arch;rm -rf /", ""),
        ("$(pacman)", "`apt-get`"),
        ("archx", "xdebian fedora2"),
        ("debian,ubuntu", "debian,ubuntu"),
        ("\"arch\"", "'debian'"),
        ("arch\0", "debian\0"),
        ("../../etc/passwd", "/usr/bin/pacman"),
        (long.as_str(), long.as_str()),
        ("nixos", ""),
        ("gentoo", "void"),
        ("freebsd", ""),
        ("\u{430}rch", "d\u{435}bian"),
    ] {
        assert_eq!(
            from_id_fields(id, like),
            None,
            "ID={:?} ID_LIKE={:?}",
            &id[..id.len().min(30)],
            &like[..like.len().min(30)]
        );
    }
}
