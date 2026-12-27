//! The secrets of links: a link's token, the client access token it stands for on the other computer, and the proof
//! that a route answers as the linked computer. They come from the system's generator; what is kept on disk beside
//! the views is their SHA-256, and the tokens themselves are in a file of their own that only this user can read.

use base64::Engine as _;
use ring::rand::SecureRandom as _;

/// T3 Code's pairing alphabet, as client access shows its codes.
const CODE_ALPHABET: &[u8; 32] = b"23456789ABCDEFGHJKLMNPQRSTUVWXYZ";
const CODE_LENGTH: usize = 12;

/// A token in the clear. It prints as `Token(..)`, so no log line, error or panic message carries it.
#[derive(Clone, PartialEq, Eq)]
pub struct Token(String);

impl Token {
    pub fn expose(&self) -> &str {
        &self.0
    }

    pub fn digest(&self) -> String {
        digest(&self.0)
    }

    /// A token as a request carried it; None for text that cannot be one.
    pub fn presented(text: &str) -> Option<Token> {
        (text.len() == 43 && text.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')).then(|| Token(text.to_string()))
    }

    /// A token kept in the secrets file.
    pub fn kept(text: &str) -> Token {
        Token(text.to_string())
    }
}

impl std::fmt::Debug for Token {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Token(..)")
    }
}

fn fill(bytes: &mut [u8]) -> Result<(), String> {
    ring::rand::SystemRandom::new().fill(bytes).map_err(|_| "The system gave no random bytes. Nothing was changed.".to_string())
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// 128 random bits as hex: the id of a link, an invitation, a request or this environment. An id admits nobody.
pub fn id() -> Result<String, String> {
    let mut bytes = [0u8; 16];
    fill(&mut bytes)?;
    Ok(hex(&bytes))
}

/// 256 random bits.
pub fn token() -> Result<Token, String> {
    let mut bytes = [0u8; 32];
    fill(&mut bytes)?;
    Ok(Token(base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)))
}

pub fn digest(text: &str) -> String {
    hex(ring::digest::digest(&ring::digest::SHA256, text.as_bytes()).as_ref())
}

/// Compares two digests in a time that does not depend on where they differ.
pub fn same(first: &str, second: &str) -> bool {
    first.len() == second.len() && first.bytes().zip(second.bytes()).fold(0u8, |differs, (a, b)| differs | (a ^ b)) == 0
}

/// A pairing code as its owner typed or pasted it, as client access reads it, by its SHA-256. None for text that is
/// no code.
pub fn code_digest(text: &str) -> Option<String> {
    let code: String = text.chars().filter(|c| !c.is_whitespace() && *c != '-').map(|c| c.to_ascii_uppercase()).collect();
    (code.len() == CODE_LENGTH && code.bytes().all(|byte| CODE_ALPHABET.contains(&byte))).then(|| digest(&code))
}

/// A fresh challenge for a route.
pub fn nonce() -> Result<String, String> {
    let mut bytes = [0u8; 24];
    fill(&mut bytes)?;
    Ok(hex(&bytes))
}

/// What a linked computer answers to `nonce` to show it holds the link: an HMAC keyed by the SHA-256 of the link's
/// token, which only the two computers know. The token itself never goes to a route before it answers this.
pub fn proof(token_sha256: &str, nonce: &str) -> String {
    let key = ring::hmac::Key::new(ring::hmac::HMAC_SHA256, token_sha256.as_bytes());
    hex(ring::hmac::sign(&key, format!("agent-link-proof:{nonce}").as_bytes()).as_ref())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_token_is_256_bits_that_never_print() {
        let token = token().unwrap();
        assert_eq!(token.expose().len(), 43);
        assert!(Token::presented(token.expose()).is_some());
        assert!(Token::presented("short").is_none() && Token::presented(&"a".repeat(42)).is_none() && Token::presented(&format!("{}!", "a".repeat(42))).is_none());
        assert_eq!(format!("{token:?}"), "Token(..)");
        assert_ne!(token, super::token().unwrap());
        assert_eq!(token.digest().len(), 64);
    }

    #[test]
    fn a_code_reads_as_client_access_shows_it() {
        let digest = code_digest("abcd-efgh-jkm2").unwrap();
        assert_eq!(code_digest(" ABCD EFGH JKM2 "), Some(digest.clone()));
        assert_eq!(code_digest("ABCDEFGHJKM2"), Some(digest));
        assert_eq!(code_digest("ABCD-EFGH-JKM"), None);
        assert_eq!(code_digest("ABCD-EFGH-JKM0"), None, "0 is not in the alphabet");
    }

    #[test]
    fn a_proof_depends_on_the_link_and_the_challenge() {
        let (one, two) = (digest("one"), digest("two"));
        assert_eq!(proof(&one, "n1"), proof(&one, "n1"));
        assert_ne!(proof(&one, "n1"), proof(&one, "n2"));
        assert_ne!(proof(&one, "n1"), proof(&two, "n1"));
        assert!(same(&proof(&one, "n1"), &proof(&one, "n1")) && !same(&one, &two) && !same("ab", "abc"));
        assert_eq!(nonce().unwrap().len(), 48);
    }
}
