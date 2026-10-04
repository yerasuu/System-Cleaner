use crate::ctx::{Ctx, command_exists};

pub fn run(ctx: &Ctx) {
    // Run as the user, never through sudo: sudo's secure_path drops the nix
    // profile from PATH, and on a multi-user install the daemon does the
    // store deletion anyway. Generations are only dropped once two weeks old,
    // so a recent rollback target always survives the run — but every older
    // one goes, since a generation pins its whole closure and is what keeps
    // the store from ever shrinking.
    if command_exists("nix-collect-garbage") {
        ctx.run_cmd("nix-collect-garbage", &["--delete-older-than", "14d"]);
    } else {
        println!("nix not installed — skipping store garbage collection.");
    }

    // Flake tarballs, fetched git trees and the evaluation cache: all of it
    // comes back on the next evaluation, at the cost of a download.
    ctx.remove_dir(&ctx.home.join(".cache/nix"));
}
