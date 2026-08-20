use crate::ctx::{command_exists, Ctx};
use crate::walk::{find_dirs, parent_has_marker};

pub fn run(ctx: &Ctx) {
    if command_exists("gem") {
        ctx.run_cmd("gem", &["cleanup"]);
    }
    find_dirs(&ctx.scan_root, &[], |_, name| name == ".bundle").iter().for_each(|d| ctx.remove_dir(d));
    find_dirs(&ctx.scan_root, &[], |p, name| name == "vendor" && parent_has_marker(p, &["Gemfile"]))
        .iter()
        .for_each(|d| ctx.remove_dir(d));
}
