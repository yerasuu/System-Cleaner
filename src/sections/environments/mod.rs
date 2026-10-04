mod leftovers;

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
    ".bash_profile",
    ".bash_aliases",
    ".zshrc",
    // Read for every zsh invocation, including non-interactive ones, which
    // is exactly why people put their PATH and their tokens in it.
    ".zshenv",
    ".zprofile",
    ".profile",
    ".config/fish/config.fish",
];

/// The fixed list plus `~/.config/fish/conf.d/*.fish` — fish splits its
/// configuration across that directory, so config.fish alone is a fraction
/// of what actually runs.
fn rc_paths(home: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut paths: Vec<std::path::PathBuf> = RC_FILES.iter().map(|rc| home.join(rc)).collect();
    if let Ok(entries) = std::fs::read_dir(home.join(".config/fish/conf.d")) {
        let mut fragments: Vec<std::path::PathBuf> = entries
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| path.extension().is_some_and(|ext| ext == "fish"))
            .collect();
        fragments.sort();
        paths.extend(fragments);
    }
    paths
}

/// Replaces the value of every assignment whose name looks sensitive with
/// `<redacted>`, leaving everything else (PATH edits, evals, sources)
/// readable.
///
/// Every `=` on the line is examined, not just the first: `export A=1
/// API_KEY=secret` is one line with two assignments, and stopping at the
/// first one printed the secret. Assignments nested inside a quoted value
/// (`alias k='kubectl --token=...'`) are masked too.
pub fn mask_secret(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    // Bytes of `line` already copied into `out`; everything between this and
    // the current match is passed through verbatim.
    let mut copied = 0;
    let mut cursor = 0;
    while let Some(offset) = line[cursor..].find('=') {
        let eq = cursor + offset;
        let name = name_before(line, eq);
        let (inner_start, inner_end, outer_end) = value_span(line, eq + 1);
        let value = &line[inner_start..inner_end];

        if !name.is_empty() && (name_looks_sensitive(name) || looks_like_a_token(value)) {
            out.push_str(&line[copied..=eq]);
            out.push_str("<redacted>");
            copied = outer_end;
        } else if inner_start != eq + 1 && value.contains('=') {
            // A quoted value carrying assignments of its own — the quotes
            // stay, the inside gets the same treatment.
            out.push_str(&line[copied..inner_start]);
            out.push_str(&mask_secret(value));
            copied = inner_end;
        }
        cursor = outer_end.max(eq + 1);
    }
    out.push_str(&line[copied..]);
    out
}

/// Masks one rc line, whichever shell wrote it.
pub fn mask_rc_line(line: &str) -> String {
    mask_fish_set(line).unwrap_or_else(|| mask_secret(line))
}

/// fish assigns with `set -gx NAME value`: no `=` anywhere on the line, so
/// the assignment scanner above cannot see it at all.
fn mask_fish_set(line: &str) -> Option<String> {
    let start = line.find("set ")?;
    if !line[..start].trim().is_empty() {
        return None;
    }
    let mut offset = start + "set ".len();
    let mut name: Option<&str> = None;
    loop {
        let rest = &line[offset..];
        let token_start = offset + (rest.len() - rest.trim_start().len());
        let rest = &line[token_start..];
        if rest.is_empty() {
            return None;
        }
        let token_end = token_start + rest.find(char::is_whitespace).unwrap_or(rest.len());
        let token = &line[token_start..token_end];
        match name {
            // Flags first (-g, -x, --global), then the variable name.
            None => {
                if !token.starts_with('-') {
                    name = Some(token);
                }
                offset = token_end;
            }
            Some(name) => {
                if name_looks_sensitive(name) || looks_like_a_token(token) {
                    return Some(format!("{}<redacted>", &line[..token_start]));
                }
                return None;
            }
        }
    }
}

fn name_looks_sensitive(name: &str) -> bool {
    let lowered = name.to_ascii_lowercase();
    SECRET_HINTS.iter().any(|hint| lowered.contains(hint))
}

/// The identifier immediately left of the `=` at `eq`, empty when there is
/// none (`[ "$x" = "y" ]` is a comparison, not an assignment).
fn name_before(line: &str, eq: usize) -> &str {
    let bytes = line.as_bytes();
    let mut start = eq;
    while start > 0 && (bytes[start - 1].is_ascii_alphanumeric() || bytes[start - 1] == b'_') {
        start -= 1;
    }
    &line[start..eq]
}

/// Byte extent of the value starting at `start`, as
/// `(inner_start, inner_end, outer_end)`. A quoted value runs to its closing
/// quote and reports its bounds without the quotes; an unquoted one runs to
/// the next whitespace. Only ASCII delimiters are matched, so the indices
/// always land on char boundaries.
fn value_span(line: &str, start: usize) -> (usize, usize, usize) {
    match line.as_bytes().get(start) {
        Some(&quote @ (b'"' | b'\'')) => match line[start + 1..].find(quote as char) {
            Some(offset) => (start + 1, start + 1 + offset, start + 2 + offset),
            None => (start + 1, line.len(), line.len()),
        },
        _ => {
            let end =
                line[start..].find(char::is_whitespace).map_or(line.len(), |off| start + off);
            (start, end, end)
        }
    }
}

/// Catches the assignments a name-based check misses — `export FOO=sk-...`.
/// Anything with a path separator is left alone: PATH edits and `source`
/// targets are the whole point of the dump.
fn looks_like_a_token(value: &str) -> bool {
    let value = value.trim().trim_matches(['"', '\'']);
    if value.contains('/') || value.contains(':') || value.contains('$') {
        return false;
    }
    const TOKEN_PREFIXES: &[&str] =
        &["sk-", "sk_", "pk_", "ghp_", "gho_", "ghu_", "github_pat_", "AKIA", "xox", "hf_"];
    if TOKEN_PREFIXES.iter().any(|prefix| value.starts_with(prefix)) {
        return true;
    }
    value.len() >= 32 && value.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// Lines worth showing: the ones that put something on PATH, pull in
/// another file, or export a variable — in either shell family's syntax.
fn is_configuration(line: &str) -> bool {
    line.contains("export")
        || line.contains("eval")
        || line.contains("source")
        || line.contains("PATH")
        || line.contains("set -x")
        || line.contains("set -gx")
        || line.contains("set -Ux")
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
    leftovers::run(ctx);

    println!();
    println!("Shell RC stale references (review manually):");
    println!("─────────────────────────────────────────────");
    for path in rc_paths(&ctx.home) {
        let Ok(content) = std::fs::read_to_string(&path) else {
            continue;
        };
        println!();
        println!("=== {} ===", path.display());
        let mut any = false;
        for line in content.lines().filter(|line| is_configuration(line)) {
            println!("{}", mask_rc_line(line));
            any = true;
        }
        if !any {
            println!("(no matches)");
        }
    }
}
