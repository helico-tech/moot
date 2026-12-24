//! Runs the built `moot`, as a person does.

use std::process::Command;

#[test]
fn version() {
    let out = Command::new(env!("CARGO_BIN_EXE_moot")).arg("--version").output().unwrap();
    assert!(out.status.success());
    assert_eq!(String::from_utf8(out.stdout).unwrap(), concat!("moot ", env!("CARGO_PKG_VERSION"), "\n"));
}
