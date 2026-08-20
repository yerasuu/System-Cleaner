use crate::ctx::Ctx;
use crate::walk::{find_dirs, parent_has_marker};

pub fn run(ctx: &Ctx) {
    // "_build" is OCaml/Dune's build dir name too — one find covers both,
    // unlike the original bash which ran the identical find twice.
    find_dirs(&ctx.scan_root, &[], |p, name| {
        name == "_build" && parent_has_marker(p, &["Build.PL", "dune-project", "dune"])
    })
    .iter()
    .for_each(|d| ctx.remove_dir(d));
    ctx.remove_dir(&ctx.home.join(".cpanm/work"));
}
