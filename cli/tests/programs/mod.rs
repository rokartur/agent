//! Programs of the tests' own to put on PATH, as real executables: Windows starts no script by a bare name.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// Puts the stub into `dir` under each of `names`.
#[allow(clippy::disallowed_methods)] // A test's compiler run; no TUI shares its terminal.
pub fn install(dir: &Path, names: &[&str]) {
    static STUB: OnceLock<PathBuf> = OnceLock::new();
    let stub = STUB.get_or_init(|| {
        let out = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("agent-stub-{}{}", std::process::id(), std::env::consts::EXE_SUFFIX));
        let source = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/programs/stub.rs");
        let built = std::process::Command::new("rustc").args(["--edition=2024", "-o"]).arg(&out).arg(source).output().unwrap();
        assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
        out
    });
    std::fs::create_dir_all(dir).unwrap();
    for name in names {
        std::fs::copy(stub, dir.join(format!("{name}{}", std::env::consts::EXE_SUFFIX))).unwrap();
    }
}

/// What the stubs in `dir` were called with, a line per call.
pub fn calls(dir: &Path) -> String {
    std::fs::read_to_string(dir.join("calls.log")).unwrap_or_default()
}
