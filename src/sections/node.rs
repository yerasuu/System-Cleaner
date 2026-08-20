use crate::ctx::{Ctx, command_exists};
use crate::walk::{find_dirs, find_files};

/// True for the layouts package managers use to hold *globally* installed
/// CLIs, where removing node_modules uninstalls every one of them:
/// `<prefix>/lib/node_modules` (npm, nvm, fnm) and the `global/` trees pnpm
/// (`~/.local/share/pnpm/global/5/node_modules`) and yarn
/// (`~/.config/yarn/global/node_modules`) use.
fn is_global_store(path: &std::path::Path) -> bool {
    let mut ancestors: Vec<&str> =
        path.components().filter_map(|c| c.as_os_str().to_str()).collect();
    ancestors.pop(); // the node_modules component itself
    ancestors.last() == Some(&"lib") || ancestors.iter().any(|c| *c == "global")
}

pub fn run(ctx: &Ctx) {
    find_dirs(&ctx.scan_root, &[], |p, name| name == "node_modules" && !is_global_store(p))
        .iter()
        .for_each(|d| ctx.remove_dir(d));

    if command_exists("npm") {
        ctx.run_cmd("npm", &["cache", "clean", "--force"]);
    }
    ctx.remove_dir(&ctx.home.join(".npm/_cacache"));
    ctx.remove_dir(&ctx.home.join(".npm/_logs"));

    if command_exists("yarn") {
        ctx.run_cmd("yarn", &["cache", "clean"]);
    }
    ctx.remove_dir(&ctx.home.join(".cache/yarn"));
    ctx.remove_dir(&ctx.home.join(".yarn/cache"));

    if command_exists("pnpm") {
        ctx.run_cmd("pnpm", &["store", "prune"]);
    }
    ctx.remove_dir(&ctx.home.join(".local/share/pnpm/store"));

    ctx.remove_dir(&ctx.home.join(".bun/install/cache"));

    find_files(&ctx.scan_root, &["node_modules"], |_, name| name.ends_with(".tsbuildinfo"))
        .iter()
        .for_each(|f| ctx.remove_file(f));
}
