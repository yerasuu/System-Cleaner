use crate::ctx::Ctx;
use crate::walk::{find_dirs, parent_has_marker};

pub fn run(ctx: &Ctx) {
    find_dirs(&ctx.scan_root, &[], |p, name| name == "build" && parent_has_marker(p, &["pubspec.yaml"]))
        .iter()
        .for_each(|d| ctx.remove_dir(d));
    // .dart_tool holds the resolved package graph; without it the next
    // build stops and asks for `dart pub get`, which needs the network.
    if ctx.clean_venvs {
        find_dirs(&ctx.scan_root, &[], |_, name| name == ".dart_tool")
            .iter()
            .for_each(|d| ctx.remove_dir(d));
    }
    ctx.remove_dir(&ctx.home.join(".pub-cache/hosted"));
    ctx.remove_dir(&ctx.home.join(".pub-cache/git"));
}
