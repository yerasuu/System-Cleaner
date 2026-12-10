//! What `$HOME` may be. Every fixed path (`~/.cache/...`) and the default
//! scan root hang off it, so a `$HOME` that is not one user's own home
//! turns "clean my caches" into a sweep of other people's files.

use std::os::unix::fs::MetadataExt;
use std::path::Path;

/// Directories that hold other users' data or the system's own, whoever
/// owns them: a container or a misconfigured image can hand `/home` to the
/// user, and the ownership check alone would then let it through.
const SYSTEM_DIRS: &[&str] = &["/usr", "/etc", "/var", "/home"];

/// Why `home` (canonical, an existing directory) may not serve as `$HOME`,
/// or `None` when it may. `uid` is the running user's; `passwd` is the text
/// of `/etc/passwd`.
///
/// Refused: a home whose owner cannot be checked or is someone else, one
/// that is one of `SYSTEM_DIRS`, and one that contains another account's
/// home directory — the invoking user's own passwd home included, so
/// `HOME=/home` is refused even where `/home` is not on the list. No flag
/// overrides any of this.
pub fn refusal(home: &Path, uid: Option<u32>, passwd: &str) -> Option<String> {
    let Some(uid) = uid else {
        return Some("cannot tell which user is running this, so cannot check who owns it".to_string());
    };
    match std::fs::metadata(home) {
        Ok(meta) if meta.uid() == uid => {}
        Ok(meta) => return Some(format!("is owned by uid {}, not by you (uid {uid})", meta.uid())),
        Err(e) => return Some(format!("cannot be checked: {e}")),
    }
    if let Some(dir) = SYSTEM_DIRS.iter().find(|dir| same_dir(home, Path::new(dir))) {
        return Some(format!("is the system directory {dir}"));
    }
    passwd_homes(passwd)
        .find(|(_, other)| other != home && other.starts_with(home))
        .map(|(user, other)| format!("contains the home directory of user '{user}' ({})", other.display()))
}

/// Same directory by device and inode, so `/home` reached through a link
/// (`/home` -> `/var/home` on Silverblue) still matches.
fn same_dir(a: &Path, b: &Path) -> bool {
    match (std::fs::metadata(a), std::fs::metadata(b)) {
        (Ok(a), Ok(b)) => a.dev() == b.dev() && a.ino() == b.ino(),
        _ => false,
    }
}

/// `(user, home)` for every passwd entry with an absolute home, the home
/// canonical where it resolves. An entry that does not parse is skipped:
/// this file only ever adds refusals.
fn passwd_homes(passwd: &str) -> impl Iterator<Item = (&str, std::path::PathBuf)> {
    passwd.lines().filter_map(|line| {
        let mut fields = line.split(':');
        let user = fields.next()?;
        let dir = Path::new(fields.nth(4)?);
        if !dir.is_absolute() {
            return None;
        }
        Some((user, dir.canonicalize().unwrap_or_else(|_| dir.to_path_buf())))
    })
}
