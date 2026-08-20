use crate::ctx::Ctx;

pub fn run(ctx: &Ctx) {
    ctx.run_cmd("sudo", &["apk", "cache", "clean"]);
}
