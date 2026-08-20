use crate::ctx::{Ctx, command_exists};

pub fn run(ctx: &Ctx) {
    if command_exists("go") {
        ctx.run_cmd("go", &["clean", "-cache"]);
        ctx.run_cmd("go", &["clean", "-modcache"]);
        ctx.run_cmd("go", &["clean", "-testcache"]);
    }

    // GOCACHE, the only "go-build" directory that is really Go's. The scan
    // used to match any directory named go-build anywhere, on the name alone
    // — the transient ones the toolchain leaves behind are named
    // "go-build<random>" under TMPDIR, and the system section already sweeps
    // those once they go cold.
    ctx.remove_dir(&ctx.home.join(".cache/go-build"));
}
