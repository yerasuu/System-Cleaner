use crate::ctx::{Ctx, command_exists, older_than};
use std::time::Duration;

/// Same cold rule the system section applies to /tmp.
const SCOPED_DIR_MIN_AGE: Duration = Duration::from_secs(7 * 24 * 3600);

pub fn run(ctx: &Ctx) {
    clean_app_caches(ctx);

    // No -y on purpose: flatpak lists the runtimes it is about to drop and
    // asks, the same last check pacman's removal prompt gives.
    if command_exists("flatpak") {
        let installs = ctx.tool_paths(&["/var/lib/flatpak", ".local/share/flatpak"], &[("XDG_DATA_HOME", "flatpak")]);
        ctx.run_cmd_on("flatpak", &["uninstall", "--unused"], &installs);
    } else {
        println!("flatpak not installed — skipping unused runtime removal.");
    }
}

/// Every Flatpak app gets ~/.var/app/<id>/cache as its XDG_CACHE_HOME, so a
/// sandboxed browser's cache never shows up under ~/.cache. Its contents are
/// removed, not the directory itself, which is bind-mounted into any running
/// instance of the app.
fn clean_app_caches(ctx: &Ctx) {
    let Ok(apps) = std::fs::read_dir(ctx.home.join(".var/app")) else {
        return;
    };
    for app in apps.flatten() {
        let cache = app.path().join("cache");
        // The app owns ~/.var/app/<id> and can replace either directory
        // with a link to anywhere; emptying "its cache" through one would
        // delete files the sandbox never gave it access to.
        let real_dir = |path: &std::path::Path| std::fs::symlink_metadata(path).is_ok_and(|m| m.is_dir());
        if !real_dir(&app.path()) || !real_dir(&cache) {
            continue;
        }
        let Ok(entries) = std::fs::read_dir(&cache) else {
            continue;
        };
        for entry in entries.flatten() {
            // Mounted as the app's /tmp: sockets and lock files of a running
            // instance live there.
            if entry.file_name() == "tmp" {
                continue;
            }
            // Chromium's per-process temp dirs, holding a running instance's
            // singleton socket; it removes them on exit, so only a crashed
            // run's leftovers ever go cold.
            if entry.file_name().to_string_lossy().starts_with("scoped_dir")
                && !older_than(&entry.path(), SCOPED_DIR_MIN_AGE)
            {
                continue;
            }
            match entry.file_type() {
                Ok(kind) if kind.is_dir() => ctx.remove_dir(&entry.path()),
                Ok(_) => ctx.remove_file(&entry.path()),
                Err(_) => {}
            }
        }
    }
}
