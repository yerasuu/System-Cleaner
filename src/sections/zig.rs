use crate::ctx::Ctx;
use crate::walk::find_dirs;

pub fn run(ctx: &Ctx) {
    // Zig 0.12 renamed the per-project cache to ".zig-cache"; matching only
    // the old undotted name meant every modern project kept its cache.
    find_dirs(&ctx.scan_root, &[], |_, name| name == "zig-cache" || name == ".zig-cache")
        .iter()
        .for_each(|d| ctx.remove_dir(d));
    find_dirs(&ctx.scan_root, &[], |_, name| name == "zig-out").iter().for_each(|d| ctx.remove_dir(d));
    ctx.remove_dir(&ctx.home.join(".cache/zig"));
}
