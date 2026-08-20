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

/// Substrings that mark an assignment as sensitive. The RC dump is meant to
/// be pasted into a terminal or an issue, and `export ANTHROPIC_API_KEY=...`
/// lines would go straight along with it.
const SECRET_HINTS: &[&str] =
    &["key", "token", "secret", "password", "passwd", "credential", "api"];

const RC_FILES: &[&str] = &[
    ".bashrc",
    ".zshrc",
    ".profile",
    ".zprofile",
    ".bash_profile",
    ".config/fish/config.fish",
];

/// Replaces the value of an assignment whose name looks sensitive with
/// `<redacted>`, leaving everything else (PATH edits, evals, sources)
/// readable.
pub fn mask_secret(line: &str) -> String {
    let Some(eq) = line.find('=') else {
        return line.to_string();
    };
    let (name, _) = line.split_at(eq);
    let lowered = name.to_ascii_lowercase();
    if SECRET_HINTS.iter().any(|hint| lowered.contains(hint)) {
        format!("{name}=<redacted>")
    } else {
        line.to_string()
    }
}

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
                println!("{}", mask_secret(line));
                any = true;
            }
        }
        if !any {
            println!("(no matches)");
        }
    }
}
