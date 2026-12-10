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

    // Rootful and rootless storage both: which one the CLI talks to depends
    // on the context it is configured for.
    if command_exists("docker") {
        // `data-root` in daemon.json moves the storage; only the daemon
        // knows where.
        let mut storage = ctx.tool_paths(
            &["/var/lib/docker", ".local/share/docker"],
            &[("XDG_DATA_HOME", "docker")],
        );
        storage.extend(ctx.queried_paths("docker", &["info", "-f", "{{.DockerRootDir}}"]));
        ctx.run_cmd_on("docker", &prune, &storage);
        ctx.run_cmd_on("docker", &["builder", "prune", "-af"], &storage);
    }
    if command_exists("podman") {
        // Same for `graphroot` in storage.conf.
        let mut storage = ctx.tool_paths(
            &["/var/lib/containers", ".local/share/containers"],
            &[("XDG_DATA_HOME", "containers")],
        );
        storage.extend(ctx.queried_paths("podman", &["info", "--format", "{{.Store.GraphRoot}}"]));
        ctx.run_cmd_on("podman", &prune, &storage);
        ctx.run_cmd_on("podman", &["builder", "prune", "-af"], &storage);
    }
}
