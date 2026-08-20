use crate::ctx::{Ctx, command_exists};
use crate::walk::find_dirs;

pub fn run(ctx: &Ctx) {
    if command_exists("go") {
        ctx.run_cmd("go", &["clean", "-cache"]);
        ctx.run_cmd("go", &["clean", "-modcache"]);
        ctx.run_cmd("go", &["clean", "-testcache"]);
    }

    ctx.remove_dir(&ctx.home.join(".cache/go-build"));
    find_dirs(&ctx.scan_root, &[], |_, name| name == "go-build").iter().for_each(|d| ctx.remove_dir(d));
}
