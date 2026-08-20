use crate::ctx::Ctx;
use crate::walk::{find_dirs, path_contains};

pub fn run(ctx: &Ctx) {
    // elpa packages under ~/.emacs.d only — its stray "*~" backup files are
    // already covered by vim.rs's generic swap-file pass.
    find_dirs(&ctx.scan_root, &[], |p, name| name == "elpa" && path_contains(p, ".emacs.d"))
        .iter()
        .for_each(|d| ctx.remove_dir(d));
}
