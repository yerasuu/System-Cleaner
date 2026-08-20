use crate::ctx::Ctx;
use crate::walk::find_dirs;

pub fn run(ctx: &Ctx) {
    find_dirs(&ctx.scan_root, &[], |_, name| name == "nimcache").iter().for_each(|d| ctx.remove_dir(d));
}
