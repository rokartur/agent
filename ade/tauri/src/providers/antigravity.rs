//! A device-owned Antigravity installation. The public provider command stays
//! agy acp, so removing the runtime never changes history or provider identity.
use super::{Probes, catalog, config};
use crate::updates::tools;
use ade_core::store::Store;
use ring::digest::{Context, SHA512};
use serde::Deserialize;
use serde_json::{Value, json};
use std::fmt::Write as _;
use std::fs::{self, File};
use std::io::Read;
use std::path::Path;
use std::process::Stdio;
use std::sync::Mutex;
use tauri::{AppHandle, Manager};

const ID: &str = "antigravity";
const DIR: &str = "antigravity-runtime";
const BIN: &str = if cfg!(windows) { "agy.exe" } else { "agy" };
const MAX: u64 = 1280 * 1024 * 1024;
const MANIFEST: &str = "https://antigravity-cli-auto-updater-974169037036.us-central1.run.app/manifests";
static BUSY: Mutex<()> = Mutex::new(());

#[derive(Deserialize)]
struct Release {
    version: String,
    url: String,
    sha512: String,
}

fn platform() -> Result<(String, String), String> {
    let (os, file) = match std::env::consts::OS {
        "macos" => ("darwin", "mac"),
        "linux" => ("linux", "linux"),
        "windows" => ("windows", "windows"),
        _ => return Err("Unsupported platform.".into()),
    };
    let (cpu, folder, arch) = match std::env::consts::ARCH {
        "aarch64" => ("arm64", "arm", "arm64"),
        "x86_64" => ("amd64", "x64", "x64"),
        _ => return Err("Unsupported architecture.".into()),
    };
    let musl = cfg!(all(target_os = "linux", target_env = "musl"));
    let suffix = if musl { "_musl" } else { "" };
    let variant = if musl { "-musl" } else { "" };
    let ext = if cfg!(windows) { "exe" } else { "tar.gz" };
    Ok((format!("{os}_{cpu}{suffix}"), format!("{os}-{folder}{variant}/cli_{file}_{arch}{suffix}.{ext}")))
}

fn valid_version(v: &str) -> bool {
    let numbers: Vec<_> = v.split('.').filter_map(|s| s.parse::<u32>().ok()).collect();
    v.len() < 48 && v.split('.').count() == 3 && v.bytes().all(|b| b.is_ascii_digit() || b == b'.') && numbers.len() == 3 && numbers.as_slice() >= &[1, 5, 1][..]
}
impl Release {
    fn validate(&self) -> Result<(), String> {
        let (_, expected) = platform()?;
        let prefix = format!("https://storage.googleapis.com/antigravity-public/antigravity-cli/{}-", self.version);
        let valid = self.url.strip_prefix(&prefix).and_then(|s| s.split_once('/')).is_some_and(|(build, path)| !build.is_empty() && build.bytes().all(|b| b.is_ascii_digit()) && path == expected);
        if !valid || !valid_version(&self.version) || self.sha512.len() != 128 || !self.sha512.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("Invalid Antigravity release metadata. Nothing was installed.".into());
        }
        Ok(())
    }
}

fn regular(path: &Path) -> bool {
    path.symlink_metadata().is_ok_and(|m| m.is_file())
}
fn installed(root: &Path) -> Option<String> {
    let dir = root.join(DIR);
    let receipt = dir.join("version");
    if !dir.symlink_metadata().is_ok_and(|m| m.is_dir()) || !regular(&dir.join(BIN)) || !receipt.symlink_metadata().is_ok_and(|m| m.is_file() && m.len() < 48) {
        return None;
    }
    fs::read_to_string(receipt).ok().filter(|v| valid_version(v))
}
pub(crate) fn resolve(store: &Store, command: &mut [String]) {
    if command.len() == 2 && command[0] == "agy" && command[1] == "acp" && catalog::locate("agy").is_none() && installed(&store.root).is_some() {
        command[0] = store.root.join(DIR).join(BIN).to_string_lossy().into_owned();
    }
}

/// Agent CLI runs Antigravity's models through `agy` from PATH. Its own copy comes first; without one, the managed
/// runtime's folder is added at the end.
pub(crate) fn offer(store: &Store, env: &mut Vec<(String, String)>) {
    if catalog::locate("agy").is_some() || installed(&store.root).is_none() || env.iter().any(|(name, _)| name == "PATH") {
        return;
    }
    let path = ade_core::agents::path();
    let dirs = std::env::split_paths(&path).chain([store.root.join(DIR)]);
    if let Some(path) = std::env::join_paths(dirs).ok().and_then(|path| path.into_string().ok()) {
        env.push(("PATH".into(), path));
    }
}

/// A stalled transfer ends after a minute; a slow one may take as long as its 100 to 300 MB need.
fn get(url: &str, dest: &Path, max: u64, stopped: &dyn Fn() -> bool) -> Result<(), String> {
    let curl = tools::tool(if cfg!(windows) { "curl.exe" } else { "curl" })?;
    let mut child = curl
        .sealed()
        .args(["-q", "--fail", "--silent", "--proto", "=https", "--connect-timeout", "10", "--speed-limit", "1024", "--speed-time", "60", "--max-filesize", &max.to_string(), "--output"])
        .arg(dest)
        .arg(url)
        .stdin(Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())?;
    let status = loop {
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            break status;
        }
        if stopped() {
            let _ = child.kill();
            let _ = child.wait();
            return Err(STOPPED.into());
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    };
    if !status.success() || !dest.metadata().is_ok_and(|m| m.len() > 0 && m.len() <= max) {
        return Err("Could not download the official Antigravity release. Check the connection and available space.".into());
    }
    Ok(())
}

const STOPPED: &str = "Installation stopped.";

fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        write!(out, "{b:02x}").expect("writing to a string");
    }
    out
}

fn verify(path: &Path, expected: &str) -> Result<(), String> {
    let mut file = File::open(path).map_err(|e| e.to_string())?;
    let mut context = Context::new(&SHA512);
    let mut chunk = vec![0u8; 65536];
    loop {
        let size = file.read(&mut chunk).map_err(|e| e.to_string())?;
        if size == 0 {
            break;
        }
        context.update(&chunk[..size]);
    }
    let digest = hex(context.finish().as_ref());
    if !expected.eq_ignore_ascii_case(&digest) {
        return Err("The Antigravity download failed the SHA-512 check. Nothing was installed.".into());
    }
    Ok(())
}

#[cfg(unix)]
fn extract(archive: &Path, dest: &Path) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    let tar = tools::tool("tar")?;
    // No archive path is ever passed to the filesystem. Only the bytes of a
    // single, regular entry may reach the newly created executable.
    for (flag, verbose) in [("-tzf", false), ("-tvzf", true)] {
        let out = tar.sealed().arg(flag).arg(archive).stdin(Stdio::null()).output().map_err(|e| e.to_string())?;
        let line = std::str::from_utf8(&out.stdout).map_err(|_| "Invalid archive.")?;
        if !out.status.success() || line.lines().count() != 1 || if verbose { !line.starts_with('-') } else { line != "antigravity\n" } {
            return Err("Expected one regular Antigravity executable.".into());
        }
    }
    let mut file = File::create_new(dest).map_err(|e| e.to_string())?;
    let mut child = tar.sealed().arg("-xOzf").arg(archive).arg("antigravity").stdin(Stdio::null()).stdout(Stdio::piped()).spawn().map_err(|e| e.to_string())?;
    let copied = std::io::copy(&mut child.stdout.take().unwrap().take(MAX + 1), &mut file);
    if !child.wait().map_err(|e| e.to_string())?.success() || !matches!(copied, Ok(1..=MAX)) {
        return Err("Could not unpack Antigravity.".into());
    }
    file.set_permissions(fs::Permissions::from_mode(0o700)).map_err(|e| e.to_string())
}

fn stage(root: &Path, stopped: &dyn Fn() -> bool) -> Result<tempfile::TempDir, String> {
    let canonical = ade_core::workspace::canonicalize(root).map_err(|e| e.to_string())?;
    let disks = sysinfo::Disks::new_with_refreshed_list();
    if disks.list().iter().filter(|d| canonical.starts_with(d.mount_point())).max_by_key(|d| d.mount_point().components().count()).is_some_and(|d| d.available_space() < MAX) {
        return Err("Free at least 1.25 GiB to install Antigravity.".into());
    }
    stage_release(root, |url, dest, max| get(url, dest, max, stopped))
}

fn stage_release(root: &Path, fetch: impl Fn(&str, &Path, u64) -> Result<(), String>) -> Result<tempfile::TempDir, String> {
    let dir = tempfile::Builder::new().prefix(".agy-").tempdir_in(root).map_err(|e| e.to_string())?;
    let meta = dir.path().join("manifest.json");
    fetch(&format!("{MANIFEST}/{}.json", platform()?.0), &meta, 65536)?;
    let release: Release = serde_json::from_slice(&fs::read(&meta).map_err(|e| e.to_string())?).map_err(|_| "Invalid Antigravity manifest.")?;
    release.validate()?;
    let archive = dir.path().join("download");
    fetch(&release.url, &archive, MAX)?;
    verify(&archive, &release.sha512)?;
    let ready = dir.path().join("ready");
    fs::create_dir(&ready).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    extract(&archive, &ready.join(BIN))?;
    #[cfg(windows)]
    fs::rename(&archive, ready.join(BIN)).map_err(|e| e.to_string())?;
    fs::write(ready.join("version"), release.version).map_err(|e| e.to_string())?;
    Ok(dir)
}

fn allowed(store: &Store, remove: bool) -> Result<(), String> {
    if store.locked(&["providers"]) || store.locked(&["agents"]) {
        return Err(store.policy.manages("this provider"));
    }
    let disabled = config::read(store).disabled.iter().any(|id| id == ID);
    if remove {
        if !disabled || store.running().iter().any(|id| store.session(id).is_some_and(|s| s.command == ["agy", "acp"])) {
            return Err("Finish running Antigravity turns and disable the provider before removal.".into());
        }
    } else if disabled || store.root.join(DIR).symlink_metadata().is_ok() {
        return Err("Enable Antigravity and remove any previous managed runtime first.".into());
    }
    Ok(())
}
fn remove(store: &Store) -> Result<(), String> {
    allowed(store, true)?;
    let dir = store.root.join(DIR);
    if installed(&store.root).is_none() || fs::read_dir(&dir).map_err(|e| e.to_string())?.count() != 2 {
        return Err("The runtime folder has changed. Nothing was removed.".into());
    }
    // Never recursively delete an existing directory, even with a receipt.
    fs::remove_file(dir.join(BIN)).and_then(|_| fs::remove_file(dir.join("version"))).and_then(|_| fs::remove_dir(dir)).map_err(|e| e.to_string())
}

fn busy() -> Result<std::sync::MutexGuard<'static, ()>, String> {
    BUSY.try_lock().map_err(|_| "An Antigravity installation is already in progress.".into())
}

/// Installs the runtime for the welcome page, where Set up is the user's consent. `stopped` ends the download, and is
/// read once more before it becomes the runtime.
pub(crate) fn install(app: &AppHandle, stopped: impl Fn() -> bool) -> Result<(), String> {
    let _busy = busy()?;
    download(app, stopped)
}

/// Downloads, verifies and places the runtime. The caller holds `BUSY`.
fn download(app: &AppHandle, stopped: impl Fn() -> bool) -> Result<(), String> {
    let state = app.state::<Mutex<Store>>();
    let root = {
        let store = state.lock().unwrap();
        allowed(&store, false)?;
        store.root.clone()
    };
    let staged = stage(&root, &stopped)?;
    let store = state.lock().unwrap();
    allowed(&store, false)?;
    if stopped() {
        return Err(STOPPED.into());
    }
    fs::rename(staged.path().join("ready"), store.root.join(DIR)).map_err(|e| e.to_string())?;
    drop(store);
    app.state::<Probes>().statuses.lock().unwrap().retain(|(id, _), _| id != ID);
    Ok(())
}

#[tauri::command]
pub async fn provider_antigravity_runtime(app: AppHandle, action: String, confirmed: bool) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<Mutex<Store>>();
        if action != "status" {
            if !confirmed || !matches!(action.as_str(), "install" | "remove") {
                return Err("Confirm the Antigravity runtime change.".into());
            }
            let _busy = busy()?;
            if action == "remove" {
                remove(&state.lock().unwrap())?;
                app.state::<Probes>().statuses.lock().unwrap().retain(|(id, _), _| id != ID);
            } else {
                download(&app, || false)?;
            }
        }
        let store = state.lock().unwrap();
        Ok(json!({"version":installed(&store.root),"pathAvailable":catalog::locate("agy").is_some()}))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn release_must_match_origin_platform_and_sha512() {
        let Ok((_, path)) = platform() else { return };
        let url = format!("https://storage.googleapis.com/antigravity-public/antigravity-cli/1.5.22-445/{path}");
        let mut release = Release { version: "1.5.22".into(), url: url.clone(), sha512: "0".repeat(128) };
        release.validate().unwrap();
        for bad in [url.replace("storage.googleapis.com", "example.invalid"), format!("{url}?override"), url.replace("445", ".."), url.replace("1.5.22", "1.5.0"), url.replace("https:", "http:")] {
            release.url = bad;
            assert!(release.validate().is_err());
        }
        release.url = url;
        release.sha512 = "g".repeat(128);
        assert!(release.validate().is_err());
        let file = tempfile::NamedTempFile::new().unwrap();
        fs::write(file.path(), b"abc").unwrap();
        let expected = "ddaf35a193617abacc417349ae20413112e6fa4e89a97ea20a9eeee64b55d39a2192992a274fc1a836ba3c23a3feebbd454d4423643ce80e2a9ac94fa54ca49f";
        verify(file.path(), expected).unwrap();
        fs::write(file.path(), b"abd").unwrap();
        assert!(verify(file.path(), expected).is_err());
    }
    #[test]
    fn agent_cli_finds_the_managed_runtime_after_everything_on_path() {
        let tmp = tempfile::tempdir().unwrap();
        let store = Store::open(tmp.path()).unwrap();
        let mut env = Vec::new();
        offer(&store, &mut env);
        assert!(env.is_empty(), "nothing is installed");
        let runtime = tmp.path().join(DIR);
        fs::create_dir(&runtime).unwrap();
        fs::write(runtime.join(BIN), "fixture").unwrap();
        fs::write(runtime.join("version"), "1.5.22").unwrap();
        offer(&store, &mut env);
        // A computer with its own agy keeps using that one.
        if catalog::locate("agy").is_some() {
            assert!(env.is_empty());
            return;
        }
        let [(name, path)] = env.as_slice() else { panic!("one variable") };
        assert_eq!(name, "PATH");
        assert_eq!(std::env::split_paths(path).last(), Some(store.root.join(DIR)));
    }
    #[test]
    fn disabled_removal_only_touches_the_two_runtime_files() {
        let tmp = tempfile::tempdir().unwrap();
        let mut store = Store::open(tmp.path()).unwrap();
        let runtime = tmp.path().join(DIR);
        fs::create_dir(&runtime).unwrap();
        fs::write(runtime.join(BIN), "fixture").unwrap();
        fs::write(runtime.join("version"), "1.5.22").unwrap();
        let history = tmp.path().join("prior-history");
        fs::write(&history, b"kept").unwrap();
        assert!(remove(&store).is_err());
        store.set_key(None, &["providers", "disabled"], Some(json!(["antigravity"]))).unwrap();
        assert!(allowed(&store, false).is_err());
        fs::write(runtime.join("user-file"), "mine").unwrap();
        assert!(remove(&store).is_err());
        fs::remove_file(runtime.join("user-file")).unwrap();
        remove(&store).unwrap();
        assert!(!runtime.exists());
        assert_eq!(fs::read(history).unwrap(), b"kept");
    }
    #[test]
    fn stages_only_the_verified_file_and_discards_failed_downloads() {
        let Ok((target, asset)) = platform() else { return };
        let tmp = tempfile::tempdir().unwrap();
        let archive = tmp.path().join("archive.tgz");
        // Windows downloads the program itself, the other systems an archive of it.
        let program = if cfg!(windows) { archive.clone() } else { tmp.path().join("antigravity") };
        fs::write(program, "fake payload").unwrap();
        #[cfg(unix)]
        assert!(tools::tool("tar").unwrap().sealed().current_dir(tmp.path()).arg("-czf").arg(&archive).arg("antigravity").status().unwrap().success());
        let hash = hex(ring::digest::digest(&SHA512, &fs::read(&archive).unwrap()).as_ref());
        let url = format!("https://storage.googleapis.com/antigravity-public/antigravity-cli/1.5.22-445/{asset}");
        let fixture = |source: &str, dest: &Path, max: u64| {
            let bytes = if max == 65536 {
                assert_eq!(source, format!("{MANIFEST}/{target}.json"));
                serde_json::to_vec(&json!({"version":"1.5.22","url":url,"sha512":hash})).unwrap()
            } else {
                assert_eq!(source, url);
                assert_eq!(max, MAX);
                fs::read(&archive).unwrap()
            };
            fs::write(dest, bytes).map_err(|e| e.to_string())
        };
        let staged = stage_release(tmp.path(), fixture).unwrap();
        let ready = staged.path().join("ready");
        assert_eq!(fs::read(ready.join(BIN)).unwrap(), b"fake payload");
        assert_eq!(fs::read_to_string(ready.join("version")).unwrap(), "1.5.22");
        drop(staged);
        fs::write(&archive, "damaged").unwrap();
        assert!(stage_release(tmp.path(), fixture).unwrap_err().contains("SHA-512"));
        assert!(fs::read_dir(tmp.path()).unwrap().flatten().all(|item| !item.file_name().to_string_lossy().starts_with(".agy-")));
    }

    #[cfg(unix)]
    #[test]
    fn only_one_regular_archive_member_can_be_installed() {
        let tmp = tempfile::tempdir().unwrap();
        let src = tmp.path().join("antigravity");
        let dest = tmp.path().join(BIN);
        let archive = tmp.path().join("archive.tgz");
        let pack = |entries: &[&str]| assert!(tools::tool("tar").unwrap().sealed().current_dir(tmp.path()).arg("-czf").arg(&archive).args(entries).status().unwrap().success());
        fs::write(&src, "fixture").unwrap();
        pack(&["antigravity"]);
        extract(&archive, &dest).unwrap();
        assert_eq!(fs::read(&dest).unwrap(), b"fixture");
        fs::remove_file(&dest).unwrap();
        fs::write(tmp.path().join("other"), "other").unwrap();
        pack(&["antigravity", "other"]);
        assert!(extract(&archive, &dest).is_err());
        fs::remove_file(&src).unwrap();
        std::os::unix::fs::symlink("other", &src).unwrap();
        pack(&["antigravity"]);
        assert!(extract(&archive, &dest).is_err());
        assert!(!dest.exists());
    }
}
