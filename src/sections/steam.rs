use crate::ctx::{Ctx, older_than};
use std::path::PathBuf;
use std::time::Duration;

/// Native, Debian-packaged and Flatpak Steam. `~/.steam/steam` is only a
/// symlink to one of these, so it is not listed.
const STEAM_ROOTS: &[&str] =
    &[".local/share/Steam", ".steam/debian-installation", ".var/app/com.valvesoftware.Steam/.local/share/Steam"];

/// `config/htmlcache` is the Steam client's whole CEF profile — its cookies
/// and IndexedDB are the store and community login — so only the parts
/// Chromium rebuilds by itself are removed, never the directory.
const CEF_CACHES: &[&str] = &[
    "Default/Cache",
    "Default/Code Cache",
    "Default/GPUCache",
    "Default/DawnGraphiteCache",
    "Default/DawnWebGPUCache",
    "GrShaderCache",
    "GraphiteDawnCache",
    "ShaderCache",
];

/// Steam rotates each log to `.previous` itself, but runtime system-info
/// reports and crash dumps are written once and never pruned.
const LOG_MIN_AGE: Duration = Duration::from_secs(7 * 24 * 3600);

pub fn run(ctx: &Ctx) {
    let roots = steam_roots(ctx);
    if roots.is_empty() {
        println!("No Steam install found — skipping.");
        return;
    }
    for root in roots {
        for cache in CEF_CACHES {
            ctx.remove_dir(&root.join("config/htmlcache").join(cache));
        }
        // Store and community page responses. librarycache next to it is
        // the library artwork, which shows up blank until refetched.
        ctx.remove_dir(&root.join("appcache/httpcache"));
        remove_cold_files(ctx, &root.join("logs"));
        remove_cold_files(ctx, &root.join("dumps"));
    }
}

/// Canonicalized so a root reached through two of the listed paths is
/// cleaned once.
fn steam_roots(ctx: &Ctx) -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = Vec::new();
    for root in STEAM_ROOTS.iter().filter_map(|rel| ctx.home.join(rel).canonicalize().ok()) {
        if root.is_dir() && !roots.contains(&root) {
            roots.push(root);
        }
    }
    roots
}

fn remove_cold_files(ctx: &Ctx, dir: &std::path::Path) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for path in entries.flatten().map(|entry| entry.path()) {
        if path.is_file() && older_than(&path, LOG_MIN_AGE) {
            ctx.remove_file(&path);
        }
    }
}
