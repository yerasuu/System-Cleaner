use crate::ctx::{Ctx, command_exists};

pub fn run(ctx: &Ctx) {
    if command_exists("go") {
        // Both caches for all three commands: an exclude on any of Go's data
        // means "leave Go alone", not a guess at which clean is harmless.
        // GOMODCACHE defaults to the first GOPATH entry's pkg/mod, GOPATH to
        // ~/go.
        // `go env -w` stores GOCACHE/GOMODCACHE in go's own env file, where
        // no env var of ours sees them; `go env` reports either way.
        let mut caches = ctx.tool_paths(
            &[".cache/go-build", "go/pkg/mod"],
            &[("XDG_CACHE_HOME", "go-build"), ("GOCACHE", ""), ("GOPATH", "pkg/mod"), ("GOMODCACHE", "")],
        );
        caches.extend(ctx.queried_paths("go", &["env", "GOCACHE", "GOMODCACHE"]));
        ctx.run_cmd_on("go", &["clean", "-cache"], &caches);
        ctx.run_cmd_on("go", &["clean", "-modcache"], &caches);
        ctx.run_cmd_on("go", &["clean", "-testcache"], &caches);
    }

    // GOCACHE, the only "go-build" directory that is really Go's. The scan
    // used to match any directory named go-build anywhere, on the name alone
    // — the transient ones the toolchain leaves behind are named
    // "go-build<random>" under TMPDIR, and the system section already sweeps
    // those once they go cold.
    ctx.remove_dir(&ctx.home.join(".cache/go-build"));
}
