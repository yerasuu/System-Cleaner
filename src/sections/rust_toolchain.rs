use crate::ctx::{Ctx, command_exists};
use crate::walk::{find_dirs, parent_has_marker};

pub fn run(ctx: &Ctx) {
    clean_targets(ctx);

    // Registry cache — keeps ~/.cargo/config, only clears downloaded crates.
    ctx.remove_dir(&ctx.home.join(".cargo/registry/cache"));
    ctx.remove_dir(&ctx.home.join(".cargo/registry/src"));
    ctx.remove_dir(&ctx.home.join(".cargo/git/checkouts"));

    // `cargo cache` comes from the cargo-cache crate — gating on `cargo`
    // alone meant a guaranteed warning on every machine without it.
    if command_exists("cargo-cache") {
        ctx.run_cmd("cargo", &["cache", "-a"]);
    }
}

fn clean_targets(ctx: &Ctx) {
    // Prefer `cargo clean-recursive` (cargo-clean-recursive crate) when
    // installed: it runs cargo's own clean logic per discovered project
    // instead of blindly rm -rf'ing anything named "target", so it can't
    // misfire on some unrelated directory that happens to share the name.
    if command_exists("cargo-clean-recursive") {
        // Scoped to scan_root, not home: a widened --root must widen this
        // branch too, or the run silently covers less than it reports.
        let root = ctx.scan_root.to_string_lossy().into_owned();
        ctx.run_cmd("cargo", &["clean-recursive", root.as_str()]);
        return;
    }

    // A bare name match on "target" is not enough with a wide `--root`:
    // kernel headers alone ship /usr/lib/modules/*/build/include/target and
    // .../drivers/target, which are source dirs, not build output. Require a
    // sibling Cargo.toml so only real cargo workspaces match.
    find_dirs(&ctx.scan_root, &["node_modules"], |p, name| {
        name == "target" && parent_has_marker(p, &["Cargo.toml"])
    })
    .iter()
    .for_each(|d| ctx.remove_dir(d));
}
