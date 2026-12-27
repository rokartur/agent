//! Office and OpenDocument files with a password (`file-office.ts`, `file-office-streams.ts`, `file-odf.ts`). The
//! password is used for one opening and kept nowhere.

// Adapted from T3 Code Nightly 6517, apps/web/src/components/files/{officeEncryption,officeEncryptedStreams,
// openDocumentEncryption}.ts. Copyright (c) 2026 T3 Tools Inc. MIT license in web/public/licenses/t3-code-MIT.txt.

use std::collections::HashSet;
use std::io::Read as _;

use base64::Engine as _;

use super::crypto::{Aes, Algorithm, SHA1, SHA256, SHA384, SHA512, hash, hmac, pbkdf2_sha1};
use super::xml::{Element, INVALID, Reader};
use super::zip::{Parts, Refused, UNSUPPORTED};

const BROKEN: Refused = Refused::Error(INVALID);
const TOO_LARGE: Refused = Refused::Error("This protected file exceeds the safe preview limit. Open it in its original app.");
const ASK: Refused = Refused::Locked { incorrect: false };
const WRONG: Refused = Refused::Locked { incorrect: true };

pub fn is_compound(data: &[u8]) -> bool {
    data.starts_with(&[0xd0, 0xcf, 0x11, 0xe0, 0xa1, 0xb1, 0x1a, 0xe1])
}

fn u16_at(data: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(*data.get(at..)?.first_chunk()?))
}

fn u32_at(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(*data.get(at..)?.first_chunk()?))
}

const END: u32 = 0xffff_fffe;

/// The container of a locked Office file, [MS-CFB]. A sector is used once, so no chain can go around.
struct Compound<'a> {
    data: &'a [u8],
    size: usize,
    count: usize,
    used: HashSet<u32>,
    fat: Vec<u8>,
}

impl<'a> Compound<'a> {
    fn sector(&mut self, id: u32) -> Option<&'a [u8]> {
        let at = (id as usize).checked_add(1)?;
        ((id as usize) < self.count && self.used.insert(id)).then(|| &self.data[at * self.size..(at + 1) * self.size])
    }

    fn chain(&mut self, start: u32, most: usize, size: Option<usize>) -> Option<Vec<u8>> {
        let (mut id, mut data, mut count) = (start, Vec::new(), 0);
        while id != END {
            if count >= most.div_ceil(self.size) {
                return None;
            }
            data.extend_from_slice(self.sector(id)?);
            count += 1;
            id = u32_at(&self.fat, id as usize * 4)?;
        }
        if let Some(size) = size {
            if count != size.div_ceil(self.size) {
                return None;
            }
            data.truncate(size);
        }
        Some(data)
    }
}

/// Its two streams: how it is locked, and the locked package.
fn streams(data: &[u8]) -> Option<(Vec<u8>, Vec<u8>)> {
    let (version, shift) = (u16_at(data, 26)?, u16_at(data, 30)?);
    let known = matches!((version, shift), (3, 9) | (4, 12));
    if data.len() < 512 || u16_at(data, 28)? != 0xfffe || u16_at(data, 32)? != 6 || u32_at(data, 56)? != 4096 || !known {
        return None;
    }
    let size = 1 << shift;
    let count = (data.len() / size).checked_sub(1).filter(|count| data.len().is_multiple_of(size) && *count > 0)?;
    let mut file = Compound { data, size, count, used: HashSet::new(), fat: Vec::new() };
    let (fats, more) = (u32_at(data, 44)? as usize, u32_at(data, 72)? as usize);
    if fats > count || more > count {
        return None;
    }
    for at in 0..fats.min(109) {
        let sector = file.sector(u32_at(data, 76 + at * 4)?)?;
        file.fat.extend_from_slice(sector);
    }
    let mut next = u32_at(data, 68)?;
    for _ in 0..more {
        let table = file.sector(next)?;
        for entry in table[..size - 4].as_chunks().0 {
            if file.fat.len() < fats * size {
                let sector = file.sector(u32::from_le_bytes(*entry))?;
                file.fat.extend_from_slice(sector);
            }
        }
        next = u32_at(table, size - 4)?;
    }
    if file.fat.len() != fats * size {
        return None;
    }
    let directory = file.chain(u32_at(data, 48)?, 1 << 20, None)?;
    // The kind of an entry, where it starts and its size.
    let entry = |index: u32| {
        let entry = directory.get(index as usize * 128..index as usize * 128 + 128)?;
        let high = if version == 3 { 0 } else { u32_at(entry, 124)? };
        Some((entry, entry[66], u32_at(entry, 116)?, u32_at(entry, 120)? as usize | (high as usize) << 32))
    };
    let (root, kind, root_start, root_size) = entry(0)?;
    if kind != 5 {
        return None;
    }
    let (mut pending, mut seen, mut found) = (vec![u32_at(root, 76)?], HashSet::new(), [None, None]);
    while let Some(index) = pending.pop() {
        if index == u32::MAX {
            continue;
        }
        let (raw, kind, start, size) = entry(index)?;
        let length = u16_at(raw, 64)? as usize;
        if !seen.insert(index) || !(2..=64).contains(&length) || !length.is_multiple_of(2) {
            return None;
        }
        let name = String::from_utf16_lossy(&raw[..length - 2].as_chunks().0.iter().map(|unit| u16::from_le_bytes(*unit)).collect::<Vec<_>>());
        if let Some(at) = ["EncryptionInfo", "EncryptedPackage"].iter().position(|known| *known == name).filter(|_| kind == 2)
            && found[at].replace((start, size)).is_some()
        {
            return None;
        }
        pending.extend([u32_at(raw, 68)?, u32_at(raw, 72)?]);
    }
    let [Some(info), Some(package)] = found else { return None };
    if !(8..=64 * 1024).contains(&info.1) || !(24..=data.len()).contains(&package.1) {
        return None;
    }
    let mut mini: Option<(Vec<u8>, Vec<u8>)> = None;
    let mut taken = HashSet::new();
    let mut stream = |(start, size): (u32, usize)| {
        if size >= 4096 {
            return file.chain(start, size, Some(size));
        }
        if mini.is_none() {
            let stream = file.chain(root_start, root_size.min(data.len()), Some(root_size))?;
            mini = Some((stream, file.chain(u32_at(data, 60)?, data.len(), Some(u32_at(data, 64)? as usize * file.size))?));
        }
        let (stream, fat) = mini.as_ref()?;
        let (mut id, mut out) = (start, Vec::with_capacity(size));
        while out.len() < size {
            let at = (id as usize).checked_mul(64)?;
            if !taken.insert(id) {
                return None;
            }
            out.extend_from_slice(&stream.get(at..at + 64)?[..(size - out.len()).min(64)]);
            id = u32_at(fat, id as usize * 4)?;
        }
        (id == END).then_some(out)
    };
    Some((stream(info)?, stream(package)?))
}

fn padded(bytes: &[u8], length: usize) -> Vec<u8> {
    let mut out = bytes[..bytes.len().min(length)].to_vec();
    out.resize(length, 0x36);
    out
}

fn iv(bytes: &[u8]) -> [u8; 16] {
    padded(bytes, 16).try_into().expect("16 bytes")
}

fn password_hash(algorithm: &'static Algorithm, salt: &[u8], password: &str, spins: u32) -> Vec<u8> {
    let password: Vec<u8> = password.encode_utf16().flat_map(u16::to_le_bytes).collect();
    (0..spins).fold(hash(algorithm, &[salt, &password]), |secret, spin| hash(algorithm, &[&spin.to_le_bytes(), &secret]))
}

fn base64(text: &str) -> Result<Vec<u8>, Refused> {
    if text.is_empty() { Err(BROKEN) } else { base64::engine::general_purpose::STANDARD.decode(text).map_err(|_| BROKEN) }
}

struct Lock {
    hash: &'static Algorithm,
    key: usize,
    salt: Vec<u8>,
}

fn lock(element: &Element) -> Result<Lock, Refused> {
    let hash = match element.attribute("hashAlgorithm") {
        "SHA1" => &SHA1,
        "SHA256" => &SHA256,
        "SHA384" => &SHA384,
        "SHA512" => &SHA512,
        _ => return Err(UNSUPPORTED),
    };
    let key = match element.attribute("keyBits") {
        "128" => 16,
        "192" => 24,
        "256" => 32,
        _ => return Err(UNSUPPORTED),
    };
    if element.attribute("cipherAlgorithm") != "AES" || element.attribute("cipherChaining") != "ChainingModeCBC" || element.attribute("blockSize") != "16" {
        return Err(UNSUPPORTED);
    }
    let salt = base64(element.attribute("saltValue"))?;
    let told = element.attribute("saltSize").parse() == Ok(salt.len());
    if told && (1..=64).contains(&salt.len()) { Ok(Lock { hash, key, salt }) } else { Err(BROKEN) }
}

/// Office 2010 and later.
fn agile(info: &[u8], package: &[u8], size: usize, password: Option<&str>) -> Result<Vec<u8>, Refused> {
    let parts = Parts::from([("info".to_string(), info[8..].to_vec())]);
    let root = Reader::new(&parts).read("info").map_err(|_| BROKEN)?;
    let data = root.first("keyData").ok_or(BROKEN)?;
    let encryptor = root.descendants("encryptedKey").into_iter().find(|key| !key.attribute("spinCount").is_empty()).ok_or(UNSUPPORTED)?;
    let (data, key) = (lock(data)?, lock(encryptor)?);
    let spins = encryptor.attribute("spinCount").parse().ok().filter(|spins| *spins <= 1_000_000).ok_or(UNSUPPORTED)?;
    let secret = password_hash(key.hash, &key.salt, password.ok_or(ASK)?, spins);
    let open = |name: &str, block: [u8; 8]| {
        let own = padded(&hash(key.hash, &[&secret, &block]), key.key);
        Ok(Aes::new(&own).ok_or(BROKEN)?.cbc(iv(&key.salt), &base64(encryptor.attribute(name))?))
    };
    let verifier = open("encryptedVerifierHashInput", [0xfe, 0xa7, 0xd2, 0x76, 0x3b, 0x4b, 0x9e, 0x79])?;
    let expected = open("encryptedVerifierHashValue", [0xd7, 0xaa, 0x0f, 0x6d, 0x30, 0x61, 0x34, 0x4e])?;
    if !expected.starts_with(&hash(key.hash, &[&verifier[..key.salt.len().min(verifier.len())]])) {
        return Err(WRONG);
    }
    let own = open("encryptedKeyValue", [0x14, 0x6e, 0x0b, 0xe7, 0xab, 0xac, 0xd0, 0xd6])?;
    let aes = own.get(..data.key).and_then(Aes::new).ok_or(BROKEN)?;
    let decrypt = |block: &[u8], value: &[u8]| aes.cbc(iv(&hash(data.hash, &[&data.salt, block])), value);
    if let Some(seal) = root.first("dataIntegrity") {
        let length = data.hash.output_len();
        let key = decrypt(&[0x5f, 0xb2, 0xad, 0x01, 0x0c, 0xb9, 0xe1, 0xf6], &base64(seal.attribute("encryptedHmacKey"))?);
        let digest = decrypt(&[0xa0, 0x67, 0x7f, 0x02, 0xb2, 0x2c, 0x84, 0x33], &base64(seal.attribute("encryptedHmacValue"))?);
        if key.len() < length || digest.get(..length) != Some(&hmac(data.hash, &key[..length], package)[..]) {
            return Err(BROKEN);
        }
    }
    let mut out: Vec<u8> = package[8..].chunks(4096).enumerate().flat_map(|(at, chunk)| decrypt(&(at as u32).to_le_bytes(), chunk)).collect();
    out.truncate(size);
    Ok(out)
}

/// Office 2007.
fn standard(info: &[u8], package: &[u8], size: usize, password: Option<&str>) -> Result<Vec<u8>, Refused> {
    let word = |at| u32_at(info, at).ok_or(BROKEN);
    let at = 12 + word(8)? as usize;
    let bits = word(28)?;
    if !matches!(bits, 128 | 192 | 256) || word(20)? != 0x660e + (bits - 128) / 64 || word(24)? != 0x8004 {
        return Err(UNSUPPORTED);
    }
    if at < 44 || at + 72 > info.len() || word(at)? != 16 || word(at + 36)? != 20 {
        return Err(BROKEN);
    }
    let secret = password_hash(&SHA1, &info[at + 4..at + 20], password.ok_or(ASK)?, 50_000);
    let own = hash(&SHA1, &[&secret, &[0; 4]]);
    let half = |byte: u8| {
        let mut block = [byte; 64];
        for (byte, own) in block.iter_mut().zip(&own) {
            *byte ^= own;
        }
        hash(&SHA1, &[&block])
    };
    let key = [half(0x36), half(0x5c)].concat();
    let aes = Aes::new(&key[..bits as usize / 8]).ok_or(BROKEN)?;
    if !aes.ecb(&info[at + 40..at + 72]).starts_with(&hash(&SHA1, &[&aes.ecb(&info[at + 20..at + 36])])) {
        return Err(WRONG);
    }
    let mut out = aes.ecb(&package[8..]);
    out.truncate(size);
    Ok(out)
}

/// The document inside a locked Office file.
pub fn open_office(data: &[u8], password: Option<&str>) -> Result<Vec<u8>, Refused> {
    let (info, package) = streams(data).ok_or(BROKEN)?;
    let size = u64::from_le_bytes(*package.first_chunk().ok_or(BROKEN)?) as usize;
    if size < 22 || size.checked_next_multiple_of(16) != Some(package.len() - 8) {
        return Err(BROKEN);
    }
    match (u16_at(&info, 0), u16_at(&info, 2)) {
        (Some(4), Some(4)) => agile(&info, &package, size, password),
        (Some(2..=4), Some(2)) => standard(&info, &package, size, password),
        _ => Err(UNSUPPORTED),
    }
}

struct Locked {
    path: String,
    size: usize,
    rounds: u32,
    key: usize,
    iv: Vec<u8>,
    salt: Vec<u8>,
    expected: Vec<u8>,
    start: &'static Algorithm,
    checksum: &'static Algorithm,
}

const MANIFEST: &str = "META-INF/manifest.xml";

fn locked(entry: &Element) -> Result<Option<Locked>, Refused> {
    let Some(encryption) = entry.first("encryption-data") else { return Ok(None) };
    let part = |name| encryption.first(name).ok_or(UNSUPPORTED);
    let (key, algorithm) = (part("key-derivation")?, part("algorithm")?);
    let bytes = match algorithm.attribute("algorithm-name").strip_prefix("http://www.w3.org/2001/04/xmlenc#aes") {
        Some("128-cbc") => 16,
        Some("192-cbc") => 24,
        Some("256-cbc") => 32,
        _ => return Err(UNSUPPORTED),
    };
    let own = |name: &str| name.strip_prefix("urn:oasis:names:tc:opendocument:xmlns:manifest:1.0#").unwrap_or(name).to_string();
    if !matches!(own(key.attribute("key-derivation-name")).as_str(), "PBKDF2" | "pbkdf2") {
        return Err(UNSUPPORTED);
    }
    let start = match encryption.first("start-key-generation").map_or("", |start| start.attribute("start-key-generation-name")) {
        "" | "SHA1" | "http://www.w3.org/2000/09/xmldsig#sha1" => &SHA1,
        "http://www.w3.org/2000/09/xmldsig#sha256" | "http://www.w3.org/2001/04/xmlenc#sha256" => &SHA256,
        _ => return Err(UNSUPPORTED),
    };
    let checksum = match own(encryption.attribute("checksum-type")).as_str() {
        "SHA1/1K" | "sha1-1k" => &SHA1,
        "sha256-1k" => &SHA256,
        _ => return Err(UNSUPPORTED),
    };
    let number = |text: &str| text.parse().map_err(|_| BROKEN);
    let bytes_of = |text: &str| if text.len() > 512 { Err(BROKEN) } else { base64(text) };
    let path = entry.attribute("full-path");
    let rounds = number(key.attribute("iteration-count"))?;
    if path.is_empty() || rounds == 0 {
        return Err(BROKEN);
    }
    Ok(Some(Locked {
        path: path.into(),
        size: number(entry.attribute("size"))? as usize,
        rounds,
        key: bytes,
        iv: bytes_of(algorithm.attribute("initialisation-vector"))?,
        salt: bytes_of(key.attribute("salt"))?,
        expected: bytes_of(encryption.attribute("checksum"))?,
        start,
        checksum,
    }))
}

/// Opens the locked parts of an OpenDocument file in their place; one without any stays as it is.
pub fn open_odf(parts: &mut Parts, password: Option<&str>) -> Result<(), Refused> {
    if !parts.contains_key(MANIFEST) {
        return Ok(());
    }
    let xml = Reader::new(parts).read(MANIFEST).map_err(Refused::Error)?;
    let locked: Vec<Locked> = xml.descendants("file-entry").into_iter().filter_map(|entry| locked(entry).transpose()).collect::<Result<_, _>>()?;
    if locked.is_empty() {
        return Ok(());
    }
    if locked.iter().any(|part| part.path == "encrypted-package") {
        return Err(UNSUPPORTED);
    }
    let password = password.ok_or(ASK)?;
    let paths: HashSet<&str> = locked.iter().map(|part| part.path.as_str()).collect();
    if paths.len() != locked.len() || paths.contains(MANIFEST) {
        return Err(BROKEN);
    }
    let open: usize = parts.iter().filter(|(name, _)| !paths.contains(name.as_str())).map(|(_, bytes)| bytes.len()).sum();
    let total = locked.iter().fold(open, |total, part| total.saturating_add(part.size));
    let rounds: u64 = locked.iter().map(|part| u64::from(part.rounds) * part.key.div_ceil(20) as u64).sum();
    let large = |part: &Locked| part.size > 16 << 20 || part.path.to_lowercase().ends_with(".xml") && part.size > 8 << 20;
    if rounds > 4_000_000 || locked.iter().any(|part| part.rounds > 1_000_000) || total > 48 << 20 || locked.iter().any(large) {
        return Err(TOO_LARGE);
    }
    for part in &locked {
        let sealed = parts.get(&part.path).filter(|sealed| !sealed.is_empty() && sealed.len() % 16 == 0 && part.iv.len() == 16 && part.salt.len() <= 64).ok_or(BROKEN)?;
        let key = pbkdf2_sha1(&hash(part.start, &[password.as_bytes()]), &part.salt, part.rounds, part.key);
        let mut packed = Aes::new(&key).ok_or(BROKEN)?.cbc(iv(&part.iv), sealed);
        let padding = packed.last().copied().unwrap_or_default() as usize;
        packed.truncate(packed.len().saturating_sub(padding));
        if !(1..=16).contains(&padding) || hash(part.checksum, &[&packed[..packed.len().min(1024)]]) != part.expected {
            return Err(WRONG);
        }
        let mut bytes = Vec::with_capacity(part.size);
        flate2::read::DeflateDecoder::new(&packed[..]).take(part.size as u64 + 1).read_to_end(&mut bytes).map_err(|_| BROKEN)?;
        if bytes.len() != part.size {
            return Err(BROKEN);
        }
        parts.insert(part.path.clone(), bytes);
    }
    // Only a file that opened whole passes the reader's own look at the manifest.
    parts.remove(MANIFEST);
    Ok(())
}
