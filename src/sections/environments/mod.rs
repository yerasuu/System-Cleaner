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
        if name.is_empty() {
            // Not an assignment, so no value to skip: an assignment may
            // still follow inside what comes next (`="API_KEY"=x`, a header
            // masked away in front of it on an earlier pass).
            cursor = eq + 1;
            continue;
        }
        let (inner_start, inner_end, outer_end) = value_span(line, eq + 1);
        let value = &line[inner_start..inner_end];

        let quoted_whole = inner_start != eq + 1;
        if name_looks_sensitive(name)
            || looks_like_a_token(value)
            || (!quoted_whole && holds_sensitive_assignment(value))
            || (quoted_whole && url_userinfo_may_hold_space(value))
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
/// handed to a command (`curl -u user:pass`, an `Authorization:` header,
/// `--password pw`) and inside URLs are masked last, over the whole line:
/// they carry a secret whatever the variable or alias is called.
pub fn mask_rc_line(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut start = 0;
    for (end, next) in statement_bounds(line) {
        let statement = &line[start..end];
        out.push_str(&mask_fish_set(statement).unwrap_or_else(|| mask_secret(statement)));
        out.push_str(&line[end..next]);
        start = next;
    }
    mask_url_credentials(&mask_command_credentials(&out))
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
                if name_looks_sensitive(name)
                    || looks_like_a_token(token)
                    || holds_sensitive_assignment(token)
                    || url_userinfo_may_hold_space(&line[token_start..])
                {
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
/// none (`[ "$x" = "y" ]` is a comparison, not an assignment). A quoted
/// identifier (`export 'PASSWORD'=x`, which the shell reads as
/// `PASSWORD=x`) is returned without its quotes.
fn name_before(line: &str, eq: usize) -> &str {
    let bytes = line.as_bytes();
    let is_name = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    let quote = match eq.checked_sub(1).map(|i| bytes[i]) {
        Some(q @ (b'\'' | b'"')) => Some(q),
        _ => None,
    };
    let end = if quote.is_some() { eq - 1 } else { eq };
    let mut start = end;
    while start > 0 && is_name(bytes[start - 1]) {
        start -= 1;
    }
    match quote {
        Some(q) if start > 0 && bytes[start - 1] == q && start < end => &line[start..end],
        Some(_) => "",
        None => &line[start..end],
    }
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
///
/// Unmatched `)` at the end of the word close a subshell the assignment sits
/// in (`(export API_KEY=x)`): the shell never reads them as part of the
/// value, so they stay outside it and in the output.
fn value_span(line: &str, start: usize) -> (usize, usize, usize) {
    let bytes = line.as_bytes();
    let word = word_end(bytes, start);
    let end = word - unmatched_closing_parens(bytes, start, word);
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

/// How many raw `)` end `bytes[start..end]` without a `(` of their own in
/// it. Parentheses inside a quote or substitution do not count; a construct
/// that does not close within the word gives 0, keeping the word whole.
fn unmatched_closing_parens(bytes: &[u8], start: usize, end: usize) -> usize {
    let mut depth = 0usize;
    let mut tail = 0;
    let mut i = start;
    while i < end {
        if opens_construct(bytes, i) {
            match skip_construct(bytes, i, 0) {
                Some(after) if after <= end => {
                    i = after;
                    tail = 0;
                    continue;
                }
                _ => return 0,
            }
        }
        match bytes[i] {
            b'(' => {
                depth += 1;
                tail = 0;
            }
            b')' if depth > 0 => {
                depth -= 1;
                tail = 0;
            }
            b')' => tail += 1,
            _ => tail = 0,
        }
        i += 1;
    }
    tail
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

/// True when `value` holds a `scheme://` whose authority is cut by
/// whitespace before an `@` further on: `"postgres://u:pa ss@host"` is a
/// password with a space in it, which `mask_url_credentials` — ending the
/// authority at the first whitespace — would print half of. Only asked of a
/// whole quoted value (or fish's), where the space cannot end the word; the
/// whole value is masked then, at the cost of a sentence that merely
/// mentions a URL and an `@`.
fn url_userinfo_may_hold_space(value: &str) -> bool {
    value.match_indices("://").any(|(at, _)| {
        let authority = &value[at + 3..];
        authority
            .find(char::is_whitespace)
            .is_some_and(|space| !authority[..space].contains('/') && authority[space..].contains('@'))
    })
}

/// Long options whose separate-word value is a credential
/// (`--password pw`, `--token t`); the `--opt=value` form is an assignment
/// and `mask_secret` already covers it.
const SECRET_OPTION_HINTS: &[&str] = &["password", "passwd", "token", "secret"];

/// Options whose value is `user:password` (curl and friends).
const USER_OPTIONS: &[&str] = &["-u", "-U", "--user", "--proxy-user"];

/// Masks the credentials a command line hands over in plain sight:
/// `-u user:pass` (the part after the first `:`), `--password pw`, and the
/// value of an `Authorization:` header or of a header named like a secret
/// (`X-Api-Key: ...`), keeping an auth scheme (`Bearer`, `Basic`) readable.
///
/// Quoting is only followed as far as needed to find the end of a value:
/// these sit inside alias and function bodies, already within quotes, so a
/// word starts after whitespace or a quote and ends at the next one. An
/// unclosed quote runs the value to the end of the line.
fn mask_command_credentials(line: &str) -> String {
    let bytes = line.as_bytes();
    let mut secrets: Vec<(usize, usize)> = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let word_start = i == 0 || matches!(bytes[i - 1], b' ' | b'\t' | b'\'' | b'"');
        if !word_start || matches!(bytes[i], b' ' | b'\t' | b'\'' | b'"') {
            i += 1;
            continue;
        }
        let word_end = bytes[i..]
            .iter()
            .position(|b| matches!(b, b' ' | b'\t' | b'\'' | b'"'))
            .map_or(bytes.len(), |off| i + off);
        let word = &line[i..word_end];
        let found = if USER_OPTIONS.contains(&word) {
            argument_span(bytes, word_end).and_then(|(start, end)| {
                let colon = line[start..end].find(':')?;
                Some((start + colon + 1, end))
            })
        } else if let Some(option) = word
            .strip_prefix("--")
            .filter(|option| option.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'))
        {
            let lowered = option.to_ascii_lowercase();
            if SECRET_OPTION_HINTS.iter().any(|hint| lowered.contains(hint)) {
                argument_span(bytes, word_end).filter(|&(start, _)| bytes.get(start) != Some(&b'-'))
            } else {
                None
            }
        } else if let Some(header) = word.strip_suffix(':').filter(|header| is_secret_header(header)) {
            let has_scheme =
                header.eq_ignore_ascii_case("authorization") || header.eq_ignore_ascii_case("proxy-authorization");
            header_value_span(bytes, word_end, has_scheme)
        } else {
            None
        };
        // Past the value whether or not it is masked now: a value masked on
        // an earlier pass must not be read as an option of its own on this
        // one, or a second pass would mask what the first left alone.
        i = match found {
            Some((start, end)) => {
                if start < end && &line[start..end] != "<redacted>" {
                    secrets.push((start, end));
                }
                end.max(word_end)
            }
            None => word_end,
        };
    }
    let mut out = String::with_capacity(line.len());
    let mut copied = 0;
    for (start, end) in secrets {
        out.push_str(&line[copied..start]);
        out.push_str("<redacted>");
        copied = end;
    }
    out.push_str(&line[copied..]);
    out
}

/// A header name (`Authorization`, `X-Api-Key`, `Private-Token`) whose
/// value is a credential.
fn is_secret_header(name: &str) -> bool {
    !name.is_empty()
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        && (name.to_ascii_lowercase().contains("authorization") || name_looks_sensitive(name))
}

/// The argument after `from`: past blanks, then either a quoted string (its
/// inside) or a run up to whitespace or a quote, backslash escapes
/// included. `None` when the line ends first. Both ends are ASCII positions
/// or the line's end.
fn argument_span(bytes: &[u8], from: usize) -> Option<(usize, usize)> {
    let start = from + bytes[from..].iter().position(|b| !matches!(b, b' ' | b'\t'))?;
    // `-ume:pw` glued to its option is not followed; a blank is required so
    // that `--token'` closing an alias is not read as a quoted argument.
    if from == start {
        return None;
    }
    if let quote @ (b'\'' | b'"') = bytes[start] {
        return Some((start + 1, quoted_end(bytes, start + 1, quote)));
    }
    let mut i = start;
    while i < bytes.len() && !matches!(bytes[i], b' ' | b'\t' | b'\'' | b'"') {
        i += if bytes[i] == b'\\' { 2 } else { 1 };
    }
    Some((start, i.min(bytes.len())))
}

/// Index of the unescaped `quote` closing a string that starts at `from`,
/// or the line's end when there is none.
fn quoted_end(bytes: &[u8], from: usize, quote: u8) -> usize {
    let mut i = from;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' if quote == b'"' => i += 2,
            b if b == quote => return i,
            _ => i += 1,
        }
    }
    bytes.len()
}

/// A header's value after the `Name:` ending at `from`: to the closing
/// quote of the string it sits in, or the line's end. For an
/// authorization header a leading scheme word stays readable.
fn header_value_span(bytes: &[u8], from: usize, has_scheme: bool) -> Option<(usize, usize)> {
    let mut start = from + bytes[from..].iter().position(|b| !matches!(b, b' ' | b'\t'))?;
    if start == from {
        return None;
    }
    let mut end = start;
    while end < bytes.len() && !matches!(bytes[end], b'\'' | b'"') {
        end += if bytes[end] == b'\\' { 2 } else { 1 };
    }
    let end = end.min(bytes.len());
    if has_scheme {
        let scheme = bytes[start..end].iter().take_while(|b| b.is_ascii_alphabetic()).count();
        let after = start + scheme;
        if scheme > 0 && after < end && matches!(bytes[after], b' ' | b'\t') {
            start = after + bytes[after..end].iter().take_while(|b| matches!(b, b' ' | b'\t')).count();
        }
    }
    Some((start, end))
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
