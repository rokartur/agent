//! Local MCP credentials are private, like Agent CLI's mcp-auth.json. The server file
//! holds opaque handles bound to a specific scope, endpoint, server and field.
use super::{files, mcp};
use ring::rand::{SecureRandom, SystemRandom};
use serde_json::{Map, Value, json};
use std::io::{Read, Write};
const LIMIT: u64 = 16 * 1024 * 1024;
use std::path::Path;
const KEY: &str = "ade-secret:v1:";
const ERROR: &str = "Cannot open the private MCP credential store. Check ownership and file permissions.";
const AGAIN: &str = "Re-enter the MCP credential for this server, address and project.";

fn validate(m: &std::fs::Metadata, dir: bool) -> Result<(), String> {
    if !(if dir { m.is_dir() } else { m.is_file() && m.len() <= LIMIT }) {
        return Err(ERROR.into());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        // SAFETY: geteuid has no arguments or preconditions.
        if m.uid() != unsafe { libc::geteuid() } || m.mode() & (if dir { 0o022 } else { 0o077 }) != 0 || (!dir && m.nlink() != 1) {
            return Err(ERROR.into());
        }
    }
    Ok(())
}

fn check(path: &Path, dir: bool) -> Result<(), String> {
    match path.symlink_metadata() {
        Ok(m) => validate(&m, dir),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        _ => Err(ERROR.into()),
    }
}

fn read_store(path: &Path) -> Result<Map<String, Value>, String> {
    check(path, false)?;
    let mut options = std::fs::File::options();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    let file = match options.open(path) {
        Ok(file) => file,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Map::new()),
        Err(_) => return Err(ERROR.into()),
    };
    validate(&file.metadata().map_err(|_| ERROR)?, false)?;
    serde_json::from_reader(file.take(LIMIT)).map_err(|_| ERROR.into())
}

/// Keeps Windows' `\\?\` spelling of the project: secrets already saved are bound to it, and nobody reads it.
#[allow(clippy::disallowed_methods)]
fn binding(project: Option<&Path>, name: &str, url: &str, field: &str) -> Result<Value, String> {
    let path = project.map(std::fs::canonicalize).transpose().map_err(|_| AGAIN)?;
    Ok(json!([path, name, url, field]))
}

pub(super) fn seal(home: &Path, project: Option<&Path>, name: &str, entry: &mut Map<String, Value>) -> Result<(), String> {
    let Some(url) = entry.get("url").and_then(Value::as_str).map(str::to_owned) else {
        return Ok(());
    };
    let mut updates = Vec::new();
    if let Some(headers) = entry.get("headers").and_then(Value::as_object) {
        for (field, raw) in headers {
            if raw.as_str().is_some_and(|text| !mcp::is_reference(text)) {
                updates.push((format!("header:{field}"), raw.clone()));
            }
        }
    }
    if let Some(oauth) = entry.get("oauth")
        && let Some(secret) = oauth["clientSecret"].as_str().filter(|s| !mcp::is_reference(s))
    {
        updates.push((format!("oauth:{}", oauth["clientId"].as_str().ok_or(AGAIN)?), Value::from(secret)));
    }
    if updates.is_empty() {
        return Ok(());
    }
    if url.contains("${") {
        return Err("Use a fixed server URL before saving credentials.".into());
    }
    let dir = home.join(".agents");
    let path = dir.join("mcp-secrets.json");
    check(&dir, true)?;
    check(&files::lock_path(&path), false)?;
    files::locked(&path, || {
        check(&dir, true)?;
        let mut store = read_store(&path)?;
        let mut changed = false;
        for (field, raw) in updates {
            let bound = binding(project, name, &url, &field)?;
            if let Some(handle) = raw.as_str().filter(|s| s.starts_with("ade-secret:")) {
                if !handle.starts_with(KEY) || !store.get(handle).is_some_and(|row| row["binding"] == bound && row["value"].is_string()) {
                    return Err(AGAIN.into());
                }
                continue;
            }
            let mut bytes = [0u8; 16];
            SystemRandom::new().fill(&mut bytes).map_err(|_| ERROR)?;
            let handle = format!("{KEY}{}", bytes.iter().map(|b| format!("{b:02x}")).collect::<String>());
            store.insert(handle.clone(), json!({"binding":bound,"value":raw}));
            if let Some(header) = field.strip_prefix("header:") {
                entry.get_mut("headers").ok_or(AGAIN)?[header] = handle.into();
            } else {
                entry.get_mut("oauth").ok_or(AGAIN)?["clientSecret"] = handle.into();
            }
            changed = true;
        }
        if changed {
            let mut tmp = tempfile::NamedTempFile::new_in(&dir).map_err(|_| ERROR)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                tmp.as_file().set_permissions(std::fs::Permissions::from_mode(0o600)).map_err(|_| ERROR)?;
            }
            serde_json::to_writer(&mut tmp, &store).map_err(|_| ERROR)?;
            if tmp.as_file().metadata().map_err(|_| ERROR)?.len() > LIMIT {
                return Err("The MCP credential store exceeds 16 MiB. No changes were saved.".into());
            }
            tmp.flush().and_then(|_| tmp.as_file().sync_all()).map_err(|_| ERROR)?;
            tmp.persist(&path).map_err(|_| ERROR)?;
        }
        Ok(())
    })
}
#[test]
fn credential_storage_scope_and_permission_checks() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let mut entry = json!({"url":"https://example.invalid","oauth":{"clientId":"demo","clientSecret":"fixture-value"},"headers":{"Authorization":"fixture-value","X-Environment":"${MCP_TEST}"}});
    seal(home, None, "maps", entry.as_object_mut().unwrap()).unwrap();
    assert!(!entry.to_string().contains("fixture-value"));
    assert_eq!(entry["headers"]["X-Environment"], "${MCP_TEST}");
    assert_ne!(entry["headers"]["Authorization"], entry["oauth"]["clientSecret"]);
    let original = entry.clone();
    seal(home, None, "maps", entry.as_object_mut().unwrap()).unwrap();
    assert_eq!(original, entry);
    assert!(seal(home, Some(home), "maps", entry.as_object_mut().unwrap()).is_err());
    assert!(seal(home, None, "renamed", entry.as_object_mut().unwrap()).is_err());
    entry["headers"]["Authorization"] = json!("ade-secret:v1:unknown");
    assert!(seal(home, None, "maps", entry.as_object_mut().unwrap()).is_err());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let vault = home.join(".agents/mcp-secrets.json");
        assert_eq!(std::fs::metadata(&vault).unwrap().permissions().mode() & 0o777, 0o600);
        entry = original.clone();
        let dir = home.join(".agents");
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o777)).unwrap();
        assert!(seal(home, None, "maps", entry.as_object_mut().unwrap()).is_err());
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();
        let target = home.join("other");
        std::fs::rename(&vault, &target).unwrap();
        std::os::unix::fs::symlink(&target, &vault).unwrap();
        entry["headers"]["Authorization"] = json!("new");
        assert!(seal(home, None, "maps", entry.as_object_mut().unwrap()).is_err());
    }
}
