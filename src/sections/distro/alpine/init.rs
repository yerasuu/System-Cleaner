use crate::ctx::Ctx;
use crate::walk::find_files;
use std::path::Path;

pub fn run(ctx: &Ctx) {
    // Default Alpine init is OpenRC, not systemd — no journald to vacuum.
    // Rotated/compressed logs under /var/log are the closest equivalent.
    // /var/log is root-owned, so removal goes through sudo like the
    // systemd side's `journalctl --vacuum` does.
    let rotated = find_files(Path::new("/var/log"), &[], |_, name| {
        name.ends_with(".gz") || name.ends_with(".old") || name.ends_with(".0")
    });
    if rotated.is_empty() {
        return;
    }
    // Batched rather than one sudo per file, which meant one process (and
    // potentially one password prompt) per rotated log.
    let paths: Vec<String> = rotated.iter().map(|p| p.to_string_lossy().into_owned()).collect();
    ctx.run_cmd_batched("sudo", &["rm", "-f"], &paths);
}
