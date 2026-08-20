use crate::ctx::Ctx;
use crate::walk::find_files;
use std::path::Path;

pub fn run(ctx: &Ctx) {
    // Default Alpine init is OpenRC, not systemd — no journald to vacuum.
    // Rotated/compressed logs under /var/log are the closest equivalent.
    // /var/log is root-owned, so removal goes through sudo like the
    // systemd side's `journalctl --vacuum` does.
    find_files(Path::new("/var/log"), &[], |_, name| {
        name.ends_with(".gz") || name.ends_with(".old") || name.ends_with(".0")
    })
    .iter()
    .for_each(|f| ctx.run_cmd("sudo", &["rm", "-f", &f.to_string_lossy()]));
}
