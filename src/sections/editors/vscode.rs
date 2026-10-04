use crate::ctx::Ctx;
use std::path::Path;

pub fn run(ctx: &Ctx) {
    ctx.remove_dir(&ctx.home.join(".cache/vscode-cpptools"));
    ctx.remove_dir(&ctx.home.join(".vscode-oss/Cache"));
    ctx.remove_dir(&ctx.home.join(".vscode/Cache"));
    for config in [".config/Code", ".config/VSCodium"] {
        // Every extension package ever downloaded, kept for reinstalls, and
        // V8's compiled-code cache, one dir per VS Code build: both are
        // fetched or rebuilt on demand and only grow across updates.
        ctx.remove_dir(&ctx.home.join(config).join("CachedExtensionVSIXs"));
        ctx.remove_dir(&ctx.home.join(config).join("CachedData"));
    }
    for extensions in [".vscode/extensions", ".vscode-oss/extensions"] {
        remove_obsolete_extensions(ctx, &ctx.home.join(extensions));
    }
}

/// An update leaves the previous version of an extension on disk and only
/// records it in `.obsolete`, a JSON object of `"<dir>": true`, until VS Code
/// gets round to deleting it. Being listed does not mean it is unused: a
/// window opened before the update keeps running the old version, with its
/// processes executing out of that directory.
fn remove_obsolete_extensions(ctx: &Ctx, extensions: &Path) {
    let Ok(obsolete) = std::fs::read_to_string(extensions.join(".obsolete")) else {
        return;
    };
    let names = obsolete.trim().trim_start_matches('{').trim_end_matches('}').split(',').filter_map(|pair| {
        let (name, flag) = pair.split_once(':')?;
        let name = name.trim().trim_matches('"');
        // The names become paths under `extensions`: one with a separator or
        // a dot-dir would reach outside it.
        let plain = !name.is_empty() && name != "." && name != ".." && !name.contains('/');
        (flag.trim() == "true" && plain).then_some(name)
    });
    for dir in names.map(|name| extensions.join(name)) {
        if in_use(&dir) {
            println!("{} is still running — left for the next run.", dir.display());
            continue;
        }
        ctx.remove_dir(&dir);
    }
}

/// True when a live process runs a binary from `dir` or names it on its
/// command line, which is how Node-based extension hosts load their code.
/// Other users' processes are unreadable and count as not using it — they
/// cannot be running an extension out of this user's home.
fn in_use(dir: &Path) -> bool {
    let Ok(procs) = std::fs::read_dir("/proc") else {
        return false;
    };
    let needle = dir.to_string_lossy();
    procs.flatten().any(|proc| {
        let pid = proc.path();
        std::fs::read_link(pid.join("exe")).is_ok_and(|exe| exe.starts_with(dir))
            || std::fs::read(pid.join("cmdline")).is_ok_and(|cmd| String::from_utf8_lossy(&cmd).contains(&*needle))
    })
}
