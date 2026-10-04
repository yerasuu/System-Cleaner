use super::distro::{self, Distro};
use crate::ctx::Ctx;
use std::path::Path;
use std::time::{Duration, SystemTime};
use walkdir::WalkDir;

const TEMP_FILE_MAX_AGE: Duration = Duration::from_secs(7 * 24 * 3600);

/// Sweep every file under `root` that has not been touched in
/// `TEMP_FILE_MAX_AGE`, then the directories the sweep left empty. Public so
/// a test can point it somewhere other than /tmp.
///
/// Log/service cleanup is distro/init-specific and lives in each
/// `distro::<name>::init` module — thumbnails and /tmp are universal.
pub fn run(ctx: &Ctx) {
    match distro::detect() {
        Some(Distro::Arch) => distro::arch::init::run(ctx),
        Some(Distro::Debian) => distro::debian::init::run(ctx),
        Some(Distro::Fedora) => distro::fedora::init::run(ctx),
        Some(Distro::Suse) => distro::suse::init::run(ctx),
        Some(Distro::Alpine) => distro::alpine::init::run(ctx),
        Some(Distro::SteamOs) => distro::steamos::init::run(ctx),
        None => println!("Unknown distro — skipping log/service cleanup."),
    }

    ctx.remove_dir(&ctx.home.join(".cache/thumbnails"));

    clean_old_temp_files(ctx, Path::new("/tmp"));
    clean_old_temp_files(ctx, Path::new("/var/tmp"));
}

pub fn clean_old_temp_files(ctx: &Ctx, root: &Path) {
    let Ok(now) = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH) else {
        return;
    };
    // Directory ages are captured on the way down, before anything is
    // deleted: removing the files inside a directory bumps its mtime to now,
    // so a check after the sweep would call every emptied directory fresh.
    let mut stale_dirs: Vec<std::path::PathBuf> = Vec::new();
    for entry in WalkDir::new(root).same_file_system(true).into_iter().filter_map(|e| e.ok()) {
        let Ok(metadata) = entry.metadata() else { continue };
        if entry.file_type().is_dir() {
            // mtime only, never atime: walking a directory is a read, and
            // under relatime that read updates its atime — every directory
            // this loop visits would look freshly touched.
            let age = metadata.modified().ok().and_then(|m| age_since(m, now));
            if entry.depth() > 0 && age.is_some_and(|age| age >= TEMP_FILE_MAX_AGE) {
                stale_dirs.push(entry.path().to_path_buf());
            }
            continue;
        }
        // A symlink is judged by its own mtime — WalkDir does not follow
        // links, so `metadata` is the lstat of the link itself and a
        // dangling one has no target to stat at all. Without this branch
        // they were the one thing the sweep could never collect.
        if entry.file_type().is_symlink() {
            let age = metadata.modified().ok().and_then(|m| age_since(m, now));
            if age.is_some_and(|age| age >= TEMP_FILE_MAX_AGE) {
                ctx.remove_file(entry.path());
            }
            continue;
        }
        // Sockets and fifos are left alone: a stale-looking one may still be
        // the endpoint something is listening on.
        if !entry.file_type().is_file() {
            continue;
        }
        // Most filesystems mount with relatime, so atime stops tracking reads
        // within the same day — a file in active use can look untouched.
        // Taking the newer of atime/mtime keeps those out of the sweep.
        let touched = match (metadata.accessed(), metadata.modified()) {
            (Ok(a), Ok(m)) => a.max(m),
            (Ok(a), Err(_)) => a,
            (Err(_), Ok(m)) => m,
            (Err(_), Err(_)) => continue,
        };
        if age_since(touched, now).is_some_and(|age| age >= TEMP_FILE_MAX_AGE) {
            ctx.remove_file(entry.path());
        }
    }

    // Deepest first, so a directory emptied by the sweep above is gone before
    // its parent is considered. Non-empty ones simply fail and stay.
    //
    // The age gate matters as much here as it does for files: an empty
    // directory is a standard locking primitive (`mkdir` succeeds for exactly
    // one process), and removing a fresh one breaks the mutual exclusion it
    // was providing.
    stale_dirs.sort_by_key(|d| std::cmp::Reverse(d.components().count()));
    for dir in &stale_dirs {
        ctx.remove_empty_dir(dir);
    }
}

fn age_since(instant: SystemTime, now: Duration) -> Option<Duration> {
    now.checked_sub(instant.duration_since(SystemTime::UNIX_EPOCH).ok()?)
}
