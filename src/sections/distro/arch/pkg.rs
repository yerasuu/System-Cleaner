use crate::ctx::{command_exists, Ctx};
use std::path::Path;
use std::time::{Duration, SystemTime};

/// A partial download younger than this may belong to a transfer that is
/// still running, so it is left alone.
const PARTIAL_MIN_AGE: Duration = Duration::from_secs(3600);

/// Removing a package can orphan the dependencies only it required, so one
/// `-Qtdq` pass never clears the whole chain. Bounded because the user can
/// decline pacman's prompt, which would otherwise leave the same list on
/// screen forever.
const MAX_ORPHAN_ROUNDS: usize = 5;

pub fn run(ctx: &Ctx) {
    remove_orphans(ctx);
    remove_partial_downloads(ctx);

    // Keep last 3 versions of installed packages, purge everything for
    // packages no longer installed. paccache ships in pacman-contrib, which
    // is not pulled in by a base install.
    if command_exists("paccache") {
        let cache = [std::path::PathBuf::from("/var/cache/pacman/pkg")];
        ctx.run_cmd_on("sudo", &["paccache", "-r"], &cache);
        ctx.run_cmd_on("sudo", &["paccache", "-ruk0"], &cache);
    } else {
        println!("paccache not installed (pacman-contrib) — skipping cache trim.");
    }
}

fn remove_orphans(ctx: &Ctx) {
    let mut previous = String::new();
    for round in 0..MAX_ORPHAN_ROUNDS {
        let orphans = ctx.query("pacman", &["-Qtdq"]).unwrap_or_default();
        if orphans.is_empty() {
            if round == 0 {
                println!("No orphaned packages found.");
            }
            return;
        }
        // Nothing changed since the last pass: either the removal was
        // declined or it failed, and repeating it just asks again.
        if orphans == previous {
            return;
        }
        println!("Found orphaned packages:");
        println!("{orphans}");
        // No --noconfirm here on purpose — pacman's own removal prompt is
        // the last safety check before packages actually get removed.
        let mut args: Vec<&str> = vec!["pacman", "-Rns"];
        args.extend(orphans.lines());
        // sudo + real argv — each package name is its own argument, no
        // string interpolation, so package names can't break out of quoting.
        ctx.run_cmd("sudo", &args);
        // A dry run removes nothing, so the next query would return the very
        // same list and print it again.
        if ctx.dry_run {
            return;
        }
        previous = orphans;
    }
}

/// pacman leaves partial downloads ("download-XXXXXX") in its cache when a
/// transfer is interrupted; paccache and `pacman -Sc` then fail on each one
/// with "could not open file ...: Error reading fd 7". They belong to no
/// package and nothing can resume them, so clear them first. Owned by the
/// alpm user, hence sudo + a real argv (never a shell glob).
fn remove_partial_downloads(ctx: &Ctx) {
    // pacman holds this lock for the whole transaction; if it exists another
    // pacman is running and its in-flight downloads are not ours to delete.
    if Path::new("/var/lib/pacman/db.lck").exists() {
        println!("pacman is running (db.lck present) — leaving partial downloads alone.");
        return;
    }

    let (files, dirs) = stale_partial_downloads(Path::new("/var/cache/pacman/pkg"));
    ctx.run_cmd_batched("sudo", &["rm", "-f"], &files);
    // pacman 7 downloads into a directory per transfer, so an interrupted one
    // leaves `download-XXXXXX/` behind, not a file — `rm -f` on it fails with
    // "Is a directory" and the leftover survives every run.
    ctx.run_cmd_batched("sudo", &["rm", "-rf"], &dirs);
}

/// The stale `download-*` leftovers in `cache`, split by what `rm` needs:
/// plain files first, directories second. Split rather than running `rm -rf`
/// over everything, so recursive removal only ever reaches an entry that was
/// checked to be a directory.
///
/// `DirEntry::file_type` does not follow symlinks, so a link is classified as
/// a link and lands in the `-f` batch, which unlinks it without touching
/// whatever it points at.
pub fn stale_partial_downloads(cache: &Path) -> (Vec<String>, Vec<String>) {
    let Ok(entries) = std::fs::read_dir(cache) else {
        return (Vec::new(), Vec::new());
    };
    let mut files = Vec::new();
    let mut dirs = Vec::new();
    for entry in entries.flatten() {
        if !entry.file_name().to_string_lossy().starts_with("download-") {
            continue;
        }
        if !is_stale(&entry) {
            continue;
        }
        let path = entry.path().to_string_lossy().into_owned();
        match entry.file_type() {
            Ok(kind) if kind.is_dir() => dirs.push(path),
            Ok(_) => files.push(path),
            // Unreadable type: leave it alone rather than guess at `rm -rf`.
            Err(_) => {}
        }
    }
    (files, dirs)
}

fn is_stale(entry: &std::fs::DirEntry) -> bool {
    entry
        .metadata()
        .and_then(|m| m.modified())
        .ok()
        .and_then(|modified| SystemTime::now().duration_since(modified).ok())
        .is_some_and(|age| age >= PARTIAL_MIN_AGE)
}
