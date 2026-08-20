use crate::ctx::{Ctx, command_exists};

pub fn run(ctx: &Ctx) {
    // `--volumes` is opt-in (--prune-volumes): prune deletes every volume no
    // running container references — named volumes included — so a stopped
    // project's database would go with it. Images and build cache rebuild;
    // volume data does not.
    let mut prune: Vec<&str> = vec!["system", "prune", "-af"];
    if ctx.prune_volumes {
        prune.push("--volumes");
    }

    if command_exists("docker") {
        ctx.run_cmd("docker", &prune);
        ctx.run_cmd("docker", &["builder", "prune", "-af"]);
    }
    if command_exists("podman") {
        ctx.run_cmd("podman", &prune);
        ctx.run_cmd("podman", &["builder", "prune", "-af"]);
    }
}
