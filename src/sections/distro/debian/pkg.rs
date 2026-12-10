use crate::ctx::Ctx;

pub fn run(ctx: &Ctx) {
    // autoremove handles orphan detection + removal in one step on Debian/Ubuntu.
    ctx.run_cmd("sudo", &["apt-get", "autoremove", "--purge", "-y"]);
    // Package removal has no path to protect; the cache clean does.
    let cache = [std::path::PathBuf::from("/var/cache/apt")];
    ctx.run_cmd_on("sudo", &["apt-get", "clean"], &cache);
    ctx.run_cmd_on("sudo", &["apt-get", "autoclean"], &cache);
}
