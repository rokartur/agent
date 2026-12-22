//! Manual edits from the owner's desktop session (ADR 0002 and 0006).
//! Negotiation is not consent. The local command below is the only writer of
//! the grant. It has no --on form, session-control equivalent or grant RPC.

use super::*;
use crate::tui::wire;
use std::io::{BufRead, BufReader, Write};

mod staged;

const FORBIDDEN: &str = "Remote editing requires filesystem:write on the host.";
const CHANGED: &str = "The file changed on the host. Reload it before saving.";
const NOT_EDITABLE: &str = "Choose a writable, non-sensitive text file in the trusted project. Check the host's Edit and Write permissions.";
const FAILED_SAVE: &str = "Unable to save on the host. Check the project and its permissions before trying again.";
const WRONG_TARGET: &str = "Select the exact running session and server on this host. Run the grant command from its trusted project directory.";
const UPDATE: &str = "This server cannot grant workspace writes. Update the CLI on the host and restart the session.";

fn marker(home: &Path, pid: u32) -> PathBuf {
    crate::serve::socket(home, pid).with_extension("workspace-write")
}

fn safe_project(home: &Path, cwd: &Path) -> bool {
    if !cwd.is_absolute() || cwd.parent().is_none() || cwd == home || home.starts_with(cwd) {
        return false;
    }
    if cwd.starts_with(home.join(".agents")) && !cwd.starts_with(home.join(".agents/app/worktrees")) {
        return false;
    }
    if [".ssh", ".config", ".gnupg", ".aws", ".local", "Library", "AppData"].iter().any(|name| cwd.starts_with(home.join(name))) {
        return false;
    }
    #[cfg(unix)]
    if ["/usr", "/bin", "/etc", "/sbin", "/private/etc", "/System", "/Library", "/dev", "/proc", "/sys"].iter().any(|name| cwd.starts_with(name)) {
        return false;
    }
    #[cfg(windows)]
    if ["SystemRoot", "ProgramFiles", "ProgramData"].iter().filter_map(std::env::var_os).any(|root| cwd.starts_with(root)) {
        return false;
    }
    true
}

fn read_record(path: &Path) -> Option<(File, Value)> {
    if !regular(path) {
        return None;
    }
    let mut options = File::options();
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    let file = options.read(true).open(path).ok()?;
    let info = file.metadata().ok()?;
    if !info.is_file() || info.len() > 16 * 1024 {
        return None;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        // SAFETY: geteuid has no preconditions and cannot fail.
        if info.uid() != unsafe { libc::geteuid() } || info.mode() & 0o077 != 0 || info.nlink() != 1 {
            return None;
        }
    }
    let record = serde_json::from_reader((&file).take(16 * 1024)).ok()?;
    Some((file, record))
}

/// One permission per *session*, never per Tailscale device. Read only the
/// server and session lines of the existing connection. The workspace id
/// rotates on every restart, session switch or working directory change.
pub(crate) fn workspace_access(home: &Path, id: &str, pid: u32, grant: bool) -> Result<(), String> {
    let path = marker(home, pid);
    if !grant {
        let (file, record) = read_record(&path).ok_or(WRONG_TARGET)?;
        if record["session"] != id || record["pid"] != pid {
            return Err(WRONG_TARGET.into());
        }
        // Wait only for an in-progress atomic commit, never for a network read.
        file.try_lock().map_err(|_| "A save is finishing on the host. Retry revoke.")?;
        fs::remove_file(path).map_err(|_| "Could not revoke filesystem:write. Close the session to end access.")?;
        println!("Revoked filesystem:write for the entire session {id} on server {pid}.");
        return Ok(());
    }
    let cwd = std::env::current_dir().and_then(crate::process::canonicalize).map_err(|_| WRONG_TARGET)?;
    let home = crate::process::canonicalize(home).map_err(|_| WRONG_TARGET)?;
    if !safe_project(&home, &cwd) || !crate::serve::live(&home).iter().any(|peer| peer.session == id && peer.pid == pid && !peer.private && Path::new(&peer.cwd) == cwd) {
        return Err(WRONG_TARGET.into());
    }
    let mut socket = crate::serve::connect(&home, pid).map_err(|_| WRONG_TARGET)?;
    let timeout = Some(Duration::from_secs(3));
    socket.set_write_timeout(timeout).and_then(|_| socket.set_read_timeout(timeout)).map_err(|_| WRONG_TARGET)?;
    let hello = json!({"protocol":wire::PROTOCOL,"version":env!("CARGO_PKG_VERSION"),"capabilities":[wire::EVENTS,wire::SESSION_CONTROLS,wire::WORKSPACE_FILES,wire::WORKSPACE_WRITE]});
    writeln!(socket, "{hello}").map_err(|_| WRONG_TARGET)?;
    let mut lines = BufReader::new(socket.take(16 * 1024)).lines();
    let mut next = || lines.next()?.ok().and_then(|line| serde_json::from_str::<Value>(&line).ok());
    let first = next().ok_or(UPDATE)?;
    if first["server"] != pid || !wire::offers(&first, wire::WORKSPACE_WRITE) {
        return Err(UPDATE.into());
    }
    let session = next().ok_or(WRONG_TARGET)?;
    if session["session"] != id || session["cwd"] != json!(cwd) || session["private"] == true {
        return Err(WRONG_TARGET.into());
    }
    let scope = session["workspaceScope"].as_str().filter(|s| s.len() == 32 && s.bytes().all(|c| c.is_ascii_hexdigit())).ok_or(WRONG_TARGET)?;
    let record = json!({"pid":pid,"session":id,"cwd":cwd,"root":staged::root(&cwd).ok_or(WRONG_TARGET)?,"scope":scope,"nonce":crate::api::oauth::random_hex(16)});
    let temp = path.with_extension(format!("access-{}", crate::api::oauth::random_hex(12)));
    let mut file = crate::process::private_file().write(true).create_new(true).open(&temp).map_err(|_| FAILED_SAVE)?;
    let result = writeln!(file, "{record}").and_then(|_| file.sync_all());
    drop(file);
    if result.and_then(|_| crate::process::replace_with(&path, &temp)).is_err() {
        let _ = fs::remove_file(temp);
        return Err("Cannot save the host's workspace decision.".into());
    }
    println!("Granted filesystem:write to the entire session {id} in this project on server {pid}. All eligible windows of this session may edit files until the project, session or process changes.");
    println!("To revoke on this host: agent connect --workspace-write revoke --session {id} --server {pid}");
    Ok(())
}

pub(super) fn eligible(cwd: &Path, name: &str, rules: &[&Settings]) -> bool {
    if !safe_name(name)
        || name.split('/').any(|part| {
            part.starts_with('.')
                || matches!(
                    part.to_ascii_lowercase().as_str(),
                    "agents.md"
                        | "claude.md"
                        | "gemini.md"
                        | "credentials"
                        | "authorized_keys"
                        | "known_hosts"
                        | "id_rsa.pub"
                        | "secrets.json"
                        | "secrets.yaml"
                        | "secrets.yml"
                        | "secrets.toml"
                        | "keychain"
                        | "ssh_config"
                )
        })
    {
        return false;
    }
    rules.iter().all(|settings| ["Read", "Write", "Edit"].iter().all(|tool| tool_allowed(settings, cwd, name, tool)))
}

#[derive(PartialEq)]
pub(super) struct Grant {
    client: u64,
    nonce: String,
    root: String,
}

impl Grant {
    fn revision_for(&self, name: &str, stamp: &str, digest: &str) -> String {
        let hash = crate::process::hash(&json!([self.client, self.nonce, self.root, name, stamp, digest]).to_string());
        hash.trim_start_matches("sha256:").to_owned()
    }
    pub(super) fn revision(&self, cwd: &Path, name: &str, text: &str) -> Option<String> {
        let file = open(cwd, name)?;
        let stamp = staged::stamp(&file)?;
        Some(self.revision_for(name, &stamp, &crate::process::hash(text)))
    }
}

impl App {
    pub(in crate::tui) fn refresh_workspace_scope(&mut self) {
        if self.session_path.is_none()
            || self.stream.read_only().is_some()
            || self.stream.thread_limit().is_some()
            || !self.settings.trusts(&self.cwd)
            || *self.plan.lock().unwrap() != Plan::Off
            || !safe_project(&self.home, &self.cwd)
        {
            self.stream.workspace_scope = None;
        } else if self.stream.workspace_scope.is_none() {
            self.stream.workspace_scope = Some(crate::api::oauth::random_hex(16));
        }
    }

    fn current_grant(&self, client: u64) -> Option<(File, Grant)> {
        let scope = self.stream.workspace_scope.as_ref()?;
        if self.session_path.is_none()
            || !self.stream.watcher(client)?.workspace_write
            || self.stream.mode_limit(client).is_some()
            || self.stream.read_only().is_some()
            || *self.plan.lock().unwrap() != Plan::Off
            || !self.settings.trusts(&self.cwd)
        {
            return None;
        }
        let pid = std::process::id();
        let (file, record) = read_record(&marker(&self.home, pid))?;
        let root = staged::root(&self.cwd)?;
        if record["pid"] != pid || record["session"] != self.session_id || record["scope"] != *scope || record["cwd"] != json!(self.cwd) || record["root"] != root {
            return None;
        }
        let nonce = record["nonce"].as_str().filter(|s| s.len() == 32 && s.bytes().all(|c| c.is_ascii_hexdigit()))?.to_owned();
        Some((file, Grant { client, nonce, root }))
    }

    pub(super) fn workspace_grant(&self, client: u64) -> Option<Grant> {
        self.current_grant(client).map(|(_, grant)| grant)
    }

    pub(super) fn prepare_workspace_write(&self, client: u64, control: &Value) -> Result<Action, String> {
        let access = self.workspace_grant(client).ok_or(FORBIDDEN)?;
        if control.as_object().is_none_or(|fields| fields.keys().any(|key| !matches!(key.as_str(), "method" | "operation" | "cwd" | "path" | "text" | "revision" | "id"))) {
            return Err(NOT_EDITABLE.into());
        }
        let name = control["path"].as_str().filter(|name| eligible(&self.cwd, name, &[&self.settings])).ok_or(NOT_EDITABLE)?.to_owned();
        let revision = control["revision"].as_str().filter(|s| s.len() == 64 && s.bytes().all(|c| c.is_ascii_hexdigit())).ok_or(CHANGED)?.to_owned();
        let text = control["text"].as_str().filter(|text| text.len() <= MAX_BYTES as usize && !privacy::sensitive(text)).ok_or(NOT_EDITABLE)?.to_owned();
        let (home, cwd, settings, trust) = (self.home.clone(), self.cwd.clone(), self.settings.clone(), self.trust_for_run.clone());
        Ok(Action::Save(Box::new(move || {
            let fresh = current_settings(&home, &cwd, trust.as_deref())?;
            if !eligible(&cwd, &name, &[&settings, &fresh]) || !(Folder { cwd: &cwd, settings: [&settings, &fresh] }).entries()?.paths.contains(&name) {
                return Err(NOT_EDITABLE.into());
            }
            let current = preview(&cwd, &name, true)?;
            let previous = current["text"].as_str().ok_or(NOT_EDITABLE)?;
            let stamp = staged::stamp(&open(&cwd, &name).ok_or(CHANGED)?).ok_or(NOT_EDITABLE)?;
            if access.revision_for(&name, &stamp, &crate::process::hash(previous)) != revision {
                return Err(CHANGED.into());
            }
            let target = staged::Stage::new(&cwd, &name, &stamp, text.as_bytes())?;
            Ok(Box::new(PreparedWrite { access, cwd, name, target, digest: crate::process::hash(&text), size: text.len() }))
        })))
    }
}

fn current_settings(home: &Path, cwd: &Path, trust: Option<&Path>) -> Result<Settings, String> {
    let trust = trust == Some(&crate::agent::prompt::trust_root(cwd));
    let fresh = settings::load_in(home, cwd, trust).map_err(|_| UNTRUSTED)?;
    if !trust && !fresh.trusts(cwd) {
        return Err(UNTRUSTED.into());
    }
    Ok(fresh)
}

pub(in crate::tui) struct PreparedWrite {
    access: Grant,
    cwd: PathBuf,
    name: String,
    target: staged::Stage,
    digest: String,
    size: usize,
}

impl PreparedWrite {
    /// This last check and rename share the session's event loop. Changes to
    /// the attached client, session, mode or directory cannot interleave.
    pub(in crate::tui) fn commit(mut self, app: &App, client: u64) -> Result<Value, String> {
        app.check_file_request(client, self.cwd.to_str())?;
        let (lease, access) = app.current_grant(client).ok_or(FORBIDDEN)?;
        lease.try_lock_shared().map_err(|_| FORBIDDEN)?;
        if access != self.access || app.workspace_grant(client).as_ref() != Some(&self.access) {
            return Err(FORBIDDEN.into());
        }
        let fresh = current_settings(&app.home, &self.cwd, app.trust_for_run.as_deref())?;
        if !eligible(&self.cwd, &self.name, &[&app.settings, &fresh]) {
            return Err(NOT_EDITABLE.into());
        }
        let stamp = self.target.replace(&self.cwd, &self.name)?;
        let revision = self.access.revision_for(&self.name, &stamp, &self.digest);
        Ok(json!({"workspace_files":{"cwd":self.cwd,"path":self.name,"size":self.size,"revision":revision,"permissions":["filesystem:write"]}}))
    }
}
