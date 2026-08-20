use std::fs;
use system_cleaner::ctx::command_exists;
use tempfile::tempdir;

// PATH is process-global state, so this lives in its own test binary: cargo
// runs the tests inside a file on multiple threads, and any other test
// calling command_exists would race with the value set here.

#[test]
fn command_exists_requires_the_execute_bit() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempdir().unwrap();
    let fake = dir.path().join("definitely-not-a-real-tool");
    fs::write(&fake, "#!/bin/sh\n").unwrap();
    fs::set_permissions(&fake, fs::Permissions::from_mode(0o644)).unwrap();

    let restore = std::env::var_os("PATH");
    unsafe { std::env::set_var("PATH", dir.path()) };
    let without_exec_bit = command_exists("definitely-not-a-real-tool");

    fs::set_permissions(&fake, fs::Permissions::from_mode(0o755)).unwrap();
    let with_exec_bit = command_exists("definitely-not-a-real-tool");
    if let Some(path) = restore {
        unsafe { std::env::set_var("PATH", path) };
    }

    assert!(!without_exec_bit);
    assert!(with_exec_bit);
}

