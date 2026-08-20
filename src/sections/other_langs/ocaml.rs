use crate::ctx::Ctx;
use crate::walk::find_dirs;

pub fn run(ctx: &Ctx) {
    // Dune's "_build" is also matched by perl.rs (Module::Build uses the
    // same name) — kept as one find call there, not duplicated here.
    //
    // "_opam" is a local opam switch: a complete compiler and dependency
    // tree, not a cache. Rebuilding one compiles the world, so it sits
    // behind --clean-venvs with the other environments.
    if ctx.clean_venvs {
        find_dirs(&ctx.scan_root, &[], |_, name| name == "_opam")
            .iter()
            .for_each(|d| ctx.remove_dir(d));
    }
    ctx.remove_dir(&ctx.home.join(".opam/repo"));
    ctx.remove_dir(&ctx.home.join(".opam/download-cache"));
}
