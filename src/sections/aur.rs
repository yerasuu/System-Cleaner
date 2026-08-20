use super::distro::{self, Distro};
use crate::ctx::Ctx;

pub fn run(ctx: &Ctx) {
    if matches!(distro::detect(), Some(Distro::Arch)) {
        distro::arch::aur::run(ctx);
    } else {
        println!("Not on Arch — no AUR to clean, skipping.");
    }
}
