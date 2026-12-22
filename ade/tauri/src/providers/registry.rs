//! ACP Registry. Only the pinned registry determines the URL and digest. Archive
//! paths never become filesystem paths: extract the named executable to stdout.
use super::{
    Probes, catalog,
    config::{self, Custom},
    grok,
};
use crate::updates::tools;
use ade_core::store::Store;
use ring::digest::{Context, SHA256};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    fs::{self, File},
    io::Read,
    path::{Path, PathBuf},
    process::Stdio,
    sync::Mutex,
};
use tauri::{AppHandle, Manager};

const INDEX: &str = "https://cdn.agentclientprotocol.com/registry/v1/latest/registry.json";
const MAX: u64 = 512 * 1024 * 1024;
const INVALID: &str = "The ACP Registry entry is missing or invalid.";
const BUSY: &str = "An ACP Registry change is in progress. Try again shortly.";
const EXE: &str = if cfg!(windows) { "agent.exe" } else { "agent" };
static INSTALL: Mutex<()> = Mutex::new(());

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Registration {
    id: String,
    version: String,
    args: Vec<String>,
    executable: String,
    auto: bool,
    #[serde(default)]
    owned: Vec<String>,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
struct Release {
    id: String,
    name: String,
    version: String,
    description: String,
    #[serde(default)]
    license: String,
    #[serde(default)]
    repository: String,
    #[serde(skip)]
    target: Option<Target>,
}
#[derive(Clone, Debug, Deserialize)]
struct Target {
    archive: String,
    cmd: String,
    #[serde(default)]
    args: Vec<String>,
    #[serde(default)]
    sha256: String,
    #[serde(default)]
    env: std::collections::BTreeMap<String, String>,
}
fn atom(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 96
        && s.as_bytes()[0].is_ascii_alphanumeric()
        && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-+".contains(&b))
        && !s.ends_with('.')
        && !matches!(s.split('.').next().unwrap_or("").to_ascii_uppercase().as_str(), "CON" | "AUX" | "PRN" | "NUL" | "COM1" | "LPT1")
}
fn member(s: &str) -> Option<&str> {
    let clean = s.strip_prefix("./").unwrap_or(s);
    (clean.len() <= 512 && clean.split('/').all(atom)).then_some(clean)
}
fn https(s: &str) -> bool {
    tauri::Url::parse(s).is_ok_and(|url| url.scheme() == "https" && url.username().is_empty() && url.password().is_none() && url.domain().is_some() && url.port().is_none())
}
fn compatible(t: &Target) -> bool {
    https(&t.archive)
        && member(&t.cmd).is_some()
        && t.env.is_empty()
        && t.args.len() <= 64
        && t.args.iter().all(|s| s.len() <= 2048 && !s.chars().any(char::is_control))
        && t.sha256.len() == 64
        && t.sha256.bytes().all(|b| b.is_ascii_hexdigit())
}
fn platform() -> String {
    let os = if cfg!(target_os = "macos") { "darwin" } else { std::env::consts::OS };
    let suffix = if cfg!(all(target_os = "linux", target_env = "musl")) { "-musl" } else { "" };
    format!("{os}-{}{suffix}", std::env::consts::ARCH)
}
fn parse(payload: &[u8]) -> Result<Vec<Release>, String> {
    let value: Value = serde_json::from_slice(payload).map_err(|_| INVALID)?;
    let key = platform();
    let mut ids = std::collections::HashSet::new();
    let mut out = Vec::new();
    for v in value["agents"].as_array().filter(|v| v.len() <= 5000).ok_or(INVALID)? {
        let Ok(mut r) = serde_json::from_value::<Release>(v.clone()) else { continue };
        if !atom(&r.id) || !atom(&r.version) || r.name.len() > 128 || r.description.len() > 4096 {
            continue;
        }
        if !ids.insert(r.id.to_ascii_lowercase()) {
            return Err("Duplicate ACP Registry identifier.".into());
        }
        if !https(&r.repository) {
            r.repository.clear();
        }
        r.target = serde_json::from_value(v["distribution"]["binary"][&key].clone()).ok().filter(compatible);
        out.push(r);
    }
    Ok(out)
}
fn download(url: &str, dest: &Path, max: u64) -> Result<(), String> {
    if !https(url) {
        return Err(INVALID.into());
    }
    let curl = tools::tool(if cfg!(windows) { "curl.exe" } else { "curl" })?;
    let status = curl
        .sealed()
        .args([
            "-q",
            "--silent",
            "--fail",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--location",
            "--max-redirs",
            "5",
            "--connect-timeout",
            "8",
            "--max-time",
            if max == MAX { "180" } else { "20" },
            "--max-filesize",
            &max.to_string(),
            "--output",
        ])
        .arg(dest)
        .arg("--")
        .arg(url)
        .stdin(Stdio::null())
        .status()
        .map_err(|e| e.to_string())?;
    if !status.success() || !dest.metadata().is_ok_and(|m| m.len() > 0 && m.len() <= max) {
        return Err("Unable to download the ACP Registry file.".into());
    }
    Ok(())
}
fn index() -> Result<Vec<Release>, String> {
    let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
    let path = dir.path().join("registry.json");
    download(INDEX, &path, 8 * 1024 * 1024)?;
    parse(&fs::read(path).map_err(|e| e.to_string())?)
}
fn digest(path: &Path) -> Result<String, String> {
    let mut file = File::open(path).map_err(|e| e.to_string())?;
    let mut context = Context::new(&SHA256);
    let mut chunk = vec![0; 65536];
    loop {
        let n = file.read(&mut chunk).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        context.update(&chunk[..n]);
    }
    Ok(context.finish().as_ref().iter().map(|b| format!("{b:02x}")).collect())
}
fn unpack(path: &Path, out: &Path, t: &Target) -> Result<(), String> {
    if !compatible(t) || !digest(path)?.eq_ignore_ascii_case(&t.sha256) {
        return Err("SHA-256 mismatch. No executable was installed.".into());
    }
    let url = tauri::Url::parse(&t.archive).map_err(|_| INVALID)?;
    let archive = url.path().to_ascii_lowercase();
    let zip = archive.ends_with(".zip");
    if zip || [".tgz", ".tar.gz", ".tar.bz2", ".tar.xz", ".tar"].iter().any(|ext| archive.ends_with(ext)) {
        let unzip = zip && cfg!(target_os = "linux");
        let tool = tools::tool(if unzip {
            "unzip"
        } else if cfg!(windows) {
            "tar.exe"
        } else {
            "tar"
        })?;
        let mut list = tool.sealed().arg(if unzip { "-Z1" } else { "-tf" }).arg(path).stdin(Stdio::null()).stdout(Stdio::piped()).spawn().map_err(|e| e.to_string())?;
        let mut text = String::new();
        let result = list.stdout.take().unwrap().take(2_000_001).read_to_string(&mut text);
        if !list.wait().map_err(|e| e.to_string())?.success() || result.is_err() || text.len() > 2_000_000 {
            return Err("Invalid or oversized archive listing.".into());
        }
        let mut found = text.lines().filter(|line| member(line) == member(&t.cmd));
        let entry = found.next().ok_or("Archive does not contain its declared executable.")?;
        if found.next().is_some() {
            return Err("Ambiguous executable path.".into());
        }
        let mut file = File::create_new(out).map_err(|e| e.to_string())?;
        let mut child = tool.sealed().arg(if unzip { "-p" } else { "-xOf" }).arg(path).arg(entry).stdin(Stdio::null()).stdout(Stdio::piped()).spawn().map_err(|e| e.to_string())?;
        let copied = std::io::copy(&mut child.stdout.take().unwrap().take(MAX + 1), &mut file);
        if !child.wait().map_err(|e| e.to_string())?.success() || !matches!(copied, Ok(1..=MAX)) {
            return Err("Could not extract the ACP executable.".into());
        }
    } else {
        fs::rename(path, out).map_err(|e| e.to_string())?;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(out, fs::Permissions::from_mode(0o700)).map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn checked(root: &Path, id: &str) -> Result<PathBuf, String> {
    if !atom(id) {
        return Err(INVALID.into());
    }
    let tools = root.join("tools");
    grok::ensure(&tools)?;
    let folder = tools.join(id);
    grok::ensure(&folder)?;
    Ok(folder)
}
fn stage(root: &Path, r: &Release, fetch: impl Fn(&str, &Path, u64) -> Result<(), String>) -> Result<tempfile::TempDir, String> {
    let t = r.target.as_ref().filter(|t| compatible(t)).ok_or("No verified binary is available for this platform. Set an executable override.")?;
    if !atom(&r.version) {
        return Err(INVALID.into());
    }
    let tmp = tempfile::tempdir_in(checked(root, &r.id)?).map_err(|e| e.to_string())?;
    let file = tmp.path().join("download");
    let ready = tmp.path().join("ready");
    fs::create_dir(&ready).map_err(|e| e.to_string())?;
    fetch(&t.archive, &file, MAX)?;
    let exe = ready.join(EXE);
    unpack(&file, &exe, t)?;
    fs::write(ready.join(".ade-acp"), digest(&exe)?).map_err(|e| e.to_string())?;
    Ok(tmp)
}
fn owned(dir: &Path) -> Result<PathBuf, String> {
    let exe = dir.join(EXE);
    let mark = dir.join(".ade-acp");
    if !dir.symlink_metadata().is_ok_and(|m| m.is_dir())
        || ![&mark, &exe].iter().all(|p| p.symlink_metadata().is_ok_and(|m| m.is_file()))
        || !mark.metadata().is_ok_and(|m| m.len() == 64)
        || fs::read_to_string(mark).ok().as_deref() != Some(&digest(&exe)?)
    {
        return Err("The ACP executable changed. Leave it intact and check its installation.".into());
    }
    Ok(exe)
}
fn lookup<'a>(all: &'a [Custom], id: &str) -> Option<&'a Registration> {
    all.iter().filter_map(|c| c.registry.as_ref()).find(|r| r.id == id)
}
pub(crate) fn resolve(store: &Store, command: &[String]) -> Result<Vec<String>, String> {
    if command.first().is_none_or(|v| v != "ade-acp-registry") {
        let mut actual = command.to_vec();
        if let Some(item) = config::read(store).custom.iter().find(|c| c.command == command && c.registry.is_none()) {
            actual.extend_from_slice(&item.instance.args);
        }
        return Ok(actual);
    }
    let [_, id] = command else { return Err(INVALID.into()) };
    let config = config::read(store);
    let reg = lookup(&config.custom, id).ok_or("Add this ACP provider on this device before resuming.")?;
    let bin = if reg.executable.is_empty() {
        if !atom(&reg.version) || !reg.owned.contains(&reg.version) {
            return Err(INVALID.into());
        }
        let path = checked(&store.root, id)?.join(&reg.version);
        if !path.symlink_metadata().is_ok_and(|m| m.is_dir()) || !path.join(EXE).symlink_metadata().is_ok_and(|m| m.is_file()) {
            return Err("The ACP binary is missing. Reinstall this agent.".into());
        }
        path.join(EXE)
    } else {
        PathBuf::from(&reg.executable)
    };
    if !bin.is_absolute() {
        return Err(INVALID.into());
    }
    let mut args = vec![bin.to_string_lossy().into_owned()];
    args.extend(reg.args.clone());
    Ok(args)
}
fn unlocked(store: &Store) -> Result<(), String> {
    if !store.policy.allows_driver("acpRegistry") || store.locked(&["providers"]) || store.locked(&["agents"]) || !store.policy.max_mode.is_empty() {
        return Err("Device policy locks ACP installation.".into());
    }
    Ok(())
}
fn newer(old: &str, new: &str) -> bool {
    fn parts(s: &str) -> Option<Vec<u64>> {
        let v = s.trim_start_matches('v').split('.').map(|s| s.parse().ok()).collect::<Option<Vec<_>>>()?;
        (v.len() == 3).then_some(v)
    }
    matches!((parts(old),parts(new)),(Some(old),Some(new)) if new>old)
}
fn save(store: &mut Store, all: &[Custom]) -> Result<(), String> {
    unlocked(store)?;
    store.set_key(None, &["providers", "custom"], Some(json!(all)))
}
fn remove(store: &mut Store, id: &str) -> Result<(), String> {
    unlocked(store)?;
    let mut all = config::read(store).custom;
    let reg = lookup(&all, id).ok_or(INVALID)?;
    let root = checked(&store.root, id)?;
    let mut dirs = Vec::new();
    for v in &reg.owned {
        if !atom(v) {
            return Err(INVALID.into());
        }
        let dir = root.join(v);
        if !dir.try_exists().map_err(|e| e.to_string())? {
            continue;
        }
        owned(&dir)?;
        dirs.push(dir);
    }
    for dir in dirs {
        fs::remove_file(dir.join(EXE)).map_err(|e| e.to_string())?;
        fs::remove_file(dir.join(".ade-acp")).map_err(|e| e.to_string())?;
        let _ = fs::remove_dir(dir);
    }
    let _ = fs::remove_dir(root);
    all.retain(|c| c.registry.as_ref().is_none_or(|reg| reg.id != id));
    save(store, &all)
}
fn commit(store: &mut Store, reg: Registration, expected: Option<&Registration>, staged: Option<&tempfile::TempDir>) -> Result<String, String> {
    unlocked(store)?;
    let mut all = config::read(store).custom;
    if !atom(&reg.id) || !atom(&reg.version) {
        return Err(INVALID.into());
    }
    if lookup(&all, &reg.id) != expected {
        return Err("Provider settings changed. Refresh the list.".into());
    }
    let name = format!("ACP · {}", reg.id);
    let id = catalog::custom_id(&name);
    if all.iter().any(|entry| entry.registry.is_none() && entry.command == ["ade-acp-registry", &reg.id]) {
        return Err("A local provider is already using this command.".into());
    }
    if expected.is_none() && catalog::all(&all).iter().any(|c| c.name.eq_ignore_ascii_case(&name)) {
        return Err("This provider name is already in use.".into());
    }
    let path = checked(&store.root, &reg.id)?.join(&reg.version);
    if let Some(stage) = staged {
        if path.symlink_metadata().is_ok() {
            return Err("A folder for that version already exists.".into());
        }
        fs::rename(stage.path().join("ready"), &path).map_err(|e| e.to_string())?;
    }
    let credentials =
        all.iter().find(|c| c.name == name).filter(|c| c.registry.as_ref().is_some_and(|previous| previous.executable == reg.executable)).map(|c| c.credentials.clone()).unwrap_or_default();
    let entry = Custom { instance: Default::default(), credentials, name, command: vec!["ade-acp-registry".into(), reg.id.clone()], registry: Some(reg) };
    if let Some(c) = all.iter_mut().find(|c| c.registry.is_some() && c.command == entry.command) {
        *c = entry
    } else {
        all.push(entry)
    }
    if let Err(e) = save(store, &all) {
        if let Some(stage) = staged {
            let _ = fs::rename(path, stage.path().join("ready"));
        }
        return Err(e);
    }
    Ok(id)
}
fn install(app: &AppHandle, id: &str, version: &str, executable: &str, auto: bool, background: bool) -> Result<Value, String> {
    let _guard = INSTALL.try_lock().map_err(|_| BUSY)?;
    let state = app.state::<Mutex<Store>>();
    let (root, old) = {
        let store = state.lock().unwrap();
        unlocked(&store)?;
        let config = config::read(&store);
        (store.root.clone(), lookup(&config.custom, id).cloned())
    };
    if background && old.as_ref().is_none_or(|reg| !reg.auto || !reg.executable.is_empty()) {
        return Ok(Value::Null);
    }
    let r = index()?.into_iter().find(|r| r.id == id).ok_or(INVALID)?;
    if background {
        if !newer(&old.as_ref().ok_or(INVALID)?.version, &r.version) {
            return Ok(Value::Null);
        }
    } else if r.version != version {
        return Err("The Registry version changed. Search again before installing.".into());
    }
    let mut owned_versions = old.as_ref().map(|reg| reg.owned.clone()).unwrap_or_default();
    let stage = if !executable.is_empty() {
        if !Path::new(executable).is_absolute() || catalog::locate(executable).is_none() {
            return Err("Enter the full path of a local executable.".into());
        }
        None
    } else if owned_versions.contains(&r.version) {
        owned(&checked(&root, id)?.join(&r.version))?;
        None
    } else {
        let stage = stage(&root, &r, download)?;
        owned_versions.push(r.version.clone());
        Some(stage)
    };
    let reg = Registration {
        id: id.to_string(),
        version: r.version,
        // The registry must not supply command-line arguments to an unrelated local executable.
        args: if executable.is_empty() { r.target.map(|t| t.args).unwrap_or_default() } else { Vec::new() },
        executable: executable.into(),
        auto: auto && executable.is_empty(),
        owned: owned_versions,
    };
    let key = commit(&mut state.lock().unwrap(), reg, old.as_ref(), stage.as_ref())?;
    app.state::<Probes>().statuses.lock().unwrap().retain(|(id, _), _| id != &key);
    Ok(json!(key))
}
pub(super) async fn refresh(app: &AppHandle, key: &str) -> Result<(), String> {
    let id = {
        let state = app.state::<Mutex<Store>>();
        let store = state.lock().unwrap();
        let config = config::read(&store);
        if config.disabled.iter().any(|s| s == key) {
            return Ok(());
        }
        let Some(reg) = config.custom.iter().find(|c| catalog::custom_id(&c.name) == key).and_then(|c| c.registry.as_ref()).filter(|r| r.auto) else { return Ok(()) };
        reg.id.clone()
    };
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || install(&app, &id, "", "", true, true)).await.map_err(|e| e.to_string())??;
    Ok(())
}
#[tauri::command]
pub async fn provider_acp_registry(app: AppHandle, request: Value) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<Mutex<Store>>();
        let id = request["id"].as_str().unwrap_or_default();
        match request["action"].as_str() {
            Some("search") => {
                let query = request["query"].as_str().unwrap_or("").trim().to_lowercase();
                let mut list = Vec::new();
                for r in index()? {
                    if !format!("{} {} {}", r.id, r.name, r.description).to_lowercase().contains(&query) {
                        continue;
                    }
                    let mut entry = json!(&r);
                    entry["verified"] = json!(r.target.is_some());
                    entry["archive"] = json!(r.target.map(|t| t.archive));
                    list.push(entry);
                }
                Ok(json!(list))
            }
            Some("status") => Ok(json!(lookup(&config::read(&state.lock().unwrap()).custom, id))),
            Some("install") if request["confirmed"] == true => {
                install(&app, id, request["version"].as_str().ok_or(INVALID)?, request["executable"].as_str().unwrap_or(""), request["auto"] == true, false)
            }
            Some("remove") if request["confirmed"] == true => {
                let _guard = INSTALL.try_lock().map_err(|_| BUSY)?;
                remove(&mut state.lock().unwrap(), id)?;
                let key = catalog::custom_id(&format!("ACP · {id}"));
                app.state::<Probes>().statuses.lock().unwrap().retain(|(id, _), _| id != &key);
                Ok(Value::Null)
            }
            _ => Err("Confirm the ACP Registry change.".into()),
        }
    })
    .await
    .map_err(|e| e.to_string())?
}
#[cfg(test)]
mod tests {
    use super::*;
    fn release(hash: &str) -> Release {
        let payload = json!({"agents":[{"id":"sample","version":"1.0.0","name":"Sample","description":"Example","distribution":{"binary":{(platform()):{"cmd":"./bin/example","archive":"https://example.invalid/binary","sha256":hash,"args":["--test","two words"]}}}}]});
        parse(payload.to_string().as_bytes()).unwrap().remove(0)
    }
    #[cfg(unix)]
    #[test]
    fn only_the_requested_executable_leaves_the_archive() {
        let folder = tempfile::tempdir().unwrap();
        let base = folder.path();
        let data = base.join("bin");
        fs::create_dir(&data).unwrap();
        fs::write(data.join("example"), b"example").unwrap();
        fs::write(data.join("unused"), b"unused").unwrap();
        let file = base.join("agent.tar.gz");
        let ok = tools::tool("tar").unwrap().sealed().current_dir(base).arg("-czf").arg(&file).arg("bin").status().unwrap();
        assert!(ok.success());
        let mut r = release(&digest(&file).unwrap());
        r.target.as_mut().unwrap().archive = "https://example.invalid/agent.tar.gz".into();
        let stage = stage(base, &r, |_, path, _| fs::copy(&file, path).map(|_| ()).map_err(|e| e.to_string())).unwrap();
        let ready = stage.path().join("ready");
        assert_eq!(fs::read(owned(&ready).unwrap()).unwrap(), b"example");
        assert_eq!(fs::read_dir(ready).unwrap().count(), 2);
    }
    #[test]
    fn invalid_hash_never_creates_a_live_binary() {
        let root = tempfile::tempdir().unwrap();
        let release = release(&"0".repeat(64));
        let err = stage(root.path(), &release, |_, path, _| fs::write(path, "fixture").map_err(|e| e.to_string())).unwrap_err();
        assert!(err.contains("SHA-256"));
        assert_eq!(fs::read_dir(root.path().join("tools/sample")).unwrap().count(), 0);
        assert!(member("../agent").is_none() && member("/agent").is_none() && member("./a/../agent").is_none());
        assert!(newer("1.2.9", "1.2.10") && !newer("1.2.10", "1.2.9"));
    }
    #[test]
    fn verified_install_resolve_override_and_uninstall_preserve_unmanaged_files() {
        let root = tempfile::tempdir().unwrap();
        let mut store = Store::open(root.path()).unwrap();
        let external = root.path().join("external");
        fs::write(&external, b"example").unwrap();
        let release = release(&digest(&external).unwrap());
        let stage = stage(&store.root, &release, |_, path, _| fs::write(path, b"example").map_err(|e| e.to_string())).unwrap();
        let reg =
            Registration { id: release.id.clone(), version: release.version.clone(), args: release.target.unwrap().args, auto: true, executable: String::new(), owned: vec![release.version.clone()] };
        commit(&mut store, reg.clone(), None, Some(&stage)).unwrap();
        let command = vec!["ade-acp-registry".into(), "sample".into()];
        let resolved = resolve(&store, &command).unwrap();
        assert_eq!(Path::new(&resolved[0]), store.root.join("tools/sample/1.0.0").join(EXE));
        assert_eq!(&resolved[1..], ["--test", "two words"]);
        let sibling = store.root.join("tools/sample/1.0.0/unmanaged");
        fs::write(&sibling, b"keep").unwrap();
        let changed = Registration { executable: external.to_string_lossy().into_owned(), auto: false, ..reg.clone() };
        commit(&mut store, changed, Some(&reg), None).unwrap();
        assert_eq!(Path::new(&resolve(&store, &command).unwrap()[0]), external);
        remove(&mut store, "sample").unwrap();
        assert!(external.is_file() && sibling.is_file() && !Path::new(&resolved[0]).exists());
        assert!(resolve(&store, &command).is_err());
    }
}
