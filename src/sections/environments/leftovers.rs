use crate::ctx::{Ctx, command_exists, dir_size};
use std::path::{Path, PathBuf};

/// Same roots the steam section cleans.
const STEAM_ROOTS: &[&str] =
    &[".local/share/Steam", ".steam/debian-installation", ".var/app/com.valvesoftware.Steam/.local/share/Steam"];

/// Non-Steam games added as shortcuts get app ids from this value up and
/// never have an appmanifest, so their prefixes cannot be judged orphaned.
const SHORTCUT_APPID_MIN: u64 = 1 << 31;

/// Space that is very likely junk but where deleting is a decision only the
/// user can make: each of these can hold the one copy of something.
pub fn run(ctx: &Ctx) {
    report_trash(ctx);
    report_orphan_prefixes(ctx);
    report_extra_toolchains(ctx);
    report_node_versions(ctx);
}

fn mb(path: &Path) -> u64 {
    dir_size(path) / 1024 / 1024
}

fn report_trash(ctx: &Ctx) {
    let files = ctx.home.join(".local/share/Trash/files");
    let size = mb(&files);
    if size > 0 {
        println!("Trash: {size} MB in {} — empty it once nothing there is needed.", files.display());
    }
}

/// A Proton prefix is left behind when its game is uninstalled, and it may
/// hold the only copy of saves for a game without Steam Cloud.
fn report_orphan_prefixes(ctx: &Ctx) {
    for root in STEAM_ROOTS.iter().map(|rel| ctx.home.join(rel)).filter(|root| root.is_dir()) {
        let libraries = library_paths(&root);
        let (mounted, missing): (Vec<&PathBuf>, Vec<&PathBuf>) =
            libraries.iter().partition(|lib| lib.join("steamapps").is_dir());
        let installed =
            |id: &str| mounted.iter().any(|lib| lib.join(format!("steamapps/appmanifest_{id}.acf")).is_file());
        let mut found = false;
        for lib in &mounted {
            let Ok(prefixes) = std::fs::read_dir(lib.join("steamapps/compatdata")) else {
                continue;
            };
            for prefix in prefixes.flatten() {
                let id = prefix.file_name().to_string_lossy().into_owned();
                let Ok(appid) = id.parse::<u64>() else {
                    continue;
                };
                if appid >= SHORTCUT_APPID_MIN || installed(&id) {
                    continue;
                }
                if !found {
                    println!("Proton prefixes of games no longer installed (saves may live here):");
                    found = true;
                }
                println!("  {} ({} MB)", prefix.path().display(), mb(&prefix.path()));
            }
        }
        if found && !missing.is_empty() {
            println!("  Not mounted, so games installed there look uninstalled too:");
            for lib in missing {
                println!("    {}", lib.display());
            }
        }
    }
}

/// The `"path"` entries of `steamapps/libraryfolders.vdf`, the Steam root
/// itself included.
fn library_paths(root: &Path) -> Vec<PathBuf> {
    let Ok(vdf) = std::fs::read_to_string(root.join("steamapps/libraryfolders.vdf")) else {
        return vec![root.to_path_buf()];
    };
    vdf.lines()
        .filter_map(|line| line.trim().strip_prefix("\"path\""))
        .map(|value| PathBuf::from(value.trim().trim_matches('"')))
        .collect()
}

/// Toolchains other than the default, which builds pin with a
/// rust-toolchain.toml and nothing ever uninstalls.
fn report_extra_toolchains(ctx: &Ctx) {
    if !command_exists("rustup") {
        return;
    }
    let Some(list) = ctx.query("rustup", &["toolchain", "list"]) else {
        return;
    };
    let toolchains = ctx.home.join(".rustup/toolchains");
    let extra: Vec<&str> = list
        .lines()
        .filter(|line| !line.contains("(default)") && !line.contains("(active"))
        .filter_map(|line| line.split_whitespace().next())
        .collect();
    if extra.is_empty() {
        return;
    }
    println!("rustup toolchains besides the default (a rust-toolchain.toml may pin them):");
    for name in extra {
        println!("  {name} ({} MB) — rustup toolchain uninstall {name}", mb(&toolchains.join(name)));
    }
}

fn report_node_versions(ctx: &Ctx) {
    let Ok(entries) = std::fs::read_dir(ctx.home.join(".nvm/versions/node")) else {
        return;
    };
    let mut versions: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
    if versions.len() < 2 {
        return;
    }
    versions.sort();
    println!("Node versions installed with nvm:");
    for version in versions {
        let name = version.file_name().unwrap_or_default().to_string_lossy().into_owned();
        println!("  {name} ({} MB) — nvm uninstall {name}", mb(&version));
    }
}
