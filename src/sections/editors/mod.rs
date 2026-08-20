mod emacs;
mod helix;
mod jetbrains;
mod neovim;
mod vim;
mod vscode;

use crate::ctx::Ctx;

pub fn run(ctx: &Ctx) {
    vim::run(ctx);
    neovim::run(ctx);
    vscode::run(ctx);
    jetbrains::run(ctx);
    emacs::run(ctx);
    helix::run(ctx);
}
