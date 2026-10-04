use super::distro::{self, Distro};
use crate::ctx::Ctx;

pub fn run(ctx: &Ctx) {
    match distro::detect() {
        Some(Distro::Arch) => distro::arch::pkg::run(ctx),
        Some(Distro::Debian) => distro::debian::pkg::run(ctx),
        Some(Distro::Fedora) => distro::fedora::pkg::run(ctx),
        Some(Distro::Suse) => distro::suse::pkg::run(ctx),
        Some(Distro::Alpine) => distro::alpine::pkg::run(ctx),
        Some(Distro::SteamOs) => distro::steamos::pkg::run(),
        None => println!("No supported package manager found (pacman/apt/dnf/zypper/apk)."),
    }
}
