//! Property checks over generated input. Every generator is seeded, so a
//! failure names the seed that reproduces it.

mod common;

use common::{
    EVERY_OPT_IN, LIVE_SECTIONS, Rng, Sandbox, Snapshot, assert_removed_exactly, assert_unchanged, mkdir, removed,
    symlink, write,
};
use std::collections::BTreeSet;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use system_cleaner::sections::distro::from_id_fields;
use system_cleaner::sections::environments::mask_rc_line;

const LINE_TOKENS: &[&str] = &[
    "export ",
    "set ",
    "set -gx ",
    "-x ",
    "alias ",
    "eval ",
    "source ",
    "API_KEY",
    "TOKEN",
    "my_secret",
    "PASSWORD",
    "PATH",
    "FOO",
    "EDITOR",
    "=",
    "=",
    "=",
    "\"",
    "'",
    " ",
    " ",
    "\t",
    "\r",
    "sk-abc",
    "ghp_x",
    "/usr/bin",
    ":",
    "$HOME",
    "é",
    "日本",
    "🔒",
    "\\",
    ";",
    "#",
    "a",
    "Z9_",
    "<redacted>",
    "0123456789abcdef0123456789abcdef",
    "\u{a0}",
    "\u{2028}",
    "--token",
    "-u ",
    "Authorization: ",
    "Bearer ",
    "(",
    ")",
    "://",
    "@",
];

fn random_line(rng: &mut Rng) -> String {
    (0..rng.below(14)).map(|_| *rng.pick(LINE_TOKENS)).collect()
}

#[test]
fn masking_never_panics_settles_and_leaves_plain_lines_alone() {
    for seed in 0..8 {
        let mut rng = Rng::new(seed);
        for _ in 0..4000 {
            let line = random_line(&mut rng);
            let masked = mask_rc_line(&line);
            // Not strict idempotence: text glued to a closing quote
            // (`KEY='a'b`) survives the first pass and goes in the second —
            // the leak pinned in safety_secrets. A pass may only ever remove.
            let twice = mask_rc_line(&masked);
            assert!(twice.len() <= masked.len(), "seed {seed}: a second pass grew {line:?}");
            assert_eq!(
                mask_rc_line(&twice),
                twice,
                "seed {seed}: masking does not settle for {line:?}"
            );
            // `--token value` and `Name: value` are credentials without an
            // `=`; `:` and `--` mark every line that can hold one.
            if !line.contains('=') && !line.contains("set ") && !line.contains(':') && !line.contains("--") {
                assert_eq!(masked, line, "seed {seed}: a line with no assignment changed");
            }
            let markers = line.matches('=').count() + line.matches(':').count() + line.matches("--").count();
            let bound = line.len() + "<redacted>".len() * (markers + 1);
            assert!(
                masked.len() <= bound,
                "seed {seed}: output grew past any redaction for {line:?}"
            );
        }
    }
}

#[test]
fn a_planted_secret_under_a_sensitive_name_never_survives_masking() {
    const NAMES: &[&str] = &[
        "API_KEY",
        "GITHUB_TOKEN",
        "db_password",
        "MySecret",
        "AWS_SECRET_ACCESS_KEY",
        "X_CREDENTIALS",
        "PASSWD",
    ];
    const FILLER: &[&str] = &[
        "export ",
        "A=1 ",
        "PATH=/bin:$PATH ",
        "EDITOR=vim ",
        " ",
        "# note ",
        "B=two ",
        "\t",
    ];
    for seed in 0..8 {
        let mut rng = Rng::new(seed);
        for round in 0..2000 {
            let secret = format!("S3CR3T{:x}", rng.next());
            let name = rng.pick(NAMES);
            let before: String = (0..rng.below(4)).map(|_| *rng.pick(FILLER)).collect();
            let after: String = (0..rng.below(4))
                .map(|_| format!(" {}", rng.pick(FILLER).trim()))
                .collect();
            let assignment = match round % 4 {
                0 => format!("{name}={secret}"),
                1 => format!("{name}=\"{secret}\""),
                2 => format!("{name}='{secret} with words'"),
                _ => format!("{name}=\"prefix {secret}\""),
            };
            let line = format!("{before}{assignment}{after}");
            let masked = mask_rc_line(&line);
            assert!(!masked.contains(&secret), "seed {seed}: {line:?} -> {masked:?}");
            assert!(masked.contains("<redacted>"));

            let fish = format!("set -gx {name} {secret}{after}");
            let masked = mask_rc_line(&fish);
            assert!(!masked.contains(&secret), "seed {seed}: {fish:?} -> {masked:?}");
        }
    }
}

#[test]
fn distro_mapping_is_total_and_only_ever_driven_by_a_known_token() {
    const TOKENS: &[&str] = &[
        "arch", "debian", "ubuntu", "fedora", "rhel", "suse", "opensuse", "alpine", "steamos", "Arch", "arch2", "",
        " ", "\t", "\n", "x", "-", "\"", "'", "=", "/", "\0", "é", "linux", "like",
    ];
    const KNOWN: &[&str] = &[
        "arch", "debian", "ubuntu", "fedora", "rhel", "suse", "opensuse", "alpine", "steamos",
    ];
    for seed in 0..8 {
        let mut rng = Rng::new(seed);
        for _ in 0..4000 {
            let id: String = (0..rng.below(3)).map(|_| *rng.pick(TOKENS)).collect();
            let like: String = (0..rng.below(6)).map(|_| *rng.pick(TOKENS)).collect();
            let result = from_id_fields(&id, &like);
            assert_eq!(result, from_id_fields(&id, &like));
            let justified = KNOWN.contains(&id.as_str()) || like.split_whitespace().any(|token| KNOWN.contains(&token));
            assert_eq!(
                result.is_some(),
                justified,
                "seed {seed}: ID={id:?} ID_LIKE={like:?} -> {result:?}"
            );
        }
    }
}

const DIR_NAMES: &[&str] = &[
    "src",
    "target",
    "build",
    "node_modules",
    "docs",
    "a",
    "b",
    "lib",
    ".git",
    "__pycache__",
    ".venv",
    "dist",
    "my proj",
    "tést",
    ".cache",
    "vendor",
    "bundle",
    "zig-out",
    ".snapshots",
];
const FILE_NAMES: &[&str] = &[
    "Cargo.toml",
    "package.json",
    "main.rs",
    "notes.txt",
    "x.pyc",
    "x.o",
    "Makefile",
    "pyvenv.cfg",
    "CMakeLists.txt",
    "a.swp",
    "lib.so",
    "pom.xml",
    "build.gradle",
    "Gemfile",
    "x.cabal",
];
const PROJECTS: &[(&str, &str)] = &[
    ("Cargo.toml", "target"),
    ("Cargo.toml", "target"),
    ("package.json", "node_modules"),
    ("pom.xml", "target"),
    ("Makefile", "build"),
    ("x.cabal", "dist"),
];
/// Names that are user data under every rule the tool has.
const NEVER_REMOVED: &[&str] = &[
    "src",
    "docs",
    "a",
    "b",
    "lib",
    "my proj",
    "tést",
    ".cache",
    "vendor",
    ".git",
    ".snapshots",
    "Cargo.toml",
    "package.json",
    "main.rs",
    "notes.txt",
    "Makefile",
    "CMakeLists.txt",
    "a.swp",
    "pom.xml",
    "build.gradle",
    "Gemfile",
    "x.cabal",
];

fn grow(rng: &mut Rng, dir: &Path, outside: &Path, depth: usize, dirs: &mut Vec<PathBuf>) {
    for index in 0..1 + rng.below(5) {
        if rng.chance(5) {
            // Links get their own names, so that a marker or an artifact is
            // always a real file or directory and the model below stays simple.
            let target = if rng.chance(50) {
                outside.to_path_buf()
            } else {
                dir.to_path_buf()
            };
            let link = dir.join(format!("lnk{index}"));
            if std::fs::symlink_metadata(&link).is_err() {
                symlink(target, link);
            }
        } else if rng.chance(55) && depth < 5 {
            let child = dir.join(rng.pick(DIR_NAMES));
            if !child.exists() {
                mkdir(&child);
                dirs.push(child.clone());
                // Plain random picks rarely put a marker beside its
                // artifact; plant whole projects so the rules get exercised.
                if rng.chance(35) {
                    let (marker, artifact) = *rng.pick(PROJECTS);
                    if !child.join(marker).exists() && !child.join(artifact).exists() {
                        write(child.join(marker), "generated");
                        write(child.join(artifact).join("out.bin"), "generated");
                        dirs.push(child.join(artifact));
                    }
                }
                grow(rng, &child, outside, depth + 1, dirs);
            }
        } else {
            let file = dir.join(rng.pick(FILE_NAMES));
            if !file.exists() {
                write(file, "generated");
            }
        }
    }
}

/// What the rust section may remove, derived from the snapshot alone: a
/// directory named `target` beside a `Cargo.toml` file, outside every
/// skipped tree, outermost match only.
fn rust_model(before: &Snapshot, exclude: Option<&Path>) -> Vec<PathBuf> {
    let mut matched: Vec<&PathBuf> = Vec::new();
    for (path, node) in before {
        let Ok(below_home) = path.strip_prefix("home") else {
            continue;
        };
        if node.kind != "dir" || path.file_name().is_none_or(|name| name != "target") {
            continue;
        }
        let marker = path.with_file_name("Cargo.toml");
        if before.get(&marker).is_none_or(|marker| marker.kind != "file") {
            continue;
        }
        let skipped = below_home
            .components()
            .any(|c| [".git", ".snapshots", "node_modules"].contains(&c.as_os_str().to_str().unwrap()));
        // BTreeMap order puts a parent before its children. A match hides
        // what is below it even when --exclude then keeps the match itself.
        let nested = matched.iter().any(|outer| path.starts_with(outer));
        if !skipped && !nested {
            matched.push(path);
        }
    }
    let protected = |path: &Path| exclude.is_some_and(|ex| path.starts_with(ex) || ex.starts_with(path));
    matched.into_iter().filter(|path| !protected(path)).cloned().collect()
}

#[test]
fn generated_trees_lose_only_what_the_rules_allow() {
    let (mut modelled, mut swept, mut excluded) = (0, 0, 0);
    for seed in 0..40 {
        let sb = Sandbox::new();
        let mut rng = Rng::new(seed);
        write(sb.outside.join("precious.txt"), "keep");
        let mut dirs = Vec::new();
        grow(&mut rng, &sb.home, &sb.outside, 0, &mut dirs);
        grow(&mut rng, &sb.home, &sb.outside, 0, &mut dirs);

        let exclude = if !dirs.is_empty() && rng.chance(60) {
            Some(rng.pick(&dirs).clone())
        } else {
            None
        };
        let exclude_rel = exclude
            .as_ref()
            .map(|ex| ex.strip_prefix(&sb.root).unwrap().to_path_buf());
        let mut flags: Vec<OsString> = Vec::new();
        if let Some(exclude) = &exclude {
            flags.extend(["--exclude".into(), exclude.clone().into_os_string()]);
        }
        let before = sb.snap();

        // The widest dry run first: it must be a no-op on any tree.
        let dry = sb.run(
            flags
                .iter()
                .cloned()
                .chain(EVERY_OPT_IN.iter().map(OsString::from))
                .chain(["--dry-run".into()]),
        );
        assert_eq!(dry.code, Some(0), "seed {seed}\n{}", dry.all());
        assert_unchanged(&before, &sb.snap());

        let rust = sb.run(
            flags
                .iter()
                .cloned()
                .chain(["--yes", "--section", "rust"].map(OsString::from)),
        );
        assert_eq!(rust.code, Some(0), "seed {seed}\n{}", rust.all());
        let after_rust = sb.snap();
        let model = rust_model(&before, exclude_rel.as_deref());
        modelled += model.len();
        excluded += usize::from(model.len() != rust_model(&before, None).len());
        assert_removed_exactly(&before, &after_rust, &model);

        let mut args = flags.clone();
        args.extend(EVERY_OPT_IN.iter().map(OsString::from));
        args.push("--yes".into());
        for section in LIVE_SECTIONS {
            args.extend(["--section".into(), section.into()]);
        }
        let all = sb.run(args);
        assert_eq!(all.code, Some(0), "seed {seed}\n{}", all.all());
        let after = sb.snap();
        let gone = removed(&after_rust, &after);
        swept += gone.len();
        // Nothing created, nothing altered among the survivors.
        assert_removed_exactly(&after_rust, &after, &gone.iter().cloned().collect::<Vec<_>>());
        for path in &gone {
            let shown = path.display();
            assert!(path.starts_with("home"), "seed {seed}: removed outside $HOME: {shown}");
            let name = path.file_name().unwrap().to_str().unwrap();
            assert!(
                !NEVER_REMOVED.contains(&name) && !name.starts_with("lnk"),
                "seed {seed}: removed user data: {shown}"
            );
            assert!(
                !path
                    .components()
                    .any(|c| c.as_os_str() == ".git" || c.as_os_str() == ".snapshots"),
                "seed {seed}: removed inside a skipped tree: {shown}"
            );
            if let Some(exclude) = &exclude_rel {
                assert!(
                    !path.starts_with(exclude) && !exclude.starts_with(path),
                    "seed {seed}: --exclude broken by {shown}"
                );
            }
        }
        if let Some(exclude) = &exclude_rel {
            let kept = |snap: &Snapshot| {
                snap.keys()
                    .filter(|path| path.starts_with(exclude))
                    .cloned()
                    .collect::<BTreeSet<_>>()
            };
            assert_eq!(
                kept(&before),
                kept(&after),
                "seed {seed}: the excluded tree lost something"
            );
        }
    }
    // A generator that never produces a match would make all of the above
    // pass vacuously.
    assert!(
        modelled >= 10 && swept >= 10 && excluded >= 1,
        "generator too tame: {modelled} {swept} {excluded}"
    );
}

#[test]
fn no_flag_combination_removes_anything_without_consent() {
    const POOL: &[&str] = &[
        "--clean-venvs",
        "--prune-volumes",
        "--clean-maven-repo",
        "--exclude",
        "--root",
        "--section",
        "rust",
        "node",
        "zig",
        "misc",
        "bogus",
        "--bogus",
        "-x",
        "",
        "--",
        "yes",
        "y",
        ".",
        "..",
        "../home",
        "../outside",
        "../home/proj",
        "-",
        "--exclude=.",
        "--exclude=/",
        "--root=../home",
        "--section=python",
    ];
    for seed in 0..6 {
        let sb = Sandbox::new();
        sb.files(&[
            "proj/Cargo.toml",
            "proj/target/x",
            "app/package.json",
            "app/node_modules/x",
            "z/zig-out/x",
            ".cache/mozilla/c",
            "py/x.pyc",
        ]);
        sb.tools(&["docker", "npm", "go", "sudo", "apt-get"]);
        write(sb.outside.join("oproj/Cargo.toml"), "");
        write(sb.outside.join("oproj/target/x"), "");
        let before = sb.snap();
        let mut rng = Rng::new(seed);
        for round in 0..60 {
            // Neither -y nor --force is in the pool: every one of these is
            // either a usage error or stops at the prompt.
            let mut args = vec!["--section", "rust"];
            args.extend((0..rng.below(7)).map(|_| *rng.pick(POOL)));
            let stdin: &[u8] = if round % 2 == 0 { b"no\n" } else { b"" };
            let run = sb.run_stdin(&args, Some(stdin));
            assert!(
                matches!(run.code, Some(2) | Some(3)),
                "seed {seed}: {args:?}\n{}",
                run.all()
            );
            assert_unchanged(&before, &sb.snap());

            let mut dry_args = args.clone();
            dry_args.push("--dry-run");
            let dry = sb.run(&dry_args);
            assert!(
                matches!(dry.code, Some(0) | Some(2)),
                "seed {seed}: {dry_args:?}\n{}",
                dry.all()
            );
            assert_unchanged(&before, &sb.snap());
        }
        assert!(
            sb.calls().is_empty(),
            "seed {seed}: something was executed: {:?}",
            sb.calls()
        );
    }
}
