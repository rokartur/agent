//! The remote folder belongs to the attached CLI. A remote path never goes
//! through Path::canonicalize, local editor mode or a local filesystem fallback.

use std::collections::HashSet;
use std::fmt::Write as _;
use std::sync::Mutex;

use ade_core::log::redact;
use ade_core::store::Store;
use serde_json::{Value, json};
use tauri::{AppHandle, Manager};

use super::{OpenTarget, RemoteRead, RemoteWorkspace};

const REPLY: &str = "The remote file response was incomplete or changed. Refresh the workspace and try again.";
const UNAVAILABLE: &str = "Remote file access is unavailable. Reconnect to the workspace and try again.";
const LIMIT: u64 = 256 << 10;
const LARGE: u64 = 1 << 20;
const MAX_ENTRIES: usize = 5000;
const WRITE: &str = "filesystem:write";
const READ_ONLY: &str = "Remote editing requires filesystem:write on the host.";

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct Workspace {
    pub(super) host: String,
    pub(super) cwd: String,
}

impl Workspace {
    pub(super) fn for_session(store: &Mutex<Store>, id: &str) -> Result<Option<Self>, String> {
        if id.is_empty() || id.contains(['/', '\\']) || matches!(id, "." | "..") {
            return Err("Invalid session id".into());
        }
        let meta = store.lock().unwrap().session(id).ok_or(UNAVAILABLE)?;
        let Some(host) = meta.remote_host() else { return Ok(None) };
        let cwd = meta.remote_cwd().ok_or(UNAVAILABLE)?;
        if !valid_root(cwd) || host.is_empty() || host.len() > 255 || host.contains(char::is_control) || redact(host) != host {
            return Err(UNAVAILABLE.into());
        }
        Ok(Some(Self { host: host.to_owned(), cwd: cwd.to_owned() }))
    }

    fn current(app: &AppHandle, id: &str) -> Result<Self, String> {
        Self::for_session(&app.state::<Mutex<Store>>(), id)?.ok_or_else(|| UNAVAILABLE.into())
    }

    async fn request(&self, app: &AppHandle, id: &str, request: Value) -> Result<Value, String> {
        let result = crate::ipc::remote_files(app, id, &self.cwd, request).await?;
        if Self::current(app, id)? != *self {
            return Err(UNAVAILABLE.into());
        }
        Ok(result)
    }

    pub(super) async fn list(&self, app: &AppHandle, id: &str) -> Result<RemoteWorkspace, String> {
        let reply = self.request(app, id, json!({"method":"workspace_files","operation":"list","cwd":self.cwd})).await?;
        listing(reply, &self.cwd)
    }
}

pub(super) async fn list(app: &AppHandle, id: &str) -> Result<RemoteWorkspace, String> {
    Workspace::current(app, id)?.list(app, id).await
}

pub(super) async fn read(app: &AppHandle, id: &str, path: &str, allow_large: bool) -> Result<RemoteRead, String> {
    let workspace = Workspace::current(app, id)?;
    if !valid_relative(path) {
        return Err("Select a file within this remote workspace.".into());
    }
    let reply = workspace.request(app, id, json!({"method":"workspace_files","operation":"read","cwd":workspace.cwd,"path":path,"allow_large":allow_large})).await?;
    document(reply, &workspace.cwd, path, allow_large)
}

fn valid_revision(revision: &str) -> bool {
    revision.len() == 64 && revision.bytes().all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
}

fn write_request(cwd: &str, path: &str, revision: &str, text: &str) -> Result<Value, String> {
    if !valid_relative(path) || !valid_revision(revision) {
        return Err("Reopen the remote file before saving.".into());
    }
    if text.len() as u64 > LARGE || text.contains('\0') || redact(text) != text {
        return Err("The remote edit could not be sent safely. Save plain text of at most 1 MiB without private credentials.".into());
    }
    Ok(json!({"method":"workspace_files","operation":"write","cwd":cwd,"path":path,"revision":revision,"text":text}))
}

fn receipt(reply: Value, cwd: &str, path: &str, bytes: usize) -> Result<String, String> {
    let file: RemoteRead = serde_json::from_value(reply).map_err(|_| REPLY)?;
    if file.cwd != cwd || file.path != path || file.large || file.text.is_some() || file.size != bytes as u64 {
        return Err(REPLY.into());
    }
    if !file.permissions.iter().any(|permission| permission == WRITE) {
        return Err(READ_ONLY.into());
    }
    file.revision.filter(|revision| valid_revision(revision)).ok_or_else(|| REPLY.into())
}

pub(super) async fn write(app: &AppHandle, id: &str, path: &str, revision: &str, text: &str) -> Result<String, String> {
    let workspace = Workspace::current(app, id)?;
    let request = write_request(&workspace.cwd, path, revision, text)?;
    let reply = workspace.request(app, id, request).await?;
    receipt(reply, &workspace.cwd, path, text.len())
}

fn valid_root(path: &str) -> bool {
    let valid_drive = path.as_bytes().first().is_some_and(u8::is_ascii_alphabetic) && matches!(path.as_bytes().get(1..3), Some(b":/" | b":\\"));
    !path.is_empty()
        && path.len() <= 4096
        && !path.contains(char::is_control)
        && !path.contains('"')
        && redact(path) == path
        && ((path.starts_with('/') && !path.starts_with("//") && !path.contains('\\')) || valid_drive)
        && !path.split(['/', '\\']).any(|s| matches!(s, "." | ".."))
}

fn valid_relative(path: &str) -> bool {
    !path.is_empty()
        && path.len() <= 4096
        && !path.contains(['\\', '"', ':'])
        && !path.contains(char::is_control)
        && path.split('/').all(|part| !matches!(part, "" | "." | ".."))
        && redact(path) == path
}

fn status(code: &str) -> Option<&'static str> {
    match code {
        "??" => Some("U"),
        "DD" | "AU" | "UD" | "UA" | "DU" | "AA" | "UU" => Some("!"),
        _ if code.len() != 2 || !code.bytes().all(|c| b" MADRCT".contains(&c)) => None,
        _ if code.contains('D') => Some("D"),
        _ if code.contains('A') => Some("A"),
        "  " => None,
        _ => Some("M"),
    }
}

fn listing(reply: Value, cwd: &str) -> Result<RemoteWorkspace, String> {
    let mut list: RemoteWorkspace = serde_json::from_value(reply).map_err(|_| REPLY)?;
    list.permissions.retain(|permission| permission == WRITE);
    list.permissions.dedup();
    if list.cwd != cwd || list.paths.len() > MAX_ENTRIES || list.changes.len() > MAX_ENTRIES {
        return Err(REPLY.into());
    }
    let mut seen = HashSet::with_capacity(list.paths.len());
    for name in &list.paths {
        if !valid_relative(name) || !seen.insert(name) {
            return Err(REPLY.into());
        }
    }
    list.changes.retain(|name, code| {
        let Some(letter) = status(code) else { return false };
        *code = letter.to_string();
        seen.contains(name)
    });
    Ok(list)
}

fn document(reply: Value, cwd: &str, path: &str, allow_large: bool) -> Result<RemoteRead, String> {
    let mut file: RemoteRead = serde_json::from_value(reply).map_err(|_| REPLY)?;
    if file.cwd != cwd || file.path != path || file.size > LARGE {
        return Err(REPLY.into());
    }
    file.permissions.retain(|permission| permission == WRITE);
    file.permissions.dedup();
    if file.large || file.permissions.is_empty() || file.revision.as_deref().is_none_or(|revision| !valid_revision(revision)) {
        file.permissions.clear();
        file.revision = None;
    }
    if file.large {
        if allow_large || file.size <= LIMIT || file.text.is_some() {
            return Err(REPLY.into());
        }
        return Ok(file);
    }
    let text = file.text.as_ref().ok_or(REPLY)?;
    if file.size != text.len() as u64 || (!allow_large && file.size > LIMIT) || text.contains('\0') || redact(text) != *text {
        return Err("The remote file could not be displayed safely. Open it in your editor on the host.".into());
    }
    Ok(file)
}

// The URI schemes and JetBrains product codes mirror T3 Code Nightly 6517,
// packages/contracts/src/editor.ts (MIT, public/licenses/t3-code-MIT.txt).
fn component(value: &str, form: bool) -> String {
    let mut encoded = String::new();
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._*".contains(&byte) || (!form && b"!~'()".contains(&byte)) {
            encoded.push(char::from(byte));
        } else if form && byte == b' ' {
            encoded.push('+');
        } else {
            let _ = write!(encoded, "%{byte:02X}");
        }
    }
    encoded
}

fn jetbrains(id: &str) -> Option<&'static str> {
    Some(match id {
        "idea" => "IU",
        "aqua" => "QA",
        "clion" => "CL",
        "datagrip" => "DB",
        "dataspell" => "DS",
        "goland" => "GO",
        "phpstorm" => "PS",
        "pycharm" => "PY",
        "rider" => "RD",
        "rubymine" => "RM",
        "rustrover" => "RR",
        "webstorm" => "WS",
        _ => return None,
    })
}

pub(super) fn editor_url(workspace: &Workspace, ssh: &str, target: &OpenTarget, is_file: bool) -> Result<String, String> {
    let id = target.editor.as_str();
    if target.reveal || (!target.path.is_empty() && !valid_relative(&target.path)) || !valid_root(&workspace.cwd) {
        return Err("unsupported-target: Choose a file in this remote workspace.".into());
    }
    let (user, host) = match ssh.rsplit_once('@') {
        Some((user, host)) => (Some(user), host),
        None => (None, ssh),
    };
    if host.is_empty() || host.starts_with('-') || user.is_some_and(|user| user.is_empty() || user.contains('@')) {
        return Err("unsupported-target: Choose a valid SSH destination in Environments.".into());
    }
    let mut path = workspace.cwd.replace('\\', "/");
    if !target.path.is_empty() {
        if !path.ends_with('/') {
            path.push('/')
        }
        path.push_str(&target.path);
    }
    if let Some(code) = jetbrains(id) {
        let username = user.map(|name| format!("&u={}", component(name, true))).unwrap_or_default();
        return Ok(format!("jetbrains://gateway/ssh/environment?h={}&launchIde=true&ideHint={code}&projectHint={}{username}", component(host, true), component(&path, true)));
    }
    let rooted = if path.starts_with('/') { path } else { format!("/{path}") };
    let encode_path = |s: &str| s.split('/').map(|s| component(s, false)).collect::<Vec<_>>().join("/");
    if id == "zed" {
        let prefix = user.map(|name| format!("{}@", component(name, false))).unwrap_or_default();
        let path = if rooted.starts_with("/C:/") || rooted.starts_with("/c:/") { &rooted[3..] } else { &rooted };
        return Ok(format!("zed://ssh/{prefix}{}{}", component(host, false), encode_path(path)));
    }
    if !matches!(id, "vscode" | "vscode-insiders" | "vscodium" | "cursor") {
        return Err("unsupported-editor: Choose an editor that supports remote workspaces.".into());
    }
    let endpoint = if ssh.contains('+') {
        let mut destination = json!({"hostName":host});
        if let Some(name) = user {
            destination["user"] = json!(name)
        }
        let mut encoded = String::new();
        for byte in destination.to_string().bytes() {
            let _ = write!(encoded, "{byte:02x}");
        }
        encoded
    } else {
        component(ssh, false)
    };
    let suffix = if is_file { format!(":{}:{}", target.line.unwrap_or(1).max(1), target.column.unwrap_or(1).max(1)) } else { "?windowId=_blank".into() };
    Ok(format!("{id}://vscode-remote/ssh-remote+{endpoint}{}{suffix}", encode_path(&rooted)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn editor_links_use_only_supported_schemes_with_encoded_remote_paths() {
        let folder = Workspace { host: "sol".into(), cwd: "/tmp".into() };
        let link =
            |editor: &str, path: &str| editor_url(&folder, "admin-user@sol", &OpenTarget { editor: editor.into(), path: path.into(), line: None, column: None, reveal: false }, !path.is_empty());
        assert_eq!(link("vscode", "my file.md").unwrap(), "vscode://vscode-remote/ssh-remote+admin-user%40sol/tmp/my%20file.md:1:1");
        assert_eq!(link("cursor", "").unwrap(), "cursor://vscode-remote/ssh-remote+admin-user%40sol/tmp?windowId=_blank");
        assert_eq!(link("zed", "a?b#λ").unwrap(), "zed://ssh/admin-user@sol/tmp/a%3Fb%23%CE%BB");
        assert_eq!(link("pycharm", "my file.md").unwrap(), "jetbrains://gateway/ssh/environment?h=sol&launchIde=true&ideHint=PY&projectHint=%2Ftmp%2Fmy+file.md&u=admin-user");
        assert!(link("file-manager", "").is_err());
        assert!(link("vscode", "../other").is_err());
        assert!(link("idea", "bad\nname").is_err());
        assert_eq!(super::super::editors::EDITORS.iter().filter(|editor| link(editor.id, "").is_ok()).count(), 17);
        let win = Workspace { host: "sol".into(), cwd: "C:\\work\\project".into() };
        let target = OpenTarget { editor: "zed".into(), path: "a.js".into(), line: Some(2), column: Some(7), reveal: false };
        assert_eq!(editor_url(&win, "sol", &target, true).unwrap(), "zed://ssh/sol/work/project/a.js");
        let target = OpenTarget { editor: "vscode-insiders".into(), ..target };
        assert_eq!(editor_url(&win, "sol", &target, true).unwrap(), "vscode-insiders://vscode-remote/ssh-remote+sol/C%3A/work/project/a.js:2:7");
        let plus = editor_url(&folder, "ops+test@sol", &target, true).unwrap();
        assert!(plus.starts_with("vscode-insiders://vscode-remote/ssh-remote+7b22"));
        assert!(!plus.contains("ops+test"));
    }
    #[test]
    fn only_a_current_bounded_remote_listing_is_accepted() {
        let src = json!({"cwd":"/srv","paths":["file","sub/new","added","conflict"],"changes":{"file":" M","added":"A ","conflict":"UU","sub/new":"??","other":" M"},"truncated":true});
        let list = listing(src.clone(), "/srv").unwrap();
        assert_eq!(json!(list.changes), json!({"file":"M","added":"A","conflict":"!","sub/new":"U"}));
        assert!(list.truncated);
        assert!(listing(src, "/other").is_err());
        for path in ["../outside", "/private", "a/..", "dir\\host", "c:/dir", "x\ny", "a//b"] {
            assert!(listing(json!({"cwd":"/srv","paths":[path]}), "/srv").is_err());
        }
        assert!(listing(json!({"cwd":"/srv","paths":["a","a"]}), "/srv").is_err());
    }
    #[test]
    fn a_remote_write_needs_a_scoped_grant_and_an_acknowledged_revision() {
        let first = "a".repeat(64);
        let second = "b".repeat(64);
        let body = json!({"cwd":"/srv","path":"a","text":"łódź","size":7,"revision":first});
        let read = |reply| document(reply, "/srv", "a", false).unwrap();
        assert!(read(body.clone()).revision.is_none());
        let mut granted = body;
        granted["permissions"] = json!(["filesystem:write", "future"]);
        let editable = read(granted.clone());
        assert_eq!(editable.revision.as_deref(), Some(first.as_str()));
        assert_eq!(editable.permissions, [WRITE]);
        granted["revision"] = json!("invalid revision");
        assert!(read(granted).permissions.is_empty());
        let request = write_request("/srv", "a", &first, "łódź").unwrap();
        assert_eq!(request["revision"], first);
        assert_eq!(request["operation"], "write");
        assert!(write_request("/srv", "../a", &first, "x").is_err());
        for version in ["", "v1", &"G".repeat(64), &"e".repeat(63), &"c".repeat(65)] {
            assert!(write_request("/srv", "a", version, "x").is_err());
        }
        assert!(write_request("/srv", "a", &first, "\0").is_err());
        assert!(write_request("/srv", "a", &first, &"x".repeat(LARGE as usize + 1)).is_err());
        let saved = json!({"cwd":"/srv","path":"a","size":7,"revision":second,"permissions":[WRITE]});
        assert_eq!(receipt(saved.clone(), "/srv", "a", 7).unwrap(), second);
        assert!(receipt(saved.clone(), "/other", "a", 7).is_err());
        assert!(receipt(saved.clone(), "/srv", "b", 7).is_err());
        assert!(receipt(saved.clone(), "/srv", "a", 4).is_err());
        let mut unconfirmed = saved;
        unconfirmed["permissions"] = json!([]);
        assert_eq!(receipt(unconfirmed, "/srv", "a", 7).unwrap_err(), READ_ONLY);
    }

    #[test]
    fn reads_are_scoped_to_the_expected_folder_path_and_requested_size() {
        let read = |reply, allow| document(reply, "/srv", "a", allow);
        let sample = json!({"cwd":"/srv","path":"a","text":"łódź","size":7});
        assert!(read(sample.clone(), false).is_ok());
        let mut wrong = sample.clone();
        wrong["path"] = json!("b");
        assert!(read(wrong, false).is_err());
        let mut wrong = sample;
        wrong["size"] = json!(4);
        assert!(read(wrong, false).is_err());
        let notice = json!({"cwd":"/srv","path":"a","size":LIMIT+1,"large":true});
        assert!(read(notice.clone(), false).unwrap().text.is_none());
        assert!(read(notice, true).is_err());
        let text = "a".repeat(LIMIT as usize + 1);
        let file = json!({"cwd":"/srv","path":"a","size":LIMIT+1,"text":text});
        assert!(read(file.clone(), false).is_err());
        assert!(read(file, true).is_ok());
        assert!(read(json!({"cwd":"/srv","path":"a","size":1,"text":"\0"}), true).is_err());
    }
}
