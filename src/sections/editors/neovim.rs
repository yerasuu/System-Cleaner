use crate::ctx::Ctx;

pub fn run(ctx: &Ctx) {
    ctx.remove_dir(&ctx.home.join(".local/share/nvim/swap"));
    ctx.remove_dir(&ctx.home.join(".local/state/nvim/swap"));
    ctx.remove_dir(&ctx.home.join(".cache/nvim"));
}
