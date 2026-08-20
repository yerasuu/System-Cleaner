use crate::ctx::Ctx;

pub fn run(ctx: &Ctx) {
    ctx.remove_dir(&ctx.home.join(".cache/vscode-cpptools"));
    ctx.remove_dir(&ctx.home.join(".vscode-oss/Cache"));
    ctx.remove_dir(&ctx.home.join(".vscode/Cache"));
}
