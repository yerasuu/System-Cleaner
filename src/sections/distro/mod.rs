pub mod alpine;
pub mod arch;
pub mod debian;
pub mod fedora;
pub mod suse;

use crate::ctx::command_exists;

/// Each distro folder owns its own pkg.rs (package manager cleanup) and
/// init.rs (service manager / log cleanup) — nothing shared between distros
/// beyond `Ctx`, so a change for one never risks touching another's paths.
pub enum Distro {
    Arch,
    Debian,
    Fedora,
    Suse,
    Alpine,
}

pub fn detect() -> Option<Distro> {
    if command_exists("pacman") {
        Some(Distro::Arch)
    } else if command_exists("apt-get") {
        Some(Distro::Debian)
    } else if command_exists("dnf") {
        Some(Distro::Fedora)
    } else if command_exists("zypper") {
        Some(Distro::Suse)
    } else if command_exists("apk") {
        Some(Distro::Alpine)
    } else {
        None
    }
}
