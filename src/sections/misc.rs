use crate::ctx::Ctx;

const CACHE_DIRS: &[&str] = &[
    ".cache/mozilla",
    ".cache/chromium",
    ".cache/google-chrome",
    ".cache/BraveSoftware",
    ".cache/discord",
    ".cache/spotify",
    ".cache/steam",
];

pub fn run(ctx: &Ctx) {
    for dir in CACHE_DIRS {
        ctx.remove_dir(&ctx.home.join(dir));
    }
}
