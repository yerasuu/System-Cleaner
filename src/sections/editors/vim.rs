use crate::ctx::{older_than, Ctx};
use crate::walk::find_files;
use std::time::Duration;

/// A swap file belonging to an open editor session is the crash-recovery
/// copy of unsaved work, and a backup file can be minutes old. Only cold
/// ones are cleaned up.
const MIN_AGE: Duration = Duration::from_secs(7 * 24 * 3600);

pub fn run(ctx: &Ctx) {
    // `ends_with` matches dotfiles too (".foo.swp" ends with ".swp"), so
    // unlike the original bash there's no need for a second, redundant
    // find pass for the hidden variants.
    find_files(&ctx.scan_root, &["node_modules"], |p, name| {
        (name.ends_with(".swp")
            || name.ends_with(".swo")
            || name.ends_with(".undo")
            || name.ends_with('~'))
            && older_than(p, MIN_AGE)
    })
    .iter()
    .for_each(|f| ctx.remove_file(f));
}
