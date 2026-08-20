use crate::ctx::Ctx;

pub fn run(ctx: &Ctx) {
    ctx.remove_dir(&ctx.home.join(".cache/helix"));
}
