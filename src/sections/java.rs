use crate::ctx::Ctx;
use crate::walk::{find_dirs, parent_has_marker};

const MAVEN_MARKERS: &[&str] = &["pom.xml", "build.xml"];
const GRADLE_MARKERS: &[&str] =
    &["build.gradle", "build.gradle.kts", "settings.gradle", "settings.gradle.kts"];

pub fn run(ctx: &Ctx) {
    // Same rule as the rust section: "target" is far too common a directory
    // name to delete on the name alone — require a maven/gradle build file
    // next to it so only real project output matches.
    find_dirs(&ctx.scan_root, &["node_modules"], |p, name| {
        name == "target" && parent_has_marker(p, MAVEN_MARKERS)
    })
    .iter()
    .for_each(|d| ctx.remove_dir(d));
    // Project-local .gradle dirs only. ~/.gradle also holds gradle.properties
    // (private-repo credentials), init.d/ and wrapper distributions — the
    // regenerable part of it is ~/.gradle/caches, removed explicitly below.
    find_dirs(&ctx.scan_root, &[], |p, name| name == ".gradle" && parent_has_marker(p, GRADLE_MARKERS))
        .iter()
        .for_each(|d| ctx.remove_dir(d));
    find_dirs(&ctx.scan_root, &[], |p, name| name == "build" && parent_has_marker(p, GRADLE_MARKERS))
        .iter()
        .for_each(|d| ctx.remove_dir(d));

    ctx.remove_dir(&ctx.home.join(".gradle/caches"));
    // Opt-in: ~/.m2/repository is not purely a download cache — anything
    // installed with `mvn install` (SNAPSHOTs of your own modules) lives
    // there and in no remote repo.
    if ctx.clean_maven_repo {
        ctx.remove_dir(&ctx.home.join(".m2/repository"));
    }

    // The Kotlin Gradle plugin writes .kotlin into the project root, so the
    // same marker rule as the rest of this section applies — nothing should
    // match on the name alone.
    find_dirs(&ctx.scan_root, &[], |p, name| name == ".kotlin" && parent_has_marker(p, GRADLE_MARKERS))
        .iter()
        .for_each(|d| ctx.remove_dir(d));
}
