/// SteamOS ships pacman, but the root filesystem is read-only and every OS
/// update replaces it whole: removing orphans needs `steamos-readonly
/// disable` first, and whatever it frees comes back with the next image.
/// Its package cache is part of that image too, so there is nothing here
/// that survives long enough to be worth cleaning.
pub fn run() {
    println!("SteamOS — the root filesystem is an immutable image, pacman is left alone.");
}
