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

        let quoted_whole = inner_start != eq + 1;
        if !name.is_empty()
            && (name_looks_sensitive(name)
                || looks_like_a_token(value)
                || (!quoted_whole && holds_sensitive_assignment(value)))
        {
            out.push_str(&line[copied..=eq]);
            out.push_str("<redacted>");
            copied = outer_end;
        } else if quoted_whole && value.contains('=') {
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
///
/// The line is split into statements first (at `;`, `&&`, `||`, `|`, `&`
/// outside quotes), since `set -gx PATH x; set -gx API_KEY v` holds a
/// second assignment the first statement says nothing about. Credentials
/// inside URLs are masked last, over the whole line: `scheme://user:pass@`
/// carries a password whatever the variable is called.
pub fn mask_rc_line(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut start = 0;
    for (end, next) in statement_bounds(line) {
        let statement = &line[start..end];
        out.push_str(&mask_fish_set(statement).unwrap_or_else(|| mask_secret(statement)));
        out.push_str(&line[end..next]);
        start = next;
    }
    mask_url_credentials(&out)
}

/// `(end, next)` for each statement of `line`: the statement is
/// `line[previous next..end]`, the separator `line[end..next]`. The last one
/// ends at the line's end. A construct that never closes (an open quote, a
/// trailing backslash) runs to the end of the line, so an unsure split puts
/// everything that follows into the statement — never out of it.
fn statement_bounds(line: &str) -> Vec<(usize, usize)> {
    let bytes = line.as_bytes();
    let mut bounds = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if matches!(bytes[i], b';' | b'&' | b'|') {
            let mut next = i;
            while next < bytes.len() && matches!(bytes[next], b';' | b'&' | b'|') {
                next += 1;
            }
            bounds.push((i, next));
            i = next;
        } else if opens_construct(bytes, i) {
            match skip_construct(bytes, i, 0) {
                Some(after) => i = after,
                None => break,
            }
        } else {
            i += 1;
        }
    }
    bounds.push((line.len(), line.len()));
    bounds
}

/// fish words that may precede `set` in the same statement.
const FISH_PREFIXES: &[&str] = &["and", "or", "not", "begin", "if", "else", "while", "command", "builtin"];

/// fish assigns with `set -gx NAME value`: no `=` anywhere on the line, so
/// the assignment scanner above cannot see it at all.
fn mask_fish_set(line: &str) -> Option<String> {
    let start = line.find("set ")?;
    if !line[..start].split_whitespace().all(|word| FISH_PREFIXES.contains(&word))
        || line[..start].ends_with(|c: char| !c.is_whitespace())
    {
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
                if name_looks_sensitive(name) || looks_like_a_token(token) || holds_sensitive_assignment(token) {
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
/// `(inner_start, inner_end, outer_end)`.
///
/// The value is one shell word: it runs to the first whitespace outside any
/// quote, escape or substitution, so `"a\"b c"`, `a\ b`, `'a'b`, `$'a b'`
/// and `$(cmd a b)` are each one value. A value that is a single closed
/// quoted segment reports its bounds without the quotes; any other word is
/// reported whole. A construct that never closes takes the rest of the
/// line: when the end is uncertain, everything after `=` is the value.
fn value_span(line: &str, start: usize) -> (usize, usize, usize) {
    let bytes = line.as_bytes();
    let end = word_end(bytes, start);
    match bytes.get(start) {
        Some(b'"' | b'\'') => match skip_construct(bytes, start, 0) {
            Some(after) if after == end => (start + 1, end - 1, end),
            None => (start + 1, line.len(), line.len()),
            Some(_) => (start, end, end),
        },
        _ => (start, end, end),
    }
}

/// End of the shell word starting at `start`: the first unquoted ASCII
/// whitespace, or the end of the line. Every index returned is either the
/// line's length or the position of an ASCII byte, so it is a char
/// boundary.
fn word_end(bytes: &[u8], start: usize) -> usize {
    let mut i = start;
    while i < bytes.len() {
        if bytes[i].is_ascii_whitespace() {
            return i;
        }
        if opens_construct(bytes, i) {
            match skip_construct(bytes, i, 0) {
                Some(after) => i = after,
                None => return bytes.len(),
            }
        } else {
            i += 1;
        }
    }
    bytes.len()
}

/// Constructs inside which whitespace and separators do not end a word.
fn opens_construct(bytes: &[u8], i: usize) -> bool {
    match bytes[i] {
        b'\\' | b'\'' | b'"' | b'`' => true,
        b'$' => matches!(bytes.get(i + 1), Some(b'\'' | b'(' | b'{')),
        _ => false,
    }
}

/// Nesting past this is not something an rc file does; the scanner gives up
/// (treats the construct as unclosed) instead of recursing without bound.
const MAX_NESTING: usize = 32;

/// Index just past the construct opening at `i` (see `opens_construct`), or
/// `None` when it does not close before the end of the line. Returned
/// indices always follow an ASCII delimiter, so they are char boundaries;
/// only the escape case may step into a multibyte char, and its result is
/// only ever used to continue scanning.
fn skip_construct(bytes: &[u8], i: usize, depth: usize) -> Option<usize> {
    if depth > MAX_NESTING {
        return None;
    }
    let len = bytes.len();
    match bytes[i] {
        b'\\' => (i + 1 < len).then_some(i + 2),
        b'\'' => bytes[i + 1..].iter().position(|&b| b == b'\'').map(|off| i + 2 + off),
        b'"' => {
            let mut j = i + 1;
            while j < len {
                match bytes[j] {
                    b'\\' => j += 2,
                    b'"' => return Some(j + 1),
                    b'`' => j = skip_construct(bytes, j, depth + 1)?,
                    b'$' if matches!(bytes.get(j + 1), Some(b'(' | b'{')) => {
                        j = skip_construct(bytes, j, depth + 1)?
                    }
                    _ => j += 1,
                }
            }
            None
        }
        b'`' => {
            let mut j = i + 1;
            while j < len {
                match bytes[j] {
                    b'\\' => j += 2,
                    b'`' => return Some(j + 1),
                    _ => j += 1,
                }
            }
            None
        }
        b'$' => match bytes.get(i + 1) {
            // ANSI-C quoting: backslash escapes, including \'.
            Some(b'\'') => {
                let mut j = i + 2;
                while j < len {
                    match bytes[j] {
                        b'\\' => j += 2,
                        b'\'' => return Some(j + 1),
                        _ => j += 1,
                    }
                }
                None
            }
            Some(b'(') => {
                let mut nesting = 1;
                let mut j = i + 2;
                while j < len {
                    match bytes[j] {
                        b'(' => {
                            nesting += 1;
                            j += 1;
                        }
                        b')' => {
                            nesting -= 1;
                            j += 1;
                            if nesting == 0 {
                                return Some(j);
                            }
                        }
                        _ if opens_construct(bytes, j) => j = skip_construct(bytes, j, depth + 1)?,
                        _ => j += 1,
                    }
                }
                None
            }
            Some(b'{') => bytes[i + 2..].iter().position(|&b| b == b'}').map(|off| i + 3 + off),
            _ => Some(i + 1),
        },
        _ => Some(i + 1),
    }
}

/// True when an unquoted value carries an assignment of its own with a
/// sensitive name — `FOO=a,API_KEY=b` — which the scan, jumping to the end
/// of the value, would otherwise never look at. The whole value is masked
/// then.
fn holds_sensitive_assignment(value: &str) -> bool {
    value.match_indices('=').any(|(eq, _)| name_looks_sensitive(name_before(value, eq)))
}

/// Masks the secret part of every `scheme://userinfo@host` on the line: the
/// password after `user:`, or the whole userinfo when it has no `:` (a bare
/// token as the user, `https://ghp_…@github.com`). The authority runs to the
/// first unescaped whitespace or quote; the last `@` before that ends the
/// userinfo, so a password holding `@` or `/` is still covered — at the
/// cost of masking a little more in URLs with an `@` in their path.
fn mask_url_credentials(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut copied = 0;
    let mut cursor = 0;
    while let Some(offset) = line[cursor..].find("://") {
        let authority = cursor + offset + 3;
        let mut end = line.len();
        let mut escaped = false;
        for (k, c) in line[authority..].char_indices() {
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c.is_whitespace() || c == '\'' || c == '"' {
                end = authority + k;
                break;
            }
        }
        if let Some(at) = line[authority..end].rfind('@') {
            let userinfo = &line[authority..authority + at];
            let secret_start = match userinfo.find(':') {
                Some(colon) => Some(authority + colon + 1),
                None if !userinfo.is_empty() && !userinfo.contains('/') => Some(authority),
                None => None,
            };
            if let Some(secret_start) = secret_start {
                let secret_end = authority + at;
                if &line[secret_start..secret_end] != "<redacted>" {
                    out.push_str(&line[copied..secret_start]);
                    out.push_str("<redacted>");
                    copied = secret_end;
                }
            }
        }
        cursor = end.max(authority);
    }
    out.push_str(&line[copied..]);
    out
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
