use crate::ctx::{command_exists, Ctx};

pub fn run(ctx: &Ctx) {
    // A container image or a non-systemd install has neither binary, and
    // calling them anyway is a guaranteed failure on every run.
    if command_exists("journalctl") {
        let journal = [std::path::PathBuf::from("/var/log/journal"), std::path::PathBuf::from("/run/log/journal")];
        ctx.run_cmd_on("sudo", &["journalctl", "--vacuum-time=2weeks"], &journal);
        ctx.run_cmd_on("sudo", &["journalctl", "--vacuum-size=500M"], &journal);
    } else {
        println!("journalctl not available — skipping log vacuum.");
    }

    if command_exists("systemctl") {
        ctx.run_cmd("sudo", &["systemctl", "reset-failed"]);
        ctx.run_cmd("systemctl", &["--user", "reset-failed"]);
    }
}
