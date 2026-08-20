use crate::ctx::Ctx;
use crate::walk::{find_dirs, parent_has_marker};

pub fn run(ctx: &Ctx) {
    // Shards vendors into ./lib — only a dir next to a shard.yml is that,
    // anything else named "lib" is somebody's library directory.
    find_dirs(&ctx.scan_root, &[], |p, name| name == "lib" && parent_has_marker(p, &["shard.yml"]))
        .iter()
        .for_each(|d| ctx.remove_dir(d));
}
