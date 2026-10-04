pub mod alpine;
pub mod arch;
pub mod debian;
pub mod fedora;
pub mod steamos;
pub mod suse;

use crate::ctx::command_exists;

/// Each distro folder owns its own pkg.rs (package manager cleanup) and
/// init.rs (service manager / log cleanup) — nothing shared between distros
/// beyond `Ctx`, so a change for one never risks touching another's paths.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Distro {
    Arch,
    Debian,
    Fedora,
    Suse,
    Alpine,
    SteamOs,
}

impl Distro {
    /// The package manager whose presence proves this distro is really the
    /// one running, not just the one an image was derived from.
    fn tool(self) -> &'static str {
        match self {
            Distro::Arch => "pacman",
            Distro::Debian => "apt-get",
            Distro::Fedora => "dnf",
            Distro::Suse => "zypper",
            Distro::Alpine => "apk",
            // pacman is there too, but only this tool proves the image is SteamOS.
            Distro::SteamOs => "steamos-readonly",
        }
    }
}

const PROBE_ORDER: &[Distro] =
    &[Distro::SteamOs, Distro::Arch, Distro::Debian, Distro::Fedora, Distro::Suse, Distro::Alpine];

/// /etc/os-release is the distro's own answer and it names derivatives
/// explicitly; the PATH probe only sees which tools happen to be installed,
/// so a machine with both `apt-get` and `dnf` came down to declaration order.
/// The probe stays as the fallback for a container with no os-release, and
/// os-release is only trusted when its package manager is actually there.
pub fn detect() -> Option<Distro> {
    if let Some(distro) = from_os_release().filter(|d| command_exists(d.tool())) {
        return Some(distro);
    }
    PROBE_ORDER.iter().copied().find(|d| command_exists(d.tool()))
}

fn from_os_release() -> Option<Distro> {
    let content = std::fs::read_to_string("/etc/os-release").ok()?;
    let field = |key: &str| {
        content
            .lines()
            .find_map(|line| line.strip_prefix(key))
            .map(|value| value.trim().trim_matches(['"', '\'']).to_ascii_lowercase())
            .unwrap_or_default()
    };
    from_id_fields(&field("ID="), &field("ID_LIKE="))
}

/// Maps the `ID` / `ID_LIKE` pair from os-release onto a supported family.
/// `ID_LIKE` is what catches derivatives that were never enumerated here —
/// every Ubuntu remix declares `ID_LIKE=debian`.
pub fn from_id_fields(id: &str, id_like: &str) -> Option<Distro> {
    from_id(id).or_else(|| id_like.split_whitespace().find_map(from_id))
}

fn from_id(id: &str) -> Option<Distro> {
    Some(match id {
        "arch" | "archarm" | "artix" | "manjaro" | "endeavouros" | "cachyos" | "garuda" => {
            Distro::Arch
        }
        "debian" | "ubuntu" | "linuxmint" | "pop" | "raspbian" | "devuan" => Distro::Debian,
        "fedora" | "rhel" | "centos" | "rocky" | "almalinux" | "ol" | "nobara" => Distro::Fedora,
        "opensuse" | "opensuse-tumbleweed" | "opensuse-leap" | "sles" | "sled" | "suse" => {
            Distro::Suse
        }
        "alpine" | "postmarketos" => Distro::Alpine,
        // Declares ID_LIKE=arch, so it has to be matched by ID before that.
        "steamos" => Distro::SteamOs,
        _ => return None,
    })
}
