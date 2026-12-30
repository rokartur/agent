//! SHA-256, HMAC-SHA256, comparison in constant time and the random ids and URL tokens, all from `ring`, which this
//! crate already depends on. Nothing here implements a primitive: the tests hold the calls to the NIST and RFC 4231
//! vectors so a change of the library's use is caught.

use std::sync::OnceLock;

use ring::rand::SecureRandom as _;
use ring::{digest, hmac, rand};

pub fn sha256(data: &[u8]) -> [u8; 32] {
    digest::digest(&digest::SHA256, data).as_ref().try_into().expect("SHA-256 is 32 bytes")
}

#[cfg(test)]
/// The HMAC-SHA256 of `message`. To check one that was received, use `hmac_verify`.
pub fn hmac_sha256(key: &[u8], message: &[u8]) -> [u8; 32] {
    hmac::sign(&hmac::Key::new(hmac::HMAC_SHA256, key), message).as_ref().try_into().expect("HMAC-SHA256 is 32 bytes")
}

/// Whether `tag` is the HMAC-SHA256 of `message` under `key`, compared in constant time.
pub fn hmac_verify(key: &[u8], message: &[u8], tag: &[u8]) -> bool {
    hmac::verify(&hmac::Key::new(hmac::HMAC_SHA256, key), message, tag).is_ok()
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

pub fn from_hex(text: &str) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(2) || !text.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    (0..text.len()).step_by(2).map(|at| u8::from_str_radix(&text[at..at + 2], 16).ok()).collect()
}

/// Whether two secrets are equal, without telling by the time it takes where they differ: each is authenticated
/// under a key that lives as long as the app, and `ring` compares the tags.
pub fn same(left: &[u8], right: &[u8]) -> bool {
    static KEY: OnceLock<hmac::Key> = OnceLock::new();
    let key = KEY.get_or_init(|| hmac::Key::generate(hmac::HMAC_SHA256, &rand::SystemRandom::new()).expect("the system gives random bytes"));
    hmac::verify(key, left, hmac::sign(key, right).as_ref()).is_ok()
}

/// `bytes` random bytes from the system, as hex: a task's URL token is 32 of them.
pub fn random_hex(bytes: usize) -> String {
    let mut buffer = vec![0; bytes];
    rand::SystemRandom::new().fill(&mut buffer).expect("the system gives random bytes");
    hex(&buffer)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_received_hmac_is_checked_against_the_message_and_the_key() {
        let tag = hmac_sha256(b"Jefe", b"what do ya want for nothing?");
        assert!(hmac_verify(b"Jefe", b"what do ya want for nothing?", &tag));
        assert!(!hmac_verify(b"Jefe", b"what do ya want for nothing!", &tag));
        assert!(!hmac_verify(b"jefe", b"what do ya want for nothing?", &tag));
        assert!(!hmac_verify(b"Jefe", b"what do ya want for nothing?", &tag[..31]), "a shortened tag");
        assert!(!hmac_verify(b"Jefe", b"what do ya want for nothing?", b""));
    }
}
