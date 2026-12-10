use clap::Parser;
use std::io::Write;
use std::path::PathBuf;
use system_cleaner::ctx::{self, Ctx};
use system_cleaner::home;
use system_cleaner::sections;

/// Recursive system cleanup for Linux — distro package manager cache
/// (pacman/apt/dnf/zypper/apk), language toolchain build artifacts, editor
/// caches, and system logs.
#[derive(Parser)]
#[command(name = "system-cleaner", version, about)]
struct Args {
    /// Preview actions without deleting or running anything
    #[arg(short = 'n', long)]
    dry_run: bool,

    /// Skip the confirmation prompt before a live run
    #[arg(short = 'y', long)]
    yes: bool,

    /// Also remove language environments found under the scan root:
    /// virtualenvs (.venv/venv/env, identified by the pyvenv.cfg inside them
    /// rather than by name), .tox, a project's .pixi (never ~/.pixi), opam's
    /// _opam switches and Dart's .dart_tool. Each one costs a download and a
    /// rebuild to restore
    #[arg(long)]
    clean_venvs: bool,

    /// Widen the recursive artifact search (target/, node_modules/, ...) to
    /// this path instead of just $HOME — e.g. `--root /` for a whole-system
    /// sweep. Stays on one filesystem and skips /proc, /sys, /dev, /run,
    /// /lost+found regardless of what's passed. Known fixed paths like
    /// ~/.cargo/registry always resolve against the real $HOME, not this.
    #[arg(long, value_name = "PATH")]
    root: Option<PathBuf>,

    /// Also prune container volumes (docker/podman `system prune
    /// --volumes`). Off by default: prune removes every volume no running
    /// container references, named ones included, so a stopped project's
    /// database volume would be deleted with it.
    #[arg(long)]
    prune_volumes: bool,

    /// Also wipe ~/.m2/repository — off by default because it holds
    /// artifacts installed locally with `mvn install` and nothing else has
    /// a copy of those
    #[arg(long)]
    clean_maven_repo: bool,

    /// Required to skip the prompt when --root widens the search past $HOME;
    /// -y alone is not enough for that
    #[arg(long)]
    force: bool,

    /// Never remove anything at or below this path (repeatable). A
    /// directory containing an excluded path is left alone too, since
    /// removing it would take the protected tree with it.
    #[arg(long, value_name = "PATH")]
    exclude: Vec<PathBuf>,

    /// Run only these sections (by id) instead of all of them
    #[arg(long = "section", value_name = "ID")]
    sections: Vec<String>,

    /// List available section ids and exit
    #[arg(long)]
    list_sections: bool,
}

/// UTC timestamp for the run header. Shelling out to `date` for this meant
/// the header depended on PATH — the one thing the rest of the tool is
/// careful never to trust.
fn timestamp() -> String {
    let Ok(now) = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH) else {
        return "unknown".to_string();
    };
    let secs = now.as_secs();
    let (year, month, day) = civil_from_days((secs / 86_400) as i64);
    let (hour, minute, second) = (secs % 86_400 / 3600, secs % 3600 / 60, secs % 60);
    format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02} UTC")
}

/// Days since the epoch to a civil date, by Howard Hinnant's algorithm —
/// shifting the year to start in March makes the leap day the last day of
/// the year, which is what removes every special case from the arithmetic.
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let shifted = days + 719_468;
    let era = if shifted >= 0 { shifted } else { shifted - 146_096 } / 146_097;
    let day_of_era = (shifted - era * 146_097) as u64;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = (day_of_year - (153 * month_index + 2) / 5 + 1) as u32;
    let month = if month_index < 10 { month_index + 3 } else { month_index - 9 } as u32;
    let year = year_of_era as i64 + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

fn header(title: &str) {
    println!();
    println!("════════════════════════════════════════════");
    println!("  {title}");
    println!("════════════════════════════════════════════");
}

fn confirm_or_exit(scan_root: &PathBuf, home: &PathBuf) {
    println!();
    if scan_root != home {
        println!("This will PERMANENTLY delete caches, build artifacts, node_modules,");
        println!("target/ dirs, and prune docker/podman across your entire $HOME, PLUS");
        println!("a recursive artifact search rooted at {} (--root).", scan_root.display());
    } else {
        println!("This will PERMANENTLY delete caches, build artifacts, node_modules,");
        println!("target/ dirs, and prune docker/podman across your entire $HOME.");
    }
    print!("Type 'yes' to continue: ");
    std::io::stdout().flush().ok();
    let mut input = String::new();
    std::io::stdin().read_line(&mut input).ok();
    if input.trim() != "yes" {
        println!("Aborted.");
        // Distinct from the failure status: a script needs to tell "the user
        // said no" apart from "forty steps blew up".
        std::process::exit(3);
    }
}

/// Reads the uid directly instead of shelling out to `id`: an empty or
/// hostile PATH made the old check fail open, and running as root turns off
/// the ownership guard that keeps removals inside your own files.
/// `--exclude` is compared against canonical paths, so it has to be one
/// itself — otherwise a relative path, a trailing `..`, or a symlinked
/// directory would silently protect nothing.
///
/// A path that cannot be canonicalized does not exist, and an `--exclude`
/// that protects nothing is the one failure mode this flag must never have:
/// `--exclude ~/Projcets/keep` used to print as though it had worked. It is
/// an error instead.
fn resolve_excludes(paths: &[PathBuf]) -> Vec<PathBuf> {
    let mut resolved = Vec::with_capacity(paths.len());
    for path in paths {
        match path.canonicalize() {
            Ok(canonical) => resolved.push(canonical),
            Err(e) => {
                eprintln!("--exclude '{}': {e}", path.display());
                eprintln!("An exclude that matches nothing protects nothing — check the path.");
                std::process::exit(2);
            }
        }
    }
    resolved
}

/// True for `/` itself and for anything that is the same directory as `/`
/// (a bind mount of the root, say), judged by device and inode rather than
/// by spelling. A path whose metadata cannot be read is not called a root
/// here; the `is_dir` check that follows rejects it anyway.
fn is_filesystem_root(path: &std::path::Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    if path.parent().is_none() {
        return true;
    }
    match (std::fs::metadata(path), std::fs::metadata("/")) {
        (Ok(p), Ok(root)) => p.dev() == root.dev() && p.ino() == root.ino(),
        _ => false,
    }
}

fn is_root() -> bool {
    ctx::current_uid() == Some(0)
}

fn main() {
    let args = Args::parse();

    let registry = sections::all();
    if args.list_sections {
        for s in &registry {
            println!("{:<12} {}", s.id, s.title);
        }
        return;
    }

    if is_root() {
        eprintln!("Run as your normal user, not root. Some steps use sudo internally.");
        std::process::exit(1);
    }

    let home = match std::env::var("HOME") {
        // No fallback to the raw value: an empty or unresolvable $HOME is a
        // relative path, and every fixed path joined onto it (`.cache/...`)
        // would then be removed from whatever directory the run started in.
        Ok(h) => match PathBuf::from(&h).canonicalize() {
            // Every "$HOME-scoped" step would then cover the whole system,
            // and -y — which deliberately does not cover --root / — would
            // sweep it without --force. No flag overrides this.
            Ok(canonical) if is_filesystem_root(&canonical) => {
                eprintln!("$HOME '{h}' resolves to the filesystem root; refusing to run.");
                eprintln!("Set HOME to your own home directory.");
                std::process::exit(1);
            }
            Ok(canonical) if canonical.is_dir() => {
                // Someone else's home, a system directory or one holding
                // other users' homes would make every "$HOME-scoped" step
                // reach into data that is not the user's. A missing
                // /etc/passwd only drops that last check.
                let passwd = std::fs::read_to_string("/etc/passwd").unwrap_or_default();
                if let Some(reason) = home::refusal(&canonical, ctx::current_uid(), &passwd) {
                    eprintln!("$HOME '{h}' ({}) {reason}; refusing to run.", canonical.display());
                    eprintln!("Set HOME to your own home directory.");
                    std::process::exit(1);
                }
                canonical
            }
            _ => {
                eprintln!("$HOME '{h}' is not a directory.");
                std::process::exit(1);
            }
        },
        Err(_) => {
            eprintln!("$HOME is not set.");
            std::process::exit(1);
        }
    };

    // A typo like `--section rustt` used to filter down to nothing and exit
    // 0, which reads exactly like a successful cleanup that freed nothing.
    let unknown: Vec<&String> =
        args.sections.iter().filter(|id| !registry.iter().any(|s| s.id == id.as_str())).collect();
    if !unknown.is_empty() {
        let names: Vec<&str> = unknown.iter().map(|s| s.as_str()).collect();
        eprintln!("Unknown section id(s): {}", names.join(", "));
        eprintln!("Run --list-sections to see the available ids.");
        std::process::exit(2);
    }

    let scan_root = match args.root.clone() {
        // Canonical form matters: the system skip list and the mount-boundary
        // check both compare exact paths, and "/home/u/.." or a symlinked
        // root would slip past both.
        Some(root) => match root.canonicalize() {
            Ok(canonical) if canonical.is_dir() => canonical,
            _ => {
                eprintln!("--root '{}' is not a directory.", root.display());
                std::process::exit(2);
            }
        },
        None => home.clone(),
    };
    // With /home on its own partition a `--root /` walk stops at the mount
    // boundary; walk.rs picks $HOME up as a second root in that case.
    system_cleaner::walk::set_extra_root(home.clone());

    if args.dry_run {
        println!("=== DRY RUN MODE — no changes will be made ===");
    }
    println!();
    println!("Linux Full Recursive Cleanup");
    println!("Date: {}", timestamp());
    println!(
        "User: {}  Home: {}",
        std::env::var("USER").unwrap_or_default(),
        home.display()
    );
    if scan_root != home {
        println!("Scan root: {} (widened via --root)", scan_root.display());
    }

    // Resolved before the prompt, not after: these are the paths the run
    // promises not to touch, so they belong on screen while the user is
    // still deciding whether to let it run at all.
    let excludes = resolve_excludes(&args.exclude);
    for path in &excludes {
        println!("Protected: {} (--exclude)", path.display());
    }

    // A widened root is the most destructive thing this tool can do, so -y
    // does not cover it — that takes --force, which nothing sets by accident.
    let widened = scan_root != home;
    let prompt_needed = !args.dry_run && ((!args.yes && !widened) || (widened && !args.force));
    if prompt_needed {
        confirm_or_exit(&scan_root, &home);
    }

    let ctx = Ctx {
        home: home.clone(),
        scan_root: scan_root.clone(),
        dry_run: args.dry_run,
        clean_venvs: args.clean_venvs,
        prune_volumes: args.prune_volumes,
        clean_maven_repo: args.clean_maven_repo,
        sudo: std::sync::OnceLock::new(),
        excludes,
        protected: std::sync::atomic::AtomicUsize::new(0),
        skipped_foreign: std::sync::atomic::AtomicUsize::new(0),
        failures: std::sync::atomic::AtomicUsize::new(0),
    };

    // Dry-run changes nothing, so the two full home scans would only print
    // "Freed 0 MB" after several minutes of walking.
    let measure = !args.dry_run;
    let before_size = if measure { ctx::dir_size(&home) } else { 0 };

    // Explicit ids run in the order they were given, not in registry order:
    // `--section rust --section cpp` is a request to clear the target dirs
    // before sweeping what is left, and silently reversing that is surprising.
    let selected: Vec<&sections::Section> = if args.sections.is_empty() {
        registry.iter().collect()
    } else {
        let mut seen: Vec<&str> = Vec::new();
        args.sections
            .iter()
            .filter(|id| {
                let fresh = !seen.contains(&id.as_str());
                seen.push(id.as_str());
                fresh
            })
            .filter_map(|id| registry.iter().find(|s| s.id == id.as_str()))
            .collect()
    };

    for section in selected {
        header(section.title);
        (section.run)(&ctx);
    }

    header("CLEANUP COMPLETE");
    println!();
    if measure {
        let after_size = ctx::dir_size(&home);
        let freed = before_size.saturating_sub(after_size);
        println!("Summary:");
        println!("  Home dir before: {} MB", before_size / 1024 / 1024);
        println!("  Home dir after:  {} MB", after_size / 1024 / 1024);
        println!("  Freed (approx): {} MB", freed / 1024 / 1024);
    } else {
        println!("Summary: dry run — nothing was deleted, no sizes measured.");
    }
    let protected = ctx.protected.load(std::sync::atomic::Ordering::Relaxed);
    let failures = ctx.failures.load(std::sync::atomic::Ordering::Relaxed);
    let skipped = ctx.skipped_foreign.load(std::sync::atomic::Ordering::Relaxed);
    // In a dry run the summary above is a sentence, not a list, so these
    // would be indented under nothing.
    let bullet = if measure { "  " } else { "" };
    if protected > 0 {
        println!("{bullet}Protected: {protected} path(s) left alone by --exclude");
    }
    if failures > 0 {
        println!("{bullet}Failed: {failures} step(s) — see the [WARN] lines above");
    }
    if skipped > 0 {
        println!(
            "{bullet}Skipped: {skipped} path(s) owned by another user (e.g. left behind by a"
        );
        println!("{bullet}         container running as root) — rerun those with sudo yourself.");
    }
    println!();
    println!("Note: System-level frees (journal, pacman cache, nix store, /tmp) are not reflected here.");
    println!();
    println!("Next steps:");
    println!("  - Review shell RC files for stale exports/PATH entries");
    println!("  - Review tool dirs flagged in the 'env' section");
    println!("  - Run: sudo du -h --max-depth=1 / 2>/dev/null | sort -rh | head -20");
    println!("    for a broader system audit");

    // Anything calling this from a script needs to be able to tell a clean
    // run from one that warned its way through hundreds of failures.
    if failures > 0 {
        eprintln!();
        eprintln!("{failures} step(s) failed — see the [WARN] lines above.");
        std::process::exit(1);
    }
}
