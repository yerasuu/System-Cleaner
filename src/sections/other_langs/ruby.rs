use crate::ctx::{command_exists, Ctx};
use crate::walk::{find_dirs, parent_has_marker};

pub fn run(ctx: &Ctx) {
    if command_exists("gem") {
        ctx.run_cmd("gem", &["cleanup"]);
    }
    // ~/.bundle/config carries credentials for private gem sources; only a
    // .bundle next to a Gemfile is project-local state worth dropping.
    find_dirs(&ctx.scan_root, &[], |p, name| name == ".bundle" && parent_has_marker(p, &["Gemfile"]))
        .iter()
        .for_each(|d| ctx.remove_dir(d));
    find_dirs(&ctx.scan_root, &[], |p, name| name == "vendor" && parent_has_marker(p, &["Gemfile"]))
        .iter()
        .for_each(|d| ctx.remove_dir(d));
}
