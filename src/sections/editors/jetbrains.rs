use crate::ctx::Ctx;

pub fn run(ctx: &Ctx) {
    // Caches only, never touches project configs.
    let jetbrains = ctx.home.join(".cache/JetBrains");
    if let Ok(entries) = std::fs::read_dir(&jetbrains) {
        for entry in entries.flatten() {
            if entry.path().is_dir() {
                ctx.remove_dir(&entry.path());
            }
        }
    }
}
