//! The secrets of client access: a client's token and a pairing's one-time code. Both come from the system's
//! generator. Only their SHA-256 is kept, on disk and in the lists the page reads, so nothing stored signs a client in.

use base64::Engine as _;
use ring::rand::SecureRandom as _;

/// T3 Code's pairing alphabet: no 0, 1, I or O, which read alike.
pub const CODE_ALPHABET: &[u8; 32] = b"23456789ABCDEFGHJKLMNPQRSTUVWXYZ";
/// 12 symbols of 5 bits: 60 bits, for a code that lives five minutes and is tried a few times a minute.
pub const CODE_LENGTH: usize = 12;
/// A token is 256 random bits.
const TOKEN_BYTES: usize = 32;

/// A token or a code in the clear. It prints as `Secret(..)`, so no log line, error or panic message carries it.
#[derive(Clone, PartialEq, Eq)]
pub struct Secret(String);

impl Secret {
    pub fn expose(&self) -> &str {
        &self.0
    }

    /// The SHA-256 of the secret as hex: what is stored and compared.
    pub fn digest(&self) -> String {
        digest(&self.0)
    }
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Secret(..)")
    }
}

pub fn fill(bytes: &mut [u8]) -> Result<(), String> {
    ring::rand::SystemRandom::new().fill(bytes).map_err(|_| "The system gave no random bytes. Nothing was created.".to_string())
}

/// 128 random bits as hex: the id of a client, a pairing, an upload or this environment. An id names, it admits nobody.
pub fn id() -> Result<String, String> {
    let mut bytes = [0u8; 16];
    fill(&mut bytes)?;
    Ok(hex(&bytes))
}

pub fn token() -> Result<Secret, String> {
    let mut bytes = [0u8; TOKEN_BYTES];
    fill(&mut bytes)?;
    Ok(Secret(base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)))
}

pub fn code() -> Result<Secret, String> {
    let mut bytes = [0u8; CODE_LENGTH];
    fill(&mut bytes)?;
    // 256 is a multiple of 32, so the low five bits of a byte pick every symbol equally often.
    Ok(Secret(bytes.iter().map(|byte| CODE_ALPHABET[usize::from(byte & 31)] as char).collect()))
}

/// A code as its owner typed or pasted it: any case, with or without the dashes and spaces it is shown with. None
/// for text that is no code, which is never compared with one.
pub fn typed_code(text: &str) -> Option<Secret> {
    let code: String = text.chars().filter(|c| !c.is_whitespace() && *c != '-').map(|c| c.to_ascii_uppercase()).collect();
    (code.len() == CODE_LENGTH && code.bytes().all(|byte| CODE_ALPHABET.contains(&byte))).then_some(Secret(code))
}

/// A token as a request carried it; None for text that cannot be one.
pub fn presented_token(text: &str) -> Option<Secret> {
    let shaped = text.len() == (TOKEN_BYTES * 4).div_ceil(3) && text.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_');
    shaped.then(|| Secret(text.to_string()))
}

/// A code in groups of four, as the page and the pairing link show it.
pub fn grouped(code: &Secret) -> String {
    code.0.as_bytes().chunks(4).map(|group| std::str::from_utf8(group).unwrap_or_default()).collect::<Vec<_>>().join("-")
}

pub fn digest(text: &str) -> String {
    hex(ring::digest::digest(&ring::digest::SHA256, text.as_bytes()).as_ref())
}

/// Whether two digests are the same, in time that does not depend on where they differ.
pub fn same(left: &str, right: &str) -> bool {
    left.len() == right.len() && left.bytes().zip(right.bytes()).fold(0u8, |differs, (a, b)| differs | (a ^ b)) == 0
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_code_is_twelve_symbols_of_the_alphabet_and_no_two_are_alike() {
        let codes: Vec<Secret> = (0..200).map(|_| code().unwrap()).collect();
        for code in &codes {
            assert_eq!(code.expose().len(), CODE_LENGTH);
            assert!(code.expose().bytes().all(|byte| CODE_ALPHABET.contains(&byte)), "{}", code.expose());
            assert!(!code.expose().contains(['0', '1', 'I', 'O']));
        }
        let distinct: std::collections::HashSet<&str> = codes.iter().map(Secret::expose).collect();
        assert_eq!(distinct.len(), codes.len());
        // Every symbol turns up: 2400 draws over 32 symbols leave none out.
        let seen: std::collections::HashSet<u8> = codes.iter().flat_map(|code| code.expose().bytes()).collect();
        assert_eq!(seen.len(), 32);
    }

    #[test]
    fn a_token_is_256_bits_of_url_safe_text() {
        let (first, second) = (token().unwrap(), token().unwrap());
        assert_eq!(first.expose().len(), 43);
        assert_ne!(first, second);
        assert_eq!(base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(first.expose()).unwrap().len(), 32);
        assert!(presented_token(first.expose()).is_some_and(|token| token == first));
        for wrong in ["", "short", &first.expose()[1..], &format!("{}=", &first.expose()[1..]), &format!("{} ", &first.expose()[1..])] {
            assert!(presented_token(wrong).is_none(), "{wrong:?}");
        }
    }

    #[test]
    fn a_typed_code_reads_in_any_case_with_dashes_and_spaces() {
        let code = Secret("ABCD2345WXYZ".into());
        assert_eq!(grouped(&code), "ABCD-2345-WXYZ");
        for typed in ["ABCD2345WXYZ", "abcd-2345-wxyz", " ABCD 2345 WXYZ\n", "AbCd-2345-wXyZ"] {
            assert_eq!(typed_code(typed), Some(code.clone()), "{typed:?}");
        }
        for wrong in ["", "ABCD2345WXY", "ABCD2345WXYZ2", "ABCD2345WXY0", "ABCD2345WXYI", "ABCD_2345_WXYZ", "ĄBCD2345WXYZ"] {
            assert_eq!(typed_code(wrong), None, "{wrong:?}");
        }
    }

    #[test]
    fn a_secret_never_prints_and_its_digest_is_sha256() {
        let secret = Secret("ABCD2345WXYZ".into());
        assert_eq!(format!("{secret:?}"), "Secret(..)");
        assert_eq!(format!("{:?}", Some(&secret)), "Some(Secret(..))");
        assert_eq!(digest("abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert_eq!(secret.digest(), digest("ABCD2345WXYZ"));
        assert!(same(&secret.digest(), &digest("ABCD2345WXYZ")));
        assert!(!same(&secret.digest(), &digest("ABCD2345WXYY")));
        assert!(!same("ab", "abc"));
    }

    #[test]
    fn an_id_is_128_bits_of_hex() {
        let (first, second) = (id().unwrap(), id().unwrap());
        assert_eq!(first.len(), 32);
        assert!(first.bytes().all(|byte| byte.is_ascii_hexdigit()));
        assert_ne!(first, second);
    }
}
