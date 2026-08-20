use crate::ctx::Ctx;

pub fn run(ctx: &Ctx) {
    // zypper has no single-command orphan autoremove equivalent to
    // apt/dnf/pacman — leaving that to manual review, cache clean only.
    ctx.run_cmd("sudo", &["zypper", "clean", "--all"]);
}
