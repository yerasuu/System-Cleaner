use crate::ctx::{Ctx, command_exists};
use std::path::Path;

pub fn run(ctx: &Ctx) {
    // --aur restricts the clean to the helper's own cache. Without it the
    // helper answers "yes" to pacman's "remove all other packages from
    // cache?" and wipes every cached package — undoing the keep-3 policy the
    // pkg section just applied with paccache.
    if command_exists("yay") {
        let cache = ctx.tool_paths(&[".cache/yay"], &[("XDG_CACHE_HOME", "yay")]);
        ctx.run_cmd_on("yay", &["-Sc", "--aur", "--noconfirm"], &cache);
    } else if command_exists("paru") {
        let cache = ctx.tool_paths(&[".cache/paru"], &[("XDG_CACHE_HOME", "paru")]);
        ctx.run_cmd_on("paru", &["-Sc", "--aur", "--noconfirm"], &cache);
    } else {
        println!("No AUR helper (yay/paru) found.");
    }

    // Only the cache of a helper that is gone gets removed wholesale. The
    // installed one just cleaned up after itself and deliberately kept the
    // clones of packages still installed — those are what it diffs against
    // on the next update, and blowing them away would only force a re-clone.
    for helper in ["yay", "paru"] {
        if !command_exists(helper) {
            ctx.remove_dir(&ctx.home.join(".cache").join(helper));
        }
    }

    // makepkg source/package leftovers — scoped to the AUR helper cache
    // trees only (~/.cache/{yay,paru}/<pkg>/src and built tarballs).
    //
    // The original bash version matched any directory named "src" anywhere
    // under $HOME via `fd '^src$'`, which is disastrous: "src" is one of
    // the most common source-directory names in existence, so it would
    // delete real project source trees, not just makepkg leftovers.
    for cache_dir in ["yay", "paru"] {
        clean_pkg_cache(ctx, &ctx.home.join(".cache").join(cache_dir));
    }
}

fn clean_pkg_cache(ctx: &Ctx, cache_dir: &Path) {
    let Ok(entries) = std::fs::read_dir(cache_dir) else {
        return;
    };
    for entry in entries.flatten() {
        let pkg_dir = entry.path();
        // `file_type` does not follow links: a link in the cache pointing at
        // a project must not get that project's own src/ removed.
        if !entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            continue;
        }
        let src_dir = pkg_dir.join("src");
        if std::fs::symlink_metadata(&src_dir).is_ok_and(|m| m.is_dir()) {
            ctx.remove_dir(&src_dir);
        }
        let Ok(pkg_files) = std::fs::read_dir(&pkg_dir) else {
            continue;
        };
        for f in pkg_files.flatten() {
            let name = f.file_name().to_string_lossy().into_owned();
            if name.contains(".pkg.tar") || name.contains(".src.tar") {
                ctx.remove_file(&f.path());
            }
        }
    }
}
