use crate::ctx::{Ctx, command_exists};

/// Dirs paired with the command that owns them. Only flagged when the
/// command is NOT on PATH — i.e. genuinely orphaned after an uninstall,
/// not just a tool the user still has installed and actively uses.
const TOOL_DIRS: &[(&str, &str)] = &[
    (".nvm", "nvm"),
    (".pyenv", "pyenv"),
    (".rbenv", "rbenv"),
    (".asdf", "asdf"),
    (".rustup", "rustup"),
    (".cargo", "cargo"),
    (".conda", "conda"),
    (".deno", "deno"),
    (".fnm", "fnm"),
    (".volta", "volta"),
    (".gem", "gem"),
    (".pixi", "pixi"),
];

/// Dirs with no single owning command — always manual review, never
/// auto-flagged based on command presence.
const MANUAL_REVIEW_DIRS: &[&str] = &["miniconda3", "anaconda3", ".meteor", ".slimerjs"];

const RC_FILES: &[&str] = &[
    ".bashrc",
    ".zshrc",
    ".profile",
    ".zprofile",
    ".bash_profile",
    ".config/fish/config.fish",
];

pub fn run(ctx: &Ctx) {
    for (dir, cmd) in TOOL_DIRS {
        let path = ctx.home.join(dir);
        if path.is_dir() && !command_exists(cmd) {
            println!("Found: {} (command '{cmd}' not on PATH — likely uninstalled)", path.display());
            println!("  -> review manually, this tool does not auto-remove it");
        }
    }
    for dir in MANUAL_REVIEW_DIRS {
        let path = ctx.home.join(dir);
        if path.is_dir() {
            println!("Found: {} (exists but may still be in use)", path.display());
            println!("  -> review manually, this tool does not auto-remove it");
        }
    }

    println!();
    println!("Shell RC stale references (review manually):");
    println!("─────────────────────────────────────────────");
    for rc in RC_FILES {
        let path = ctx.home.join(rc);
        let Ok(content) = std::fs::read_to_string(&path) else {
            continue;
        };
        println!();
        println!("=== {} ===", path.display());
        let mut any = false;
        for line in content.lines() {
            if line.contains("export") || line.contains("eval") || line.contains("source") || line.contains("PATH") {
                println!("{line}");
                any = true;
            }
        }
        if !any {
            println!("(no matches)");
        }
    }
}
