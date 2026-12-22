//! Exercise the installer against this build with an isolated home, PATH and release source.
#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
#[allow(clippy::disallowed_methods)] // This is a separate process test with no attached TUI.
fn dependency_modes_and_failed_downloads() {
    let output = std::process::Command::new("/bin/sh").args(["tests/install.sh", env!("CARGO_BIN_EXE_agent")]).output().unwrap();
    assert!(output.status.success(), "{}\n{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
}
