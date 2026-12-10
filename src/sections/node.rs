use crate::ctx::{Ctx, command_exists};
use crate::walk::{find_dirs, find_files, parent_has_marker};

/// Application data trees. A node_modules in here belongs to installed
/// software that vendors its own dependencies — a VS Code extension, an
/// Electron app's native modules — not to a project of yours. `npm install`
/// cannot bring those back: the application itself has to be reinstalled.
const APP_DATA: &[&str] = &[
    ".config",
    ".local",
    ".cache",
    ".var",
    ".vscode",
    ".vscode-oss",
    ".vscode-server",
    "snap",
];

/// Files that mark the parent as a real project root. Without one of them a
/// node_modules is vendored payload rather than something a package manager
/// can reinstall from a manifest.
const PROJECT_MARKERS: &[&str] =
    &["package.json", "deno.json", "deno.jsonc", "bun.lockb", "pnpm-workspace.yaml"];

/// True for the layouts package managers use to hold *globally* installed
/// CLIs, where removing node_modules uninstalls every one of them:
/// `<prefix>/lib/node_modules` (npm, nvm, fnm) and the `global/` trees pnpm
/// (`~/.local/share/pnpm/global/5/node_modules`) and yarn
/// (`~/.config/yarn/global/node_modules`) use. Yarn writes a package.json
/// into that global dir, so the project-marker check alone would match it.
///
/// Anything *inside* another node_modules counts too: those are the
/// dependencies of an installed package, never a project of yours. In a
/// project the outer node_modules matches first and takes its subtree with
/// it, so this only bites inside a global prefix — where the walk used to go
/// past `lib/node_modules` and delete `npm/node_modules`, leaving node with a
/// broken npm (and every global CLI with missing dependencies).
fn is_global_store(path: &std::path::Path) -> bool {
    let mut ancestors: Vec<&str> =
        path.components().filter_map(|c| c.as_os_str().to_str()).collect();
    ancestors.pop(); // the node_modules component itself
    ancestors.last() == Some(&"lib") || ancestors.contains(&"global") || ancestors.contains(&"node_modules")
}

pub fn run(ctx: &Ctx) {
    find_dirs(&ctx.scan_root, APP_DATA, |p, name| {
        name == "node_modules" && !is_global_store(p) && parent_has_marker(p, PROJECT_MARKERS)
    })
    .iter()
    .for_each(|d| ctx.remove_dir(d));

    if command_exists("npm") {
        let mut cache = ctx.tool_paths(&[".npm/_cacache"], &[("npm_config_cache", ""), ("NPM_CONFIG_CACHE", "")]);
        // `cache=` in an .npmrc moves it without any env var.
        cache.extend(ctx.queried_paths("npm", &["config", "get", "cache"]));
        ctx.run_cmd_on("npm", &["cache", "clean", "--force"], &cache);
    }
    ctx.remove_dir(&ctx.home.join(".npm/_cacache"));
    ctx.remove_dir(&ctx.home.join(".npm/_logs"));

    if command_exists("yarn") {
        let mut cache = ctx.tool_paths(
            &[".cache/yarn", ".yarn/berry/cache"],
            &[("XDG_CACHE_HOME", "yarn"), ("YARN_CACHE_FOLDER", "")],
        );
        // Berry answers the first (cacheFolder in .yarnrc.yml), classic the
        // second; each prints nothing usable for the other.
        cache.extend(ctx.queried_paths("yarn", &["config", "get", "cacheFolder"]));
        cache.extend(ctx.queried_paths("yarn", &["cache", "dir"]));
        ctx.run_cmd_on("yarn", &["cache", "clean"], &cache);
    }
    ctx.remove_dir(&ctx.home.join(".cache/yarn"));
    ctx.remove_dir(&ctx.home.join(".yarn/cache"));

    if command_exists("pnpm") {
        // ~/.pnpm-store is where pnpm before v7 kept it; `store-dir` in an
        // .npmrc puts it anywhere, which only `pnpm store path` reports.
        let mut store = ctx.tool_paths(
            &[".local/share/pnpm/store", ".pnpm-store"],
            &[("XDG_DATA_HOME", "pnpm/store"), ("PNPM_HOME", "")],
        );
        store.extend(ctx.queried_paths("pnpm", &["store", "path"]));
        ctx.run_cmd_on("pnpm", &["store", "prune"], &store);
    }
    ctx.remove_dir(&ctx.home.join(".local/share/pnpm/store"));

    ctx.remove_dir(&ctx.home.join(".bun/install/cache"));

    let skip: Vec<&str> = APP_DATA.iter().copied().chain(["node_modules"]).collect();
    find_files(&ctx.scan_root, &skip, |_, name| name.ends_with(".tsbuildinfo"))
        .iter()
        .for_each(|f| ctx.remove_file(f));
}
