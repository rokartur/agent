//! The pages and files the listener serves beside the API: the mobile client of the app's bundle when the build
//! carries one, and a small pairing page of its own when it does not. Nothing here needs a token and nothing here
//! says anything about this computer: the files are the same for everyone, and a page learns what it shows from the
//! API, as the client it is. The window's own page (`index.html`) is not among them.

use super::api::Context;
use super::http::{Head, Response};

const PAIR_HTML: &str = include_str!("pair.html");
const PAIR_CSS: &str = include_str!("pair.css");
const PAIR_JS: &str = include_str!("pair.js");

/// The mobile client's page in the bundle.
const MOBILE: &str = "mobile.html";

/// What the mobile client may load: its own files, and nothing from anywhere else.
const MOBILE_CSP: &str = "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; media-src 'self' data: blob:; font-src 'self' data:; connect-src 'self'; worker-src 'self'; manifest-src 'self'; frame-src 'none'; object-src 'none'; base-uri 'none'; form-action 'self'; frame-ancestors 'none'";
/// The pairing page needs less.
const PAIR_CSP: &str = "default-src 'none'; script-src 'self'; style-src 'self'; connect-src 'self'; img-src 'self' data:; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";
const HASHED: &str = "public, max-age=31536000, immutable";

/// What a path outside the API is.
#[derive(Debug, PartialEq, Eq)]
enum Served {
    /// The client's page: the bundle's mobile client, or the pairing page.
    Page,
    /// A file of the pairing page.
    Own(&'static str, &'static str),
    /// A file of the bundle, by its path there.
    Bundle(String),
}

/// One segment of a bundle path: a plain file name, never a way up or a hidden file.
fn plain(segment: &str) -> bool {
    !segment.is_empty() && !segment.starts_with('.') && segment.len() <= 200 && segment.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_' | b'~' | b'@' | b'+'))
}

fn route(path: &str) -> Option<Served> {
    match path {
        "/" | "/pair" | "/mobile.html" => return Some(Served::Page),
        "/client-access/pair.css" => return Some(Served::Own("text/css; charset=utf-8", PAIR_CSS)),
        "/client-access/pair.js" => return Some(Served::Own("text/javascript; charset=utf-8", PAIR_JS)),
        _ => {}
    }
    let rest = path.strip_prefix('/')?;
    let nested = rest.strip_prefix("assets/").or_else(|| rest.strip_prefix("licenses/"));
    let listed = match nested {
        // The bundle's hashed files and the licenses of what it is built from.
        Some(inner) => inner.split('/').all(plain),
        // The mobile client's own files beside its page: its manifest, its service worker, its icons.
        None => rest.starts_with("mobile") && plain(rest),
    };
    listed.then(|| Served::Bundle(rest.to_string()))
}

/// Whether `path` is one this module answers, so no mounted module takes it over.
pub fn is_built_in(path: &str) -> bool {
    route(path).is_some()
}

/// The type a file is served as, by its name: with `nosniff` on every answer a wrong one is a broken page.
fn mime_of(path: &str, guessed: &str) -> String {
    let known = match path.rsplit('.').next().unwrap_or_default() {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" | "map" => "application/json",
        "webmanifest" => "application/manifest+json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "ico" => "image/x-icon",
        "woff2" => "font/woff2",
        "woff" => "font/woff",
        "ttf" => "font/ttf",
        "wasm" => "application/wasm",
        "txt" | "md" => "text/plain; charset=utf-8",
        _ => guessed,
    };
    known.to_string()
}

fn html(body: Vec<u8>, csp: &'static str) -> Response {
    Response::bytes("text/html; charset=utf-8", body).with("Content-Security-Policy", csp).with("Cache-Control", "no-cache")
}

/// Answers a request outside the API.
pub fn serve(context: &Context, head: &Head) -> Response {
    let nothing = || Response::bytes("text/plain; charset=utf-8", b"Not found\n".to_vec()).with("Cache-Control", "no-store").status(404);
    let Some(served) = route(&head.path) else { return nothing() };
    if !matches!(head.method.as_str(), "GET" | "HEAD") {
        return Response::error(405, "method_not_allowed", "This address does not take that kind of request.").with("Allow", "GET, HEAD");
    }
    match served {
        Served::Page => match context.asset(MOBILE) {
            Some((bytes, _)) => html(bytes, MOBILE_CSP),
            None => html(PAIR_HTML.as_bytes().to_vec(), PAIR_CSP),
        },
        Served::Own(mime, text) => Response::bytes(mime, text.as_bytes().to_vec()).with("Cache-Control", "no-cache"),
        Served::Bundle(path) => match context.asset(&path) {
            Some((bytes, guessed)) => {
                let response = Response::bytes(&mime_of(&path, &guessed), bytes).with("Cache-Control", if path.starts_with("assets/") { HASHED } else { "no-cache" });
                // A page of the bundle gets the page's rules, whichever name it has.
                if path.ends_with(".html") { response.with("Content-Security-Policy", MOBILE_CSP) } else { response }
            }
            None => nothing(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client_access::api::Assets;
    use crate::client_access::backend::{Backend, Done, Failure, Reply};
    use std::sync::Arc;

    struct Nobody;

    impl Backend for Nobody {
        fn call(&self, _: &str, _: serde_json::Value) -> Result<Reply, Failure> {
            Err(Failure::Refused("not here".into()))
        }
        fn send_prompt(&self, _: String, _: String, _: Vec<String>, _: Done) -> Result<(), Failure> {
            Err(Failure::Refused("not here".into()))
        }
        fn private(&self, _: &str) -> bool {
            true
        }
        fn working(&self, _: &str) -> bool {
            unreachable!()
        }
        fn modes(&self, _: &str) -> (String, Option<ade_core::event::ConfigOption>) {
            (String::new(), None)
        }
        fn project(&self, _: &str) -> bool {
            false
        }
        fn blobs(&self) -> std::path::PathBuf {
            std::path::PathBuf::new()
        }
        fn name(&self) -> String {
            "Test Mac".into()
        }
    }

    fn get(context: &Context, path: &str) -> Response {
        post(context, "GET", path)
    }

    fn post(context: &Context, method: &str, path: &str) -> Response {
        let request = format!("{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:4000\r\n\r\n");
        let head = crate::client_access::http::read_head(&mut request.as_bytes()).unwrap();
        serve(context, &head)
    }

    fn context(root: &std::path::Path, files: &'static [(&'static str, &'static str)]) -> Arc<Context> {
        let context = Context::with_clock(root, Box::new(|| 1_800_000_000_000));
        let assets: Assets = Box::new(move |path| files.iter().find(|(name, _)| *name == path).map(|(_, text)| (text.as_bytes().to_vec(), "application/octet-stream".to_string())));
        context.attach(Arc::new(Nobody), assets, Box::new(|| {}));
        context
    }

    const BUNDLE: &[(&str, &str)] = &[
        ("mobile.html", "<!doctype html><title>Agent</title>"),
        ("index.html", "<!doctype html><title>The window</title>"),
        ("assets/mobile-abc123.js", "export {}"),
        ("mobile.webmanifest", "{}"),
        ("mobile-sw.js", "self.skipWaiting()"),
        ("mobile-icon.svg", "<svg/>"),
        ("licenses/react.txt", "MIT"),
    ];

    #[test]
    fn without_a_mobile_client_in_the_build_the_address_opens_the_pairing_page() {
        let root = tempfile::tempdir().unwrap();
        let context = context(root.path(), &[]);
        for path in ["/", "/pair", "/mobile.html"] {
            let page = get(&context, path);
            assert_eq!(page.status, 200, "{path}");
            assert!(String::from_utf8_lossy(&page.body).contains("Pair with Agent"));
            assert_eq!(page.header("Content-Security-Policy"), Some(PAIR_CSP));
            assert_eq!(page.header("Cache-Control"), Some("no-cache"));
        }
        let script = get(&context, "/client-access/pair.js");
        assert_eq!((script.status, script.header("Content-Type")), (200, Some("text/javascript; charset=utf-8")));
        assert_eq!(get(&context, "/client-access/pair.css").header("Content-Type"), Some("text/css; charset=utf-8"));
        // The page's script holds no secret and reads the code from the link's fragment, which no server sees.
        let text = String::from_utf8_lossy(&script.body).into_owned();
        assert!(text.contains("location.hash") && text.contains("replaceState"), "the code leaves the address bar once read");
        assert!(text.contains(r#"var API = "/client/v1";"#) && text.contains(r#""/pair""#), "it pairs through the API of this listener, by a path of its own origin");
        assert!(!text.contains("localStorage") && !text.contains("sessionStorage") && !text.contains("document.cookie"), "the page keeps nothing itself");
    }

    #[test]
    fn the_bundles_mobile_client_is_served_with_its_own_rules_and_the_windows_page_is_not() {
        let root = tempfile::tempdir().unwrap();
        let context = context(root.path(), BUNDLE);
        for path in ["/", "/pair", "/mobile.html"] {
            let page = get(&context, path);
            assert_eq!(String::from_utf8_lossy(&page.body), "<!doctype html><title>Agent</title>", "{path}");
            assert_eq!(page.header("Content-Security-Policy"), Some(MOBILE_CSP));
            assert_eq!(page.header("Content-Type"), Some("text/html; charset=utf-8"));
            assert_eq!(page.header("Cache-Control"), Some("no-cache"));
        }
        let script = get(&context, "/assets/mobile-abc123.js");
        assert_eq!((script.status, script.header("Content-Type"), script.header("Cache-Control")), (200, Some("text/javascript; charset=utf-8"), Some(HASHED)));
        assert_eq!(get(&context, "/mobile.webmanifest").header("Content-Type"), Some("application/manifest+json"));
        assert_eq!(get(&context, "/mobile-sw.js").header("Cache-Control"), Some("no-cache"), "a new worker is found at once");
        assert_eq!(get(&context, "/mobile-icon.svg").header("Content-Type"), Some("image/svg+xml"));
        assert_eq!(get(&context, "/licenses/react.txt").status, 200);
        // What the bundle holds for the window stays in the window.
        for path in [
            "/index.html",
            "/index",
            "/assets/../index.html",
            "/assets/%2e%2e/index.html",
            "/assets//mobile-abc123.js",
            "/assets/.hidden",
            "/mobile/../index.html",
            "/licenses/../index.html",
            "/unknown",
            "/assets/",
            "/client-access/",
            "/client-access/pair.html",
            "/mobile.html/extra",
        ] {
            // A missing fixture also returns 404. Check the route before any resource lookup.
            assert!(!is_built_in(path), "{path}");
            let refused = get(&context, path);
            assert_eq!(refused.status, 404, "{path}");
            assert!(!String::from_utf8_lossy(&refused.body).contains("The window"), "{path}");
        }
        assert_eq!(get(&context, "/assets/missing.js").status, 404);
        assert_eq!(get(&context, "/mobile-share").status, 404, "the share target is the service worker's");
    }

    #[test]
    fn a_page_is_read_never_written() {
        let root = tempfile::tempdir().unwrap();
        let context = context(root.path(), BUNDLE);
        for method in ["POST", "PUT", "DELETE", "PATCH", "OPTIONS"] {
            let refused = post(&context, method, "/pair");
            assert_eq!((refused.status, refused.header("Allow")), (405, Some("GET, HEAD")), "{method}");
        }
        assert_eq!(post(&context, "POST", "/unknown").status, 404);
        assert_eq!(post(&context, "HEAD", "/mobile.html").status, 200);
    }

    #[test]
    fn only_the_listed_paths_are_built_in() {
        for path in ["/", "/pair", "/mobile.html", "/mobile-sw.js", "/assets/a.js", "/licenses/a.txt", "/client-access/pair.js"] {
            assert!(is_built_in(path), "{path}");
        }
        for path in ["/mcp", "/.well-known/oauth-authorization-server", "/oauth/token", "/index.html", "/client/v1/me", "/assets", "/mobile/x"] {
            assert!(!is_built_in(path), "{path}");
        }
    }
}
