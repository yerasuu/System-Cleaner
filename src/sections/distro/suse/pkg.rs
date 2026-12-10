use crate::ctx::Ctx;

pub fn run(ctx: &Ctx) {
    // zypper has no single-command orphan autoremove equivalent to
    // apt/dnf/pacman — leaving that to manual review, cache clean only.
    ctx.run_cmd_on("sudo", &["zypper", "clean", "--all"], &[std::path::PathBuf::from("/var/cache/zypp")]);
}
