use crate::ctx::Ctx;
use crate::walk::find_files;

pub fn run(ctx: &Ctx) {
    // `ends_with` matches dotfiles too (".foo.swp" ends with ".swp"), so
    // unlike the original bash there's no need for a second, redundant
    // find pass for the hidden variants.
    find_files(&ctx.scan_root, &[], |_, name| {
        name.ends_with(".swp") || name.ends_with(".swo") || name.ends_with(".undo") || name.ends_with('~')
    })
    .iter()
    .for_each(|f| ctx.remove_file(f));
}
