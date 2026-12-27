//! Where Agent is installed, and how a downloaded package becomes a checked folder beside it. The download and the
//! unpacked copy sit in the installation's own folder, so the swap is a rename on one volume.
//!
//! The trust per platform: on macOS the Developer ID of team N529W98U62 with the app's own identifier (`codesign`),
//! as 0.1.138 and older trust their update; on Windows and Linux the signed manifest (`manifest.rs`, ADR 0007). Every
//! program here is the system's by its path, sealed from the user's environment (`tools.rs`).

use std::path::{Path, PathBuf};

use super::manifest::{self, Key};
use super::tools;
use super::version::is_newer;

/// A packaged Agent: the bundle or folder an update replaces, and the binary's path inside it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Installation {
    pub app: PathBuf,
    /// The running binary relative to `app`; a replacement must have it too, or the restart would find nothing.
    pub exe: PathBuf,
}

/// The installation `exe` runs from; the error says why this build does not update itself.
pub fn installation(exe: &Path) -> Result<Installation, String> {
    let relative = |app: &Path| exe.strip_prefix(app).map(Path::to_path_buf).ok();
    if cfg!(target_os = "macos") {
        let app = exe.parent().and_then(Path::parent).and_then(Path::parent).filter(|app| app.extension().is_some_and(|extension| extension == "app") && app.join("Contents/Info.plist").is_file());
        if let Some(app) = app {
            return Ok(Installation { exe: relative(app).expect("exe sits in the app"), app: app.to_path_buf() });
        }
    } else if let Some(app) = exe.parent().filter(|dir| dir.join(manifest::MANIFEST).is_file() && dir.join(manifest::SIGNATURE).is_file()) {
        return Ok(Installation { exe: relative(app).expect("exe sits in its folder"), app: app.to_path_buf() });
    }
    Err("This build of Agent does not update itself: only a packaged release does. It stays as it is; download a release from github.com/rokartur/agent/releases or build it again.".into())
}

/// What the running app checks a download against.
#[derive(Clone, Debug)]
pub struct Trust {
    /// The codesign requirement a macOS replacement must satisfy.
    pub requirement: String,
    /// The manifest key on Windows and Linux.
    pub key: Key,
    /// The target the manifest must name.
    pub target: String,
}

/// The team that signs Agent's macOS releases.
pub const TEAM: &str = "N529W98U62";

/// A Developer ID Application certificate of `TEAM` for the app `identifier`; an ad hoc or another team's signature fails it.
pub fn requirement(identifier: &str) -> Result<String, String> {
    if identifier.is_empty() || !identifier.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-') {
        return Err(format!("The app identifier {identifier:?} cannot be checked, so Agent does not update itself."));
    }
    Ok(format!(
        "anchor apple generic and identifier \"{identifier}\" and certificate 1[field.1.2.840.113635.100.6.2.6] exists and certificate leaf[field.1.2.840.113635.100.6.1.13] exists and certificate leaf[subject.OU] = \"{TEAM}\""
    ))
}

/// The folder the update of `version` unpacks to, beside the installation, and its download file.
pub fn staging(installation: &Installation, version: &str) -> (PathBuf, PathBuf) {
    let parent = installation.app.parent().unwrap_or(Path::new("/"));
    (parent.join(format!(".Agent-update-{version}")), parent.join(format!(".Agent-update-{version}.download")))
}

/// Every leftover of an update beside the installation but `keep`: a staged folder of an older run, a partial download.
pub fn clear_leftovers(installation: &Installation, keep: Option<&Path>) {
    let Some(parent) = installation.app.parent() else { return };
    let Ok(entries) = std::fs::read_dir(parent) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        if entry.file_name().to_string_lossy().starts_with(".Agent-update-") && Some(path.as_path()) != keep {
            let _ = if path.is_dir() { std::fs::remove_dir_all(&path) } else { std::fs::remove_file(&path) };
        }
    }
}

/// Unpacks `archive` into the empty folder `dir` and returns the one folder it holds, named `folder`. An archive with
/// an entry outside `dir`, a link, or anything else beside `folder` is refused, before or after unpacking.
pub fn unpack(archive: &Path, dir: &Path, folder: &str) -> Result<PathBuf, String> {
    std::fs::create_dir_all(dir).map_err(|error| format!("Cannot create {}: {error}.", dir.display()))?;
    extract(archive, dir)?;
    let entries: Vec<_> = std::fs::read_dir(dir).map_err(|error| format!("Cannot read {}: {error}.", dir.display()))?.flatten().map(|entry| entry.file_name()).collect();
    if entries.len() != 1 || entries[0] != folder {
        return Err(format!("Refused the update, its archive does not hold just {folder}."));
    }
    Ok(dir.join(folder))
}

fn outside(name: &str) -> bool {
    name.starts_with(['/', '\\']) || name.contains(':') || name.split(['/', '\\']).any(|part| part == "..")
}

/// ditto writes a `../` entry outside `dir`, and a file through an unpacked symlink, before any signature check runs,
/// so an archive with either is refused unopened. A packaged Agent.app holds no symlink: CEF's framework is flat. The
/// listing is zipinfo's own: sealed, it reads no ZIPINFO that would print names alone and hide a link's `l`.
#[cfg(target_os = "macos")]
fn extract(archive: &Path, dir: &Path) -> Result<(), String> {
    let zip = archive.to_string_lossy();
    let names = run("zipinfo", &["-1", &zip])?;
    let listing = run("zipinfo", &[&zip])?;
    if names.lines().any(outside) || listing.lines().any(|line| line.starts_with('l')) {
        return Err(ESCAPES.into());
    }
    run("ditto", &["-x", "-k", &zip, &dir.to_string_lossy()]).map(drop)
}

/// Windows' own tar reads zip; Git's tar earlier on a PATH does not. Entries outside `dir` and links are refused unopened.
#[cfg(windows)]
fn extract(archive: &Path, dir: &Path) -> Result<(), String> {
    let zip = archive.to_string_lossy();
    let names = run("tar.exe", &["-tf", &zip])?;
    let listing = run("tar.exe", &["-tvf", &zip])?;
    if names.lines().any(outside) || listing.lines().any(|line| line.starts_with(['l', 'h'])) {
        return Err(ESCAPES.into());
    }
    run("tar.exe", &["-xf", &zip, "-C", &dir.to_string_lossy()]).map(drop)
}

/// The system's tar, sealed: no TAR_OPTIONS adds an option, and the gzip it starts is the system's too.
#[cfg(all(unix, not(target_os = "macos")))]
fn extract(archive: &Path, dir: &Path) -> Result<(), String> {
    let archive = archive.to_string_lossy();
    let names = run("tar", &["-tzf", &archive])?;
    let listing = run("tar", &["-tvzf", &archive])?;
    if names.lines().any(outside) || listing.lines().any(|line| line.starts_with(['l', 'h'])) {
        return Err(ESCAPES.into());
    }
    run("tar", &["-xzf", &archive, "-C", &dir.to_string_lossy(), "--no-same-owner"]).map(drop)
}

const ESCAPES: &str = "Refused the update, its archive reaches outside its folder.";

/// Checks the unpacked `staged` against `trust`, then that it is newer than `current` and has the binary at `exe`.
/// Returns the version it carries. A refusal changes nothing; the caller removes `staged`.
pub fn verify(staged: &Path, exe: &Path, trust: &Trust, current: &str) -> Result<String, String> {
    let version = verify_signature(staged, trust, current)?;
    if !staged.join(exe).is_file() {
        return Err(format!("Refused the update, it has no {}.", exe.display()));
    }
    Ok(version)
}

/// Both checks build on every target, so each field of `Trust` is in use everywhere; the platform picks one.
fn verify_signature(staged: &Path, trust: &Trust, current: &str) -> Result<String, String> {
    if cfg!(target_os = "macos") { codesigned(staged, &trust.requirement, current) } else { manifest::verify_folder(staged, &trust.key, current, &trust.target) }
}

fn codesigned(staged: &Path, requirement: &str, current: &str) -> Result<String, String> {
    let text = staged.to_string_lossy();
    run("codesign", &["--verify", "--deep", "--strict", &format!("-R={requirement}"), &text]).map_err(|error| format!("Refused the update, its signature is not Agent's ({error})."))?;
    // The signature seals Info.plist, so the version read after the check is the signed one.
    let version = run("plutil", &["-extract", "CFBundleShortVersionString", "raw", "-o", "-", &staged.join("Contents/Info.plist").to_string_lossy()])?;
    let version = version.trim();
    if !is_newer(version, current) {
        return Err(format!("Refused the update, its version {version} is not newer than {current}."));
    }
    Ok(version.to_string())
}

/// Runs the system's `name` (`tools::tool`), sealed from the user's environment: its stdout, or an error with its stderr.
pub fn run(name: &'static str, args: &[&str]) -> Result<String, String> {
    let tool = tools::tool(name)?;
    let output = tool.sealed().args(args).output().map_err(|error| format!("Cannot run {}: {error}", tool.path().display()))?;
    if !output.status.success() {
        return Err(format!("{name} failed: {}", String::from_utf8_lossy(&output.stderr).trim()));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

#[cfg(test)]
pub mod tests {
    use std::path::{Path, PathBuf};

    use super::{Installation, installation, requirement, staging, unpack};

    pub fn dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("ade-updates-stage-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn the_requirement_pins_team_and_identifier_and_refuses_odd_identifiers() {
        let text = requirement("com.rokartur.ade").unwrap();
        assert!(text.contains("identifier \"com.rokartur.ade\"") && text.contains("leaf[subject.OU] = \"N529W98U62\"") && text.starts_with("anchor apple generic"));
        assert!(requirement("com.x\" or true or \"").is_err());
        assert!(requirement("").is_err());
    }

    #[test]
    fn a_build_outside_a_package_does_not_update_itself() {
        let error = installation(Path::new("/Users/me/agent/ade/target/release/ade-tauri")).unwrap_err();
        assert!(error.starts_with("This build of Agent does not update itself"), "{error}");
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn a_folder_with_its_signed_manifest_is_its_own_installation_and_stages_beside_itself() {
        let root = dir("folder");
        let app = root.join("ADE");
        std::fs::create_dir_all(&app).unwrap();
        let exe = app.join(if cfg!(windows) { "ade-tauri.exe" } else { "ade-tauri" });
        std::fs::write(&exe, b"binary").unwrap();
        assert!(installation(&exe).is_err(), "no manifest, no update");
        std::fs::write(app.join("update-manifest"), b"x").unwrap();
        std::fs::write(app.join("update-manifest.sig"), b"x").unwrap();
        let found = installation(&exe).unwrap();
        assert_eq!(found, Installation { app: app.clone(), exe: PathBuf::from(exe.file_name().unwrap()) });
        assert_eq!(staging(&found, "0.1.150").0, root.join(".Agent-update-0.1.150"));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    #[test]
    fn an_archive_with_a_link_or_more_than_the_folder_is_refused() {
        let root = dir("tar");
        std::fs::create_dir_all(root.join("build/ADE")).unwrap();
        std::fs::write(root.join("build/ADE/ade-tauri"), "x").unwrap();
        std::fs::write(root.join("build/other.txt"), "x").unwrap();
        let tar = |name: &str, args: &[&str]| {
            let status = std::process::Command::new("tar").arg("-czf").arg(root.join(name)).args(args).current_dir(root.join("build")).status().unwrap();
            assert!(status.success());
            root.join(name)
        };
        let two = tar("two.tar.gz", &["ADE", "other.txt"]);
        assert_eq!(unpack(&two, &root.join("out-two"), "ADE").unwrap_err(), "Refused the update, its archive does not hold just ADE.");
        let fine = tar("fine.tar.gz", &["ADE"]);
        assert_eq!(unpack(&fine, &root.join("out-fine"), "ADE").unwrap(), root.join("out-fine/ADE"));
        std::os::unix::fs::symlink("/etc/passwd", root.join("build/ADE/link")).unwrap();
        let link = tar("link.tar.gz", &["ADE"]);
        assert_eq!(unpack(&link, &root.join("out-link"), "ADE").unwrap_err(), "Refused the update, its archive reaches outside its folder.");
        assert!(!root.join("out-link/ADE").exists());
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn a_zip_with_more_than_the_folder_is_refused_on_windows() {
        let root = dir("winzip");
        std::fs::create_dir_all(root.join("build/ADE")).unwrap();
        std::fs::write(root.join("build/ADE/ade-tauri.exe"), "x").unwrap();
        std::fs::write(root.join("build/other.txt"), "x").unwrap();
        let tar = PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join(r"System32\tar.exe");
        let zip = |name: &str, args: &[&str]| {
            let status = std::process::Command::new(&tar).args(["-a", "-c", "-f"]).arg(root.join(name)).args(args).current_dir(root.join("build")).status().unwrap();
            assert!(status.success());
            root.join(name)
        };
        let two = zip("two.zip", &["ADE", "other.txt"]);
        assert_eq!(unpack(&two, &root.join("out-two"), "ADE").unwrap_err(), "Refused the update, its archive does not hold just ADE.");
        let fine = zip("fine.zip", &["ADE"]);
        assert_eq!(unpack(&fine, &root.join("out-fine"), "ADE").unwrap(), root.join("out-fine/ADE"));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_bundle_is_its_own_installation_and_stages_beside_itself() {
        let root = dir("bundle");
        let app = root.join("Agent.app");
        std::fs::create_dir_all(app.join("Contents/MacOS")).unwrap();
        std::fs::write(app.join("Contents/Info.plist"), "<plist/>").unwrap();
        let found = installation(&app.join("Contents/MacOS/ade-tauri")).unwrap();
        assert_eq!(found, Installation { app: app.clone(), exe: PathBuf::from("Contents/MacOS/ade-tauri") });
        assert_eq!(staging(&found, "0.1.150"), (root.join(".Agent-update-0.1.150"), root.join(".Agent-update-0.1.150.download")));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn an_archive_reaching_outside_or_holding_more_than_the_app_is_refused() {
        let root = dir("zip");
        std::fs::create_dir_all(root.join("build/in/Agent.app/Contents")).unwrap();
        std::fs::write(root.join("build/escaped.txt"), "x").unwrap();
        std::fs::write(root.join("build/in/Agent.app/Contents/Info.plist"), "x").unwrap();
        std::fs::write(root.join("build/in/other.txt"), "x").unwrap();
        std::os::unix::fs::symlink("/tmp", root.join("build/in/Agent.app/Contents/escape")).unwrap();
        let zip = |name: &str, args: &[&str]| {
            let status = std::process::Command::new("zip").arg("-q").arg("-r").arg(root.join(name)).args(args).current_dir(root.join("build/in")).status().unwrap();
            assert!(status.success());
            root.join(name)
        };
        let dots = zip("dots.zip", &["../escaped.txt"]);
        let link = zip("link.zip", &["-y", "Agent.app"]);
        let two = zip("two.zip", &["other.txt"]);
        for (archive, error) in [
            (dots, "Refused the update, its archive reaches outside its folder."),
            (link, "Refused the update, its archive reaches outside its folder."),
            (two, "Refused the update, its archive does not hold just Agent.app."),
        ] {
            let out = root.join(format!("out-{}", archive.file_name().unwrap().to_string_lossy()));
            assert_eq!(unpack(&archive, &out, "Agent.app").unwrap_err(), error, "{}", archive.display());
            assert!(!out.join("escaped.txt").exists() && !root.join("escaped.txt").exists());
        }
        std::fs::remove_file(root.join("build/in/Agent.app/Contents/escape")).unwrap();
        let fine = zip("fine.zip", &["-y", "Agent.app"]);
        assert_eq!(unpack(&fine, &root.join("out-fine"), "Agent.app").unwrap(), root.join("out-fine/Agent.app"));
        std::fs::remove_dir_all(&root).unwrap();
    }
}
