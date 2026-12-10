use crate::ctx::Ctx;

pub fn run(ctx: &Ctx) {
    // /etc/apk/cache is the configured cache, usually a link into /var/cache.
    let cache = [std::path::PathBuf::from("/var/cache/apk"), std::path::PathBuf::from("/etc/apk/cache")];
    ctx.run_cmd_on("sudo", &["apk", "cache", "clean"], &cache);
}
