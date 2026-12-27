//! A custom frontend, as T3 Code's `View → Use Custom Frontend…`: a build folder with `index.html` or a running
//! development server, chosen by the user, saved once they trust it and loaded at each start.
//!
//! T3 Code loads it in the main window with its full bridge. Agent does not: `SECURITY.md` counts a web page that
//! makes the agent act outside its permission mode as a vulnerability, so the frontend runs in a sandboxed frame of
//! the bundled window, from a loopback address of its own. Tauri treats that address as remote and no capability names
//! it, so the frame can call no command; it can only draw.
//!
//! A development server proves which checkout it is, as in T3 Code: it signs a challenge and then every response
//! (`ade/web/src/desktop-frontend-vite.ts`). T3 Code signs with ML-DSA-44; this app has `ring`, so Ed25519.

use std::net::Shutdown;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, UNIX_EPOCH};

use base64::Engine as _;
use ring::rand::SecureRandom as _;
use ring::signature::{ED25519, UnparsedPublicKey};
use serde::{Deserialize, Serialize};
use serde_json::json;

use super::hosts;
use super::http::{self, Authority, Request, Response};

/// Carries the challenge to the server and its instance id back.
pub const CHALLENGE_HEADER: &str = "x-agent-desktop-frontend";
pub const KEY_HEADER: &str = "x-agent-frontend-key";
pub const PROOF_HEADER: &str = "x-agent-frontend-proof";
/// The server holds this request open; when it ends, the server is gone.
pub const WATCH_PATH: &str = "/@agent/desktop-frontend";
const PROOF_VERSION: &str = "agent-frontend-v1";
/// The server writes to the watch connection this often; three missed beats mean it is gone.
const HEARTBEAT: Duration = Duration::from_secs(15);
/// A signed response is held whole before it is served, so it has a size limit.
const MAX_BYTES: usize = 64 * 1024 * 1024;
const OPEN_TIMEOUT: Duration = Duration::from_secs(3);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
/// How often a build folder's `index.html` is looked at, and how long it must stay the same to count as built.
const FOLDER_POLL: Duration = Duration::from_millis(300);
const RECONNECT: Duration = Duration::from_secs(1);
/// The DER that precedes the 32 key bytes in an Ed25519 SubjectPublicKeyInfo.
const SPKI_ED25519: [u8; 12] = [0x30, 0x2a, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x03, 0x21, 0x00];

pub const SERVER_HINT: &str = "Enter the root URL of a running Agent development server on this device, your LAN or your tailnet.";
pub const HTTPS_HINT: &str = "Agent loads a development server over http:// only. Enter its http:// address on this device, your LAN or your tailnet.";
pub const FOLDER_HINT: &str = "Enter the full path to a build folder containing index.html.";
pub const NOT_SAVED: &str = "Could not save the frontend preference";

/// What the user chose and trusted, as saved.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Selection {
    /// A build folder, as its real path.
    Directory { directory: String },
    /// A development server's origin and the public key it proved it holds.
    Server { server: String, public_key: String },
}

impl Selection {
    /// The folder or the origin, as the menu and the picker show it.
    pub fn label(&self) -> &str {
        match self {
            Selection::Directory { directory } => directory,
            Selection::Server { server, .. } => server,
        }
    }
}

/// A source that opened, for the user to approve.
#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct Candidate {
    pub selection: Selection,
    /// Set when the user must compare the server's identity before it is used: a server on another device that is
    /// new, or the saved server answering with another key.
    pub trust: Option<Trust>,
}

#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct Trust {
    /// The saved server now answers with another key.
    pub changed: bool,
    pub server: String,
    /// Neither this device nor a tailnet: others on the network can read the traffic.
    pub plain_http: bool,
    /// The key's fingerprint, as the server prints it in its terminal.
    pub fingerprint: String,
}

/// What the window shows about the custom frontend.
#[derive(Clone, Debug, Default, PartialEq, Serialize, specta::Type)]
pub struct FrontendState {
    pub saved: Option<Selection>,
    /// The loopback address the frame loads while the saved frontend is in use; None while the bundled one is.
    pub url: Option<String>,
    /// Goes up each time the frame must load again: a rebuilt folder, a server that came back, a retry.
    pub generation: u32,
    /// The frontend's page did not load: its server stopped or its folder has no `index.html` now.
    pub unavailable: bool,
    /// The trusted server's fingerprint.
    pub fingerprint: Option<String>,
}

enum Source {
    Directory { root: PathBuf },
    Server { authority: Authority, instance: String, key: Vec<u8> },
}

/// A source that answered. Its watch connection ends when a server goes away; a folder is polled instead.
struct Opened {
    source: Source,
    selection: Selection,
    watch: Watch,
}

enum Watch {
    Folder { root: PathBuf, loaded: String },
    Server { stream: http::Stream },
}

struct Active {
    source: Arc<Source>,
    /// Closing it wakes the thread that waits on a server's watch connection.
    closer: Option<std::net::TcpStream>,
}

#[derive(Default)]
struct State {
    saved: Option<Selection>,
    current: Option<Active>,
    /// Which watcher is the current one; an older one stops when it sees another number.
    epoch: u64,
    generation: u32,
    unavailable: bool,
    server: Option<http::Server>,
}

type Save = dyn Fn(Option<&Selection>) -> Result<(), String> + Send + Sync;
type Changed = dyn Fn(&FrontendState) + Send + Sync;

struct Inner {
    state: Mutex<State>,
    /// One switch at a time: a start, a choice and a restore never interleave.
    switches: Mutex<()>,
    save: Box<Save>,
    changed: Box<Changed>,
}

#[derive(Clone)]
pub struct Frontend(Arc<Inner>);

impl Frontend {
    /// `save` writes the choice where the next launch reads it; `changed` hears each new state.
    pub fn new(saved: Option<Selection>, save: Box<Save>, changed: Box<Changed>) -> Frontend {
        Frontend(Arc::new(Inner { state: Mutex::new(State { saved, ..State::default() }), switches: Mutex::default(), save, changed }))
    }

    pub fn state(&self) -> FrontendState {
        self.0.snapshot(&self.0.state.lock().unwrap())
    }

    /// Opens the saved frontend if it still answers as approved. A stopped server or a missing build leaves the
    /// bundled frontend in the window and the choice saved.
    pub fn start(&self) {
        let _switch = self.0.switches.lock().unwrap();
        let Some(saved) = self.0.state.lock().unwrap().saved.clone() else { return };
        // A saved folder must still resolve to the path the user approved; a saved server must still hold its key.
        if let Ok(opened) = open(&saved)
            && opened.selection == saved
        {
            let _ = self.0.activate(opened);
        }
    }

    /// Validates what the user typed and opens it once, without using it yet.
    pub fn check(&self, input: &str, home: &Path) -> Result<Candidate, String> {
        let value = input.trim();
        let lower = value.to_ascii_lowercase();
        if lower.starts_with("http://") || lower.starts_with("https://") {
            let opened = open_server(value, None)?;
            let saved = self.0.state.lock().unwrap().saved.clone();
            return Ok(Candidate { trust: trust(&opened.selection, saved.as_ref()), selection: opened.selection });
        }
        let directory = match value.strip_prefix("~/").or_else(|| value.strip_prefix("~\\")) {
            Some(rest) => home.join(rest),
            None => PathBuf::from(value),
        };
        let opened = open_directory(&directory).ok_or(FOLDER_HINT)?;
        Ok(Candidate { selection: opened.selection, trust: None })
    }

    /// Saves and uses a selection the user approved. It opens again here, with the approved key or path, so what
    /// loads is what was approved.
    pub fn choose(&self, selection: &Selection) -> Result<FrontendState, String> {
        let _switch = self.0.switches.lock().unwrap();
        let opened = open(selection)?;
        if opened.selection != *selection {
            return Err(FOLDER_HINT.into());
        }
        (self.0.save)(Some(selection)).map_err(|_| NOT_SAVED.to_string())?;
        self.0.state.lock().unwrap().saved = Some(selection.clone());
        self.0.activate(opened)?;
        Ok(self.state())
    }

    /// Back to the bundled frontend. The window goes back first, so this works even when the choice cannot be
    /// removed from disk; then the error says so.
    pub fn restore(&self) -> Result<FrontendState, String> {
        let _switch = self.0.switches.lock().unwrap();
        {
            let mut state = self.0.state.lock().unwrap();
            state.epoch += 1;
            if let Some(active) = state.current.take() {
                active.close();
                state.generation += 1;
            }
            state.unavailable = false;
        }
        let saved = (self.0.save)(None);
        if saved.is_ok() {
            self.0.state.lock().unwrap().saved = None;
        }
        self.0.notify();
        saved.map(|_| self.state()).map_err(|_| NOT_SAVED.to_string())
    }

    /// Loads the frame again; when the saved frontend is not in use, tries to open it.
    pub fn retry(&self) -> FrontendState {
        let active = {
            let mut state = self.0.state.lock().unwrap();
            if state.current.is_some() {
                state.generation += 1;
                state.unavailable = false;
            }
            state.current.is_some()
        };
        if active {
            self.0.notify()
        } else {
            self.start()
        }
        self.state()
    }

    /// Ends the watcher and the loopback server.
    pub fn stop(&self) {
        let mut state = self.0.state.lock().unwrap();
        state.epoch += 1;
        if let Some(active) = state.current.take() {
            active.close();
        }
        state.server = None;
    }
}

impl Active {
    fn close(&self) {
        if let Some(closer) = &self.closer {
            let _ = closer.shutdown(Shutdown::Both);
        }
    }
}

impl Inner {
    fn snapshot(&self, state: &State) -> FrontendState {
        let active = state.current.is_some();
        FrontendState {
            saved: state.saved.clone(),
            url: state.server.as_ref().filter(|_| active).map(http::Server::url),
            generation: state.generation,
            unavailable: active && state.unavailable,
            fingerprint: match &state.saved {
                Some(Selection::Server { public_key, .. }) => Some(fingerprint(public_key)),
                _ => None,
            },
        }
    }

    fn notify(&self) {
        let snapshot = self.snapshot(&self.state.lock().unwrap());
        (self.changed)(&snapshot);
    }

    fn activate(self: &Arc<Self>, opened: Opened) -> Result<(), String> {
        let epoch = {
            let mut state = self.state.lock().unwrap();
            if state.server.is_none() {
                let inner = Arc::downgrade(self);
                state.server = Some(http::Server::start(move |request| match inner.upgrade() {
                    Some(inner) => inner.answer(request),
                    None => Response::status(404),
                })?);
            }
            state.epoch += 1;
            if let Some(active) = state.current.take() {
                active.close();
            }
            let closer = match &opened.watch {
                Watch::Server { stream } => stream.closer(),
                Watch::Folder { .. } => None,
            };
            state.current = Some(Active { source: Arc::new(opened.source), closer });
            state.generation += 1;
            state.unavailable = false;
            state.epoch
        };
        let (inner, selection, watch) = (Arc::downgrade(self), opened.selection, opened.watch);
        std::thread::Builder::new()
            .name("ade-frontend-watch".into())
            .spawn(move || follow(&inner, epoch, &selection, watch))
            .map_err(|error| format!("The frontend watcher did not start: {error}"))?;
        self.notify();
        Ok(())
    }

    /// Whether watcher `epoch` is still the current one.
    fn current(&self, epoch: u64) -> bool {
        self.state.lock().unwrap().epoch == epoch
    }

    /// A rebuilt folder or a server that came back: the frame loads again.
    fn reload(&self, epoch: u64, reopened: Option<(Source, Option<std::net::TcpStream>)>) -> bool {
        {
            let mut state = self.state.lock().unwrap();
            if state.epoch != epoch {
                return false;
            }
            if let Some((source, closer)) = reopened {
                state.current = Some(Active { source: Arc::new(source), closer });
            }
            state.generation += 1;
            state.unavailable = false;
        }
        self.notify();
        true
    }

    fn answer(&self, request: &Request) -> Response {
        let source = self.state.lock().unwrap().current.as_ref().map(|active| active.source.clone());
        let Some(source) = source else { return Response::status(404) };
        if foreign_read(request) {
            return Response::status(404);
        }
        let response = match source.as_ref() {
            Source::Directory { root } => serve_asset(root, request),
            Source::Server { authority, instance, key } => proxy(authority, instance, key, request),
        };
        let response = if !response.ok() && request.method == "GET" && request.wants_document() {
            let newly = {
                let mut state = self.state.lock().unwrap();
                !std::mem::replace(&mut state.unavailable, true)
            };
            if newly {
                self.notify();
            }
            // The window draws its own page over the frame, with the way back to the bundled frontend.
            Response::status(503).with("content-type", "text/html; charset=utf-8").body(b"<!doctype html><title>Custom frontend unavailable</title>".to_vec())
        } else {
            response
        };
        // Only the frame reads these: no other origin may embed them, and nothing is kept past a rebuild.
        let response = if response.header("cache-control").is_none() { response.with("cache-control", "no-store") } else { response };
        response.with("x-content-type-options", "nosniff").with("cross-origin-resource-policy", "same-origin").with("referrer-policy", "no-referrer")
    }
}

/// A script, style or fetch from another site's page. A page may show this server in a frame, as the window does,
/// but must not read its files.
fn foreign_read(request: &Request) -> bool {
    let site = request.header("sec-fetch-site").unwrap_or("none");
    let navigation = matches!(request.header("sec-fetch-dest"), Some("document" | "iframe"));
    !matches!(site, "same-origin" | "none") && !navigation
}

/// Waits until the source changes, then makes the frame load again, until another watcher takes over.
fn follow(inner: &Weak<Inner>, epoch: u64, selection: &Selection, mut watch: Watch) {
    let alive = || inner.upgrade().filter(|inner| inner.current(epoch));
    loop {
        match &mut watch {
            Watch::Folder { root, loaded } => {
                std::thread::sleep(FOLDER_POLL);
                let Some(inner) = alive() else { return };
                // Every build rewrites index.html. A build still writing changes it again, so it must hold still.
                let Some(version) = index_version(root).filter(|version| version.as_str() != loaded.as_str()) else { continue };
                std::thread::sleep(FOLDER_POLL);
                if index_version(root).as_ref() == Some(&version) {
                    *loaded = version;
                    if !inner.reload(epoch, None) {
                        return;
                    }
                }
            }
            Watch::Server { stream } => {
                while stream.wait(HEARTBEAT * 3) {
                    if alive().is_none() {
                        return;
                    }
                }
                // The server went away. The loaded page stays; only the same checkout, by its key, brings it back.
                let reopened = loop {
                    if alive().is_none() {
                        return;
                    }
                    match open(selection) {
                        Ok(opened) => break opened,
                        Err(_) => std::thread::sleep(RECONNECT),
                    }
                };
                let Watch::Server { stream } = reopened.watch else { return };
                let Some(inner) = alive() else { return };
                if !inner.reload(epoch, Some((reopened.source, stream.closer()))) {
                    return;
                }
                watch = Watch::Server { stream };
            }
        }
    }
}

fn open(selection: &Selection) -> Result<Opened, String> {
    match selection {
        Selection::Directory { directory } => open_directory(Path::new(directory)).ok_or_else(|| FOLDER_HINT.to_string()),
        Selection::Server { server, public_key } => open_server(server, Some(public_key)),
    }
}

/// `index.html`'s modification time and size, when it is a file inside `root`.
fn index_version(root: &Path) -> Option<String> {
    let index = ade_core::workspace::canonicalize(root.join("index.html")).ok()?;
    if index == root || !index.starts_with(root) {
        return None;
    }
    let metadata = std::fs::metadata(&index).ok()?;
    if !metadata.is_file() {
        return None;
    }
    let modified = metadata.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_millis();
    Some(format!("{modified}:{}", metadata.len()))
}

fn open_directory(directory: &Path) -> Option<Opened> {
    if !directory.is_absolute() {
        return None;
    }
    let root = ade_core::workspace::canonicalize(directory).ok()?;
    let loaded = index_version(&root)?;
    let selection = Selection::Directory { directory: root.to_str()?.to_string() };
    Some(Opened { source: Source::Directory { root: root.clone() }, selection, watch: Watch::Folder { root, loaded } })
}

/// The origin of a development server the app may load: `http://host[:port]` with nothing after it, on this device,
/// a private network or a `.lan` name.
fn frontend_origin(value: &str) -> Result<(Authority, String), &'static str> {
    let lower = value.to_ascii_lowercase();
    let rest = lower.strip_prefix("http://").or_else(|| lower.strip_prefix("https://")).ok_or(SERVER_HINT)?;
    let authority = rest.strip_suffix('/').unwrap_or(rest);
    if authority.is_empty() || authority.chars().any(|c| c.is_whitespace() || matches!(c, '\\' | '/' | '?' | '#' | '@' | '\u{feff}')) {
        return Err(SERVER_HINT);
    }
    let url = crate::shell::Url::parse(value).map_err(|_| SERVER_HINT)?;
    let host = url.host_str().ok_or(SERVER_HINT)?;
    if url.port() == Some(0) || hosts::is_wildcard(host) {
        return Err(SERVER_HINT);
    }
    if !hosts::is_private_network(host) && !hosts::normalize(host).ends_with(".lan") {
        return Err(SERVER_HINT);
    }
    if url.scheme() != "http" {
        return Err(HTTPS_HINT);
    }
    let host = if host == "localhost" { "127.0.0.1" } else { host };
    let port = url.port().unwrap_or(80);
    let origin = if port == 80 { format!("http://{host}") } else { format!("http://{host}:{port}") };
    Ok((Authority { host: host.to_string(), port }, origin))
}

fn random_hex(bytes: usize) -> Result<String, String> {
    let mut buffer = vec![0u8; bytes];
    ring::rand::SystemRandom::new().fill(&mut buffer).map_err(|_| "No randomness for the frontend challenge.".to_string())?;
    Ok(hex(&buffer))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn sha256_hex(bytes: &[u8]) -> String {
    hex(ring::digest::digest(&ring::digest::SHA256, bytes).as_ref())
}

/// The first 24 hex digits of the SHA-256 of the encoded key, in groups of four: short enough to compare by eye.
pub fn fingerprint(public_key: &str) -> String {
    let digest = sha256_hex(public_key.as_bytes());
    digest.as_bytes()[..24].chunks(4).map(|group| std::str::from_utf8(group).unwrap_or_default()).collect::<Vec<_>>().join(" ")
}

/// What the server signs: the challenge and its instance, and for a response also what was asked and answered.
fn proof(challenge: &str, instance: &str, response: Option<(&str, u16, &str, &str)>) -> Vec<u8> {
    let value = match response {
        None => json!([PROOF_VERSION, challenge, instance, null, null, null, null]),
        Some((target, status, kind, digest)) => json!([PROOF_VERSION, challenge, instance, target, status, kind, digest]),
    };
    serde_json::to_vec(&value).expect("a proof serializes")
}

fn decode(value: &str) -> Option<Vec<u8>> {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(value).ok()
}

fn signed(key: &[u8], message: &[u8], signature: &str) -> bool {
    decode(signature).is_some_and(|signature| UnparsedPublicKey::new(&ED25519, key).verify(message, &signature).is_ok())
}

/// The key a server proved it holds for `challenge`, with its instance id.
fn verify_server(stream: &http::Stream, challenge: &str) -> Option<(String, String, Vec<u8>)> {
    let instance = stream.header(CHALLENGE_HEADER).filter(|instance| !instance.is_empty() && instance.len() <= 128 && instance.bytes().all(|byte| byte.is_ascii_graphic()))?;
    let public_key = stream.header(KEY_HEADER).filter(|key| !key.is_empty() && key.len() <= 4096 && key.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-'))?;
    let spki = decode(public_key)?;
    let key = spki.strip_prefix(&SPKI_ED25519).filter(|key| key.len() == 32)?;
    signed(key, &proof(challenge, instance, None), stream.header(PROOF_HEADER)?).then(|| (instance.to_string(), public_key.to_string(), key.to_vec()))
}

/// Connects to a development server and checks its identity; with `expected`, only that key is accepted.
fn open_server(server: &str, expected: Option<&str>) -> Result<Opened, String> {
    let (authority, origin) = frontend_origin(server)?;
    let challenge = random_hex(16)?;
    let stream = http::open(&authority, WATCH_PATH, &[(CHALLENGE_HEADER, &challenge)], OPEN_TIMEOUT).map_err(|_| SERVER_HINT)?;
    let verified = verify_server(&stream, &challenge).filter(|_| (200..300).contains(&stream.status));
    let Some((instance, public_key, key)) = verified else { return Err(SERVER_HINT.into()) };
    if expected.is_some_and(|expected| expected != public_key) {
        return Err(format!(
            "The frontend server at {origin} no longer answers with the identity you approved, so it was not loaded. Check the server, then choose it again in View → Use Custom Frontend…"
        ));
    }
    Ok(Opened { source: Source::Server { authority, instance, key }, selection: Selection::Server { server: origin, public_key }, watch: Watch::Server { stream } })
}

/// Whether the user must compare the server's identity: T3 Code asks for a server on another device that is new,
/// and for the saved server when its key changed.
fn trust(candidate: &Selection, saved: Option<&Selection>) -> Option<Trust> {
    let Selection::Server { server, public_key } = candidate else { return None };
    let known = match saved {
        Some(Selection::Server { server: saved, public_key }) if saved == server => Some(public_key),
        _ => None,
    };
    let changed = known.is_some_and(|known| known != public_key);
    let host = crate::shell::Url::parse(server).ok().and_then(|url| url.host_str().map(str::to_string)).unwrap_or_default();
    let local = hosts::is_loopback(&host);
    if !changed && (known.is_some() || local) {
        return None;
    }
    Some(Trust { changed, server: server.clone(), plain_http: !local && !hosts::is_tailnet(&host), fingerprint: fingerprint(public_key) })
}

/// A URL path as the file it names: percent escapes decoded, `.` and `..` resolved. None when it is not UTF-8,
/// holds a NUL or leaves the folder.
fn asset_path(path: &str) -> Option<PathBuf> {
    let mut bytes = Vec::with_capacity(path.len());
    let mut rest = path.as_bytes();
    while let Some((&byte, tail)) = rest.split_first() {
        if byte == b'%' {
            let digits = std::str::from_utf8(tail.get(..2)?).ok()?;
            bytes.push(u8::from_str_radix(digits, 16).ok().filter(|_| digits.bytes().all(|digit| digit.is_ascii_hexdigit()))?);
            rest = &tail[2..];
        } else {
            bytes.push(byte);
            rest = tail;
        }
    }
    let decoded = String::from_utf8(bytes).ok()?;
    if decoded.contains('\0') || (cfg!(windows) && decoded.contains(['\\', ':'])) {
        return None;
    }
    let mut parts: Vec<&str> = Vec::new();
    for part in decoded.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            part => parts.push(part),
        }
    }
    Some(parts.iter().collect())
}

/// A file of the build folder. A path without an extension and any page request fall back to `index.html`, as a
/// single-page app's routes need. A link that leaves the folder is not followed.
fn serve_asset(root: &Path, request: &Request) -> Response {
    let Some(relative) = asset_path(request.path()) else { return Response::status(400) };
    if relative.components().any(|component| !matches!(component, Component::Normal(_))) {
        return Response::status(404);
    }
    let asset = root.join(&relative);
    let file = if (asset.extension().is_none() || request.wants_document()) && !asset.is_file() { root.join("index.html") } else { asset };
    let Ok(resolved) = ade_core::workspace::canonicalize(&file) else { return Response::status(404) };
    if resolved == root || !resolved.starts_with(root) {
        return Response::status(404);
    }
    match std::fs::metadata(&resolved) {
        Ok(metadata) if metadata.is_file() && metadata.len() <= MAX_BYTES as u64 => {}
        _ => return Response::status(404),
    }
    match std::fs::read(&resolved) {
        Ok(body) => Response::status(200).with("content-type", http::mime(&file)).body(body),
        Err(_) => Response::status(404),
    }
}

/// Vite's client finds its hot-reload socket from its own URL, which here is the loopback address of this app.
/// Point it at the development server instead, as T3 Code does.
fn retarget_vite_client(code: &str, origin: &str, path: &str) -> String {
    let url = serde_json::to_string(&format!("{origin}{path}")).expect("a string serializes");
    let code = code.replace("import.meta.url", &url);
    const DIRECT: &str = "const directSocketHost = ";
    let Some(start) = code.find(DIRECT) else { return code };
    let line_end = code[start..].find('\n').map_or(code.len(), |end| start + end);
    let Some(end) = code[start..line_end].find(';').map(|end| start + end + 1) else { return code };
    format!("{}{DIRECT}socketHost;{}", &code[..start], &code[end..])
}

/// Fetches `request` from the development server and serves it only when the server signed exactly these bytes for
/// this request, so nothing on the network between can change what the frame runs.
fn proxy(authority: &Authority, instance: &str, key: &[u8], request: &Request) -> Response {
    if request.method != "GET" || request.path() == WATCH_PATH {
        return Response::status(404);
    }
    let Ok(challenge) = random_hex(16) else { return Response::status(502) };
    let headers = [(CHALLENGE_HEADER, challenge.as_str()), ("accept", request.header("accept").unwrap_or("*/*"))];
    let deadline = std::time::Instant::now() + REQUEST_TIMEOUT;
    let mut pause = Duration::from_millis(50);
    let mut attempt = 0;
    let upstream = loop {
        let Some(left) = deadline.checked_duration_since(std::time::Instant::now()) else { return Response::status(502) };
        match http::get(authority, &request.target, &headers, MAX_BYTES, left) {
            Ok(upstream) => break upstream,
            // A server busy restarting refuses for a moment; two more tries, as T3 Code.
            Err(_) if attempt < 2 => {
                std::thread::sleep(pause);
                pause *= 3;
                attempt += 1;
            }
            Err(_) => return Response::status(502),
        }
    };
    // A redirect would leave the origin the user approved.
    if (300..400).contains(&upstream.status) {
        return Response::status(502);
    }
    let kind = upstream.header("content-type").unwrap_or("");
    let (Some(signature), true) = (upstream.header(PROOF_HEADER), upstream.header(CHALLENGE_HEADER) == Some(instance)) else { return Response::status(503) };
    let message = proof(&challenge, instance, Some((&request.target, upstream.status, kind, &sha256_hex(&upstream.body))));
    if !signed(key, &message, signature) {
        return Response::status(503);
    }
    let response = Response::status(upstream.status).with("content-type", kind).with("cache-control", "no-store");
    if upstream.ok() && request.path() == "/@vite/client" {
        let origin = if authority.port == 80 { format!("http://{}", authority.host) } else { format!("http://{}:{}", authority.host, authority.port) };
        return response.body(retarget_vite_client(&String::from_utf8_lossy(&upstream.body), &origin, request.path()).into_bytes());
    }
    response.body(upstream.body)
}

#[cfg(test)]
pub mod tests {
    use std::io::Write as _;
    use std::net::{Ipv4Addr, TcpListener, TcpStream};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc;

    use ring::signature::{Ed25519KeyPair, KeyPair as _};

    use super::*;

    fn encode(bytes: &[u8]) -> String {
        base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
    }

    /// A development server as `desktop-frontend-vite.ts` makes one: it answers the watch request with its key and a
    /// signed challenge and holds it open, and signs every other response.
    pub struct DevServer {
        pub port: u16,
        pub public_key: String,
        stop: Arc<AtomicBool>,
        streams: Arc<Mutex<Vec<TcpStream>>>,
        thread: Mutex<Option<std::thread::JoinHandle<()>>>,
    }

    /// Each started server is another process to the app, with an instance id of its own.
    static STARTED: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

    pub struct Tamper {
        /// Serve a body other than the signed one.
        pub body: bool,
        /// Answer as another instance.
        pub instance: bool,
    }

    /// Listens on `port`, or on a free one for 0. A port a server of this test has just left can stay taken for a
    /// moment: a program another test starts right then holds a copy of the closed listener until it runs.
    fn listen(port: u16) -> TcpListener {
        let started = std::time::Instant::now();
        loop {
            match TcpListener::bind((Ipv4Addr::LOCALHOST, port)) {
                Ok(listener) => return listener,
                Err(error) if port != 0 && error.kind() == std::io::ErrorKind::AddrInUse && started.elapsed() < Duration::from_secs(5) => std::thread::sleep(Duration::from_millis(2)),
                Err(error) => panic!("port {port} is not free: {error}"),
            }
        }
    }

    impl DevServer {
        pub fn start(port: u16, seed: u8, tamper: Tamper) -> DevServer {
            let listener = listen(port);
            let port = listener.local_addr().unwrap().port();
            let pair = Ed25519KeyPair::from_seed_unchecked(&[seed; 32]).unwrap();
            let public_key = encode(&[SPKI_ED25519.as_slice(), pair.public_key().as_ref()].concat());
            let stop = Arc::new(AtomicBool::new(false));
            let streams: Arc<Mutex<Vec<TcpStream>>> = Arc::default();
            let (stopped, held, key) = (stop.clone(), streams.clone(), public_key.clone());
            let instance = format!("instance-{seed}-{}", STARTED.fetch_add(1, Ordering::Relaxed));
            let thread = std::thread::spawn(move || {
                for stream in listener.incoming() {
                    if stopped.load(Ordering::Relaxed) {
                        break;
                    }
                    let Ok(mut stream) = stream else { continue };
                    let mut reader = std::io::BufReader::new(stream.try_clone().unwrap());
                    let mut lines = Vec::new();
                    loop {
                        let mut line = String::new();
                        if std::io::BufRead::read_line(&mut reader, &mut line).unwrap_or(0) == 0 || line.trim().is_empty() {
                            break;
                        }
                        lines.push(line.trim().to_string());
                    }
                    let Some(target) = lines.first().and_then(|line| line.split(' ').nth(1)).map(str::to_string) else { continue };
                    let Some(challenge) = lines.iter().find_map(|line| line.strip_prefix("x-agent-desktop-frontend: ")) else {
                        let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 6\r\n\r\nplain\n");
                        continue;
                    };
                    let sign = |message: &[u8]| encode(pair.sign(message).as_ref());
                    if target == WATCH_PATH {
                        let head = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n{CHALLENGE_HEADER}: {instance}\r\n{KEY_HEADER}: {key}\r\n{PROOF_HEADER}: {}\r\n\r\n: connected\n\n",
                            sign(&proof(challenge, &instance, None))
                        );
                        if stream.write_all(head.as_bytes()).is_ok() {
                            held.lock().unwrap().push(stream);
                        }
                        continue;
                    }
                    let (status, kind, body) = match target.split('?').next().unwrap() {
                        "/" | "/index.html" | "/session/1" => (200, "text/html", format!("<!doctype html><title>dev {seed}</title>")),
                        "/@vite/client" => (200, "text/javascript", "const importMetaUrl = new URL(import.meta.url);\nconst directSocketHost = \"localhost:5173/\";\n".to_string()),
                        "/moved" => (302, "text/plain", String::new()),
                        _ => (404, "text/plain", "missing".to_string()),
                    };
                    let signature = sign(&proof(challenge, &instance, Some((&target, status, kind, &sha256_hex(body.as_bytes())))));
                    let served = if tamper.body { body.replace("dev", "evil") } else { body };
                    let answered = if tamper.instance { "someone-else" } else { instance.as_str() };
                    let head = format!(
                        "HTTP/1.1 {status} X\r\nContent-Type: {kind}\r\nContent-Length: {}\r\n{CHALLENGE_HEADER}: {answered}\r\n{PROOF_HEADER}: {signature}\r\nLocation: http://elsewhere/\r\n\r\n",
                        served.len()
                    );
                    let _ = stream.write_all(format!("{head}{served}").as_bytes());
                }
            });
            DevServer { port, public_key, stop, streams, thread: Mutex::new(Some(thread)) }
        }

        pub fn origin(&self) -> String {
            format!("http://127.0.0.1:{}", self.port)
        }

        /// Ends the server: its watch connections close and its port frees.
        pub fn stop(&self) {
            let Some(thread) = self.thread.lock().unwrap().take() else { return };
            self.stop.store(true, Ordering::Relaxed);
            let _ = TcpStream::connect((Ipv4Addr::LOCALHOST, self.port));
            let _ = thread.join();
            for stream in self.streams.lock().unwrap().drain(..) {
                let _ = stream.shutdown(Shutdown::Both);
            }
        }
    }

    impl Drop for DevServer {
        fn drop(&mut self) {
            self.stop();
        }
    }

    const HONEST: Tamper = Tamper { body: false, instance: false };

    /// What the frontend asked to save, in order.
    type Writes = Arc<Mutex<Vec<Option<Selection>>>>;

    fn frontend(saved: Option<Selection>) -> (Frontend, mpsc::Receiver<FrontendState>, Writes, Arc<AtomicBool>) {
        let (sender, states) = mpsc::channel();
        let writes = Writes::default();
        let writable = Arc::new(AtomicBool::new(true));
        let (written, can_write) = (writes.clone(), writable.clone());
        let frontend = Frontend::new(
            saved,
            Box::new(move |selection| {
                if !can_write.load(Ordering::Relaxed) {
                    return Err("read-only".into());
                }
                written.lock().unwrap().push(selection.cloned());
                Ok(())
            }),
            Box::new(move |state| {
                let _ = sender.send(state.clone());
            }),
        );
        (frontend, states, writes, writable)
    }

    fn fetch(url: &str, path: &str, headers: &[(&str, &str)]) -> Response {
        let port = url.trim_start_matches("http://127.0.0.1:").trim_end_matches('/').parse().unwrap();
        http::get(&Authority { host: "127.0.0.1".into(), port }, path, headers, MAX_BYTES, Duration::from_secs(10)).unwrap()
    }

    fn page(url: &str, path: &str) -> Response {
        fetch(url, path, &[("accept", "text/html"), ("sec-fetch-dest", "iframe"), ("sec-fetch-site", "cross-site")])
    }

    fn build(dir: &Path, title: &str) {
        std::fs::create_dir_all(dir.join("assets")).unwrap();
        std::fs::write(dir.join("index.html"), format!("<!doctype html><title>{title}</title>")).unwrap();
        std::fs::write(dir.join("assets/app.js"), "console.log(1)").unwrap();
    }

    fn until(states: &mpsc::Receiver<FrontendState>, what: &str, done: impl Fn(&FrontendState) -> bool) -> FrontendState {
        loop {
            let state = states.recv_timeout(Duration::from_secs(20)).unwrap_or_else(|_| panic!("no state where {what}"));
            if done(&state) {
                return state;
            }
        }
    }

    #[test]
    fn only_a_root_http_address_on_a_private_network_is_a_server() {
        let origin = |value: &str| frontend_origin(value).map(|(authority, origin)| (authority.host, authority.port, origin));
        assert_eq!(origin("http://localhost:5173"), Ok(("127.0.0.1".into(), 5173, "http://127.0.0.1:5173".into())));
        assert_eq!(origin("HTTP://127.0.0.1:5173/"), Ok(("127.0.0.1".into(), 5173, "http://127.0.0.1:5173".into())));
        assert_eq!(origin("http://192.168.1.20"), Ok(("192.168.1.20".into(), 80, "http://192.168.1.20".into())));
        assert_eq!(origin("http://studio.lan:5173"), Ok(("studio.lan".into(), 5173, "http://studio.lan:5173".into())));
        assert_eq!(origin("http://box.tail1234.ts.net:5173"), Ok(("box.tail1234.ts.net".into(), 5173, "http://box.tail1234.ts.net:5173".into())));
        assert_eq!(origin("http://[::1]:5173"), Ok(("[::1]".into(), 5173, "http://[::1]:5173".into())));
        for value in [
            "http://example.com:5173",
            "http://8.8.8.8",
            "http://0.0.0.0:5173",
            "http://[::]:5173",
            "http://127.0.0.1:0",
            "http://127.0.0.1:5173/app",
            "http://127.0.0.1:5173/?a=1",
            "http://127.0.0.1:5173/#a",
            "http://user@127.0.0.1:5173",
            "http://127.0.0.1:5173\\@example.com",
            "http://127.0.0.1 :5173",
            "http://",
            "ftp://127.0.0.1",
            "127.0.0.1:5173",
        ] {
            assert_eq!(origin(value), Err(SERVER_HINT), "{value}");
        }
        assert_eq!(origin("https://127.0.0.1:5173"), Err(HTTPS_HINT));
        assert_eq!(origin("https://example.com"), Err(SERVER_HINT), "a public host is refused before its scheme");
    }

    #[test]
    fn a_fingerprint_is_24_hex_digits_in_groups_of_four() {
        let print = fingerprint("MCowBQYDK2VwAyEA");
        assert_eq!(print.len(), 29);
        assert!(print.split(' ').all(|group| group.len() == 4 && group.bytes().all(|byte| byte.is_ascii_hexdigit())), "{print}");
        assert_eq!(print.replace(' ', ""), sha256_hex(b"MCowBQYDK2VwAyEA")[..24]);
        assert_ne!(print, fingerprint("MCowBQYDK2VwAyEB"));
    }

    #[test]
    fn a_proof_is_the_json_node_signs() {
        assert_eq!(proof("c", "i", None), br#"["agent-frontend-v1","c","i",null,null,null,null]"#);
        assert_eq!(proof("c", "i", Some(("/a?b=\"1\"", 200, "text/html", "ab"))), br#"["agent-frontend-v1","c","i","/a?b=\"1\"",200,"text/html","ab"]"#);
    }

    #[test]
    fn a_url_path_names_a_file_inside_the_folder_or_nothing() {
        let path = |value: &str| asset_path(value);
        assert_eq!(path("/"), Some(PathBuf::new()));
        assert_eq!(path("/assets/app.js"), Some(PathBuf::from("assets/app.js")));
        assert_eq!(path("/a/./b/../c%20d.js"), Some(PathBuf::from("a/c d.js")));
        assert_eq!(path("/%E2%9C%93.txt"), Some(PathBuf::from("✓.txt")));
        for escaping in ["/..", "/../etc/passwd", "/a/../../etc/passwd", "/%2e%2e/secret", "/a/%2E%2E/%2E%2E/b"] {
            assert_eq!(path(escaping), None, "{escaping}");
        }
        for malformed in ["/%", "/%4", "/%zz", "/%+1", "/%ff", "/a%00b"] {
            assert_eq!(path(malformed), None, "{malformed}");
        }
        // An encoded slash is still a separator once decoded, so it cannot smuggle a parent folder.
        assert_eq!(path("/a%2f..%2f..%2fb"), None);
    }

    #[test]
    fn vite_s_client_is_pointed_at_the_development_server() {
        let code = "const importMetaUrl = new URL(import.meta.url);\nconst directSocketHost = \"localhost:5173/\";\nconst x = 1;\n";
        assert_eq!(
            retarget_vite_client(code, "http://192.168.1.20:5173", "/@vite/client"),
            "const importMetaUrl = new URL(\"http://192.168.1.20:5173/@vite/client\");\nconst directSocketHost = socketHost;\nconst x = 1;\n"
        );
        assert_eq!(retarget_vite_client("nothing to change", "http://a", "/b"), "nothing to change");
    }

    #[test]
    fn a_build_folder_is_checked_served_saved_and_reloaded_when_rebuilt() {
        let temp = tempfile::tempdir().unwrap();
        let home = ade_core::workspace::canonicalize(temp.path()).unwrap();
        let dist = home.join("dist");
        build(&dist, "one");
        std::fs::write(home.join("secret.txt"), "secret").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(home.join("secret.txt"), dist.join("leak.txt")).unwrap();
        std::fs::create_dir_all(home.join("empty")).unwrap();
        std::fs::create_dir_all(home.join("folder-index/index.html")).unwrap();
        let (frontend, states, writes, _) = frontend(None);

        // A folder without index.html, a file, a relative path and a missing folder are refused with the same hint.
        for refused in [home.join("empty"), home.join("folder-index"), dist.join("index.html"), PathBuf::from("dist"), home.join("missing")] {
            assert_eq!(frontend.check(refused.to_str().unwrap(), &home), Err(FOLDER_HINT.to_string()), "{}", refused.display());
        }
        assert_eq!(frontend.state(), FrontendState::default());
        assert!(writes.lock().unwrap().is_empty(), "a check saves nothing");

        let selection = Selection::Directory { directory: dist.to_str().unwrap().to_string() };
        assert_eq!(frontend.check("  ~/dist  ", &home), Ok(Candidate { selection: selection.clone(), trust: None }));
        let state = frontend.choose(&selection).unwrap();
        assert_eq!((state.saved.as_ref(), state.generation, state.unavailable, state.fingerprint.as_ref()), (Some(&selection), 1, false, None));
        assert_eq!(*writes.lock().unwrap(), vec![Some(selection.clone())]);
        let url = state.url.unwrap();
        assert!(url.starts_with("http://127.0.0.1:") && url.ends_with('/'), "{url}");

        let index = page(&url, "/");
        assert_eq!(
            (index.status, index.header("content-type"), String::from_utf8_lossy(&index.body).into_owned()),
            (200, Some("text/html; charset=utf-8"), "<!doctype html><title>one</title>".into())
        );
        assert_eq!((index.header("cache-control"), index.header("x-content-type-options"), index.header("cross-origin-resource-policy")), (Some("no-store"), Some("nosniff"), Some("same-origin")));
        // The app's own routes get index.html; a missing file with an extension does not.
        assert_eq!(page(&url, "/session/12").body, index.body);
        assert_eq!(fetch(&url, "/session/12", &[]).body, index.body);
        let script = fetch(&url, "/assets/app.js", &[("sec-fetch-site", "same-origin"), ("sec-fetch-dest", "script")]);
        assert_eq!((script.status, script.header("content-type"), script.body.as_slice()), (200, Some("text/javascript; charset=utf-8"), b"console.log(1)".as_slice()));
        assert_eq!(fetch(&url, "/assets/missing.js", &[]).status, 404);
        // Nothing outside the folder, by path or by link.
        assert_eq!(fetch(&url, "/../secret.txt", &[]).status, 400);
        assert_eq!(fetch(&url, "/%2e%2e/secret.txt", &[]).status, 400);
        #[cfg(unix)]
        assert_eq!(fetch(&url, "/leak.txt", &[]).status, 404);
        // Another site's page may not read a file from here.
        assert_eq!(fetch(&url, "/assets/app.js", &[("sec-fetch-site", "cross-site"), ("sec-fetch-dest", "script")]).status, 404);
        assert_eq!(fetch(&url, "/assets/app.js", &[("sec-fetch-site", "same-site"), ("sec-fetch-dest", "empty")]).status, 404);
        assert!(!frontend.state().unavailable);
        while states.try_recv().is_ok() {}

        // A rebuild reloads the frame once index.html holds still.
        std::thread::sleep(Duration::from_millis(20));
        build(&dist, "two, a longer title");
        let rebuilt = until(&states, "the rebuild reloads the frame", |state| state.generation == 2);
        assert_eq!((rebuilt.url.as_deref(), rebuilt.unavailable), (Some(url.as_str()), false));
        assert_eq!(String::from_utf8_lossy(&page(&url, "/").body), "<!doctype html><title>two, a longer title</title>");

        // A build that removed index.html: the page request fails and the window is told; files still load.
        std::fs::remove_file(dist.join("index.html")).unwrap();
        assert_eq!(page(&url, "/").status, 503);
        let gone = until(&states, "the window hears the page failed", |state| state.unavailable);
        assert_eq!((gone.generation, gone.saved.as_ref()), (2, Some(&selection)));
        assert_eq!(fetch(&url, "/assets/app.js", &[]).status, 200);
        // "Try again" loads the frame again; it fails the same way until the build is back.
        assert_eq!(frontend.retry().generation, 3);
        assert_eq!(page(&url, "/").status, 503);
        build(&dist, "three");
        let back = until(&states, "index.html came back", |state| state.generation == 4 && !state.unavailable);
        assert_eq!(back.url.as_deref(), Some(url.as_str()));

        let restored = frontend.restore().unwrap();
        assert_eq!((restored.saved, restored.url, restored.unavailable), (None, None, false));
        assert_eq!(writes.lock().unwrap().last(), Some(&None));
        assert_eq!(fetch(&url, "/", &[]).status, 404, "the bundled frontend is back; the address serves nothing");
    }

    #[test]
    fn a_saved_folder_opens_at_start_only_where_the_user_approved_it() {
        let temp = tempfile::tempdir().unwrap();
        let home = ade_core::workspace::canonicalize(temp.path()).unwrap();
        build(&home.join("dist"), "one");
        let selection = Selection::Directory { directory: home.join("dist").to_str().unwrap().to_string() };
        let (started, _states, writes, _) = frontend(Some(selection.clone()));
        started.start();
        assert!(started.state().url.is_some());
        assert!(writes.lock().unwrap().is_empty(), "a start saves nothing");
        started.stop();

        // The saved path is now a link to another folder: it is not what the user approved.
        #[cfg(unix)]
        {
            build(&home.join("other"), "other");
            std::os::unix::fs::symlink(home.join("other"), home.join("link")).unwrap();
            let linked = Selection::Directory { directory: home.join("link").to_str().unwrap().to_string() };
            let (frontend, _states, _, _) = self::frontend(Some(linked.clone()));
            frontend.start();
            assert_eq!(frontend.state(), FrontendState { saved: Some(linked.clone()), ..FrontendState::default() });
            assert_eq!(frontend.choose(&linked), Err(FOLDER_HINT.to_string()));
        }

        // A saved folder whose build is gone stays saved and unused, and the window can still go back.
        std::fs::remove_file(home.join("dist/index.html")).unwrap();
        let (missing, _states, writes, writable) = frontend(Some(selection.clone()));
        missing.start();
        assert_eq!(missing.state(), FrontendState { saved: Some(selection.clone()), ..FrontendState::default() });
        assert_eq!(missing.retry().url, None);
        // The preference cannot be written: the window is back on the bundled frontend and the error says what stayed.
        writable.store(false, Ordering::Relaxed);
        assert_eq!(missing.restore(), Err(NOT_SAVED.to_string()));
        assert_eq!(missing.state(), FrontendState { saved: Some(selection), ..FrontendState::default() });
        writable.store(true, Ordering::Relaxed);
        assert_eq!(missing.restore().unwrap().saved, None);
        assert_eq!(*writes.lock().unwrap(), vec![None]);
    }

    #[test]
    fn a_failed_save_leaves_the_bundled_frontend() {
        let temp = tempfile::tempdir().unwrap();
        let home = ade_core::workspace::canonicalize(temp.path()).unwrap();
        build(&home.join("dist"), "one");
        let (frontend, _states, _, writable) = frontend(None);
        writable.store(false, Ordering::Relaxed);
        let selection = Selection::Directory { directory: home.join("dist").to_str().unwrap().to_string() };
        assert_eq!(frontend.choose(&selection), Err(NOT_SAVED.to_string()));
        assert_eq!(frontend.state(), FrontendState::default());
    }

    #[test]
    fn a_development_server_is_trusted_by_its_key_and_every_response_is_checked() {
        let temp = tempfile::tempdir().unwrap();
        let server = DevServer::start(0, 7, HONEST);
        let (frontend, states, writes, _) = frontend(None);
        let selection = Selection::Server { server: server.origin(), public_key: server.public_key.clone() };

        // This device's own server needs no second question; `localhost` is saved as 127.0.0.1.
        assert_eq!(frontend.check(&format!("http://localhost:{}/", server.port), temp.path()), Ok(Candidate { selection: selection.clone(), trust: None }));
        assert!(writes.lock().unwrap().is_empty());
        // Nothing listens, a server without the identity endpoint, and a public address all get the same hint.
        let closed = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap().local_addr().unwrap().port();
        assert_eq!(frontend.check(&format!("http://127.0.0.1:{closed}"), temp.path()), Err(SERVER_HINT.to_string()));
        let (plain, plain_thread) = http::tests::upstream(|_| b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok".to_vec());
        assert_eq!(frontend.check(&format!("http://127.0.0.1:{}", plain.port), temp.path()), Err(SERVER_HINT.to_string()));
        http::tests::stop(&plain, plain_thread);
        assert_eq!(frontend.check("http://example.com:5173", temp.path()), Err(SERVER_HINT.to_string()));
        assert_eq!(frontend.check("https://127.0.0.1:5173", temp.path()), Err(HTTPS_HINT.to_string()));

        let state = frontend.choose(&selection).unwrap();
        assert_eq!(state.fingerprint, Some(fingerprint(&server.public_key)));
        assert_eq!(*writes.lock().unwrap(), vec![Some(selection.clone())]);
        let url = state.url.unwrap();
        let index = page(&url, "/session/1");
        assert_eq!((index.status, index.header("content-type"), String::from_utf8_lossy(&index.body).into_owned()), (200, Some("text/html"), "<!doctype html><title>dev 7</title>".into()));
        assert_eq!(index.header("cache-control"), Some("no-store"));
        let client = fetch(&url, "/@vite/client", &[]);
        assert_eq!(String::from_utf8_lossy(&client.body), format!("const importMetaUrl = new URL(\"{}/@vite/client\");\nconst directSocketHost = socketHost;\n", server.origin()));
        // The server's own 404 is signed and passed on; a redirect, the watch path and a POST never are.
        assert_eq!(fetch(&url, "/missing.js", &[]).status, 404);
        assert_eq!(fetch(&url, "/moved", &[]).status, 502);
        assert_eq!(fetch(&url, WATCH_PATH, &[]).status, 404);
        assert!(!frontend.state().unavailable);

        // The server stops: the frame keeps its page, a new page request fails, and the window is told.
        while states.try_recv().is_ok() {}
        server.stop();
        assert_eq!(page(&url, "/").status, 503);
        let stopped = until(&states, "the window hears the page failed", |state| state.unavailable);
        assert_eq!((stopped.generation, stopped.url.as_deref()), (1, Some(url.as_str())));

        // Another checkout takes the port: its key is not the approved one, so it is never loaded.
        let port = server.port;
        drop(server);
        let stranger = DevServer::start(port, 9, HONEST);
        std::thread::sleep(RECONNECT * 2);
        assert_eq!(page(&url, "/").status, 503);
        assert_eq!(frontend.state().generation, 1);
        // The picker asks before it is trusted: the saved server's identity changed.
        let changed = frontend.check(&stranger.origin(), temp.path()).unwrap();
        assert_eq!(changed.trust, Some(Trust { changed: true, server: stranger.origin(), plain_http: false, fingerprint: fingerprint(&stranger.public_key) }));
        assert_ne!(changed.trust.unwrap().fingerprint, fingerprint(&selection_key(&selection)));
        // Using the old approval against the new server is refused, and nothing is saved.
        let refused = frontend.choose(&selection).unwrap_err();
        assert!(refused.contains("no longer answers with the identity you approved"), "{refused}");
        assert_eq!(writes.lock().unwrap().len(), 1);
        drop(stranger);

        // The same checkout comes back: the frame loads again on its own.
        let returned = DevServer::start(port, 7, HONEST);
        let reloaded = until(&states, "the returning server reloads the frame", |state| state.generation == 2);
        assert_eq!((reloaded.unavailable, reloaded.url.as_deref()), (false, Some(url.as_str())));
        assert_eq!(page(&url, "/").status, 200);
        drop(returned);
        frontend.stop();
    }

    fn selection_key(selection: &Selection) -> String {
        match selection {
            Selection::Server { public_key, .. } => public_key.clone(),
            Selection::Directory { .. } => String::new(),
        }
    }

    #[test]
    fn a_response_the_server_did_not_sign_is_not_served() {
        for tamper in [Tamper { body: true, instance: false }, Tamper { body: false, instance: true }] {
            let server = DevServer::start(0, 3, tamper);
            let (frontend, states, _, _) = frontend(None);
            let url = frontend.choose(&Selection::Server { server: server.origin(), public_key: server.public_key.clone() }).unwrap().url.unwrap();
            assert_eq!(fetch(&url, "/index.html", &[]).status, 503);
            assert_eq!(page(&url, "/").status, 503);
            assert!(until(&states, "the window hears the page failed", |state| state.unavailable).unavailable);
            frontend.stop();
        }
    }

    #[test]
    fn a_new_server_on_another_device_asks_for_trust_and_plain_http_is_named() {
        let key = "MCowBQYDK2VwAyEAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA".to_string();
        let server = |server: &str| Selection::Server { server: server.into(), public_key: key.clone() };
        let asked = |server: &str, plain_http: bool| Some(Trust { changed: false, server: server.into(), plain_http, fingerprint: fingerprint(&key) });
        assert_eq!(trust(&server("http://127.0.0.1:5173"), None), None);
        assert_eq!(trust(&server("http://[::1]:5173"), None), None);
        assert_eq!(trust(&server("http://192.168.1.20:5173"), None), asked("http://192.168.1.20:5173", true));
        assert_eq!(trust(&server("http://studio.lan:5173"), None), asked("http://studio.lan:5173", true));
        assert_eq!(trust(&server("http://box.tail1234.ts.net:5173"), None), asked("http://box.tail1234.ts.net:5173", false));
        // The saved server with the same key is known; with another key it is asked about even on this device.
        assert_eq!(trust(&server("http://192.168.1.20:5173"), Some(&server("http://192.168.1.20:5173"))), None);
        assert_eq!(trust(&server("http://192.168.1.20:5173"), Some(&server("http://192.168.1.21:5173"))), asked("http://192.168.1.20:5173", true));
        let other = Selection::Server { server: "http://127.0.0.1:5173".into(), public_key: "other".into() };
        assert_eq!(trust(&server("http://127.0.0.1:5173"), Some(&other)), Some(Trust { changed: true, server: "http://127.0.0.1:5173".into(), plain_http: false, fingerprint: fingerprint(&key) }));
        assert_eq!(trust(&Selection::Directory { directory: "/dist".into() }, Some(&other)), None);
    }
}
