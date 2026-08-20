use super::distro::{self, Distro};
use crate::ctx::Ctx;
use std::path::Path;
use std::time::{Duration, SystemTime};
use walkdir::WalkDir;

const TEMP_FILE_MAX_AGE: Duration = Duration::from_secs(7 * 24 * 3600);

/// Log/service cleanup is distro/init-specific and lives in each
/// `distro::<name>::init` module — thumbnails and /tmp are universal.
pub fn run(ctx: &Ctx) {
    match distro::detect() {
        Some(Distro::Arch) => distro::arch::init::run(ctx),
        Some(Distro::Debian) => distro::debian::init::run(ctx),
        Some(Distro::Fedora) => distro::fedora::init::run(ctx),
        Some(Distro::Suse) => distro::suse::init::run(ctx),
        Some(Distro::Alpine) => distro::alpine::init::run(ctx),
        None => println!("Unknown distro — skipping log/service cleanup."),
    }

    ctx.remove_dir(&ctx.home.join(".cache/thumbnails"));

    clean_old_temp_files(ctx, Path::new("/tmp"));
    clean_old_temp_files(ctx, Path::new("/var/tmp"));
}

fn clean_old_temp_files(ctx: &Ctx, root: &Path) {
    let Ok(now) = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH) else {
        return;
    };
    for entry in WalkDir::new(root).same_file_system(true).into_iter().filter_map(|e| e.ok()) {
        if !entry.file_type().is_file() {
            continue;
        }
        let Ok(metadata) = entry.metadata() else { continue };
        // Most filesystems mount with relatime, so atime stops tracking reads
        // within the same day — a file in active use can look untouched.
        // Taking the newer of atime/mtime keeps those out of the sweep.
        let touched = match (metadata.accessed(), metadata.modified()) {
            (Ok(a), Ok(m)) => a.max(m),
            (Ok(a), Err(_)) => a,
            (Err(_), Ok(m)) => m,
            (Err(_), Err(_)) => continue,
        };
        let Ok(touched_since_epoch) = touched.duration_since(SystemTime::UNIX_EPOCH) else { continue };
        let Some(age) = now.checked_sub(touched_since_epoch) else { continue };
        if age >= TEMP_FILE_MAX_AGE {
            ctx.remove_file(entry.path());
        }
    }
}
