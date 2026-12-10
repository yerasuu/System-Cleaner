# Distro support

Package manager and log/service cleanup is per distro. Detection reads
`/etc/os-release` first — `ID`, then `ID_LIKE`, so unlisted derivatives still
resolve — and only trusts the answer when that distro's package manager is
actually installed. Without a usable os-release it falls back to probing
`PATH`:

| Distro | os-release `ID` / `ID_LIKE` | Package manager |
|---|---|---|
| Arch | `arch`, `cachyos`, `manjaro`, `endeavouros`, `artix`, `garuda` | `pacman` |
| Debian/Ubuntu | `debian`, `ubuntu`, `linuxmint`, `pop`, `devuan` | `apt-get` |
| Fedora | `fedora`, `rhel`, `centos`, `rocky`, `almalinux`, `nobara` | `dnf` |
| openSUSE | `opensuse*`, `sles`, `suse` | `zypper` |
| Alpine | `alpine`, `postmarketos` | `apk` |
| SteamOS | `steamos` | none — detected by `steamos-readonly` |

Optional binaries are checked before use rather than failed into: `paccache`
ships in `pacman-contrib`, and `journalctl`/`systemctl` are absent on a
non-systemd install.

SteamOS declares `ID_LIKE=arch` but is matched before Arch, and its `pacman`
is never touched: the root filesystem is a read-only image that every OS
update replaces, so orphan removal needs `steamos-readonly disable` and
whatever it frees comes back with the next update. The journal is on the
writable `/var` and is still vacuumed.

Each distro owns its own `pkg.rs` (package cleanup) and `init.rs` (logs and
services) under [src/sections/distro/](src/sections/distro/), so a change for
one distro cannot touch another's paths. Unknown distro: those two steps are
skipped, everything else still runs.
