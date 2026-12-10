//! The `env` section reads shell rc files and prints the lines worth a
//! review. It must never write to them, and what it prints must not carry
//! the secrets those files hold.

mod common;

use common::{Sandbox, assert_unchanged, chmod, symlink, write};
use system_cleaner::sections::environments::{mask_rc_line, mask_secret};

const SECRETS: &[&str] = &[
    "hunter2secret",
    "ghp_tokenvalue123",
    "two words here",
    "tok_alias_secret",
    "fishy_secret_1",
];

fn awkward_rc_files(sb: &Sandbox) {
    write(
        sb.h(".bashrc"),
        "# comment\r\nexport API_KEY=hunter2secret\r\nexport PATH=\"$HOME/bin:$PATH\"\r\nalias ll='ls -l'\r\n",
    );
    write(
        sb.h(".bash_profile"),
        "export GH=\"ghp_tokenvalue123\"\nsource ~/.bashrc",
    );
    write(sb.h(".bash_aliases"), "");
    write(
        sb.h(".zshrc"),
        format!(
            "export PASSWORD='two words here'\nexport LONG={}\n",
            "x".repeat(1 << 20)
        ),
    );
    write(sb.h(".zshenv"), b"export API_KEY=\xff\xfe\x00binary\x01\n".as_slice());
    write(
        sb.h(".profile"),
        "export EDITOR=vim\n\n\n   \n\teval \"$(ssh-agent)\" --token=tok_alias_secret\n",
    );
    write(
        sb.h(".config/fish/config.fish"),
        "set -gx MY_TOKEN fishy_secret_1\nset -gx EDITOR vim\n",
    );
    write(
        sb.h(".config/fish/conf.d/a.fish"),
        "set -Ux API_SECRET fishy_secret_1 extra words\n",
    );
    write(
        sb.h(".config/fish/conf.d/not-fish.txt"),
        "export API_KEY=hunter2secret\n",
    );
    write(
        sb.outside.join("dotfiles/zprofile"),
        "export API_KEY=hunter2secret\nexport PATH=/opt/bin:$PATH\n",
    );
    symlink(sb.outside.join("dotfiles/zprofile"), sb.h(".zprofile"));
    chmod(sb.h(".bashrc"), 0o600);
    chmod(sb.h(".bash_profile"), 0o400);
    chmod(sb.h(".config/fish/config.fish"), 0o444);
}

#[test]
fn rc_files_are_byte_identical_after_dry_and_repeated_live_runs() {
    let sb = Sandbox::new();
    awkward_rc_files(&sb);
    let before = sb.snap();
    for mode in ["--dry-run", "--yes", "--yes"] {
        let run = sb.run([mode, "--section", "env"]);
        run.assert_code(0);
        // Contents, modes, mtimes, link targets and the absence of any
        // backup or temp file next to them.
        assert_unchanged(&before, &sb.snap());
    }
}

#[test]
fn rc_dump_shows_configuration_without_the_secrets_in_it() {
    let sb = Sandbox::new();
    awkward_rc_files(&sb);
    let run = sb.run(["--dry-run", "--section", "env"]);
    run.assert_code(0);
    let printed = format!("{}{}", run.stdout, run.stderr);
    for secret in SECRETS {
        assert!(
            !printed.contains(secret),
            "'{secret}' was printed:\n{}",
            &run.stdout[..run.stdout.len().min(4000)]
        );
    }
    assert!(
        printed.contains("export PATH=\"$HOME/bin:$PATH\""),
        "non-secret lines must stay readable"
    );
    assert!(
        printed.contains("export PATH=/opt/bin:$PATH"),
        "a symlinked rc file is still read"
    );
    assert!(printed.contains("set -gx EDITOR vim"));
    assert!(printed.contains("(no matches)"), "an empty rc file is reported as such");
    assert!(!printed.contains("not-fish.txt"), "only *.fish fragments are read");
}

#[test]
fn rc_dump_is_the_same_on_every_run() {
    let sb = Sandbox::new();
    awkward_rc_files(&sb);
    let first = sb.run(["--yes", "--section", "env"]);
    let second = sb.run(["--yes", "--section", "env"]);
    let body = |out: &str| {
        out.split_once("Shell RC stale references")
            .map(|(_, rest)| rest.to_owned())
    };
    assert!(body(&first.stdout).is_some());
    assert_eq!(body(&first.stdout), body(&second.stdout));
}

#[test]
fn unreadable_or_non_file_rc_paths_are_skipped_without_failing() {
    skip_if_root!("root reads through mode 000");
    let sb = Sandbox::new();
    write(sb.h(".bashrc"), "export API_KEY=hunter2secret\n");
    chmod(sb.h(".bashrc"), 0o000);
    sb.dir(".zshrc");
    symlink("nowhere", sb.h(".profile"));
    symlink(".zshenv", sb.h(".zshenv"));
    sb.dir(".config/fish/conf.d/dir.fish");
    let before = sb.snap();
    let run = sb.run(["--yes", "--section", "env"]);
    chmod(sb.h(".bashrc"), 0o600);
    run.assert_code(0);
    assert!(!run.stdout.contains("hunter2secret"));
    chmod(sb.h(".bashrc"), 0o000);
    assert_unchanged(&before, &sb.snap());
    chmod(sb.h(".bashrc"), 0o600);
}

#[test]
fn lines_without_a_sensitive_assignment_pass_through_untouched() {
    for line in [
        "",
        " ",
        "=",
        "==",
        "= =",
        "a=",
        "x==y",
        "export PATH=\"$HOME/.cargo/bin:$PATH\"",
        "export PATH=$PATH:/usr/local/go/bin",
        "export EDITOR=vim",
        "export LANG=en_US.UTF-8",
        "source ~/.nvm/nvm.sh",
        ". \"$HOME/.cargo/env\"",
        "eval \"$(pyenv init -)\"",
        "[ \"$x\" = \"y\" ] && echo ok",
        "if [[ $a == b ]]; then",
        "alias ll='ls -l --color=auto'",
        "export MANPAGER='sh -c \"col -bx | bat -l man -p\"'",
        "export NVM_DIR=\"$HOME/.nvm\"",
        "export GOPATH=$HOME/go",
        "set -gx EDITOR vim",
        "set PATH $PATH /opt/bin",
        "set -e fish_greeting",
        "set",
        "set ",
        "set -gx",
        "settings",
        "# export API_KEY goes here",
        "export NAÏVE=ünïcödé",
        "export EMOJI=\u{1f512}",
        "\t\texport X=1\t\t",
        "export A=1\r",
    ] {
        assert_eq!(mask_rc_line(line), line, "line was altered");
        assert_eq!(mask_secret(line), line, "line was altered");
    }
}

#[test]
fn sensitive_assignments_are_redacted_and_the_rest_of_the_line_kept() {
    for (line, expected) in [
        ("export API_KEY=abc", "export API_KEY=<redacted>"),
        ("API_KEY=", "API_KEY=<redacted>"),
        ("export API_KEY=abc\r", "export API_KEY=<redacted>\r"),
        ("export A=1 API_KEY=abc B=2", "export A=1 API_KEY=<redacted> B=2"),
        (
            "export GITHUB_TOKEN=\"a b c\" EDITOR=vim",
            "export GITHUB_TOKEN=<redacted> EDITOR=vim",
        ),
        (
            "export DB_PASSWORD='p w' # prod",
            "export DB_PASSWORD=<redacted> # prod",
        ),
        ("export Secret_Thing=x", "export Secret_Thing=<redacted>"),
        ("export TOKEN=\"never closed", "export TOKEN=<redacted>"),
        ("export FOO=sk-abcdef", "export FOO=<redacted>"),
        ("export FOO=\"ghp_abcdef\"", "export FOO=<redacted>"),
        ("export FOO=0123456789abcdef0123456789abcdef", "export FOO=<redacted>"),
        (
            "alias k='kubectl --token=abc get pods'",
            "alias k='kubectl --token=<redacted> get pods'",
        ),
        (
            "export AWS_SECRET_ACCESS_KEY=ab/cd+ef==",
            "export AWS_SECRET_ACCESS_KEY=<redacted>",
        ),
        ("export PASSWORD=pässwörd", "export PASSWORD=<redacted>"),
        ("reset API_KEY=1", "reset API_KEY=<redacted>"),
        ("set -gx API_KEY abc", "set -gx API_KEY <redacted>"),
        ("  set -x GH ghp_abc", "  set -x GH <redacted>"),
        ("set -Ux MY_TOKEN one two three", "set -Ux MY_TOKEN <redacted>"),
        (
            "set --global --export API_SECRET \"quoted value\"",
            "set --global --export API_SECRET <redacted>",
        ),
    ] {
        assert_eq!(mask_rc_line(line), expected, "for {line:?}");
        assert_eq!(
            mask_rc_line(expected),
            expected,
            "masking must be idempotent for {line:?}"
        );
    }
}

#[test]
fn pathological_lines_are_masked_in_bounded_time_without_panicking() {
    let many = "A=1 ".repeat(200_000);
    assert_eq!(mask_rc_line(&many), many);
    let secrets = "API_KEY=x ".repeat(100_000);
    assert_eq!(mask_rc_line(&secrets), "API_KEY=<redacted> ".repeat(100_000));
    let quotes = "=\"".repeat(100_000);
    let _ = mask_rc_line(&quotes);
    let equals = "=".repeat(1 << 20);
    assert_eq!(mask_rc_line(&equals), equals);
    let nested = format!("alias a={}", "'x=".repeat(5_000));
    let _ = mask_rc_line(&nested);
    let fish = format!("set {}", "-x ".repeat(100_000));
    assert_eq!(mask_rc_line(&fish), fish);
    let multibyte = "ключ=значение 鍵=値 ".repeat(10_000);
    assert_eq!(mask_rc_line(&multibyte), multibyte);
}

#[test]
fn shell_escapes_inside_a_secret_do_not_cut_the_redaction_short() {
    for line in [
        r#"export API_KEY="abc\"LEAKED tail""#,
        r"export API_KEY=abc\ LEAKED",
        r"export API_KEY=$'abc LEAKED'",
        r#"export API_KEY="abc"'LEAKED'"#,
        "set -gx API_KEY abc; set -gx OTHER_TOKEN LEAKED",
    ] {
        let masked = mask_rc_line(line);
        assert!(!masked.contains("LEAKED"), "{line:?} -> {masked:?}");
    }
}

#[test]
fn credentials_inside_urls_are_redacted() {
    for line in [
        "export DATABASE_URL=postgres://admin:LEAKED@db.internal/prod",
        "export HTTPS_PROXY=http://user:LEAKED@proxy:8080",
        "export PIP_INDEX_URL=https://__token__:LEAKED@pypi.example/simple",
    ] {
        let masked = mask_rc_line(line);
        assert!(!masked.contains("LEAKED"), "{line:?} -> {masked:?}");
    }
}

#[test]
fn no_part_of_a_secret_survives_quoting_substitution_or_a_second_statement() {
    for line in [
        "set -gx PATH /opt/bin; set -gx API_KEY LEAKED",
        "test -n x; and set -gx API_KEY LEAKED",
        "if true; set -gx MY_TOKEN LEAKED; end",
        "export PATH=/x; export API_KEY=LEAKED",
        "export A=1 && export TOKEN=\"x LEAKED\"",
        "export A=1 || API_KEY=LEAKED",
        "export API_KEY=$(pass show api LEAKED)",
        "export API_KEY=\"$(echo \"a LEAKED\")\"",
        "export API_KEY=`cat key LEAKED`",
        "export API_KEY=${KEY:-LEAKED}",
        "export API_KEY=$'a\\' LEAKED'",
        "export API_KEY='a'\"b\"\\ LEAKED",
        "export FOO=a,API_KEY=LEAKED",
        "export API_KEY=\"unterminated \\\" LEAKED",
        "export API_KEY=abc\\",
        "set -gx API_KEY 'a; LEAKED'",
        r"set -gx API_KEY a\;LEAKED",
    ] {
        let masked = mask_rc_line(line);
        assert!(!masked.contains("LEAKED") && !masked.ends_with("abc\\"), "{line:?} -> {masked:?}");
        assert_eq!(mask_rc_line(&masked), masked, "masking must be idempotent for {line:?}");
    }
}

#[test]
fn statements_around_a_secret_stay_readable() {
    for (line, expected) in [
        (
            "set -gx PATH /opt/bin; set -gx API_KEY v",
            "set -gx PATH /opt/bin; set -gx API_KEY <redacted>",
        ),
        (
            "export TOKEN=\"a\\\"b c\" && echo done",
            "export TOKEN=<redacted> && echo done",
        ),
        ("export API_KEY=a\\ b EDITOR=vim", "export API_KEY=<redacted> EDITOR=vim"),
        ("export API_KEY='a'b'c' X=1", "export API_KEY=<redacted> X=1"),
    ] {
        assert_eq!(mask_rc_line(line), expected, "for {line:?}");
    }
}

#[test]
fn url_credentials_lose_the_password_and_keep_the_rest() {
    for (line, expected) in [
        (
            "export DATABASE_URL=postgres://admin:s3cret@db.internal/prod",
            "export DATABASE_URL=postgres://admin:<redacted>@db.internal/prod",
        ),
        (
            "export REPO=https://ghp_abc@github.com/o/r.git",
            "export REPO=https://<redacted>@github.com/o/r.git",
        ),
        (
            "alias db='psql postgres://u:pw@h/db'",
            "alias db='psql postgres://u:<redacted>@h/db'",
        ),
        ("set -gx DB mysql://u:pw@h", "set -gx DB mysql://u:<redacted>@h"),
        // A password holding @, / or an escaped space is covered whole.
        ("export U=http://u:LE/AK@ED@h/x", "export U=http://u:<redacted>@h/x"),
        ("export U=http://u:LEA\\ KED@h", "export U=http://u:<redacted>@h"),
    ] {
        assert_eq!(mask_rc_line(line), expected, "for {line:?}");
        assert_eq!(mask_rc_line(expected), expected, "idempotent for {line:?}");
    }
    for line in [
        "export URL=https://example.com/pkg@1.0",
        "git clone https://github.com/o/r",
        "export PATH=$PATH:/usr/local/bin",
        "source <(curl -s https://example.com/x)",
    ] {
        assert_eq!(mask_rc_line(line), line, "a URL without credentials was altered");
    }
}

#[test]
fn deep_or_unclosed_constructs_are_masked_in_bounded_time() {
    let nested = format!("export API_KEY={}LEAKED", "$(".repeat(100_000));
    assert_eq!(mask_rc_line(&nested), "export API_KEY=<redacted>");
    let closed = format!("export API_KEY={}x{} LEAKED", "\"$(".repeat(20), ")\"".repeat(20));
    assert!(!mask_rc_line(&closed).contains("LEAKED"));
    for line in [
        "\\".repeat(1 << 20),
        "\"\\\"".repeat(100_000),
        "$'".repeat(100_000),
        "`;".repeat(100_000),
        "a://".repeat(100_000),
        "x://u:p@".repeat(50_000),
        format!("A={}", "${".repeat(100_000)),
    ] {
        let _ = mask_rc_line(&line);
    }
}

#[test]
fn a_url_password_with_whitespace_inside_quotes_is_never_printed() {
    for line in [
        "export DB=\"postgres://u:pa LEAKED@host/db\"",
        "export DB='postgres://u:pa LEAKED more@host/db'",
        "DB=\"mysql://u:a\tLEAKED@h\" EDITOR=vim",
        "alias db='psql \"postgres://u:p LEAKED@h/db\"'",
        "set -gx DB \"postgres://u:pa LEAKED@h/db\"",
    ] {
        let masked = mask_rc_line(line);
        assert!(!masked.contains("LEAKED"), "{line:?} -> {masked:?}");
        assert_eq!(mask_rc_line(&masked), masked, "idempotent for {line:?}");
    }
    assert_eq!(
        mask_rc_line("export DB=\"postgres://u:pa ss@host/db\" EDITOR=vim"),
        "export DB=<redacted> EDITOR=vim"
    );
    // No space in the authority: only the password goes, as before.
    assert_eq!(
        mask_rc_line("export DB=\"postgres://u:pw@host/my db\""),
        "export DB=\"postgres://u:<redacted>@host/my db\""
    );
}

#[test]
fn a_quoted_variable_name_is_judged_without_its_quotes() {
    for (line, expected) in [
        ("export 'PASSWORD'=LEAKED", "export 'PASSWORD'=<redacted>"),
        ("export \"API_KEY\"=LEAKED", "export \"API_KEY\"=<redacted>"),
        ("'DB_TOKEN'=\"LEAKED x\"", "'DB_TOKEN'=<redacted>"),
    ] {
        assert_eq!(mask_rc_line(line), expected, "for {line:?}");
        assert_eq!(mask_rc_line(expected), expected, "idempotent for {line:?}");
    }
    for line in ["export 'EDITOR'=vim", "[ \"$x\"=\"y\" ]", "export ''=x", "export 'A\"=x"] {
        assert_eq!(mask_rc_line(line), line, "line was altered");
    }
}

#[test]
fn closing_parentheses_after_a_masked_value_are_kept() {
    for (line, expected) in [
        ("(export A=1; export API_KEY=abc)", "(export A=1; export API_KEY=<redacted>)"),
        ("( API_KEY=abc )", "( API_KEY=<redacted> )"),
        ("((export TOKEN=abc))", "((export TOKEN=<redacted>))"),
        ("(export TOKEN=\"a b\")", "(export TOKEN=<redacted>)"),
        ("(export API_KEY=$(cat key))", "(export API_KEY=<redacted>)"),
    ] {
        assert_eq!(mask_rc_line(line), expected, "for {line:?}");
        assert_eq!(mask_rc_line(expected), expected, "idempotent for {line:?}");
    }
    // A `)` inside the value, or one the value opened, stays masked with it.
    for (line, expected) in [
        ("export API_KEY=a)LEAKED", "export API_KEY=<redacted>"),
        ("export API_KEY=(LEAKED)", "export API_KEY=<redacted>"),
        ("export API_KEY='LEAKED)'", "export API_KEY=<redacted>"),
    ] {
        assert_eq!(mask_rc_line(line), expected, "for {line:?}");
    }
}

#[test]
fn credentials_handed_to_a_command_lose_only_the_secret() {
    for (line, expected) in [
        (
            "alias up='curl -u me:LEAKED https://x/api; source ~/.x'",
            "alias up='curl -u me:<redacted> https://x/api; source ~/.x'",
        ),
        ("curl --user me:LEAKED url", "curl --user me:<redacted> url"),
        ("curl -u \"me:LEAKED pw\" url", "curl -u \"me:<redacted>\" url"),
        (
            "alias gh='curl -H \"Authorization: Bearer LEAKED\" https://api'",
            "alias gh='curl -H \"Authorization: Bearer <redacted>\" https://api'",
        ),
        (
            "export H=\"Authorization: token LEAKED\"",
            "export H=\"Authorization: token <redacted>\"",
        ),
        (
            "alias x='curl -H \"X-Api-Key: LEAKED\" url'",
            "alias x='curl -H \"X-Api-Key: <redacted>\" url'",
        ),
        ("f() { curl -H 'authorization: LEAKED' u; }", "f() { curl -H 'authorization: <redacted>' u; }"),
        (
            "alias db='mysqldump --password LEAKED db'",
            "alias db='mysqldump --password <redacted> db'",
        ),
        ("alias db='tool --password=LEAKED db'", "alias db='tool --password=<redacted> db'"),
        ("gh auth login --with-token \"LEAKED x\"", "gh auth login --with-token \"<redacted>\""),
    ] {
        assert_eq!(mask_rc_line(line), expected, "for {line:?}");
        assert_eq!(mask_rc_line(expected), expected, "idempotent for {line:?}");
    }
    for line in [
        "alias s='sort -u file'",
        "alias d='docker run --user 1000 img'",
        "alias t='tool --token-file'",
        "alias t='tool --password --other'",
        "export URL=https://example.com",
        "echo Authorization:",
        "alias c='curl -H \"Accept: text/plain\" url'",
    ] {
        assert_eq!(mask_rc_line(line), line, "line was altered");
    }
}

#[test]
fn credential_forms_are_masked_in_the_printed_dump() {
    let sb = Sandbox::new();
    write(
        sb.h(".bashrc"),
        "export DB=\"postgres://u:pa LEAKED1@h/db\"\n\
         export 'PASSWORD'=LEAKED2\n\
         (export A=1; export API_KEY=LEAKED3)\n\
         alias up='curl -u me:LEAKED4 -H \"Authorization: Bearer LEAKED5\" u; source ~/.x'\n",
    );
    let run = sb.run(["--dry-run", "--section", "env"]);
    run.assert_code(0);
    assert!(!run.stdout.contains("LEAKED"), "{}", run.all());
    assert!(run.stdout.contains("(export A=1; export API_KEY=<redacted>)"), "{}", run.all());
    assert!(run.stdout.contains("Authorization: Bearer <redacted>"), "{}", run.all());
}
