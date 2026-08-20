use crate::ctx::Ctx;
use crate::walk::{find_dirs, find_files, parent_has_marker, path_contains};

/// Native node addons ship .so/.a and build/ dirs inside node_modules; the
/// node section removes the whole tree, so matching in there is redundant.
const SKIP: &[&str] = &["node_modules"];

const BUILD_MARKERS: &[&str] =
    &["CMakeLists.txt", "meson.build", "Makefile", "configure.ac", "CMakePresets.json"];

pub fn run(ctx: &Ctx) {
    // Object files, skipping node_modules entirely. ".obj" is deliberately
    // absent: on Linux it is a Wavefront 3D model, not compiler output.
    find_files(&ctx.scan_root, SKIP, |_, name| {
        name.ends_with(".o") || name.ends_with(".ko")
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
