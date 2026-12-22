//! Read only an explicitly scoped reference. Do not resolve vault handles sent by an ACP client.
use serde_json::{Value, json};
use std::io::Read;
use std::path::Path;
const BAD: &str = "Re-enter the MCP credential for this server, address and project.";

// The ADE writer stores the OS path verbatim, including Windows device prefixes.
// This is an on-disk identity, never an argument to a shell or Git.
#[expect(clippy::disallowed_methods, reason = "match the ADE vault binding byte for byte")]
fn binding_scope(project: &Path) -> std::io::Result<std::path::PathBuf> {
    std::fs::canonicalize(project)
}

pub(super) fn read(home: &Path, project: Option<&Path>, name: &str, url: &str, field: &str, handle: &str) -> Result<String, String> {
    let key = handle.strip_prefix("ade-secret:v1:").ok_or(BAD)?;
    if key.len() != 32 || !key.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(BAD.into());
    }
    let dir = home.join(".agents");
    let path = dir.join("mcp-secrets.json");
    let directory = dir.symlink_metadata().map_err(|_| BAD)?;
    if !directory.is_dir() || !path.symlink_metadata().is_ok_and(|m| m.is_file()) {
        return Err(BAD.into());
    }
    let mut options = std::fs::File::options();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    let file = options.open(path).map_err(|_| BAD)?;
    const LIMIT: u64 = 16 * 1024 * 1024;
    let m = file.metadata().map_err(|_| BAD)?;
    if !m.is_file() || m.len() > LIMIT {
        return Err(BAD.into());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        // SAFETY: geteuid has no arguments or preconditions.
        let uid = unsafe { libc::geteuid() };
        if directory.uid() != uid || directory.mode() & 0o022 != 0 || m.uid() != uid || m.mode() & 0o077 != 0 || m.nlink() != 1 {
            return Err(BAD.into());
        }
    }
    let store: Value = serde_json::from_reader(file.take(LIMIT)).map_err(|_| BAD)?;
    let scope = project.map(binding_scope).transpose().map_err(|_| BAD)?;
    if store[handle]["binding"] != json!([scope, name, url, field]) {
        return Err(BAD.into());
    }
    store[handle]["value"].as_str().map(String::from).ok_or_else(|| BAD.into())
}

pub(super) fn resolve(mut launch: super::Launch, home: &Path, project: Option<&Path>, name: &str) -> Result<super::Launch, String> {
    if let super::Launch::Http { url, headers } = &mut launch {
        for (field, value) in headers {
            if value.starts_with("ade-secret:") {
                *value = read(home, project, name, url, &format!("header:{field}"), value)?;
            }
        }
    }
    Ok(launch)
}

#[test]
fn vault_keys_are_bound_to_the_project_name_url_and_field() {
    let home = std::env::temp_dir().join(format!("agent-mcp-vault-{}", std::process::id()));
    std::fs::create_dir(&home).unwrap();
    let dir = home.join(".agents");
    std::fs::create_dir(&dir).unwrap();
    let key = "ade-secret:v1:00000000000000000000000000000000";
    let path = dir.join("mcp-secrets.json");
    let url = "https://example.invalid/";
    let field = "header:Authorization";
    let scope = binding_scope(&home).unwrap();
    let data = json!({(key):{"binding":[scope,"maps",url,field],"value":"fixture"}});
    std::fs::write(&path, data.to_string()).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
    }
    let project = Some(home.as_path());
    assert_eq!(read(&home, project, "maps", url, field, key).unwrap(), "fixture");
    assert!(read(&home, None, "maps", url, field, key).is_err());
    assert!(read(&home, project, "other", url, field, key).is_err());
    assert!(read(&home, project, "maps", "https://other.invalid/", field, key).is_err());
    assert!(read(&home, project, "maps", url, "header:Other", key).is_err());
    assert!(read(&home, project, "maps", url, field, "ade-secret:v1:unknown").is_err());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o777)).unwrap();
        assert!(read(&home, project, "maps", url, field, key).is_err());
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();
        let other = dir.join("other");
        std::fs::rename(&path, &other).unwrap();
        std::os::unix::fs::symlink(&other, &path).unwrap();
        assert!(read(&home, project, "maps", url, field, key).is_err());
    }
    std::fs::remove_dir_all(&home).unwrap();
}
