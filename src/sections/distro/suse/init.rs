use crate::ctx::Ctx;

pub fn run(ctx: &Ctx) {
    ctx.run_cmd("sudo", &["journalctl", "--vacuum-time=2weeks"]);
    ctx.run_cmd("sudo", &["journalctl", "--vacuum-size=500M"]);

    ctx.run_cmd("sudo", &["systemctl", "reset-failed"]);
    ctx.run_cmd("systemctl", &["--user", "reset-failed"]);
}
