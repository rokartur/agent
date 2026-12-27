//! Auto update: the newest GitHub release's `Agent.zip`, put in place of the running `Agent.app` only when its
//! signature is the Developer ID of team N529W98U62 and its version is newer. The signature is the trust: the release
//! JSON names the download, and a forged one can only point at a build Apple's code signing check refuses.
//!
//! On Windows the release carries `Agent-windows-x86_64.zip`: an `Agent` folder with `ade.exe`, `VERSION` and
//! `ade.sig`, the Ed25519 signature of the version, a NUL and the exe (`scripts/package-windows.sh`). The key the
//! release job signs with is the trust there.

use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

const LATEST: &str = "https://api.github.com/repos/rokartur/agent/releases/latest";
const DOWNLOADS: &str = "https://github.com/rokartur/agent/releases/download/";
/// A Developer ID Application certificate issued to team N529W98U62; an ad-hoc or another team's signature fails it.
#[cfg(not(windows))]
pub const REQUIREMENT: &str = "anchor apple generic and identifier \"com.rokartur.agent\" and certificate 1[field.1.2.840.113635.100.6.2.6] exists and certificate leaf[field.1.2.840.113635.100.6.1.13] exists and certificate leaf[subject.OU] = \"N529W98U62\"";
/// The public half, base64, of the Ed25519 key in the release job's `ADE_WINDOWS_SIGNING_KEY` secret.
#[cfg(windows)]
pub const REQUIREMENT: &str = "n2zNuSqEOQd5Gu/VoIfTiwj7MUd36P7nW1sUSpPBNEI=";
pub const CURRENT: &str = env!("CARGO_PKG_VERSION");
#[cfg(not(windows))]
const ASSET: &str = "Agent.zip";
#[cfg(windows)]
const ASSET: &str = "Agent-windows-x86_64.zip";
/// What the asset unpacks to.
#[cfg(not(windows))]
const APP: &str = "Agent.app";
#[cfg(windows)]
const APP: &str = "Agent";
/// What an `Agent` folder holds on Windows; `install` swaps each.
#[cfg(windows)]
const FILES: [&str; 3] = ["ade.exe", "VERSION", "ade.sig"];

pub struct Release {
    pub version: String,
    pub(crate) zip: String,
    /// The release body: what the update pill shows before the restart.
    pub notes: String,
}

/// The `.app` the running binary sits in, when it runs from one.
#[cfg(not(windows))]
pub fn bundle() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let app = exe.parent()?.parent()?.parent()?;
    (app.extension()? == "app").then(|| app.to_path_buf())
}

/// The `Agent` folder the running exe sits in, when it came from a release: a build in `target/` has no `VERSION`.
#[cfg(windows)]
pub fn bundle() -> Option<PathBuf> {
    let app = std::env::current_exe().ok()?.parent()?.to_path_buf();
    app.join("VERSION").is_file().then_some(app)
}

/// The newest release, when it is newer than this build and carries the app.
pub fn check() -> Result<Option<Release>, String> {
    let json = run("curl", &["-fsSL", "--max-time", "20", "-H", "Accept: application/vnd.github+json", LATEST])?;
    let release: Value = serde_json::from_str(&json).map_err(|error| format!("The release list is not JSON: {error}"))?;
    Ok(newer(&release, CURRENT))
}

fn newer(release: &Value, current: &str) -> Option<Release> {
    let version = release["tag_name"].as_str()?.strip_prefix('v')?;
    let asset = release["assets"].as_array()?.iter().find(|asset| asset["name"] == ASSET)?;
    // Pins the host, and keeps a value curl would read as an option out of its arguments.
    let zip = asset["browser_download_url"].as_str().filter(|url| url.starts_with(DOWNLOADS))?;
    let notes = release["body"].as_str().unwrap_or_default().trim().to_string();
    is_newer(version, current).then(|| Release { version: version.to_string(), zip: zip.to_string(), notes })
}

/// Downloads and unpacks `release` beside `app`, so the swap is a rename on one volume. Returns the unpacked app;
/// its directory is the caller's to remove.
pub fn download(release: &Release, app: &Path) -> Result<PathBuf, String> {
    let dir = app.with_file_name(format!(".Agent-update-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).map_err(|error| format!("Cannot create {}: {error}", dir.display()))?;
    let zip = dir.join("Agent.zip");
    run("curl", &["-fsSL", "--max-time", "600", "-o", &zip.to_string_lossy(), &release.zip])?;
    unpack(&zip, &dir)?;
    Ok(dir.join(APP))
}

/// Unpacks `zip` into `dir`. ditto writes a `../` entry outside `dir`, and a file through an unpacked symlink, before
/// any signature check runs, so an archive with either is refused unopened; Agent.app holds no symlink.
#[cfg(not(windows))]
fn unpack(zip: &Path, dir: &Path) -> Result<(), String> {
    let zip = zip.to_string_lossy();
    let names = run("zipinfo", &["-1", &zip])?;
    let listing = run("zipinfo", &[&zip])?;
    if names.lines().any(|name| name.starts_with('/') || name.split('/').any(|part| part == "..")) || listing.lines().any(|line| line.starts_with('l')) {
        return Err("Refused the update, its archive reaches outside its folder.".into());
    }
    run("ditto", &["-x", "-k", &zip, &dir.to_string_lossy()]).map(drop)
}

/// Puts `staged` in place of `app` when its signature satisfies `requirement` and its version is newer than `current`;
/// any refusal leaves `app` as it was.
#[cfg(not(windows))]
pub fn install(staged: &Path, app: &Path, current: &str, requirement: &str) -> Result<(), String> {
    let staged_text = staged.to_string_lossy();
    run("codesign", &["--verify", "--deep", "--strict", &format!("-R={requirement}"), &staged_text]).map_err(|error| format!("Refused the update, its signature is not Agent's: {error}"))?;
    // The signature seals Info.plist, so the version read after the check is the signed one.
    let plist = staged.join("Contents/Info.plist");
    let version = run("plutil", &["-extract", "CFBundleShortVersionString", "raw", "-o", "-", &plist.to_string_lossy()])?;
    let version = version.trim();
    if !is_newer(version, current) {
        return Err(format!("Refused the update, its version {version} is not newer than {current}."));
    }
    let old = app.with_file_name(format!(".Agent-old-{}", std::process::id()));
    std::fs::rename(app, &old).map_err(|error| format!("Cannot move {} aside: {error}", app.display()))?;
    if let Err(error) = std::fs::rename(staged, app) {
        let _ = std::fs::rename(&old, app);
        return Err(format!("Cannot put the update in place: {error}"));
    }
    let _ = std::fs::remove_dir_all(&old);
    Ok(())
}

/// Unpacks `zip` into `dir` with Windows' own tar, which reads zip; Git's tar earlier on a PATH does not. An entry
/// outside `dir`, or a link, is refused unopened, as on macOS.
#[cfg(windows)]
fn unpack(zip: &Path, dir: &Path) -> Result<(), String> {
    let tar = PathBuf::from(std::env::var_os("SystemRoot").ok_or("SystemRoot is not set.")?).join(r"System32\tar.exe");
    let tar = tar.to_string_lossy();
    let zip = zip.to_string_lossy();
    let names = run(&tar, &["-tf", &zip])?;
    let listing = run(&tar, &["-tvf", &zip])?;
    let outside = |name: &str| name.starts_with(['/', '\\']) || name.contains(':') || name.split(['/', '\\']).any(|part| part == "..");
    if names.lines().any(outside) || listing.lines().any(|line| line.starts_with('l')) {
        return Err("Refused the update, its archive reaches outside its folder.".into());
    }
    run(&tar, &["-xf", &zip, "-C", &dir.to_string_lossy()]).map(drop)
}

/// Puts the files of `staged` in place of `app`'s when `ade.sig` is the signature of its `VERSION`, a NUL and its
/// `ade.exe` by the key `requirement` names, and its version is newer than `current`; any refusal leaves `app` as it
/// was. The running `ade.exe` cannot be replaced but can be renamed: it moves aside to `ade.exe.old`, which the next
/// update replaces.
#[cfg(windows)]
pub fn install(staged: &Path, app: &Path, current: &str, requirement: &str) -> Result<(), String> {
    let read = |name: &str| std::fs::read(staged.join(name)).map_err(|error| format!("Refused the update, it has no {name}: {error}"));
    let (version, exe, signature) = (read("VERSION")?, read("ade.exe")?, read("ade.sig")?);
    if !signed(&version, &exe, &signature, requirement) {
        return Err("Refused the update, its signature is not Agent's.".into());
    }
    let version = String::from_utf8_lossy(&version);
    let version = version.trim();
    if !is_newer(version, current) {
        return Err(format!("Refused the update, its version {version} is not newer than {current}."));
    }
    let aside = |name: &str| app.join(format!("{name}.old"));
    // Only these go back on a failure: an `.old` left by the last update is no file of this one.
    let mut moved_aside = Vec::new();
    for name in FILES {
        let placed = std::fs::rename(app.join(name), aside(name)).map(|()| moved_aside.push(name)).and_then(|()| std::fs::rename(staged.join(name), app.join(name)));
        if let Err(error) = placed {
            for name in moved_aside {
                let _ = std::fs::rename(aside(name), app.join(name));
            }
            return Err(format!("Cannot put the update in place: {error}"));
        }
    }
    for name in ["VERSION", "ade.sig"] {
        let _ = std::fs::remove_file(aside(name));
    }
    Ok(())
}

/// Whether `signature` is the Ed25519 signature of `version`, a NUL and `exe` by the base64 public key `key`.
#[cfg(windows)]
fn signed(version: &[u8], exe: &[u8], signature: &[u8], key: &str) -> bool {
    use base64::Engine as _;
    let Ok(key) = base64::engine::general_purpose::STANDARD.decode(key) else { return false };
    let (Ok(key), Ok(signature)) = (ed25519_compact::PublicKey::from_slice(&key), ed25519_compact::Signature::from_slice(signature)) else { return false };
    let message = [version, b"\0", exe].concat();
    key.verify(message, &signature).is_ok()
}

/// `latest` above `current`, comparing dot-separated numbers; a pre-release suffix is ignored, `releases/latest` has none.
fn is_newer(latest: &str, current: &str) -> bool {
    let parts = |version: &str| version.split('-').next().unwrap_or_default().split('.').map(str::parse::<u64>).collect::<Result<Vec<_>, _>>();
    matches!((parts(latest), parts(current)), (Ok(latest), Ok(current)) if latest > current)
}

fn run(program: &str, args: &[&str]) -> Result<String, String> {
    let output = Command::new(program).args(args).output().map_err(|error| format!("Cannot run {program}: {error}"))?;
    if !output.status.success() {
        return Err(format!("{program} failed: {}", String::from_utf8_lossy(&output.stderr).trim()));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use serde_json::json;

    use super::{ASSET, REQUIREMENT, install, is_newer, newer, run, unpack};

    /// A minimal `Agent.app` of `version` in a fresh directory, signed ad hoc as com.rokartur.agent.
    fn signed_app(name: &str, version: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("ade-update-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let app = dir.join("Agent.app");
        std::fs::create_dir_all(app.join("Contents/MacOS")).unwrap();
        std::fs::copy("/usr/bin/true", app.join("Contents/MacOS/Agent")).unwrap();
        let plist = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict><key>CFBundleExecutable</key><string>Agent</string><key>CFBundleIdentifier</key><string>com.rokartur.agent</string><key>CFBundleShortVersionString</key><string>{version}</string></dict></plist>"#
        );
        std::fs::write(app.join("Contents/Info.plist"), plist).unwrap();
        run("codesign", &["--force", "--sign", "-", &app.to_string_lossy()]).unwrap();
        app
    }

    fn version_of(app: &Path) -> String {
        run("plutil", &["-extract", "CFBundleShortVersionString", "raw", "-o", "-", &app.join("Contents/Info.plist").to_string_lossy()]).unwrap().trim().to_string()
    }

    /// Ad hoc signatures carry the identifier, so this requirement lets a test build through where `REQUIREMENT` does not.
    const ANY_AGENT: &str = "identifier \"com.rokartur.agent\"";

    #[test]
    fn an_update_without_the_developer_id_signature_is_refused_and_the_app_stays() {
        let app = signed_app("installed-a", "1.0.0");
        let staged = signed_app("staged-a", "2.0.0");
        let error = install(&staged, &app, "1.0.0", REQUIREMENT).unwrap_err();
        assert!(error.starts_with("Refused the update, its signature is not Agent's"), "{error}");
        assert_eq!(version_of(&app), "1.0.0");
        assert!(staged.exists());
    }

    #[test]
    fn an_update_changed_after_signing_is_refused() {
        let app = signed_app("installed-b", "1.0.0");
        let staged = signed_app("staged-b", "2.0.0");
        std::fs::write(staged.join("Contents/MacOS/Agent"), b"#!/bin/sh\necho swapped\n").unwrap();
        assert!(install(&staged, &app, "1.0.0", ANY_AGENT).unwrap_err().starts_with("Refused the update, its signature"));
        assert_eq!(version_of(&app), "1.0.0");
    }

    #[test]
    fn an_older_signed_build_is_refused() {
        let app = signed_app("installed-c", "1.0.0");
        let staged = signed_app("staged-c", "0.9.0");
        assert_eq!(install(&staged, &app, "1.0.0", ANY_AGENT).unwrap_err(), "Refused the update, its version 0.9.0 is not newer than 1.0.0.");
        assert_eq!(version_of(&app), "1.0.0");
    }

    #[test]
    fn a_signed_newer_build_takes_the_apps_place() {
        let app = signed_app("installed-d", "1.0.0");
        let staged = signed_app("staged-d", "2.0.0");
        install(&staged, &app, "1.0.0", ANY_AGENT).unwrap();
        assert_eq!(version_of(&app), "2.0.0");
        assert!(!staged.exists());
        let leftovers: Vec<_> = std::fs::read_dir(app.parent().unwrap()).unwrap().map(|entry| entry.unwrap().file_name()).collect();
        assert_eq!(leftovers, ["Agent.app"]);
    }

    #[cfg(unix)]
    #[test]
    fn an_archive_reaching_outside_its_folder_is_refused_unopened() {
        let dir = std::env::temp_dir().join(format!("ade-update-zip-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("build/in")).unwrap();
        std::fs::write(dir.join("build/escaped.txt"), "x").unwrap();
        std::os::unix::fs::symlink("/tmp", dir.join("build/in/link")).unwrap();
        let zip = |name: &str, args: &[&str]| {
            let status = std::process::Command::new("zip").arg("-q").arg(dir.join(name)).args(args).current_dir(dir.join("build/in")).status().unwrap();
            assert!(status.success());
            dir.join(name)
        };
        let (dots, link) = (zip("dots.zip", &["../escaped.txt"]), zip("link.zip", &["-y", "link"]));
        for archive in [dots, link] {
            let out = dir.join("out/staged");
            std::fs::create_dir_all(&out).unwrap();
            assert_eq!(unpack(&archive, &out).unwrap_err(), "Refused the update, its archive reaches outside its folder.");
            assert_eq!(std::fs::read_dir(dir.join("out")).unwrap().count(), 1, "{}", archive.display());
            assert_eq!(std::fs::read_dir(&out).unwrap().count(), 0);
        }
        let app = signed_app("zip", "2.0.0");
        run("ditto", &["-c", "-k", "--keepParent", &app.to_string_lossy(), &dir.join("Agent.zip").to_string_lossy()]).unwrap();
        unpack(&dir.join("Agent.zip"), &dir.join("out/staged")).unwrap();
        assert_eq!(version_of(&dir.join("out/staged/Agent.app")), "2.0.0");
    }

    #[test]
    fn only_a_higher_release_with_the_app_counts() {
        let release =
            |tag: &str, asset: &str| json!({"tag_name": tag, "assets": [{"name": asset, "browser_download_url": format!("https://github.com/rokartur/agent/releases/download/{tag}/{asset}")}]});
        assert_eq!(newer(&release("v0.1.122", ASSET), "0.1.121").unwrap().version, "0.1.122");
        let mut noted = release("v0.1.122", ASSET);
        noted["body"] = json!("## Fixes\n- faster\n");
        assert_eq!(newer(&noted, "0.1.121").unwrap().notes, "## Fixes\n- faster");
        let elsewhere = json!({"tag_name": "v0.1.122", "assets": [{"name": ASSET, "browser_download_url": "https://example.com/Agent.zip"}]});
        assert!(newer(&elsewhere, "0.1.121").is_none());
        assert!(newer(&release("v0.1.121", ASSET), "0.1.121").is_none());
        assert!(newer(&release("v0.1.122", "agent-macos-aarch64"), "0.1.121").is_none());
        assert!(is_newer("0.2.0", "0.1.121") && !is_newer("0.1.9", "0.1.10") && !is_newer("garbage", "0.1.0"));
    }

    /// `scripts/package-windows.sh` run on `exe` with a new key, the archive unpacked; returns the `Agent` folder and
    /// the key's public half, as `REQUIREMENT` holds it.
    #[cfg(windows)]
    fn packaged(name: &str, exe: &Path, version: &str) -> (PathBuf, String) {
        let dir = std::env::temp_dir().join(format!("ade-update-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let slashed = |path: &Path| path.to_string_lossy().replace('\\', "/");
        let (key, zip) = (slashed(&dir.join("key.pem")), slashed(&dir.join("Agent.zip")));
        let script = slashed(&Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts/package-windows.sh"));
        // Git's sh: Windows looks in System32 before PATH, where bash.exe is WSL's.
        let sh = |command: String| {
            let output = std::process::Command::new("sh").args(["-c", &command]).output().unwrap();
            assert!(output.status.success(), "{command}: {}", String::from_utf8_lossy(&output.stderr));
            String::from_utf8_lossy(&output.stdout).trim().to_string()
        };
        sh(format!("openssl genpkey -algorithm ed25519 -out '{key}'"));
        sh(format!("sh '{script}' '{}' {version} '{key}' '{zip}'", slashed(exe)));
        let public = sh(format!("openssl pkey -in '{key}' -pubout -outform DER | tail -c 32 | base64"));
        unpack(&dir.join("Agent.zip"), &dir).unwrap();
        (dir.join("Agent"), public)
    }

    #[cfg(windows)]
    fn system32(name: &str) -> PathBuf {
        PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32").join(name)
    }

    #[cfg(windows)]
    #[test]
    fn a_signed_newer_build_takes_the_place_of_the_running_one() {
        let (app, _) = packaged("installed-w", &system32("PING.EXE"), "1.0.0");
        let (staged, key) = packaged("staged-w", &system32("whoami.exe"), "2.0.0");
        // A running exe cannot be replaced, only renamed.
        let mut running = std::process::Command::new(app.join("ade.exe")).args(["-n", "30", "127.0.0.1"]).stdout(std::process::Stdio::null()).spawn().unwrap();
        let installed = install(&staged, &app, "1.0.0", &key);
        let _ = running.kill();
        let _ = running.wait();
        installed.unwrap();
        assert_eq!(std::fs::read(app.join("ade.exe")).unwrap(), std::fs::read(system32("whoami.exe")).unwrap());
        assert_eq!(std::fs::read_to_string(app.join("VERSION")).unwrap(), "2.0.0");
        assert!(app.join("ade.exe.old").exists());
    }

    #[cfg(windows)]
    #[test]
    fn a_changed_an_older_or_another_keys_build_is_refused() {
        let (app, _) = packaged("installed-r", &system32("PING.EXE"), "1.0.0");
        let (older, key) = packaged("older-r", &system32("whoami.exe"), "0.9.0");
        assert_eq!(install(&older, &app, "1.0.0", &key).unwrap_err(), "Refused the update, its version 0.9.0 is not newer than 1.0.0.");
        let (changed, key) = packaged("changed-r", &system32("whoami.exe"), "2.0.0");
        std::fs::write(changed.join("ade.exe"), b"MZ changed").unwrap();
        assert_eq!(install(&changed, &app, "1.0.0", &key).unwrap_err(), "Refused the update, its signature is not Agent's.");
        let (newer, _) = packaged("newer-r", &system32("whoami.exe"), "2.0.0");
        assert_eq!(install(&newer, &app, "1.0.0", REQUIREMENT).unwrap_err(), "Refused the update, its signature is not Agent's.");
        assert_eq!(std::fs::read_to_string(app.join("VERSION")).unwrap(), "1.0.0");
        assert_eq!(std::fs::read(app.join("ade.exe")).unwrap(), std::fs::read(system32("PING.EXE")).unwrap());
    }
}
