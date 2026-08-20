use crate::ctx::{command_exists, Ctx};

pub fn run(ctx: &Ctx) {
    if command_exists("deno") {
        ctx.run_cmd("deno", &["clean"]);
    }
    ctx.remove_dir(&ctx.home.join(".deno"));
}
