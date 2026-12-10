use crate::ctx::{command_exists, Ctx};

pub fn run(ctx: &Ctx) {
    // `deno clean` empties DENO_DIR (the module/npm cache) itself.
    if command_exists("deno") {
        let dir = ctx.tool_paths(&[".cache/deno"], &[("XDG_CACHE_HOME", "deno"), ("DENO_DIR", "")]);
        ctx.run_cmd_on("deno", &["clean"], &dir);
    }
    // Only the regenerable parts by hand. ~/.deno is NOT a cache: the
    // official installer puts the deno binary in ~/.deno/bin and every
    // `deno install` script lands there too, so removing it uninstalls deno
    // along with all of its globally installed tools.
    ctx.remove_dir(&ctx.home.join(".deno/gen"));
    ctx.remove_dir(&ctx.home.join(".cache/deno/gen"));
    ctx.remove_dir(&ctx.home.join(".cache/deno/npm"));
}
