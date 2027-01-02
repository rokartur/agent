//! A policy that only points at a signed one on a web server (`ade/core/src/policy/remote.rs`). Agent's window downloads
//! that one when it starts and saves it here; this reads the copy and checks it again, since the user owns the file.

use std::path::{Path, PathBuf};

use ring::signature::{ED25519, UnparsedPublicKey};
use serde_json::Value;

use super::Source;

const TYPE: &str = "agent-managed-policy+jwt";
/// What DER puts before the 32 bytes of an Ed25519 public key (RFC 8410).
const SPKI: &[u8] = b"\x30\x2a\x30\x05\x06\x03\x2b\x65\x70\x03\x21\x00";

pub(super) fn saved() -> Option<PathBuf> {
    Some(std::env::home_dir()?.join(".agents/app/managed-policy.jwt"))
}

/// The policy that applies for an installed one: itself, or the copy of the policy it points at.
pub(super) fn follow(policy: Value, copy: Option<&Path>) -> Source {
    let Some(remote) = policy.get("remote") else { return Ok(Some(policy)) };
    let (Some(url), Some(keys), None, None) = (remote["url"].as_str(), remote["publicKeys"].as_array(), policy.get("settings"), policy.get("limits")) else { return Err(()) };
    let keys: Vec<_> = keys.iter().filter_map(|key| public_key(key.as_str()?)).collect();
    let token = copy.and_then(|path| std::fs::read_to_string(path).ok());
    match token.and_then(|token| claims(token.trim(), url.trim(), &keys)) {
        Some(signed) => Ok(Some(signed)),
        None if remote["required"] == false => Ok(None),
        None => Err(()),
    }
}

fn claims(token: &str, url: &str, keys: &[Vec<u8>]) -> Option<Value> {
    let (signed, signature) = token.rsplit_once('.')?;
    let (header, payload) = signed.split_once('.')?;
    let signature = decode(signature)?;
    if !keys.iter().any(|key| UnparsedPublicKey::new(&ED25519, key).verify(signed.as_bytes(), &signature).is_ok()) {
        return None;
    }
    let header: Value = serde_json::from_slice(&decode(header)?).ok()?;
    let kind = header["typ"].as_str()?.to_ascii_lowercase();
    if header["alg"] != "EdDSA" || kind.strip_prefix("application/").unwrap_or(&kind) != TYPE || header.get("crit").is_some() || header.get("b64").is_some() {
        return None;
    }
    let mut claims: Value = serde_json::from_slice(&decode(payload)?).ok()?;
    let audience = claims.as_object_mut()?.remove("aud")?;
    let named = audience == url || audience.as_array().is_some_and(|all| all.iter().any(|one| one == url));
    // The window refuses any other key, such as a second `remote` or an `exp` it would not enforce.
    let known = claims.as_object()?.keys().all(|key| matches!(key.as_str(), "schemaVersion" | "organization" | "supportUrl" | "settings" | "limits"));
    (named && known && claims["schemaVersion"] == 1).then_some(claims)
}

fn decode(segment: &str) -> Option<Vec<u8>> {
    crate::image::unbase64(&segment.replace('-', "+").replace('_', "/"))
}

fn public_key(pem: &str) -> Option<Vec<u8>> {
    let body = pem.trim().strip_prefix("-----BEGIN PUBLIC KEY-----")?.strip_suffix("-----END PUBLIC KEY-----")?;
    let der = crate::image::unbase64(&body.split_whitespace().collect::<String>())?;
    der.strip_prefix(SPKI).filter(|key| key.len() == 32).map(<[u8]>::to_vec)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const URL: &str = "https://it.example.org/agent.jwt";
    /// Made by openssl from the key pair of RFC 8032, test 1. `ade/core/src/policy/remote.rs` reads the same token.
    const KEY: &str = "-----BEGIN PUBLIC KEY-----\nMCowBQYDK2VwAyEA11qYAYKxCrfVS/7TyWQHOg7hcvPapiMlrwIaaPcHURo=\n-----END PUBLIC KEY-----\n";
    const TOKEN: &str = "eyJhbGciOiJFZERTQSIsInR5cCI6ImFnZW50LW1hbmFnZWQtcG9saWN5K2p3dCJ9.eyJzY2hlbWFWZXJzaW9uIjoxLCJvcmdhbml6YXRpb24iOiJPcmNoYXJkIiwibGltaXRzIjp7Im1jcEdhdGV3YXkiOmZhbHNlfSwiYXVkIjoiaHR0cHM6Ly9pdC5leGFtcGxlLm9yZy9hZ2VudC5qd3QifQ.TFnI8WvCy1YvW4NpWbdSvSBLCSKjren63DrxdrUwCeVk-PUmeDmhBQgJMuR7GlvVAHyCbXBaQu_ITeZIyUhQAg";

    fn pointer(url: &str, keys: &[&str]) -> Value {
        json!({"schemaVersion": 1, "organization": "Orchard", "remote": {"url": url, "publicKeys": keys}})
    }

    #[test]
    fn a_pointer_means_the_signed_copy_the_window_saved() {
        let copy = std::env::temp_dir().join(format!("agent-managed-policy-{}.jwt", std::process::id()));
        let read = |policy: Value| follow(policy, Some(&copy));
        let optional = |mut policy: Value| {
            policy["remote"]["required"] = false.into();
            policy
        };
        let _ = std::fs::remove_file(&copy);
        assert_eq!(read(pointer(URL, &[KEY])), Err(()));
        assert_eq!(read(optional(pointer(URL, &[KEY]))), Ok(None));

        std::fs::write(&copy, TOKEN).unwrap();
        for policy in [pointer(URL, &[KEY]), pointer(URL, &["not a key", KEY]), optional(pointer(URL, &[KEY]))] {
            assert_eq!(read(policy).unwrap().unwrap()["limits"]["mcpGateway"], false);
        }
        let other_key = KEY.replace("11qYAY", "11qYAZ");
        for unsigned in [pointer("https://it.example.org/other.jwt", &[KEY]), pointer(URL, &[&other_key]), pointer(URL, &[])] {
            assert_eq!(read(unsigned.clone()), Err(()));
            assert_eq!(read(optional(unsigned)), Ok(None));
        }
        let mut mixed = optional(pointer(URL, &[KEY]));
        mixed["limits"] = json!({});
        assert_eq!(read(mixed), Err(()));

        let parts: Vec<_> = TOKEN.split('.').collect();
        // {"schemaVersion":1,"aud":"https://it.example.org/agent.jwt"}
        let lax = "eyJzY2hlbWFWZXJzaW9uIjoxLCJhdWQiOiJodHRwczovL2l0LmV4YW1wbGUub3JnL2FnZW50Lmp3dCJ9";
        std::fs::write(&copy, format!("{}.{lax}.{}", parts[0], parts[2])).unwrap();
        assert_eq!(read(pointer(URL, &[KEY])), Err(()));
        std::fs::remove_file(&copy).unwrap();
    }
}
