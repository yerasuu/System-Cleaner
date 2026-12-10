//! Per section: a dry run changes nothing on disk, and a live run removes
//! exactly the expected set — every fixture mixes what must go with
//! look-alikes that must stay, and the whole sandbox is compared before and
//! after (contents, modes, mtimes, symlink targets).

mod common;

use common::{DAY, Sandbox, age, assert_removed_exactly, assert_unchanged, in_home, symlink, write};

/// Queries are read-only by contract and run in a dry run too.
const QUERIES: &[&str] = &["pacman -Qtdq", "rustup toolchain list"];

const ALL_TOOLS: &[&str] = &[
    "sudo",
    "paccache",
    "yay",
    "paru",
    "docker",
    "podman",
    "go",
    "npm",
    "yarn",
    "pnpm",
    "pip",
    "conda",
    "uv",
    "pixi",
    "ghcup",
    "deno",
    "gem",
    "flatpak",
    "nix-collect-garbage",
    "journalctl",
    "systemctl",
    "cargo",
    "cargo-cache",
    "rustup",
];

/// Dry run, live run, second live run — with the tree compared at each step.
fn check(sb: &Sandbox, sections: &[&str], flags: &[&str], gone: &[&str]) {
    let mut args: Vec<String> = flags.iter().map(|f| f.to_string()).collect();
    for section in sections {
        args.extend(["--section".to_string(), section.to_string()]);
    }
    let before = sb.snap();

    let dry = sb.run(args.iter().map(String::as_str).chain(["--dry-run"]));
    dry.assert_code(0);
    assert_unchanged(&before, &sb.snap());
    assert!(dry.run_paths().is_empty(), "a dry run printed [RUN]:\n{}", dry.all());
    let announced = dry.dry_paths();
    for path in &announced {
        assert!(
            gone.iter().any(|g| path.starts_with(sb.h(g))),
            "dry run announced an unexpected removal: {}\n{}",
            path.display(),
            dry.all()
        );
    }
    for g in gone {
        assert!(
            announced.contains(&sb.h(g)),
            "dry run did not announce {g}\n{}",
            dry.all()
        );
    }
    for call in sb.calls() {
        assert!(QUERIES.contains(&call.as_str()), "dry run executed: {call}");
    }

    let live = sb.run(args.iter().map(String::as_str).chain(["--yes"]));
    live.assert_code(0);
    let after = sb.snap();
    assert_removed_exactly(&before, &after, &in_home(gone));

    // Nothing left to do: a second pass must be a no-op, not a wider sweep.
    let again = sb.run(args.iter().map(String::as_str).chain(["--yes"]));
    again.assert_code(0);
    assert!(
        again.run_paths().is_empty(),
        "second run removed more:\n{}",
        again.all()
    );
    assert_removed_exactly(&before, &sb.snap(), &in_home(gone));
}

fn fx_cpp(sb: &Sandbox) -> Vec<&'static str> {
    sb.files(&[
        "cproj/CMakeLists.txt",
        "cproj/src/main.c",
        "cproj/build/main.o",
        "cproj/build/libx.a",
        "cproj/build/sub/gen.h",
        "out/CMakeCache.txt",
        "out/cmake_install.cmake",
        "out/CTestTestfile.cmake",
        "out/CMakeFiles/x.txt",
        "out/keep.txt",
        "ide/cmake-build-debug/a.o",
        "mk/Makefile",
        "mk/foo.o",
        "mk/mod.ko",
        "mk/foo.c",
        "ms/meson.build",
        "ms/Build/x",
        // Look-alikes that must stay.
        "vendor/pre/asm.o",
        "models/cube.obj",
        "notes/build/readme.txt",
        "notes/Build/x.txt",
        "lib/libfoo.so",
        "lib/libfoo.a",
        "web/node_modules/addon/build/addon.so",
        "web/node_modules/addon/build/addon.o",
        "rs/target/debug/build/x.o",
        "repo/.git/CMakeFiles/x",
    ]);
    vec![
        "cproj/build",
        "out/CMakeCache.txt",
        "out/cmake_install.cmake",
        "out/CTestTestfile.cmake",
        "out/CMakeFiles",
        "ide/cmake-build-debug",
        "mk/foo.o",
        "mk/mod.ko",
        "ms/Build",
    ]
}

fn fx_rust(sb: &Sandbox) -> Vec<&'static str> {
    sb.files(&[
        "rsp/Cargo.toml",
        "rsp/src/main.rs",
        "rsp/target/debug/app",
        "ws/member/Cargo.toml",
        "ws/member/target/x",
        ".cargo/registry/cache/c.crate",
        ".cargo/registry/src/s.rs",
        ".cargo/git/checkouts/k",
        ".cargo/config.toml",
        ".cargo/bin/tool",
        ".cargo/registry/index/i",
        ".cargo/git/db/d",
        "docs/target/notes.txt",
        "jsweb/node_modules/dep/Cargo.toml",
        "jsweb/node_modules/dep/target/x",
        "filetarget/Cargo.toml",
        "filetarget/target",
        "odd/Cargo.toml/inner",
        "odd/target/x",
        "lnk/Cargo.toml",
    ]);
    write(sb.outside.join("real_target/precious"), "keep");
    symlink(sb.outside.join("real_target"), sb.h("lnk/target"));
    vec![
        "rsp/target",
        "ws/member/target",
        ".cargo/registry/cache",
        ".cargo/registry/src",
        ".cargo/git/checkouts",
    ]
}

fn fx_go(sb: &Sandbox) -> Vec<&'static str> {
    sb.files(&[
        ".cache/go-build/ab/x",
        "go/pkg/mod/m",
        "work/go-build/mine.txt",
        "go/bin/tool",
    ]);
    vec![".cache/go-build"]
}

fn fx_node(sb: &Sandbox) -> Vec<&'static str> {
    sb.files(&[
        "app/package.json",
        "app/src/index.js",
        "app/node_modules/dep/index.js",
        "app/node_modules/dep/node_modules/inner/i.js",
        "app/tsconfig.tsbuildinfo",
        "mono/package.json",
        "mono/node_modules/a",
        "mono/packages/a/package.json",
        "mono/packages/a/node_modules/b",
        ".npm/_cacache/x",
        ".npm/_logs/l",
        ".npmrc",
        ".cache/yarn/y",
        ".yarn/cache/y",
        ".yarn/releases/yarn.cjs",
        ".local/share/pnpm/store/s",
        ".bun/install/cache/c",
        ".bun/bin/bun",
        // Not a project: no manifest beside it.
        "stuff/node_modules/mine.txt",
        // Installed software that vendors its dependencies.
        ".config/Code/ext/package.json",
        ".config/Code/ext/node_modules/x",
        ".config/Code/ext/a.tsbuildinfo",
        ".vscode/extensions/e/package.json",
        ".vscode/extensions/e/node_modules/x",
        ".nvm/versions/node/v20/lib/node_modules/npm/package.json",
        ".nvm/versions/node/v20/lib/node_modules/npm/node_modules/x",
        ".local/share/pnpm/global/5/package.json",
        ".local/share/pnpm/global/5/node_modules/x",
    ]);
    vec![
        "app/node_modules",
        "app/tsconfig.tsbuildinfo",
        "mono/node_modules",
        "mono/packages/a/node_modules",
        ".npm/_cacache",
        ".npm/_logs",
        ".cache/yarn",
        ".yarn/cache",
        ".local/share/pnpm/store",
        ".bun/install/cache",
    ]
}

fn fx_python(sb: &Sandbox) -> Vec<&'static str> {
    sb.files(&[
        "py/mod.py",
        "py/__pycache__/mod.cpython-312.pyc",
        "py/stray.py",
        "py/stray.pyc",
        "py/stray.pyo",
        "py/sourceless.pyc",
        "py/native.pyd",
        "py/.pytest_cache/v",
        "py/.mypy_cache/m",
        "py/.ruff_cache/r",
        "py/pkg.egg-info/PKG-INFO",
        ".cache/rattler/c",
        // Environments: opt-in only.
        "py/.venv/pyvenv.cfg",
        "py/.venv/bin/python",
        "py/.venv/lib/python3.12/site-packages/dep/__init__.py",
        "py/.venv/lib/python3.12/site-packages/dep.egg-info/PKG-INFO",
        "py/.tox/t",
        "py/pixi.toml",
        "py/.pixi/p",
        "p2/venv/pyvenv.cfg",
        "p3/env/pyvenv.cfg",
        // Ordinary directories that only share a name.
        "data/env/settings.ini",
        "data/venv/notes.txt",
        "data/.venv/notes.txt",
        "jsproj/node_modules/gyp/__pycache__/x.pyc",
        "notes/pyc.txt",
    ]);
    vec![
        "py/__pycache__",
        "py/stray.pyc",
        "py/stray.pyo",
        "py/.pytest_cache",
        "py/.mypy_cache",
        "py/.ruff_cache",
        "py/pkg.egg-info",
        ".cache/rattler",
    ]
}

fn fx_java(sb: &Sandbox) -> Vec<&'static str> {
    sb.files(&[
        "mvn/pom.xml",
        "mvn/target/classes/A.class",
        "gr/build.gradle",
        "gr/.gradle/g",
        "gr/build/libs/a.jar",
        "gr/.kotlin/k",
        "gr/src/Main.java",
        ".gradle/caches/c",
        ".gradle/gradle.properties",
        ".gradle/wrapper/dists/d",
        ".m2/repository/local/snapshot.jar",
        ".m2/settings.xml",
        "plain/build/mine.txt",
        "plain/.kotlin/mine.txt",
        "plain/target/mine.txt",
    ]);
    vec!["mvn/target", "gr/.gradle", "gr/build", "gr/.kotlin", ".gradle/caches"]
}

fn fx_haskell(sb: &Sandbox) -> Vec<&'static str> {
    sb.files(&[
        "hs/dist-newstyle/d",
        "hs/stack.yaml",
        "hs/.stack-work/w",
        "cab/pkg.cabal",
        "cab/dist/d",
        "site/package.json",
        "site/dist/index.html",
        "loose/.stack-work/mine.txt",
        ".stack/programs/ghc",
        ".cabal/packages/p",
    ]);
    vec!["hs/dist-newstyle", "hs/.stack-work", "cab/dist"]
}

fn fx_zig(sb: &Sandbox) -> Vec<&'static str> {
    sb.files(&[
        "z/build.zig",
        "z/zig-cache/o",
        "z/.zig-cache/o",
        "z/zig-out/bin/z",
        "z/src/main.zig",
        ".cache/zig/z",
    ]);
    vec!["z/zig-cache", "z/.zig-cache", "z/zig-out", ".cache/zig"]
}

fn fx_other(sb: &Sandbox) -> Vec<&'static str> {
    sb.files(&[
        "nimp/nimcache/n",
        "dp/.dub/d",
        ".opam/repo/r",
        ".opam/download-cache/c",
        ".opam/default/bin/ocaml",
        "ml/_opam/bin/ocaml",
        "cr/shard.yml",
        "cr/lib/dep/x",
        "usr/lib/mine.so.txt",
        ".deno/gen/g",
        ".deno/bin/deno",
        ".cache/deno/gen/g",
        ".cache/deno/npm/n",
        ".cache/deno/deps/d",
        "rb/Gemfile",
        "rb/.bundle/config",
        "rb/vendor/bundle/gems/g",
        "rb/vendor/assets/logo.svg",
        ".bundle/config",
        "nogem/vendor/bundle/mine.txt",
        "fl/pubspec.yaml",
        "fl/build/app",
        "fl/.dart_tool/package_config.json",
        ".pub-cache/hosted/h",
        ".pub-cache/git/g",
        ".pub-cache/bin/tool",
        "pl/Build.PL",
        "pl/_build/b",
        "dune/dune-project",
        "dune/_build/b",
        "nomark/_build/mine.txt",
        ".cpanm/work/w",
        ".cpanm/build.log",
        "net/app.csproj",
        "net/bin/Debug/app.dll",
        "net/obj/o",
        "bin/my-script",
        "obj/mine.txt",
    ]);
    vec![
        "nimp/nimcache",
        "dp/.dub",
        ".opam/repo",
        ".opam/download-cache",
        "cr/lib",
        ".deno/gen",
        ".cache/deno/gen",
        ".cache/deno/npm",
        "rb/.bundle",
        "rb/vendor/bundle",
        "fl/build",
        ".pub-cache/hosted",
        ".pub-cache/git",
        "pl/_build",
        "dune/_build",
        ".cpanm/work",
        "net/bin",
        "net/obj",
    ]
}

fn fx_editors(sb: &Sandbox) -> Vec<&'static str> {
    sb.files(&[
        "txt/.old.txt.swp",
        "txt/.old.txt.swo",
        "txt/old.undo",
        "txt/old.txt~",
        "txt/.fresh.txt.swp",
        "txt/fresh.txt~",
        "txt/old.txt",
        "jsed/node_modules/dep/.x.swp",
        ".local/share/nvim/swap/s",
        ".local/share/nvim/site/plugin.vim",
        ".local/state/nvim/swap/s",
        ".local/state/nvim/shada/main.shada",
        ".cache/nvim/c",
        ".cache/vscode-cpptools/c",
        ".vscode-oss/Cache/c",
        ".vscode/Cache/c",
        ".config/Code/CachedExtensionVSIXs/v",
        ".config/Code/CachedData/d",
        ".config/Code/User/settings.json",
        ".config/VSCodium/CachedData/d",
        ".config/VSCodium/User/settings.json",
        ".vscode/extensions/old.ext-1.0.0/package.json",
        ".vscode/extensions/new.ext-2.0.0/package.json",
        ".cache/JetBrains/IntelliJIdea2024.1/caches/c",
        ".cache/JetBrains/stray.txt",
        ".config/JetBrains/IntelliJIdea2024.1/options/o.xml",
        ".emacs.d/elpa/pkg/p.el",
        ".emacs.d/init.el",
        "projects/elpa/mine.txt",
        ".cache/helix/helix.log",
        ".config/helix/config.toml",
    ]);
    write(sb.h(".vscode/extensions/.obsolete"), r#"{"old.ext-1.0.0":true}"#);
    for old in [
        "txt/.old.txt.swp",
        "txt/.old.txt.swo",
        "txt/old.undo",
        "txt/old.txt~",
        "txt/old.txt",
    ] {
        age(sb.h(old), 8 * DAY);
    }
    age(sb.h("jsed/node_modules/dep/.x.swp"), 8 * DAY);
    vec![
        "txt/.old.txt.swp",
        "txt/.old.txt.swo",
        "txt/old.undo",
        "txt/old.txt~",
        ".local/share/nvim/swap",
        ".local/state/nvim/swap",
        ".cache/nvim",
        ".cache/vscode-cpptools",
        ".vscode-oss/Cache",
        ".vscode/Cache",
        ".config/Code/CachedExtensionVSIXs",
        ".config/Code/CachedData",
        ".config/VSCodium/CachedData",
        ".vscode/extensions/old.ext-1.0.0",
        ".cache/JetBrains/IntelliJIdea2024.1",
        ".emacs.d/elpa",
        ".cache/helix",
    ]
}

fn fx_env(sb: &Sandbox) -> Vec<&'static str> {
    sb.files(&[
        ".nvm/versions/node/v18.0.0/bin/node",
        ".nvm/versions/node/v20.0.0/bin/node",
        ".pyenv/versions/3.12/bin/python",
        ".rustup/toolchains/stable/bin/rustc",
        "miniconda3/bin/conda",
        ".local/share/Trash/files/deleted.txt",
        ".local/share/Steam/steamapps/compatdata/12345/pfx/save.dat",
        ".config/fish/conf.d/keys.fish",
    ]);
    write(
        sb.h(".bashrc"),
        "export PATH=\"$HOME/.cargo/bin:$PATH\"\nexport API_KEY=hunter2secret\nalias ll='ls -l'\n",
    );
    write(sb.h(".zshrc"), "source ~/.nvm/nvm.sh\n");
    write(sb.h(".config/fish/config.fish"), "set -gx GITHUB_TOKEN ghp_abcdef\n");
    vec![]
}

fn fx_misc(sb: &Sandbox) -> Vec<&'static str> {
    sb.files(&[
        ".cache/mozilla/firefox/c",
        ".cache/chromium/c",
        ".cache/google-chrome/c",
        ".cache/BraveSoftware/c",
        ".cache/discord/c",
        ".cache/spotify/c",
        ".cache/steam/c",
        ".cache/winetricks/c",
        ".cache/keepme/c",
        ".mozilla/firefox/profile/places.sqlite",
        ".config/discord/GPUCache/g",
        ".config/discord/Cache/c",
        ".config/discord/Code Cache/c",
        ".config/discord/Service Worker/CacheStorage/c",
        ".config/discord/Service Worker/Database/d",
        ".config/discord/Cookies",
        ".config/discord/Local Storage/leveldb/l",
        ".config/discord/IndexedDB/i",
        // No GPUCache, so not a Chromium profile: "Cache" here is the user's.
        ".config/myapp/Cache/mine.txt",
        ".cache/foo-updater/pending/update.bin",
        ".cache/foo-updater/installer.bin",
        "docs/pending/mine.txt",
    ]);
    vec![
        ".cache/mozilla",
        ".cache/chromium",
        ".cache/google-chrome",
        ".cache/BraveSoftware",
        ".cache/discord",
        ".cache/spotify",
        ".cache/steam",
        ".cache/winetricks",
        ".config/discord/GPUCache",
        ".config/discord/Cache",
        ".config/discord/Code Cache",
        ".config/discord/Service Worker/CacheStorage",
        ".cache/foo-updater/pending",
    ]
}

fn fx_nix(sb: &Sandbox) -> Vec<&'static str> {
    sb.files(&[
        ".cache/nix/tarballs/t",
        ".nix-profile-notes",
        ".config/nix/nix.conf",
        ".local/state/nix/profiles/p",
    ]);
    vec![".cache/nix"]
}

fn fx_steam(sb: &Sandbox) -> Vec<&'static str> {
    sb.files(&[
        ".local/share/Steam/config/htmlcache/Default/Cache/c",
        ".local/share/Steam/config/htmlcache/Default/Code Cache/c",
        ".local/share/Steam/config/htmlcache/Default/GPUCache/c",
        ".local/share/Steam/config/htmlcache/Default/Cookies",
        ".local/share/Steam/config/htmlcache/Default/IndexedDB/i",
        ".local/share/Steam/config/htmlcache/GrShaderCache/c",
        ".local/share/Steam/config/htmlcache/ShaderCache/c",
        ".local/share/Steam/config/config.vdf",
        ".local/share/Steam/appcache/httpcache/h",
        ".local/share/Steam/appcache/librarycache/art.jpg",
        ".local/share/Steam/logs/old.txt",
        ".local/share/Steam/logs/fresh.txt",
        ".local/share/Steam/logs/olddir/kept.txt",
        ".local/share/Steam/dumps/old.dmp",
        ".local/share/Steam/dumps/fresh.dmp",
        ".local/share/Steam/steamapps/common/Game/game.bin",
        ".local/share/Steam/steamapps/compatdata/1/pfx/save.dat",
        ".local/share/Steam/userdata/1/config/localconfig.vdf",
    ]);
    for old in ["logs/old.txt", "logs/olddir/kept.txt", "logs/olddir", "dumps/old.dmp"] {
        age(sb.h(".local/share/Steam").join(old), 8 * DAY);
    }
    vec![
        ".local/share/Steam/config/htmlcache/Default/Cache",
        ".local/share/Steam/config/htmlcache/Default/Code Cache",
        ".local/share/Steam/config/htmlcache/Default/GPUCache",
        ".local/share/Steam/config/htmlcache/GrShaderCache",
        ".local/share/Steam/config/htmlcache/ShaderCache",
        ".local/share/Steam/appcache/httpcache",
        ".local/share/Steam/logs/old.txt",
        ".local/share/Steam/dumps/old.dmp",
    ]
}

fn fx_flatpak(sb: &Sandbox) -> Vec<&'static str> {
    sb.files(&[
        ".var/app/org.x.App/cache/mesa_shader_cache/idx",
        ".var/app/org.x.App/cache/fontconfig.cache",
        ".var/app/org.x.App/cache/tmp/socket-placeholder",
        ".var/app/org.x.App/cache/scoped_dirFRESH/SingletonSocket",
        ".var/app/org.x.App/cache/scoped_dirOLD/SingletonSocket",
        ".var/app/org.x.App/data/save.dat",
        ".var/app/org.x.App/config/settings.ini",
        ".var/app/org.y.Empty/data/d",
    ]);
    age(sb.h(".var/app/org.x.App/cache/scoped_dirOLD"), 8 * DAY);
    vec![
        ".var/app/org.x.App/cache/mesa_shader_cache",
        ".var/app/org.x.App/cache/fontconfig.cache",
        ".var/app/org.x.App/cache/scoped_dirOLD",
    ]
}

macro_rules! section_case {
    ($name:ident, $section:literal, $fixture:ident) => {
        #[test]
        fn $name() {
            let sb = Sandbox::new();
            let gone = $fixture(&sb);
            check(&sb, &[$section], &[], &gone);
        }
    };
}

section_case!(cpp_removes_exactly_generated_output, "cpp", fx_cpp);
section_case!(rust_removes_exactly_cargo_output_and_registry_caches, "rust", fx_rust);
section_case!(go_removes_only_gocache, "go", fx_go);
section_case!(node_removes_exactly_project_node_modules_and_caches, "node", fx_node);
section_case!(python_removes_exactly_bytecode_and_tool_caches, "python", fx_python);
section_case!(java_removes_exactly_marked_build_output, "java", fx_java);
section_case!(haskell_removes_exactly_marked_build_output, "haskell", fx_haskell);
section_case!(zig_removes_exactly_its_caches, "zig", fx_zig);
section_case!(other_langs_remove_exactly_marked_output, "other", fx_other);
section_case!(editors_remove_exactly_caches_and_cold_swap_files, "editors", fx_editors);
section_case!(env_section_removes_nothing_at_all, "env", fx_env);
section_case!(misc_removes_exactly_the_listed_caches, "misc", fx_misc);
section_case!(nix_removes_only_the_fetcher_cache, "nix", fx_nix);
section_case!(steam_removes_exactly_caches_and_cold_logs, "steam", fx_steam);
section_case!(flatpak_removes_exactly_cache_contents, "flatpak", fx_flatpak);

#[test]
fn containers_and_pkg_touch_no_file_without_their_tools() {
    let sb = Sandbox::new();
    fx_misc(&sb);
    fx_node(&sb);
    check(&sb, &["containers", "pkg", "aur"], &[], &[]);
}

#[test]
fn python_environments_go_only_with_the_opt_in_and_only_real_ones() {
    let sb = Sandbox::new();
    let mut gone = fx_python(&sb);
    gone.extend(["py/.venv", "py/.tox", "py/.pixi", "p2/venv", "p3/env"]);
    check(&sb, &["python"], &["--clean-venvs"], &gone);
}

#[test]
fn opam_switch_and_dart_tool_go_only_with_the_opt_in() {
    let sb = Sandbox::new();
    let mut gone = fx_other(&sb);
    gone.extend(["ml/_opam", "fl/.dart_tool"]);
    check(&sb, &["other"], &["--clean-venvs"], &gone);
}

#[test]
fn maven_repository_goes_only_with_the_opt_in() {
    let sb = Sandbox::new();
    let mut gone = fx_java(&sb);
    gone.push(".m2/repository");
    check(&sb, &["java"], &["--clean-maven-repo"], &gone);
}

#[test]
fn aur_without_a_helper_drops_only_the_orphaned_helper_caches() {
    let sb = Sandbox::new();
    // pacman alone makes the run resolve to Arch on any host.
    sb.tool("pacman");
    sb.files(&[
        ".cache/yay/pkg/PKGBUILD",
        ".cache/paru/pkg/src/s",
        ".cache/other/src/mine.c",
        "code/src/main.c",
    ]);
    check(&sb, &["aur"], &[], &[".cache/yay", ".cache/paru"]);
    assert!(
        sb.calls().is_empty(),
        "nothing should have been executed: {:?}",
        sb.calls()
    );
}

#[test]
fn aur_with_a_helper_keeps_its_clones_and_removes_only_build_leftovers() {
    let sb = Sandbox::new();
    sb.tools(&["pacman", "yay"]);
    sb.files(&[
        ".cache/yay/pkg/PKGBUILD",
        ".cache/yay/pkg/.git/HEAD",
        ".cache/yay/pkg/src/unpacked/main.c",
        ".cache/yay/pkg/pkg-1.0-1-x86_64.pkg.tar.zst",
        ".cache/yay/pkg/pkg-1.0.src.tar.gz",
        ".cache/yay/stray.pkg.tar.zst",
        ".cache/paru/pkg/PKGBUILD",
        "code/src/main.c",
        "code/release.pkg.tar.zst",
    ]);
    check(
        &sb,
        &["aur"],
        &[],
        &[
            ".cache/yay/pkg/src",
            ".cache/yay/pkg/pkg-1.0-1-x86_64.pkg.tar.zst",
            ".cache/yay/pkg/pkg-1.0.src.tar.gz",
            ".cache/paru",
        ],
    );
    // Two live passes, one helper call each; the dry run made none.
    assert_eq!(sb.calls(), ["yay -Sc --aur --noconfirm", "yay -Sc --aur --noconfirm"]);
}

type Fixture = fn(&Sandbox) -> Vec<&'static str>;

const FIXTURES: &[Fixture] = &[
    fx_cpp, fx_rust, fx_go, fx_node, fx_python, fx_java, fx_haskell, fx_zig, fx_other, fx_editors, fx_env, fx_misc,
    fx_nix, fx_steam, fx_flatpak,
];

fn section_ids(sb: &Sandbox) -> Vec<String> {
    let listed = sb.run(["--list-sections"]);
    listed.assert_code(0);
    listed
        .stdout
        .lines()
        .filter_map(|line| line.split_whitespace().next())
        .map(str::to_owned)
        .collect()
}

#[test]
fn full_dry_run_over_every_section_changes_nothing_and_executes_nothing() {
    let sb = Sandbox::new();
    for fixture in FIXTURES {
        fixture(&sb);
    }
    sb.tools(ALL_TOOLS);
    sb.tool("pacman");
    let before = sb.snap();

    for flags in [
        vec!["--dry-run"],
        vec![
            "-n",
            "--clean-venvs",
            "--clean-maven-repo",
            "--prune-volumes",
            "-y",
            "--force",
        ],
    ] {
        let run = sb.run(flags);
        run.assert_code(0);
        assert_unchanged(&before, &sb.snap());
        assert!(!run.stdout.contains("[RUN]"), "a dry run printed [RUN]:\n{}", run.all());
        assert!(
            run.stdout.contains("Summary: dry run — nothing was deleted"),
            "{}",
            run.all()
        );
    }
    for call in sb.calls() {
        assert!(QUERIES.contains(&call.as_str()), "dry run executed: {call}");
    }
}

#[test]
fn full_live_run_removes_the_union_of_the_per_section_sets_and_nothing_else() {
    let sb = Sandbox::new();
    let mut gone = Vec::new();
    for fixture in FIXTURES {
        gone.extend(fixture(&sb));
    }
    // No pacman and no sudo: the package sections find no distro, so nothing
    // derived from the host's /var ever reaches even a fake command.
    sb.tools(
        &ALL_TOOLS
            .iter()
            .copied()
            .filter(|tool| *tool != "sudo")
            .collect::<Vec<_>>(),
    );
    let before = sb.snap();

    let mut args = vec!["--yes".to_string()];
    for id in section_ids(&sb).into_iter().filter(|id| id != "system") {
        args.extend(["--section".to_string(), id]);
    }
    let run = sb.run(&args);
    run.assert_code(0);
    assert_removed_exactly(&before, &sb.snap(), &in_home(&gone));
    assert!(
        !sb.calls().iter().any(|call| call.starts_with("sudo")),
        "sudo was reached: {:?}",
        sb.calls()
    );
}

#[test]
fn dry_run_wins_over_every_flag_that_skips_the_prompt() {
    let sb = Sandbox::new();
    let gone = fx_rust(&sb);
    let before = sb.snap();
    for flags in [
        vec!["-n", "-y"],
        vec!["--dry-run", "--yes", "--force"],
        vec!["--force", "-n"],
    ] {
        let run = sb.run(flags.iter().copied().chain(["--section", "rust"]));
        run.assert_code(0);
        assert_unchanged(&before, &sb.snap());
        assert_eq!(run.dry_paths().len(), gone.len(), "{}", run.all());
    }
}

#[test]
fn dry_run_reads_stdin_from_nobody_and_needs_no_confirmation() {
    let sb = Sandbox::new();
    fx_zig(&sb);
    let before = sb.snap();
    // A "yes" waiting on stdin must not turn a dry run into a live one.
    let run = sb.run_stdin(["--dry-run", "--section", "zig"], Some(b"yes\n"));
    run.assert_code(0);
    assert!(!run.stdout.contains("Type 'yes'"), "{}", run.all());
    assert_unchanged(&before, &sb.snap());
}
