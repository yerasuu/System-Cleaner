use crate::ctx::{Ctx, command_exists};
use crate::walk::{find_dirs, parent_has_marker};

pub fn run(ctx: &Ctx) {
    if command_exists("stack") {
        // --full wipes .stack-work entirely; "--workdir" is a value-taking
        // global flag and errored out on every run.
        ctx.run_cmd("stack", &["clean", "--full"]);
    }
    if command_exists("cabal") {
        ctx.run_cmd("cabal", &["clean"]);
    }
    if command_exists("ghcup") {
        ctx.run_cmd("ghcup", &["gc", "-h"]);
        ctx.run_cmd("ghcup", &["gc", "-c"]);
    }

    find_dirs(&ctx.scan_root, &[], |_, name| name == "dist-newstyle").iter().for_each(|d| ctx.remove_dir(d));
    find_dirs(&ctx.scan_root, &[], |p, name| name == "dist" && parent_has_marker(p, &["*.cabal"]))
        .iter()
        .for_each(|d| ctx.remove_dir(d));
}
