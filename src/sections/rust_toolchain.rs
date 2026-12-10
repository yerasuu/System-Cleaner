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
        let caches = ctx.tool_paths(
            &[".cargo/registry", ".cargo/git"],
            &[("CARGO_HOME", "registry"), ("CARGO_HOME", "git")],
        );
        ctx.run_cmd_on("cargo", &["cache", "-a"], &caches);
    }
}

fn clean_targets(ctx: &Ctx) {
    // Handing the scan root to `cargo clean-recursive` (the
    // cargo-clean-recursive crate) looked like the safer option — cargo's own
    // clean logic per project instead of matching directory names — but it
    // walks that root with none of this tool's guarantees: no mount boundary,
    // no /proc or /sys skip, no snapshot or container-storage skip, no
    // ownership check and no --exclude. A `--root /` run had it reading
    // /proc/<pid>/task/<pid>/net and reporting "Invalid argument (os error
    // 22)" per thread. The indexed walk below honours all of that, and the
    // sibling Cargo.toml requirement is what made the name match safe.
    //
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
