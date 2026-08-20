use crate::ctx::Ctx;
use crate::walk::{find_dirs, parent_has_marker};

const PROJECT_MARKERS: &[&str] = &["*.csproj", "*.fsproj", "*.vbproj", "*.sln"];

pub fn run(ctx: &Ctx) {
    // "bin" and "obj" are only .NET output when a project file sits beside
    // them — the old "path contains .net" heuristic matched any path with
    // ".net" in it and missed every project stored elsewhere.
    find_dirs(&ctx.scan_root, &[], |p, name| {
        (name == "bin" || name == "obj") && parent_has_marker(p, PROJECT_MARKERS)
    })
    .iter()
    .for_each(|d| ctx.remove_dir(d));
}
