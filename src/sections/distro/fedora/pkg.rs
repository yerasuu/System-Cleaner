use crate::ctx::Ctx;

pub fn run(ctx: &Ctx) {
    ctx.run_cmd("sudo", &["dnf", "autoremove", "-y"]);
    ctx.run_cmd_on("sudo", &["dnf", "clean", "all"], &[std::path::PathBuf::from("/var/cache/dnf")]);
}
