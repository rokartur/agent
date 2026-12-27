//! What protected documents are locked with: AES in the modes ZIP, OpenDocument and Office use, and their hashes.

use aes::cipher::{Array, BlockCipherDecrypt, BlockCipherEncrypt, KeyInit};
use aes::{Aes128, Aes192, Aes256};
use ring::digest;
pub use ring::digest::{Algorithm, SHA1_FOR_LEGACY_USE_ONLY as SHA1, SHA256, SHA384, SHA512};

pub enum Aes {
    Short(Aes128),
    Middle(Aes192),
    Long(Aes256),
}

impl Aes {
    /// None for a key of another length than 16, 24 or 32 bytes.
    pub fn new(key: &[u8]) -> Option<Aes> {
        match key.len() {
            16 => Aes128::new_from_slice(key).ok().map(Aes::Short),
            24 => Aes192::new_from_slice(key).ok().map(Aes::Middle),
            _ => Aes256::new_from_slice(key).ok().map(Aes::Long),
        }
    }

    fn encrypted(&self, block: [u8; 16]) -> [u8; 16] {
        let mut block = Array::from(block);
        match self {
            Aes::Short(aes) => aes.encrypt_block(&mut block),
            Aes::Middle(aes) => aes.encrypt_block(&mut block),
            Aes::Long(aes) => aes.encrypt_block(&mut block),
        }
        block.into()
    }

    fn decrypted(&self, block: [u8; 16]) -> [u8; 16] {
        let mut block = Array::from(block);
        match self {
            Aes::Short(aes) => aes.decrypt_block(&mut block),
            Aes::Middle(aes) => aes.decrypt_block(&mut block),
            Aes::Long(aes) => aes.decrypt_block(&mut block),
        }
        block.into()
    }

    /// ECB without padding; a part of a block at the end is left out.
    pub fn ecb(&self, data: &[u8]) -> Vec<u8> {
        data.as_chunks().0.iter().flat_map(|block| self.decrypted(*block)).collect()
    }

    /// CBC without padding; a part of a block at the end is left out.
    pub fn cbc(&self, iv: [u8; 16], data: &[u8]) -> Vec<u8> {
        let (mut before, mut plain) = (iv, Vec::with_capacity(data.len()));
        for block in data.as_chunks().0 {
            let open = self.decrypted(*block);
            plain.extend(open.iter().zip(before).map(|(byte, before)| byte ^ before));
            before = *block;
        }
        plain
    }

    /// The counter mode of a ZIP: little-endian, from 1.
    pub fn zip_counter(&self, data: &mut [u8]) {
        for (at, block) in data.chunks_mut(16).enumerate() {
            let key = self.encrypted((at as u128 + 1).to_le_bytes());
            for (byte, key) in block.iter_mut().zip(key) {
                *byte ^= key;
            }
        }
    }
}

pub fn hash(algorithm: &'static Algorithm, parts: &[&[u8]]) -> Vec<u8> {
    let mut context = digest::Context::new(algorithm);
    for part in parts {
        context.update(part);
    }
    context.finish().as_ref().to_vec()
}

pub fn pbkdf2_sha1(secret: &[u8], salt: &[u8], rounds: u32, length: usize) -> Vec<u8> {
    let mut key = vec![0; length];
    let rounds = std::num::NonZeroU32::new(rounds).unwrap_or(std::num::NonZeroU32::MIN);
    ring::pbkdf2::derive(ring::pbkdf2::PBKDF2_HMAC_SHA1, rounds, salt, secret, &mut key);
    key
}

pub fn hmac(algorithm: &'static Algorithm, key: &[u8], data: &[u8]) -> Vec<u8> {
    use ring::hmac;
    let algorithm = match algorithm.output_len() {
        20 => hmac::HMAC_SHA1_FOR_LEGACY_USE_ONLY,
        32 => hmac::HMAC_SHA256,
        48 => hmac::HMAC_SHA384,
        _ => hmac::HMAC_SHA512,
    };
    hmac::sign(&hmac::Key::new(algorithm, key), data).as_ref().to_vec()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// NIST SP 800-38A, F.2.1 and F.1.1.
    #[test]
    fn the_modes_give_the_published_text() {
        let bytes = |hex: &str| (0..hex.len()).step_by(2).map(|at| u8::from_str_radix(&hex[at..at + 2], 16).unwrap()).collect::<Vec<_>>();
        let aes = Aes::new(&bytes("2b7e151628aed2a6abf7158809cf4f3c")).unwrap();
        let plain = bytes("6bc1bee22e409f96e93d7e117393172a");
        assert_eq!(aes.ecb(&bytes("3ad77bb40d7a3660a89ecaf32466ef97")), plain);
        assert_eq!(aes.cbc(std::array::from_fn(|at| at as u8), &bytes("7649abac8119b246cee98e9b12e9197d")), plain);
        assert!(Aes::new(&[0; 15]).is_none());
    }
}
