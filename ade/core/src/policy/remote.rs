//! A policy kept on a web server. The installed one only points at it: the address and the Ed25519 keys that may sign
//! it. What the address serves is a JWT, so nobody on the way, nor the user who owns the saved copy, can change it.

use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::process::Stdio;

use base64::Engine as _;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use ring::signature::{ED25519, Ed25519KeyPair, UnparsedPublicKey};
use serde::Deserialize;
use serde_json::{Map, Value, json};

const TYPE: &str = "agent-managed-policy+jwt";
/// The start waits for the download, so a server that does not answer gives way to the saved copy quickly.
const SECONDS: &str = "5";
const LIMIT: usize = 1024 * 1024;
/// What DER puts before the 32 bytes of an Ed25519 public key (RFC 8410).
const SPKI: &[u8] = b"\x30\x2a\x30\x05\x06\x03\x2b\x65\x70\x03\x21\x00";

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Remote {
    url: String,
    public_keys: Vec<String>,
    /// `false` starts without limits when neither a download nor a saved copy is usable. The user can bring that about.
    required: Option<bool>,
}

/// The `remote` of an installed policy, if it has one.
pub(super) fn pointer(doc: &Value) -> Result<Option<Remote>, String> {
    let Some(remote) = doc.get("remote") else { return Ok(None) };
    if doc.get("schemaVersion").is_none() {
        return Err("remote needs schemaVersion 1 and an organization".into());
    }
    if doc.get("settings").is_some() || doc.get("limits").is_some() {
        return Err("A policy has either remote or its own settings and limits, not both".into());
    }
    let mut remote: Remote = serde_json::from_value(remote.clone()).map_err(|error| format!("remote: {error}"))?;
    remote.url = address(&remote.url)?;
    if remote.public_keys.is_empty() || remote.public_keys.iter().any(|key| key.trim().is_empty()) {
        return Err("remote.publicKeys needs at least one key and no empty one".into());
    }
    Ok(Some(remote))
}

/// As the administrator wrote it: the signature names the same text.
fn address(raw: &str) -> Result<String, String> {
    let raw = raw.trim();
    let refused = "The address of a remote policy must be an HTTPS URL without credentials";
    let url = url::Url::parse(raw).map_err(|_| refused)?;
    if url.scheme() != "https" || url.host_str().is_none() || !url.username().is_empty() || url.password().is_some() || raw.contains(char::is_control) {
        return Err(refused.into());
    }
    Ok(raw.to_owned())
}

/// Without the query, which can hold a token.
fn shown(address: &str) -> String {
    address.split(['?', '#']).next().unwrap_or_default().to_owned()
}

pub(super) fn saved() -> PathBuf {
    std::env::home_dir().expect("a home directory").join(".agents/app/managed-policy.jwt")
}

/// The policy `doc` points at and where it lives, or `doc` itself when it points nowhere. Only the installed policy has
/// a `saved` copy to write and fall back to, so the check of a draft reports what is wrong with it.
pub(super) fn resolve(source: String, doc: Value, saved: Option<&Path>, download: impl Fn(&str) -> Result<String, String>) -> Result<(String, Value), String> {
    let Some(remote) = pointer(&doc).map_err(|error| format!("{source}: {error}"))? else { return Ok((source, doc)) };
    super::parse(doc.clone()).map_err(|error| format!("{source}: {error}"))?;
    match policy(&remote, saved, download) {
        Ok(policy) => Ok((shown(&remote.url), policy)),
        Err(error) if saved.is_some() && remote.required == Some(false) => {
            eprintln!("ade: no managed policy restrictions apply, the remote policy is unusable: {error}");
            Ok((source, doc))
        }
        Err(error) => Err(format!("Cannot use the managed policy {source} points at: {error}")),
    }
}

fn policy(remote: &Remote, saved: Option<&Path>, download: impl Fn(&str) -> Result<String, String>) -> Result<Value, String> {
    let mut keys = Vec::new();
    for (index, pem) in remote.public_keys.iter().enumerate() {
        match public_key(pem) {
            Some(key) => keys.push(key),
            // A typo in a new key must not disable the one it will replace.
            None => eprintln!("ade: key {} in remote.publicKeys of the managed policy is not an Ed25519 public key in PEM form and is ignored", index + 1),
        }
    }
    if keys.is_empty() {
        return Err("none of remote.publicKeys is an Ed25519 public key in PEM form".into());
    }
    let address = shown(&remote.url);
    let reason = match download(&remote.url).and_then(|token| Ok((verify(&token, &remote.url, &keys)?, token))) {
        Ok((policy, token)) => {
            if let Some(Err(error)) = saved.map(|path| save(path, &token)) {
                eprintln!("ade: could not save the managed policy: {error}");
            }
            return Ok(policy);
        }
        Err(reason) => reason,
    };
    let Some(path) = saved else { return Err(format!("{address}: {reason}")) };
    let copy = std::fs::read_to_string(path).ok().and_then(|token| verify(&token, &remote.url, &keys).ok());
    let policy = copy.ok_or_else(|| format!("{address}: {reason}, and no usable earlier copy is saved"))?;
    eprintln!("ade: using the saved managed policy, the current one at {address} is unusable: {reason}");
    Ok(policy)
}

fn save(path: &Path, token: &str) -> Result<(), String> {
    std::fs::create_dir_all(path.parent().expect("the store folder")).map_err(|error| error.to_string())?;
    crate::store::write_private_bytes(path, token.as_bytes())
}

/// The policy in `token`, when one of `keys` signed it for `url` and this version can enforce all of it.
fn verify(token: &str, url: &str, keys: &[Vec<u8>]) -> Result<Value, String> {
    let policy = claims(token.trim(), url, keys).ok_or("it is not signed for this URL by a pinned key")?;
    if policy.get("remote").is_some() {
        return Err("a remote policy cannot point at another one".into());
    }
    if policy.get("schemaVersion").is_none() {
        return Err("it has no schemaVersion".into());
    }
    super::parse(policy.clone())?;
    Ok(policy)
}

fn claims(token: &str, url: &str, keys: &[Vec<u8>]) -> Option<Value> {
    let (signed, signature) = token.rsplit_once('.')?;
    let (header, payload) = signed.split_once('.')?;
    let signature = URL_SAFE_NO_PAD.decode(signature).ok()?;
    if !keys.iter().any(|key| UnparsedPublicKey::new(&ED25519, key).verify(signed.as_bytes(), &signature).is_ok()) {
        return None;
    }
    let header = object(header)?;
    let kind = header.get("typ")?.as_str()?.to_ascii_lowercase();
    // `crit` and `b64` change how a token is read, so a token with one is refused instead of misread.
    if header.get("alg")? != "EdDSA" || kind.strip_prefix("application/").unwrap_or(&kind) != TYPE || header.contains_key("crit") || header.contains_key("b64") {
        return None;
    }
    let mut claims = object(payload)?;
    let audience = claims.remove("aud")?;
    let named = audience == url || audience.as_array().is_some_and(|all| all.iter().any(|one| one == url));
    named.then_some(Value::Object(claims))
}

fn object(segment: &str) -> Option<Map<String, Value>> {
    let text = URL_SAFE_NO_PAD.decode(segment).ok()?;
    match serde_json::from_slice::<super::Document>(&text).ok()?.0 {
        Value::Object(object) => Some(object),
        _ => None,
    }
}

fn public_key(text: &str) -> Option<Vec<u8>> {
    let der = pem(text, "PUBLIC KEY")?;
    der.strip_prefix(SPKI).filter(|key| key.len() == 32).map(<[u8]>::to_vec)
}

fn pem(text: &str, label: &str) -> Option<Vec<u8>> {
    let body = text.trim().strip_prefix(&format!("-----BEGIN {label}-----"))?.strip_suffix(&format!("-----END {label}-----"))?;
    STANDARD.decode(body.split_whitespace().collect::<String>()).ok()
}

/// The text to publish at `url`: the policy `doc` signed with an Ed25519 private key in PKCS#8 PEM.
pub fn sign(doc: &Value, url: &str, private_key: &str) -> Result<String, String> {
    let url = address(url)?;
    if doc.get("remote").is_some() || doc.get("schemaVersion").is_none() {
        return Err("Only a policy with schemaVersion and no remote can be signed".into());
    }
    super::parse(doc.clone())?;
    // openssl writes the first version of PKCS#8, which holds no public key to check the private one against.
    let key = pem(private_key, "PRIVATE KEY").and_then(|der| Ed25519KeyPair::from_pkcs8_maybe_unchecked(&der).ok());
    let key = key.ok_or("The key is not an Ed25519 private key in PEM form. Make one with: openssl genpkey -algorithm ed25519")?;
    let mut claims = doc.clone();
    claims["aud"] = url.into();
    let encode = |value: Value| URL_SAFE_NO_PAD.encode(value.to_string());
    let signed = format!("{}.{}", encode(json!({"alg": "EdDSA", "typ": TYPE})), encode(claims));
    Ok(format!("{signed}.{}", URL_SAFE_NO_PAD.encode(key.sign(signed.as_bytes()))))
}

pub(super) fn download(url: &str) -> Result<String, String> {
    fetch(url, "=https").ok_or_else(|| "it cannot be downloaded".into())
}

/// The system's `curl`, which follows no redirect here. It reads the address on stdin: other programs see arguments.
fn fetch(url: &str, scheme: &str) -> Option<String> {
    let url = url::Url::parse(url).ok()?.as_str().replace('\\', "\\\\").replace('"', "\\\"");
    let arguments = ["-q", "-sS", "-g", "--proto", scheme, "--max-time", SECONDS, "-o", "-", "-w", "\n%{http_code}", "--config", "-"];
    let mut child = crate::agents::command("curl").args(arguments).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    let asked = child.stdin.take()?.write_all(format!("url = \"{url}\"\n").as_bytes());
    let most = LIMIT + "\n200".len();
    let mut answer = Vec::new();
    let read = child.stdout.take()?.take(most as u64 + 1).read_to_end(&mut answer);
    let whole = answer.len() <= most;
    if !whole {
        let _ = child.kill();
    }
    let ended = child.wait().ok()?.success();
    if asked.is_err() || read.is_err() || !whole || !ended {
        return None;
    }
    let answer = String::from_utf8(answer).ok()?;
    let (body, status) = answer.rsplit_once('\n')?;
    status.starts_with('2').then(|| body.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ring::rand::SystemRandom;
    use ring::signature::KeyPair as _;
    use std::cell::Cell;
    use std::net::TcpListener;

    const URL: &str = "https://it.example.org/agent.jwt";

    /// A new key pair, private and public, in PEM.
    fn pair() -> (String, String) {
        let der = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).unwrap();
        let public = [SPKI, Ed25519KeyPair::from_pkcs8(der.as_ref()).unwrap().public_key().as_ref()].concat();
        let pem = |label: &str, der: &[u8]| format!("-----BEGIN {label}-----\n{}\n-----END {label}-----\n", STANDARD.encode(der));
        (pem("PRIVATE KEY", der.as_ref()), pem("PUBLIC KEY", &public))
    }

    fn strict() -> Value {
        json!({"schemaVersion": 1, "organization": "Orchard", "limits": {"telemetry": false}})
    }

    fn pointing(keys: &[&str], required: Option<bool>) -> Value {
        let mut doc = json!({"schemaVersion": 1, "organization": "Orchard", "remote": {"url": URL, "publicKeys": keys}});
        if let Some(required) = required {
            doc["remote"]["required"] = required.into();
        }
        doc
    }

    /// Signs any claims, also those `sign` refuses.
    fn forge(private: &str, header: Value, claims: Value) -> String {
        let key = Ed25519KeyPair::from_pkcs8_maybe_unchecked(&pem(private, "PRIVATE KEY").unwrap()).unwrap();
        let signed = format!("{}.{}", URL_SAFE_NO_PAD.encode(header.to_string()), URL_SAFE_NO_PAD.encode(claims.to_string()));
        format!("{signed}.{}", URL_SAFE_NO_PAD.encode(key.sign(signed.as_bytes())))
    }

    fn served(body: Option<String>) -> impl Fn(&str) -> Result<String, String> {
        move |_| body.clone().ok_or_else(|| "it cannot be downloaded".into())
    }

    #[test]
    fn only_a_policy_signed_for_its_address_applies_and_the_last_good_copy_replaces_a_bad_one() {
        let home = tempfile::tempdir().unwrap();
        let copy = home.path().join("app/managed-policy.jwt");
        let (admin, next, user) = (pair(), pair(), pair());
        let pinned = [admin.1.as_str(), next.1.as_str()];
        let apply = |body: Option<&str>, required: Option<bool>, saved: bool| {
            let pointer = pointing(&pinned, required);
            let (source, found) = resolve("file".into(), pointer.clone(), saved.then_some(&*copy), served(body.map(str::to_owned)))?;
            assert_eq!(source, if found == pointer { "file" } else { URL });
            Ok::<_, String>(found)
        };
        let good = sign(&strict(), URL, &admin.0).unwrap();
        let changed = {
            let parts: Vec<_> = good.split('.').collect();
            let lax = json!({"schemaVersion": 1, "organization": "Orchard", "aud": URL}).to_string();
            format!("{}.{}.{}", parts[0], URL_SAFE_NO_PAD.encode(lax), parts[2])
        };
        let newer = json!({"schemaVersion": 1, "organization": "Orchard", "limits": {"unknown": false}, "aud": URL});
        let header = json!({"alg": "EdDSA", "typ": TYPE});
        let unusable = [
            None,
            Some("<html>Sign in to the network</html>".to_owned()),
            Some(changed),
            Some(sign(&strict(), URL, &user.0).unwrap()),
            Some(sign(&strict(), "https://it.example.org/laxer.jwt", &admin.0).unwrap()),
            Some(forge(&admin.0, header.clone(), newer)),
            Some(forge(&admin.0, header.clone(), json!({"schemaVersion": 1, "organization": "Orchard"}))),
            Some(forge(&admin.0, header.clone(), json!({"schemaVersion": 1, "organization": "Orchard", "aud": URL, "exp": 4_102_444_800_u64}))),
            Some(forge(&admin.0, header.clone(), json!({"max_mode": "full-access", "aud": URL}))),
            Some(forge(&admin.0, header, json!({"schemaVersion": 1, "organization": "Orchard", "remote": {"url": URL, "publicKeys": [user.1]}, "aud": URL}))),
            Some(forge(&admin.0, json!({"alg": "EdDSA", "typ": "JWT"}), json!({"schemaVersion": 1, "organization": "Orchard", "aud": URL}))),
            Some(forge(&admin.0, json!({"alg": "EdDSA", "typ": TYPE, "crit": ["exp"]}), json!({"schemaVersion": 1, "organization": "Orchard", "aud": URL}))),
        ];

        for body in &unusable {
            assert!(apply(body.as_deref(), None, true).unwrap_err().contains("no usable earlier copy"), "{body:?}");
            assert!(apply(body.as_deref(), Some(true), true).is_err());
            assert_eq!(apply(body.as_deref(), Some(false), true).unwrap(), pointing(&pinned, Some(false)));
        }
        assert!(!copy.exists());

        // The check of a draft saves nothing and forgives nothing.
        assert_eq!(apply(Some(&good), None, false).unwrap(), strict());
        assert!(!copy.exists());

        assert_eq!(apply(Some(&good), None, true).unwrap(), strict());
        for body in &unusable {
            assert_eq!(apply(body.as_deref(), None, true).unwrap(), strict());
            assert_eq!(apply(body.as_deref(), Some(false), true).unwrap(), strict());
            assert!(apply(body.as_deref(), Some(false), false).is_err());
        }

        let replaced = json!({"schemaVersion": 1, "organization": "Orchard", "limits": {"telemetry": true}});
        assert_eq!(apply(Some(&sign(&replaced, URL, &next.0).unwrap()), None, true).unwrap(), replaced);
        assert_eq!(apply(None, None, true).unwrap(), replaced);

        // The user owns the copy: one they sign, or move from another address, counts as none.
        for forged in [sign(&strict(), URL, &user.0).unwrap(), sign(&strict(), "https://it.example.org/laxer.jwt", &admin.0).unwrap()] {
            std::fs::write(&copy, forged).unwrap();
            assert!(apply(None, None, true).is_err());
            assert_eq!(apply(None, Some(false), true).unwrap(), pointing(&pinned, Some(false)));
        }
    }

    #[test]
    fn a_mistyped_key_leaves_the_others_working_and_none_left_stops_the_start() {
        let home = tempfile::tempdir().unwrap();
        let (private, public) = pair();
        let good = sign(&strict(), URL, &private).unwrap();
        let apply = |keys: &[&str], required| resolve("file".into(), pointing(keys, required), Some(&home.path().join("copy")), served(Some(good.clone()))).map(|(_, doc)| doc);
        assert_eq!(apply(&["not a key", &public], None).unwrap(), strict());
        assert!(apply(&["not a key"], None).is_err());
        assert_eq!(apply(&["not a key"], Some(false)).unwrap(), pointing(&["not a key"], Some(false)));
    }

    #[test]
    fn a_pointer_holds_no_policy_of_its_own_and_is_checked_before_anything_is_downloaded() {
        let (_, public) = pair();
        let asked = Cell::new(false);
        let refused = |change: &dyn Fn(&mut Value)| {
            let mut doc = pointing(&[&public], Some(false));
            change(&mut doc);
            assert!(crate::policy::parse(doc.clone()).is_err(), "{doc}");
            let ask = |_: &str| {
                asked.set(true);
                Err(String::new())
            };
            assert!(resolve("file".into(), doc, Some(Path::new("/no/copy")), ask).is_err());
        };
        refused(&|doc| doc["settings"] = json!({}));
        refused(&|doc| doc["limits"] = json!({}));
        refused(&|doc| doc["unknown"] = json!(1));
        refused(&|doc| doc["schemaVersion"] = json!(2));
        refused(&|doc| drop(doc.as_object_mut().unwrap().remove("schemaVersion")));
        refused(&|doc| doc["remote"] = Value::Null);
        refused(&|doc| doc["remote"]["publicKeys"] = json!([]));
        refused(&|doc| doc["remote"]["publicKeys"] = json!([" "]));
        refused(&|doc| doc["remote"]["key"] = json!("x"));
        for url in ["http://it.example.org/agent.jwt", "https://u:p@it.example.org/", "file:///etc/agent/policy.jwt", ""] {
            refused(&|doc| doc["remote"]["url"] = url.into());
        }
        assert!(!asked.get());
        let free = crate::policy::parse(pointing(&[&public], None)).unwrap();
        assert_eq!(free, crate::policy::Policy { organization: "Orchard".into(), ..Default::default() });
    }

    /// Made by openssl from the key pair of RFC 8032, test 1. `cli/src/mcp/managed/remote.rs` reads the same one.
    #[test]
    fn a_token_another_program_signed_is_read() {
        let key = "-----BEGIN PUBLIC KEY-----\nMCowBQYDK2VwAyEA11qYAYKxCrfVS/7TyWQHOg7hcvPapiMlrwIaaPcHURo=\n-----END PUBLIC KEY-----\n";
        let token = "eyJhbGciOiJFZERTQSIsInR5cCI6ImFnZW50LW1hbmFnZWQtcG9saWN5K2p3dCJ9.eyJzY2hlbWFWZXJzaW9uIjoxLCJvcmdhbml6YXRpb24iOiJPcmNoYXJkIiwibGltaXRzIjp7Im1jcEdhdGV3YXkiOmZhbHNlfSwiYXVkIjoiaHR0cHM6Ly9pdC5leGFtcGxlLm9yZy9hZ2VudC5qd3QifQ.TFnI8WvCy1YvW4NpWbdSvSBLCSKjren63DrxdrUwCeVk-PUmeDmhBQgJMuR7GlvVAHyCbXBaQu_ITeZIyUhQAg";
        let policy = verify(token, URL, &[public_key(key).unwrap()]).unwrap();
        assert_eq!(policy["limits"]["mcpGateway"], false);
    }

    #[test]
    fn signing_refuses_what_no_computer_would_accept_and_never_shows_the_key() {
        let (private, public) = pair();
        assert!(sign(&pointing(&[&public], None), URL, &private).is_err());
        assert!(sign(&json!({"max_mode": "ask"}), URL, &private).is_err());
        assert!(sign(&json!({"schemaVersion": 1, "organization": "Orchard", "limits": {"unknown": 1}}), URL, &private).is_err());
        assert!(sign(&strict(), "http://it.example.org/", &private).is_err());
        let broken = private.replace("PRIVATE KEY", "EC PRIVATE KEY");
        let error = sign(&strict(), URL, &broken).unwrap_err();
        assert!(!error.contains(private.lines().nth(1).unwrap()));
    }

    #[test]
    fn a_query_stays_out_of_what_is_shown() {
        assert_eq!(shown("https://it.example.org/agent.jwt?token=secret#x"), URL);
    }

    #[test]
    fn a_redirect_an_error_and_an_answer_past_the_limit_are_not_a_policy() {
        let answer = |head: &str, body: &str| {
            let server = TcpListener::bind("127.0.0.1:0").unwrap();
            let url = format!("http://{}/agent.jwt", server.local_addr().unwrap());
            let text = format!("HTTP/1.1 {head}\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}", body.len());
            let serving = std::thread::spawn(move || {
                let (mut stream, _) = server.accept().unwrap();
                let _ = stream.read(&mut [0; 4096]);
                let _ = stream.write_all(text.as_bytes());
                server
            });
            let got = fetch(&url, "=http");
            let server = serving.join().unwrap();
            server.set_nonblocking(true).unwrap();
            assert!(server.accept().is_err(), "one request only");
            got
        };
        assert_eq!(answer("200 OK", "a.b.c\n").as_deref(), Some("a.b.c\n"));
        assert_eq!(answer("302 Found\r\nLocation: /other.jwt", "a.b.c"), None);
        assert_eq!(answer("404 Not Found", "a.b.c"), None);
        assert_eq!(answer("200 OK", &"a".repeat(LIMIT)).map(|body| body.len()), Some(LIMIT));
        assert_eq!(answer("200 OK", &"a".repeat(LIMIT + 1)), None);
        assert!(download("http://127.0.0.1:9/agent.jwt").is_err());
    }
}
