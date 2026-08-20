use crate::ctx::{Ctx, command_exists};

pub fn run(ctx: &Ctx) {
    if command_exists("docker") {
        ctx.run_cmd("docker", &["system", "prune", "-af", "--volumes"]);
        ctx.run_cmd("docker", &["builder", "prune", "-af"]);
    }
    if command_exists("podman") {
        ctx.run_cmd("podman", &["system", "prune", "-af"]);
        ctx.run_cmd("podman", &["builder", "prune", "-af"]);
    }
}
