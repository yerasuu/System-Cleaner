use crate::ctx::Ctx;

pub fn run(ctx: &Ctx) {
    ctx.run_cmd("sudo", &["dnf", "autoremove", "-y"]);
    ctx.run_cmd("sudo", &["dnf", "clean", "all"]);
}
