use crate::ctx::{command_exists, Ctx};

pub fn run(ctx: &Ctx) {
    // A container image or a non-systemd install has neither binary, and
    // calling them anyway is a guaranteed failure on every run.
    if command_exists("journalctl") {
        ctx.run_cmd("sudo", &["journalctl", "--vacuum-time=2weeks"]);
        ctx.run_cmd("sudo", &["journalctl", "--vacuum-size=500M"]);
    } else {
        println!("journalctl not available — skipping log vacuum.");
    }

    if command_exists("systemctl") {
        ctx.run_cmd("sudo", &["systemctl", "reset-failed"]);
        ctx.run_cmd("systemctl", &["--user", "reset-failed"]);
    }
}
