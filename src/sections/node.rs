use crate::ctx::{Ctx, command_exists};
use crate::walk::{find_dirs, find_files};

pub fn run(ctx: &Ctx) {
    // `<prefix>/lib/node_modules` is npm's global install layout (nvm, fnm,
    // ~/.local, /usr). Deleting one of those uninstalls every globally
    // installed CLI, so only project-local node_modules match.
    find_dirs(&ctx.scan_root, &[], |p, name| {
        name == "node_modules"
            && p.parent().and_then(|parent| parent.file_name()) != Some(std::ffi::OsStr::new("lib"))
    })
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
