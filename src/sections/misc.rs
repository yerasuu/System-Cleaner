use crate::ctx::Ctx;

const CACHE_DIRS: &[&str] = &[
    ".cache/mozilla",
    ".cache/chromium",
    ".cache/google-chrome",
    ".cache/BraveSoftware",
    ".cache/discord",
    ".cache/spotify",
    ".cache/steam",
    ".cache/winetricks",
];

/// What Chromium writes into an Electron app's profile that it rebuilds on
/// its own: HTTP cache, compiled JS, shader caches and service-worker caches.
/// Cookies, Local Storage and IndexedDB sit right next to them and are the
/// app's login and data, so nothing outside this list is touched.
const CHROMIUM_CACHES: &[&str] = &[
    "Cache",
    "Code Cache",
    "GPUCache",
    "DawnCache",
    "DawnGraphiteCache",
    "DawnWebGPUCache",
    "Service Worker/CacheStorage",
    "Service Worker/ScriptCache",
];

pub fn run(ctx: &Ctx) {
    for dir in CACHE_DIRS {
        ctx.remove_dir(&ctx.home.join(dir));
    }
    clean_electron_profiles(ctx);
    clean_updater_downloads(ctx);
}

/// Electron apps keep their Chromium profile in ~/.config/<app>, not under
/// ~/.cache, so discord alone held a gigabyte the cache list never reached.
/// `Cache` is far too common a name to delete on sight, so a profile is only
/// recognized by `GPUCache` — a name nothing but Chromium uses.
fn clean_electron_profiles(ctx: &Ctx) {
    let Ok(entries) = std::fs::read_dir(ctx.home.join(".config")) else {
        return;
    };
    for profile in entries.flatten().map(|entry| entry.path()) {
        if !profile.join("GPUCache").is_dir() {
            continue;
        }
        for cache in CHROMIUM_CACHES {
            ctx.remove_dir(&profile.join(cache));
        }
    }
}

/// electron-updater stages each update in ~/.cache/<app>-updater/pending and
/// downloads it again if it is missing, so the staged copy is pure cache.
fn clean_updater_downloads(ctx: &Ctx) {
    let Ok(entries) = std::fs::read_dir(ctx.home.join(".cache")) else {
        return;
    };
    for entry in entries.flatten() {
        if entry.file_name().to_string_lossy().ends_with("-updater") {
            ctx.remove_dir(&entry.path().join("pending"));
        }
    }
}
