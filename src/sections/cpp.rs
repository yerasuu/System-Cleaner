use crate::ctx::Ctx;
use crate::walk::{find_dirs, find_files, parent_has_marker, path_contains};

/// Native node addons ship .so/.a and build/ dirs inside node_modules; the
/// node section removes the whole tree, so matching in there is redundant.
/// A cargo/maven "target" is likewise removed whole by its own section —
/// walking into one only means deleting thousands of incremental objects
/// one at a time first.
const SKIP: &[&str] = &["node_modules", "target"];

const BUILD_MARKERS: &[&str] =
    &["CMakeLists.txt", "meson.build", "Makefile", "configure.ac", "CMakePresets.json"];

pub fn run(ctx: &Ctx) {
    // Object files. ".obj" is deliberately absent: on Linux it is a Wavefront
    // 3D model, not compiler output.
    //
    // A bare extension match is not enough — plenty of source trees ship
    // pregenerated objects that no build step recreates (the `ring` crate
    // keeps its hand-written assembly as .o files under
    // ~/.cargo/registry/src/ring-*/pregenerated). Require the build system's
    // own file beside the object, or a build/ dir above it, exactly like the
    // .a/.so pass below.
    find_files(&ctx.scan_root, SKIP, |p, name| {
        (name.ends_with(".o") || name.ends_with(".ko"))
            && (parent_has_marker(p, BUILD_MARKERS) || path_contains(p, "/build/"))
    })
    .iter()
    .for_each(|f| ctx.remove_file(f));

    // Static/shared libs — only inside an actual build/ directory, never
    // system libs lying around elsewhere in the home dir.
    find_files(&ctx.scan_root, SKIP, |p, name| {
        (name.ends_with(".a") || name.ends_with(".so")) && path_contains(p, "/build/")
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
