use crate::ctx::Ctx;
use crate::walk::{find_dirs, find_files, parent_has_marker};
use std::path::Path;

/// Native node addons ship .so/.a and build/ dirs inside node_modules; the
/// node section removes the whole tree, so matching in there is redundant.
/// A cargo/maven "target" is likewise removed whole by its own section —
/// walking into one only means deleting thousands of incremental objects
/// one at a time first.
const SKIP: &[&str] = &["node_modules", "target"];

const BUILD_MARKERS: &[&str] =
    &["CMakeLists.txt", "meson.build", "Makefile", "configure.ac", "CMakePresets.json"];

/// Besides `BUILD_MARKERS`, what makes a `build/` directory a build tree:
/// autotools' `configure` next to it, or the files a configured build
/// directory holds itself (an out-of-tree CMake, Meson or autotools build).
const BUILD_PARENT_MARKERS: &[&str] =
    &["CMakeLists.txt", "meson.build", "Makefile", "configure.ac", "CMakePresets.json", "configure"];
const BUILD_DIR_MARKERS: &[&str] = &["Makefile", "build.ninja", "CMakeCache.txt"];

/// True when `path` sits below a `build/` directory that a build system
/// produced, looking only at directories strictly below `root`.
///
/// The old test was `/build/` anywhere in the absolute path, which made a
/// home under `/srv/build/home` — or any `--root` below such a directory —
/// all build output, and took `~/Games/X/build/libgame.so` with no build
/// system in sight. A directory named `build` is only trusted with a marker
/// in it or beside it, and nothing at or above the scan root counts.
fn in_marked_build_dir(path: &Path, root: &Path) -> bool {
    path.ancestors()
        .skip(1)
        .take_while(|dir| *dir != root && dir.starts_with(root))
        .any(|dir| {
            dir.file_name().is_some_and(|name| name == "build")
                && (parent_has_marker(dir, BUILD_PARENT_MARKERS)
                    || BUILD_DIR_MARKERS.iter().any(|marker| dir.join(marker).is_file()))
        })
}

pub fn run(ctx: &Ctx) {
    // Object files. ".obj" is deliberately absent: on Linux it is a Wavefront
    // 3D model, not compiler output.
    //
    // A bare extension match is not enough — plenty of source trees ship
    // pregenerated objects that no build step recreates (the `ring` crate
    // keeps its hand-written assembly as .o files under
    // ~/.cargo/registry/src/ring-*/pregenerated). Require the build system's
    // own file beside the object, or a marked build/ dir above it, exactly
    // like the .a/.so pass below.
    let root = ctx.scan_root.as_path();
    find_files(root, SKIP, |p, name| {
        (name.ends_with(".o") || name.ends_with(".ko"))
            && (parent_has_marker(p, BUILD_MARKERS) || in_marked_build_dir(p, root))
    })
    .iter()
    .for_each(|f| ctx.remove_file(f));

    // Static/shared libs — only inside an actual build tree, never libraries
    // a game or an SDK ships in a directory that happens to be called build.
    find_files(root, SKIP, |p, name| {
        (name.ends_with(".a") || name.ends_with(".so")) && in_marked_build_dir(p, root)
    })
    .iter()
    .for_each(|f| ctx.remove_file(f));

    // CMake generated files.
    find_files(&ctx.scan_root, SKIP, |_, name| {
        matches!(name, "CMakeCache.txt" | "cmake_install.cmake" | "CTestTestfile.cmake")
    })
    .iter()
    .for_each(|f| ctx.remove_file(f));

    find_dirs(&ctx.scan_root, SKIP, |_, name| name == "CMakeFiles").iter().for_each(|d| ctx.remove_dir(d));
    find_dirs(&ctx.scan_root, SKIP, |_, name| name.starts_with("cmake-build-"))
        .iter()
        .for_each(|d| ctx.remove_dir(d));
    // "build"/"Build" on the name alone would match half the system once
    // --root widens past $HOME; require the build system's own file beside
    // it so only generated output matches.
    find_dirs(&ctx.scan_root, SKIP, |p, name| {
        (name == "build" || name == "Build") && parent_has_marker(p, BUILD_MARKERS)
    })
    .iter()
    .for_each(|d| ctx.remove_dir(d));
}
