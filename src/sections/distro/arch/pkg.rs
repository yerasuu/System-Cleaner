use crate::ctx::Ctx;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// A partial download younger than this may belong to a transfer that is
/// still running, so it is left alone.
const PARTIAL_MIN_AGE: Duration = Duration::from_secs(3600);

pub fn run(ctx: &Ctx) {
    let orphans = ctx.query("pacman", &["-Qtdq"]).unwrap_or_default();
    if orphans.is_empty() {
        println!("No orphaned packages found.");
    } else {
        println!("Found orphaned packages:");
        println!("{orphans}");
        // No --noconfirm here on purpose — pacman's own removal prompt is
        // the last safety check before packages actually get removed.
        let mut args: Vec<&str> = vec!["pacman", "-Rns"];
        let pkgs: Vec<&str> = orphans.lines().collect();
        args.extend(pkgs);
        // sudo + real argv — each package name is its own argument, no
        // string interpolation, so package names can't break out of quoting.
        ctx.run_cmd("sudo", &args);
    }

    remove_partial_downloads(ctx);

    // Keep last 3 versions of installed packages, purge everything for
    // packages no longer installed.
    ctx.run_cmd("sudo", &["paccache", "-r"]);
    ctx.run_cmd("sudo", &["paccache", "-ruk0"]);
}

/// pacman leaves partial downloads ("download-XXXXXX") in its cache when a
/// transfer is interrupted; paccache and `pacman -Sc` then fail on each one
/// with "could not open file ...: Error reading fd 7". They belong to no
/// package and nothing can resume them, so clear them first. Root-owned,
/// hence sudo + a real argv (never a shell glob).
fn remove_partial_downloads(ctx: &Ctx) {
    // pacman holds this lock for the whole transaction; if it exists another
    // pacman is running and its in-flight downloads are not ours to delete.
    if Path::new("/var/lib/pacman/db.lck").exists() {
        println!("pacman is running (db.lck present) — leaving partial downloads alone.");
        return;
    }

    let cache = Path::new("/var/cache/pacman/pkg");
    let Ok(entries) = std::fs::read_dir(cache) else {
        return;
    };
    let stale: Vec<PathBuf> = entries
        .filter_map(|e| e.ok())
        .filter(|e| e.file_name().to_string_lossy().starts_with("download-"))
        .filter(|e| is_stale(e))
        .map(|e| e.path())
        .collect();
    if stale.is_empty() {
        return;
    }
    let paths: Vec<String> = stale.iter().map(|p| p.to_string_lossy().into_owned()).collect();
    let mut args: Vec<&str> = vec!["rm", "-f"];
    args.extend(paths.iter().map(|s| s.as_str()));
    ctx.run_cmd("sudo", &args);
}

fn is_stale(entry: &std::fs::DirEntry) -> bool {
    entry
        .metadata()
        .and_then(|m| m.modified())
        .ok()
        .and_then(|modified| SystemTime::now().duration_since(modified).ok())
        .is_some_and(|age| age >= PARTIAL_MIN_AGE)
}
