use crate::ctx::Ctx;

pub fn run(ctx: &Ctx) {
    // autoremove handles orphan detection + removal in one step on Debian/Ubuntu.
    ctx.run_cmd("sudo", &["apt-get", "autoremove", "--purge", "-y"]);
    ctx.run_cmd("sudo", &["apt-get", "clean"]);
    ctx.run_cmd("sudo", &["apt-get", "autoclean"]);
}
