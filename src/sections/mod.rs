pub mod distro;
mod pkgmgr;
mod aur;
mod cpp;
mod rust_toolchain;
mod go;
mod node;
mod python;
mod java;
mod haskell;
mod zig;
mod other_langs;
mod editors;
mod flatpak;
pub mod environments;
pub mod system;
mod containers;
mod misc;
mod nix;
mod steam;

use crate::ctx::Ctx;

pub struct Section {
    pub id: &'static str,
    pub title: &'static str,
    pub run: fn(&Ctx),
}

/// Every cleanup feature, one entry per section — nothing shared between
/// them beyond `Ctx`. `--section <id>` filters this list; with none given,
/// all run in order.
pub fn all() -> Vec<Section> {
    vec![
        Section { id: "pkg", title: "1. PACKAGE MANAGER — Orphaned Packages & Cache", run: pkgmgr::run },
        Section { id: "aur", title: "2. AUR — Build Cache (Arch only)", run: aur::run },
        Section { id: "cpp", title: "3. C/C++ — Object Files & Build Directories", run: cpp::run },
        Section { id: "rust", title: "4. Rust — target/ dirs & Cargo cache", run: rust_toolchain::run },
        Section { id: "go", title: "5. Go — Build & Module Cache", run: go::run },
        Section { id: "node", title: "6. Node.js — node_modules, npm/yarn/pnpm caches", run: node::run },
        Section { id: "python", title: "7. Python — __pycache__, .pyc, .mypy_cache, .pytest_cache", run: python::run },
        Section { id: "java", title: "8. Java — Gradle, Maven, target dirs", run: java::run },
        Section { id: "haskell", title: "9. Haskell — Cabal & Stack caches", run: haskell::run },
        Section { id: "zig", title: "10. Zig — .zig-cache & zig-out", run: zig::run },
        Section { id: "other", title: "11. Other — Nim, D, OCaml, Crystal, Deno, Ruby, Dart/Flutter, Perl, .NET", run: other_langs::run },
        Section { id: "editors", title: "12. Editors — Vim, Neovim, VS Code, JetBrains, Emacs, Helix", run: editors::run },
        Section { id: "env", title: "13. Environments — Orphaned tool dirs & stale shell config", run: environments::run },
        Section { id: "system", title: "14. System — Logs, Thumbnails, Temp, Failed Units", run: system::run },
        Section { id: "containers", title: "15. Containers — Docker & Podman", run: containers::run },
        Section { id: "misc", title: "16. Misc — Application caches", run: misc::run },
        Section { id: "nix", title: "17. Nix — Store garbage collection & fetcher cache", run: nix::run },
        Section { id: "steam", title: "18. Steam — Client web cache, logs & crash dumps", run: steam::run },
        Section { id: "flatpak", title: "19. Flatpak — App caches & unused runtimes", run: flatpak::run },
    ]
}
