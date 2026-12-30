//! SHA-256 fingerprints of the exact approved configuration, in the same format as Agent CLI.

pub fn digest(data: &[u8]) -> [u8; 32] {
    ring::digest::digest(&ring::digest::SHA256, data).as_ref().try_into().expect("SHA256 has a 32-byte digest")
}

/// The CLI's `process::hash`: `sha256:` and the lowercase hex digest of `text`.
pub fn hash(text: &str) -> String {
    let hex: String = digest(text.as_bytes()).iter().map(|byte| format!("{byte:02x}")).collect();
    format!("sha256:{hex}")
}
