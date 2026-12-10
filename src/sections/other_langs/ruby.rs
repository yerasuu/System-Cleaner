use crate::ctx::{command_exists, Ctx};
use crate::walk::{find_dirs, parent_has_marker};
use std::path::Path;

pub fn run(ctx: &Ctx) {
    if command_exists("gem") {
        // Old versions are removed from every gem dir the user can write to.
        let gems = ctx.tool_paths(&[".gem", ".local/share/gem"], &[("GEM_HOME", ""), ("GEM_PATH", "")]);
        ctx.run_cmd_on("gem", &["cleanup"], &gems);
    }
    // ~/.bundle/config carries credentials for private gem sources; only a
    // .bundle next to a Gemfile is project-local state worth dropping.
    find_dirs(&ctx.scan_root, &[], |p, name| name == ".bundle" && parent_has_marker(p, &["Gemfile"]))
        .iter()
        .for_each(|d| ctx.remove_dir(d));
    // Only vendor/bundle — what `bundle install --path vendor/bundle` writes
    // and `bundle install` rebuilds. A Rails app keeps checked-in source in
    // the same tree (vendor/assets, vendor/javascript), so the whole vendor/
    // dir is not disposable just because a Gemfile sits above it.
    find_dirs(&ctx.scan_root, &[], |p, name| {
        name == "bundle"
            && p.parent().and_then(Path::file_name).is_some_and(|n| n == "vendor")
            && p.parent()
                .and_then(Path::parent)
                .is_some_and(|project| project.join("Gemfile").is_file())
    })
    .iter()
    .for_each(|d| ctx.remove_dir(d));
}
