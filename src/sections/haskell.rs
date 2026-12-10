use crate::ctx::{Ctx, command_exists};
use crate::walk::{find_dirs, parent_has_marker};

pub fn run(ctx: &Ctx) {
    // `stack clean` and `cabal clean` act on the current working directory —
    // whatever the user happened to launch this from — while every other
    // section works over the scan root. The build dirs those commands remove
    // are matched directly below instead, so the project a run cleans no
    // longer depends on where it was started.
    if command_exists("ghcup") {
        let mut ghcup = ctx.tool_paths(&[".ghcup"], &[("GHCUP_INSTALL_BASE_PREFIX", ".ghcup")]);
        // With GHCUP_USE_XDG_DIRS set ghcup keeps its data and cache in the
        // XDG dirs instead.
        if std::env::var_os("GHCUP_USE_XDG_DIRS").is_some() {
            ghcup.extend(ctx.tool_paths(
                &[".local/share/ghcup", ".cache/ghcup"],
                &[("XDG_DATA_HOME", "ghcup"), ("XDG_CACHE_HOME", "ghcup")],
            ));
        }
        ctx.run_cmd_on("ghcup", &["gc", "-h"], &ghcup);
        ctx.run_cmd_on("ghcup", &["gc", "-c"], &ghcup);
    }

    find_dirs(&ctx.scan_root, &[], |_, name| name == "dist-newstyle").iter().for_each(|d| ctx.remove_dir(d));
    find_dirs(&ctx.scan_root, &[], |p, name| {
        name == ".stack-work" && parent_has_marker(p, &["stack.yaml", "package.yaml"])
    })
    .iter()
    .for_each(|d| ctx.remove_dir(d));
    find_dirs(&ctx.scan_root, &[], |p, name| name == "dist" && parent_has_marker(p, &["*.cabal"]))
        .iter()
        .for_each(|d| ctx.remove_dir(d));
}
