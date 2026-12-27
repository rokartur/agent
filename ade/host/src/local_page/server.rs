//! The loopback HTTP server behind local previews and MCP App documents. It answers only GET and HEAD for its own
//! `Host`, so a page on another site cannot reach it through DNS rebinding, and only under the random id of a route
//! the window registered. A folder route serves the folder's files and nothing outside it: no `..`, no hidden files,
//! no symbolic link that leaves the folder. HTML runs sandboxed, as T3 Code serves it: scripts run in an opaque
//! origin, which cannot read the folder's other files back, store data or reach the app.

use std::collections::HashMap;
use std::fs::File;
use std::io::{BufWriter, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const MAX_HEAD_BYTES: usize = 16 * 1024;
const MAX_CONNECTIONS: usize = 32;

/// T3 Code's policy for HTML it serves: an opaque origin that may run scripts and forms, open a link in the tab
/// and download, which the tab refuses.
pub const HTML_POLICY: &str = "sandbox allow-scripts allow-forms allow-popups allow-downloads";
/// SVG and XML render as documents; they get no scripts at all.
const SVG_POLICY: &str = "default-src 'none'; style-src 'unsafe-inline'; sandbox";
/// No feature that reaches the user's devices, whatever a document asks for.
pub const PERMISSIONS_POLICY: &str = "camera=(), microphone=(), geolocation=(), display-capture=(), clipboard-read=(), clipboard-write=(), usb=(), serial=(), hid=(), bluetooth=(), midi=(), payment=(), publickey-credentials-get=(), publickey-credentials-create=()";

pub enum Content {
    /// A folder whose files a browser tab shows; `root` is canonical.
    Folder { root: PathBuf },
    /// One HTML document, as an MCP App's frame loads it, with its policy header.
    Document { body: Arc<[u8]>, policy: String },
    /// A page of Agent's own around such a frame, which only a web view of a window loads.
    Page { body: Arc<[u8]>, policy: String },
}

/// What a window registered: the content and who may release it.
pub struct Route {
    pub content: Content,
    pub window: String,
    pub tab: Option<String>,
}

type Routes = Arc<Mutex<HashMap<String, Route>>>;

pub struct Server {
    port: u16,
    routes: Routes,
    stop: Arc<AtomicBool>,
}

impl Server {
    pub fn start() -> Result<Server, String> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).map_err(|error| format!("The preview server did not start: {error}"))?;
        let port = listener.local_addr().map_err(|error| error.to_string())?.port();
        let routes: Routes = Arc::default();
        let stop = Arc::new(AtomicBool::new(false));
        let active = Arc::new(AtomicUsize::new(0));
        let (accepted_routes, stopped) = (routes.clone(), stop.clone());
        std::thread::Builder::new()
            .name("ade-local-pages".into())
            .spawn(move || {
                for stream in listener.incoming() {
                    if stopped.load(Ordering::Relaxed) {
                        break;
                    }
                    let Ok(stream) = stream else { continue };
                    if active.load(Ordering::Relaxed) >= MAX_CONNECTIONS {
                        continue;
                    }
                    let slot = Slot::take(&active);
                    let routes = accepted_routes.clone();
                    // A thread that cannot start drops the closure, and with it the slot.
                    let _ = std::thread::Builder::new().name("ade-local-page".into()).spawn(move || {
                        let _slot = slot;
                        serve(stream, port, &routes);
                    });
                }
            })
            .map_err(|error| format!("The preview server did not start: {error}"))?;
        Ok(Server { port, routes, stop })
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    /// Registers `route` under a new random id, the first segment of its addresses.
    pub fn add(&self, route: Route) -> Result<String, String> {
        let id = random_id()?;
        self.routes.lock().unwrap().insert(id.clone(), route);
        Ok(id)
    }

    /// The id of a route `matches` accepts.
    pub fn find(&self, mut matches: impl FnMut(&Route) -> bool) -> Option<String> {
        self.routes.lock().unwrap().iter().find_map(|(id, route)| matches(route).then(|| id.clone()))
    }

    pub fn remove_if(&self, mut drop: impl FnMut(&str, &Route) -> bool) {
        self.routes.lock().unwrap().retain(|id, route| !drop(id, route));
    }

    /// The folder of a folder route.
    pub fn folder(&self, id: &str) -> Option<PathBuf> {
        match &self.routes.lock().unwrap().get(id)?.content {
            Content::Folder { root } => Some(root.clone()),
            Content::Document { .. } | Content::Page { .. } => None,
        }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        // Wakes the accept loop, which sees the flag and ends.
        let _ = TcpStream::connect((Ipv4Addr::LOCALHOST, self.port));
    }
}

/// One connection's place under `MAX_CONNECTIONS`, given back when the connection ends.
struct Slot(Arc<AtomicUsize>);

impl Slot {
    fn take(active: &Arc<AtomicUsize>) -> Slot {
        active.fetch_add(1, Ordering::Relaxed);
        Slot(active.clone())
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Relaxed);
    }
}

/// 128 random bits as 32 hex digits.
pub fn random_id() -> Result<String, String> {
    let mut bytes = [0u8; 16];
    fill_random(&mut bytes)?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

#[cfg(unix)]
fn fill_random(bytes: &mut [u8]) -> Result<(), String> {
    File::open("/dev/urandom").and_then(|mut random| random.read_exact(bytes)).map_err(|error| format!("No randomness for the preview server: {error}"))
}

#[cfg(not(unix))]
fn fill_random(bytes: &mut [u8]) -> Result<(), String> {
    use std::hash::{BuildHasher, Hasher};
    // The standard library seeds each RandomState's SipHash keys from the system's generator.
    for chunk in bytes.chunks_mut(8) {
        let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
        hasher.write_u64(0);
        chunk.copy_from_slice(&hasher.finish().to_le_bytes()[..chunk.len()]);
    }
    Ok(())
}

pub struct Request {
    pub method: String,
    pub target: String,
    pub headers: Vec<(String, String)>,
}

impl Request {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(key, _)| key == name).map(|(_, value)| value.as_str())
    }
}

pub enum Body {
    Empty,
    Bytes(Arc<[u8]>),
    File(File, u64),
}

pub struct Response {
    pub status: u16,
    pub headers: Vec<(&'static str, String)>,
    pub body: Body,
}

impl Response {
    fn status(status: u16) -> Response {
        Response { status, headers: Vec::new(), body: Body::Empty }
    }

    fn with(mut self, name: &'static str, value: impl Into<String>) -> Response {
        self.headers.push((name, value.into()));
        self
    }
}

fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        301 => "Moved Permanently",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        431 => "Request Header Fields Too Large",
        _ => "Error",
    }
}

fn serve(mut stream: TcpStream, port: u16, routes: &Mutex<HashMap<String, Route>>) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(30)));
    let (response, head) = match read_request(&mut stream) {
        Ok(request) => (route(&request, port, routes), request.method == "HEAD"),
        Err(status) => (Response::status(status), false),
    };
    let _ = write_response(&mut stream, response, head);
}

/// The request line and headers; the server reads no body.
pub fn read_request(stream: &mut impl Read) -> Result<Request, u16> {
    let mut head = Vec::new();
    let mut buffer = [0u8; 1024];
    while !head.windows(4).any(|window| window == b"\r\n\r\n") {
        if head.len() > MAX_HEAD_BYTES {
            return Err(431);
        }
        let read = stream.read(&mut buffer).map_err(|_| 400u16)?;
        if read == 0 {
            return Err(400);
        }
        head.extend_from_slice(&buffer[..read]);
    }
    let end = head.windows(4).position(|window| window == b"\r\n\r\n").unwrap_or(head.len());
    let text = std::str::from_utf8(&head[..end]).map_err(|_| 400u16)?;
    let mut lines = text.split("\r\n");
    let mut parts = lines.next().unwrap_or_default().split(' ');
    let (Some(method), Some(target), Some(version), None) = (parts.next(), parts.next(), parts.next(), parts.next()) else { return Err(400) };
    if !version.starts_with("HTTP/1.") {
        return Err(400);
    }
    let mut headers = Vec::new();
    for line in lines {
        let (name, value) = line.split_once(':').ok_or(400u16)?;
        headers.push((name.trim().to_ascii_lowercase(), value.trim().to_string()));
    }
    Ok(Request { method: method.to_string(), target: target.to_string(), headers })
}

/// Writes `response`; a HEAD request gets the GET answer's headers, its length included, without the body.
fn write_response(stream: &mut TcpStream, response: Response, head: bool) -> std::io::Result<()> {
    let mut out = BufWriter::new(stream);
    let length = match &response.body {
        Body::Empty => 0,
        Body::Bytes(bytes) => bytes.len() as u64,
        Body::File(_, length) => *length,
    };
    write!(out, "HTTP/1.1 {} {}\r\nContent-Length: {length}\r\nConnection: close\r\n", response.status, reason(response.status))?;
    for (name, value) in &response.headers {
        write!(out, "{name}: {value}\r\n")?;
    }
    out.write_all(b"\r\n")?;
    match response.body {
        _ if head => {}
        Body::Empty => {}
        Body::Bytes(bytes) => out.write_all(&bytes)?,
        Body::File(file, length) => {
            std::io::copy(&mut file.take(length), &mut out)?;
        }
    }
    out.flush()
}

/// The answer to `request` without a body for HEAD, as the tests read it.
#[cfg(test)]
fn respond(request: &Request, port: u16, routes: &Mutex<HashMap<String, Route>>) -> Response {
    let response = route(request, port, routes);
    if request.method == "HEAD" {
        return Response { body: Body::Empty, ..response };
    }
    response
}

/// What the route a request names holds, copied out so no lock is held while a file is read.
enum Found {
    /// The body, its policy and what may load it.
    Document(Arc<[u8]>, String, &'static str),
    Folder(PathBuf),
}

fn route(request: &Request, port: u16, routes: &Mutex<HashMap<String, Route>>) -> Response {
    let hosts: Vec<&str> = request.headers.iter().filter(|(name, _)| name == "host").map(|(_, value)| value.as_str()).collect();
    // A page that rebinds its own name to 127.0.0.1 still sends that name.
    if hosts.len() != 1 || !hosts[0].eq_ignore_ascii_case(&format!("127.0.0.1:{port}")) {
        return Response::status(403);
    }
    if request.method != "GET" && request.method != "HEAD" {
        return Response::status(405).with("Allow", "GET, HEAD");
    }
    // A service worker would outlive the page and answer for the whole origin.
    if request.header("service-worker").is_some() {
        return Response::status(403);
    }
    let path = request.target.split(['?', '#']).next().unwrap_or_default();
    let Some(rest) = path.strip_prefix('/') else { return Response::status(400) };
    let (id, rest) = rest.split_once('/').map_or((rest, None), |(id, rest)| (id, Some(rest)));
    let found = match routes.lock().unwrap().get(id).map(|route| &route.content) {
        Some(Content::Document { body, policy }) => Found::Document(body.clone(), policy.clone(), "iframe"),
        Some(Content::Page { body, policy }) => Found::Document(body.clone(), policy.clone(), "document"),
        Some(Content::Folder { root }) => Found::Folder(root.clone()),
        None => return Response::status(404),
    };
    match found {
        Found::Document(body, policy, place) => {
            if rest.is_some_and(|rest| !rest.is_empty()) {
                return Response::status(404);
            }
            // Only a frame gets the document, with the proof in it; a fetch or a top-level load does not, and the page
            // around it goes to no frame.
            if request.header("sec-fetch-dest") != Some(place) {
                return Response::status(403);
            }
            secure(Response { status: 200, headers: Vec::new(), body: Body::Bytes(body) }).with("Content-Type", "text/html; charset=utf-8").with("Content-Security-Policy", policy)
        }
        Found::Folder(root) => {
            let Some(rest) = rest else { return Response::status(301).with("Location", format!("/{id}/")) };
            folder_file(&root, id, rest)
        }
    }
}

fn secure(response: Response) -> Response {
    response.with("X-Content-Type-Options", "nosniff").with("Cache-Control", "no-store").with("Referrer-Policy", "no-referrer").with("Permissions-Policy", PERMISSIONS_POLICY)
}

/// One path segment, percent-decoded; None for one that is not a plain name in the folder.
pub fn decode_segment(segment: &str) -> Option<String> {
    let bytes = segment.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut ix = 0;
    while ix < bytes.len() {
        if bytes[ix] == b'%' {
            let hex = std::str::from_utf8(bytes.get(ix + 1..ix + 3)?).ok()?;
            decoded.push(u8::from_str_radix(hex, 16).ok()?);
            ix += 3;
        } else {
            decoded.push(bytes[ix]);
            ix += 1;
        }
    }
    let name = String::from_utf8(decoded).ok()?;
    let hidden = name.starts_with('.');
    let separator = name.contains(['/', '\\', '\0']);
    (!hidden && !separator).then_some(name)
}

fn folder_file(root: &Path, id: &str, rest: &str) -> Response {
    let mut path = root.to_path_buf();
    let segments: Vec<&str> = rest.split('/').collect();
    for (ix, segment) in segments.iter().enumerate() {
        // `a//b` and a trailing slash leave empty segments; the last one asks for the folder's index.
        if segment.is_empty() {
            if ix + 1 == segments.len() {
                path.push("index.html");
            }
            continue;
        }
        let Some(name) = decode_segment(segment) else { return Response::status(404) };
        path.push(name);
    }
    let Ok(canonical) = ade_core::workspace::canonicalize(&path) else { return Response::status(404) };
    // A symbolic link may point anywhere; only what resolves inside the folder, and to no hidden name there, is served.
    let Ok(inside) = canonical.strip_prefix(root) else { return Response::status(404) };
    if inside.components().any(|part| part.as_os_str().to_string_lossy().starts_with('.')) {
        return Response::status(404);
    }
    if canonical.is_dir() {
        return Response::status(301).with("Location", format!("/{id}/{}/", rest.trim_end_matches('/')));
    }
    let Ok(file) = File::open(&canonical) else { return Response::status(404) };
    let Ok(metadata) = file.metadata() else { return Response::status(404) };
    if !metadata.is_file() || !same_file(&metadata, &canonical) {
        return Response::status(404);
    }
    let mime = mime_type(&canonical);
    let response = secure(Response { status: 200, headers: Vec::new(), body: Body::File(file, metadata.len()) }).with("Content-Type", mime);
    match mime {
        "text/html; charset=utf-8" => response.with("Content-Security-Policy", HTML_POLICY),
        "image/svg+xml" | "application/xml" | "text/xml" => response.with("Content-Security-Policy", SVG_POLICY),
        _ => response,
    }
}

/// The opened file is still the one the checked path names, and not one a link swapped in since.
#[cfg(unix)]
fn same_file(opened: &std::fs::Metadata, path: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    std::fs::metadata(path).is_ok_and(|named| named.dev() == opened.dev() && named.ino() == opened.ino())
}

#[cfg(not(unix))]
fn same_file(_opened: &std::fs::Metadata, _path: &Path) -> bool {
    true
}

pub fn mime_type(path: &Path) -> &'static str {
    let extension = path.extension().and_then(|extension| extension.to_str()).unwrap_or_default().to_ascii_lowercase();
    match extension.as_str() {
        "html" | "htm" => "text/html; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "js" | "mjs" | "cjs" => "text/javascript; charset=utf-8",
        "json" | "map" => "application/json",
        "txt" | "md" => "text/plain; charset=utf-8",
        "csv" => "text/csv; charset=utf-8",
        "xml" => "application/xml",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "avif" => "image/avif",
        "ico" => "image/x-icon",
        "bmp" => "image/bmp",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        "ttf" => "font/ttf",
        "otf" => "font/otf",
        "wasm" => "application/wasm",
        "mp4" => "video/mp4",
        "webm" => "video/webm",
        "ogg" => "audio/ogg",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "pdf" => "application/pdf",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PORT: u16 = 4321;

    fn request(method: &str, target: &str, headers: &[(&str, &str)]) -> Request {
        let mut all = vec![("host".to_string(), format!("127.0.0.1:{PORT}"))];
        all.extend(headers.iter().map(|(name, value)| (name.to_string(), value.to_string())));
        Request { method: method.into(), target: target.into(), headers: all }
    }

    fn header<'a>(response: &'a Response, name: &str) -> Option<&'a str> {
        response.headers.iter().find(|(key, _)| key.eq_ignore_ascii_case(name)).map(|(_, value)| value.as_str())
    }

    fn body(response: Response) -> Vec<u8> {
        match response.body {
            Body::Empty => Vec::new(),
            Body::Bytes(bytes) => bytes.to_vec(),
            Body::File(mut file, _) => {
                let mut bytes = Vec::new();
                file.read_to_end(&mut bytes).unwrap();
                bytes
            }
        }
    }

    /// A folder with a page, its assets, a hidden file and links that point out of it, beside a secret.
    fn site() -> (PathBuf, PathBuf) {
        let base = std::env::temp_dir().join(format!("ade-t3-6517-browser-server-{}-{}", std::process::id(), random_id().unwrap()));
        let root = base.join("site");
        std::fs::create_dir_all(root.join("css")).unwrap();
        std::fs::create_dir_all(root.join("My Pages")).unwrap();
        std::fs::write(base.join("secret.txt"), "secret").unwrap();
        std::fs::write(root.join("index.html"), "<link rel=stylesheet href=css/site.css><img src=logo.svg>").unwrap();
        std::fs::write(root.join("css/site.css"), "body{}").unwrap();
        std::fs::write(root.join("logo.svg"), "<svg/>").unwrap();
        std::fs::write(root.join("My Pages/zażółć.html"), "<p>utf</p>").unwrap();
        std::fs::write(root.join(".env"), "TOKEN=1").unwrap();
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(base.join("secret.txt"), root.join("link.txt")).unwrap();
            std::os::unix::fs::symlink(&base, root.join("up")).unwrap();
            std::os::unix::fs::symlink(root.join("css/site.css"), root.join("inside.css")).unwrap();
            std::os::unix::fs::symlink(root.join(".env"), root.join("env.txt")).unwrap();
        }
        (base, ade_core::workspace::canonicalize(&root).unwrap())
    }

    fn routes(root: &Path) -> (Mutex<HashMap<String, Route>>, String) {
        let id = random_id().unwrap();
        let map = HashMap::from([(id.clone(), Route { content: Content::Folder { root: root.to_path_buf() }, window: "main".into(), tab: Some("t".into()) })]);
        (Mutex::new(map), id)
    }

    #[test]
    fn a_folder_route_serves_its_files_with_types_and_a_sandbox_for_html() {
        let (base, root) = site();
        let (routes, id) = routes(&root);
        let page = respond(&request("GET", &format!("/{id}/index.html"), &[]), PORT, &routes);
        assert_eq!(page.status, 200);
        assert_eq!(header(&page, "content-type"), Some("text/html; charset=utf-8"));
        assert_eq!(header(&page, "content-security-policy"), Some(HTML_POLICY));
        assert_eq!(header(&page, "x-content-type-options"), Some("nosniff"));
        assert_eq!(header(&page, "cache-control"), Some("no-store"));
        assert!(body(page).starts_with(b"<link"));
        let css = respond(&request("GET", &format!("/{id}/css/site.css?v=1"), &[]), PORT, &routes);
        assert_eq!((css.status, header(&css, "content-type")), (200, Some("text/css; charset=utf-8")));
        assert_eq!(header(&css, "content-security-policy"), None);
        let svg = respond(&request("GET", &format!("/{id}/logo.svg"), &[]), PORT, &routes);
        assert_eq!(header(&svg, "content-security-policy"), Some(SVG_POLICY));
        let utf = respond(&request("GET", &format!("/{id}/My%20Pages/za%C5%BC%C3%B3%C5%82%C4%87.html"), &[]), PORT, &routes);
        assert_eq!(body(utf), b"<p>utf</p>");
        let index = respond(&request("GET", &format!("/{id}/"), &[]), PORT, &routes);
        assert_eq!(index.status, 200);
        let folder = respond(&request("GET", &format!("/{id}/css"), &[]), PORT, &routes);
        assert_eq!((folder.status, header(&folder, "location")), (301, Some(format!("/{id}/css/").as_str())));
        #[cfg(unix)]
        assert_eq!(respond(&request("GET", &format!("/{id}/inside.css"), &[]), PORT, &routes).status, 200, "a link that stays inside is fine");
        let head = respond(&request("HEAD", &format!("/{id}/index.html"), &[]), PORT, &routes);
        assert_eq!(head.status, 200);
        assert!(matches!(head.body, Body::Empty));
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn nothing_outside_the_folder_or_hidden_in_it_is_served() {
        let (base, root) = site();
        let (routes, id) = routes(&root);
        for target in [
            format!("/{id}/../secret.txt"),
            format!("/{id}/%2e%2e/secret.txt"),
            format!("/{id}/css/%2e%2e%2f%2e%2e%2fsecret.txt"),
            format!("/{id}/..%2fsecret.txt"),
            format!("/{id}/.env"),
            format!("/{id}/%2eenv"),
            format!("/{id}/link.txt"),
            format!("/{id}/env.txt"),
            format!("/{id}/up/secret.txt"),
            format!("/{id}/css%5c..%5c..%5csecret.txt"),
            format!("/{id}/index.html%00.png"),
            format!("/{id}/%zz"),
            format!("/{id}/missing.html"),
            format!("/{}/index.html", random_id().unwrap()),
            "/index.html".to_string(),
        ] {
            let response = respond(&request("GET", &target, &[]), PORT, &routes);
            assert!(matches!(response.status, 400 | 404), "{target} answered {}", response.status);
            let body = body(response);
            assert!(!body.starts_with(b"secret") && !body.starts_with(b"TOKEN"), "{target}");
        }
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn another_host_a_write_or_a_service_worker_is_refused() {
        let (base, root) = site();
        let (routes, id) = routes(&root);
        let target = format!("/{id}/index.html");
        for host in ["localhost:4321", "127.0.0.1:1", "evil.example", "127.0.0.1"] {
            let mut rebound = request("GET", &target, &[]);
            rebound.headers[0].1 = host.into();
            assert_eq!(respond(&rebound, PORT, &routes).status, 403, "{host}");
        }
        let mut twice = request("GET", &target, &[]);
        twice.headers.push(("host".into(), "evil.example".into()));
        assert_eq!(respond(&twice, PORT, &routes).status, 403);
        let post = respond(&request("POST", &target, &[]), PORT, &routes);
        assert_eq!((post.status, header(&post, "allow")), (405, Some("GET, HEAD")));
        assert_eq!(respond(&request("GET", &target, &[("service-worker", "script")]), PORT, &routes).status, 403);
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn a_document_route_answers_only_its_frame() {
        let id = random_id().unwrap();
        let body_bytes: Arc<[u8]> = Arc::from(&b"<p>app</p>"[..]);
        let routes = Mutex::new(HashMap::from([(
            id.clone(),
            Route { content: Content::Document { body: body_bytes, policy: "sandbox allow-scripts allow-forms; default-src 'none'".into() }, window: "main".into(), tab: None },
        )]));
        let framed = respond(&request("GET", &format!("/{id}"), &[("sec-fetch-dest", "iframe")]), PORT, &routes);
        assert_eq!(framed.status, 200);
        assert_eq!(header(&framed, "content-security-policy"), Some("sandbox allow-scripts allow-forms; default-src 'none'"));
        assert_eq!(header(&framed, "permissions-policy"), Some(PERMISSIONS_POLICY));
        assert_eq!(header(&framed, "referrer-policy"), Some("no-referrer"));
        assert_eq!(body(framed), b"<p>app</p>");
        for dest in [Some("document"), Some("empty"), None] {
            let headers: Vec<(&str, &str)> = dest.map(|dest| ("sec-fetch-dest", dest)).into_iter().collect();
            assert_eq!(respond(&request("GET", &format!("/{id}"), &headers), PORT, &routes).status, 403, "{dest:?}");
        }
        assert_eq!(respond(&request("GET", &format!("/{id}/x"), &[("sec-fetch-dest", "iframe")]), PORT, &routes).status, 404);
    }

    #[test]
    fn segments_decode_to_plain_names_only() {
        assert_eq!(decode_segment("a%20b"), Some("a b".into()));
        assert_eq!(decode_segment("za%C5%BC"), Some("zaż".into()));
        for bad in ["%2e%2e", "..", ".git", "a%2fb", "a%5cb", "a%00", "%zz", "%e2%28"] {
            assert_eq!(decode_segment(bad), None, "{bad}");
        }
    }

    #[test]
    fn a_request_head_is_read_and_a_huge_or_broken_one_refused() {
        let mut ok = &b"GET /a/b HTTP/1.1\r\nHost: 127.0.0.1:1\r\nSec-Fetch-Dest: iframe\r\n\r\n"[..];
        let request = read_request(&mut ok).unwrap();
        assert_eq!((request.method.as_str(), request.target.as_str()), ("GET", "/a/b"));
        assert_eq!(request.header("sec-fetch-dest"), Some("iframe"));
        let mut huge = vec![b'a'; MAX_HEAD_BYTES + 2048];
        huge.extend_from_slice(b"\r\n\r\n");
        assert_eq!(read_request(&mut &huge[..]).err(), Some(431));
        assert_eq!(read_request(&mut &b"GET /\r\n\r\n"[..]).err(), Some(400));
        assert_eq!(read_request(&mut &b"GET / HTTP/2\r\n\r\n"[..]).err(), Some(400));
        assert_eq!(read_request(&mut &b"GET / HTTP/1.1\r\nno colon\r\n\r\n"[..]).err(), Some(400));
    }

    #[test]
    fn the_server_serves_a_route_and_its_head_over_loopback_tcp() {
        let (base, root) = site();
        let server = Server::start().unwrap();
        let id = server.add(Route { content: Content::Folder { root: root.clone() }, window: "main".into(), tab: None }).unwrap();
        let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, server.port())).unwrap();
        write!(stream, "GET /{id}/css/site.css HTTP/1.1\r\nHost: 127.0.0.1:{}\r\n\r\n", server.port()).unwrap();
        let mut answer = String::new();
        stream.read_to_string(&mut answer).unwrap();
        assert!(answer.starts_with("HTTP/1.1 200 OK\r\n"), "{answer}");
        assert!(answer.ends_with("\r\n\r\nbody{}"), "{answer}");
        assert!(answer.contains("Connection: close\r\n"));
        let mut head = TcpStream::connect((Ipv4Addr::LOCALHOST, server.port())).unwrap();
        write!(head, "HEAD /{id}/css/site.css HTTP/1.1\r\nHost: 127.0.0.1:{}\r\n\r\n", server.port()).unwrap();
        let mut answer = String::new();
        head.read_to_string(&mut answer).unwrap();
        assert!(answer.contains("Content-Length: 6\r\n") && answer.ends_with("\r\n\r\n"), "{answer}");
        server.remove_if(|route, _| route == id);
        let mut gone = TcpStream::connect((Ipv4Addr::LOCALHOST, server.port())).unwrap();
        write!(gone, "GET /{id}/index.html HTTP/1.1\r\nHost: 127.0.0.1:{}\r\n\r\n", server.port()).unwrap();
        let mut answer = String::new();
        gone.read_to_string(&mut answer).unwrap();
        assert!(answer.starts_with("HTTP/1.1 404 "), "{answer}");
        drop(server);
        std::fs::remove_dir_all(base).unwrap();
    }
}
