//! What is in an Apple disk image with an HFS+ volume (`file-disk-image.ts`), read from its trailer, block map and
//! catalog only: images run to gigabytes, and none is ever mounted.

// Adapted from T3 Code Nightly 6517, apps/web/src/components/files/diskImage.ts. Copyright (c) 2026 T3 Tools Inc. MIT
// license in web/public/licenses/t3-code-MIT.txt.

use std::collections::{HashMap, HashSet, VecDeque};
use std::io::Read as _;
use std::ops::Range;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use base64::Engine as _;

use super::binary::{Entry, Modified};
use super::xml::Refusal;

const DAMAGED: Refusal = "Could not read the disk image. Check the file or open it in another app.";
const ENCRYPTED: Refusal = "This disk image is encrypted. Open it in its original app.";
const APFS: Refusal = "APFS disk image previews are unavailable. Only HFS+ volumes are supported.";
const COMPRESSION: Refusal = "This disk image uses unsupported compression.";
const TOO_LARGE: Refusal = "This disk image exceeds the preview limits.";
const TOO_MANY: Refusal = "This disk image contains too many entries.";
const EMPTY: Refusal = "This disk image is empty.";
const UNSUPPORTED: Refusal = "This image does not contain a supported HFS+ volume.";
const CHANGED: Refusal = "The disk image changed or became unavailable. Reopen the file to try again.";
const SLOW: Refusal = "The disk image took too long to open.";
/// Nobody waits for the answer any more.
const STOPPED: Refusal = "";

const SECTOR: usize = 512;
const MAX_CHUNK: usize = 64 << 20;
const MAX_CATALOG: usize = 128 << 20;
const MAX_PLIST: usize = 16 << 20;
const MAX_REQUEST: usize = 16 << 20;
const CACHE: usize = 96 << 20;
const MAX_ENTRIES: usize = 100_000;
/// The largest file shown from inside of an image.
const MAX_FILE: usize = 16 << 20;

/// Reads `length` bytes at a place of the one file that is open.
pub type Read = Box<dyn Fn(u64, usize) -> Result<Vec<u8>, String> + Send + Sync>;

struct Limits {
    budget: usize,
    requests: usize,
    until: Instant,
}

/// The file behind an image. Nothing inside the image can make it read elsewhere, or for ever.
struct Source {
    size: u64,
    read: Read,
    limits: Mutex<Limits>,
}

impl Source {
    fn new(size: u64, budget: usize, read: Read) -> Source {
        Source { size, read, limits: Mutex::new(Limits { budget, requests: 0, until: Instant::now() + Duration::from_secs(20) }) }
    }

    fn read(&self, at: u64, length: usize) -> Result<Vec<u8>, Refusal> {
        if at.checked_add(length as u64).is_none_or(|end| end > self.size) {
            return Err(DAMAGED);
        }
        {
            let mut limits = self.limits.lock().unwrap_or_else(PoisonError::into_inner);
            limits.requests += length.div_ceil(MAX_REQUEST);
            if length > limits.budget || length > MAX_CHUNK || limits.requests > 8192 {
                return Err(TOO_LARGE);
            }
            if Instant::now() > limits.until {
                return Err(SLOW);
            }
            limits.budget -= length;
        }
        let mut bytes = Vec::with_capacity(length);
        while bytes.len() < length {
            let take = MAX_REQUEST.min(length - bytes.len());
            let part = (self.read)(at + bytes.len() as u64, take).map_err(|_| CHANGED)?;
            if part.len() != take {
                return Err(CHANGED);
            }
            bytes.extend(part);
        }
        Ok(bytes)
    }
}

fn u16_at(data: &[u8], at: usize) -> Result<usize, Refusal> {
    data.get(at..).and_then(|data| data.first_chunk()).map(|bytes| u16::from_be_bytes(*bytes).into()).ok_or(DAMAGED)
}

fn u32_at(data: &[u8], at: usize) -> Result<u32, Refusal> {
    data.get(at..).and_then(|data| data.first_chunk()).map(|bytes| u32::from_be_bytes(*bytes)).ok_or(DAMAGED)
}

/// Kept under 2^53, so sums of them never overflow.
fn u64_at(data: &[u8], at: usize) -> Result<u64, Refusal> {
    data.get(at..).and_then(|data| data.first_chunk()).map(|bytes| u64::from_be_bytes(*bytes)).filter(|value| *value < 1 << 53).ok_or(DAMAGED)
}

const ZERO: u32 = 0;
const RAW: u32 = 1;
const IGNORE: u32 = 2;
const ADC: u32 = 0x8000_0004;
const ZLIB: u32 = 0x8000_0005;
const COMMENT: u32 = 0x7fff_fffe;
const LAST: u32 = 0xffff_ffff;

#[derive(Debug)]
struct Chunk {
    kind: u32,
    start: u64,
    length: u64,
    packed: u64,
    packed_length: u64,
}

struct Partition {
    name: String,
    chunks: Vec<Chunk>,
}

/// Apple Data Compression, the LZ77 of old images.
fn adc(input: &[u8], length: usize) -> Option<Vec<u8>> {
    let mut out: Vec<u8> = Vec::with_capacity(length);
    let mut at = 0;
    while at < input.len() && out.len() < length {
        let byte = usize::from(input[at]);
        if byte & 0x80 != 0 {
            let count = (byte & 0x7f) + 1;
            out.extend_from_slice(input.get(at + 1..at + 1 + count)?);
            at += count + 1;
        } else {
            let next = |offset: usize| input.get(at + offset).map(|byte| usize::from(*byte));
            let (count, distance, used) = if byte & 0x40 != 0 { ((byte & 0x3f) + 4, (next(1)? << 8 | next(2)?) + 1, 3) } else { ((byte >> 2) + 3, ((byte & 3) << 8 | next(1)?) + 1, 2) };
            at += used;
            // A match may run over its own output, so byte by byte.
            for _ in 0..count {
                out.push(*out.get(out.len().checked_sub(distance)?)?);
            }
        }
        if out.len() > length {
            return None;
        }
    }
    (out.len() == length).then_some(out)
}

fn inflate(input: &[u8], length: usize) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(length);
    flate2::read::ZlibDecoder::new(input).take(length as u64 + 1).read_to_end(&mut out).ok()?;
    (out.len() == length).then_some(out)
}

fn chunks(table: &[u8], data_fork: u64) -> Result<Vec<Chunk>, Refusal> {
    if !table.starts_with(b"mish") || table.len() < 204 {
        return Err(DAMAGED);
    }
    let (data, count) = (u64_at(table, 24)?, u32_at(table, 200)? as usize);
    let mut chunks = Vec::new();
    for entry in table[204..].get(..count * 40).ok_or(DAMAGED)?.as_chunks::<40>().0 {
        let kind = u32_at(entry, 0)?;
        let length = u64_at(entry, 16)?.checked_mul(SECTOR as u64).ok_or(DAMAGED)?;
        if kind == LAST {
            break;
        }
        if kind == COMMENT || length == 0 {
            continue;
        }
        // Only stored chunks are ever held, so only they need a bound.
        if length > MAX_CHUNK as u64 && kind != ZERO && kind != IGNORE {
            return Err(DAMAGED);
        }
        let start = u64_at(entry, 8)?.checked_mul(SECTOR as u64).ok_or(DAMAGED)?;
        chunks.push(Chunk { kind, start, length, packed: data_fork + data + u64_at(entry, 24)?, packed_length: u64_at(entry, 32)? });
    }
    chunks.sort_by_key(|chunk| chunk.start);
    // Chunks over one another would unpack the same range many times for one small read.
    if chunks.windows(2).any(|pair| pair[1].start < pair[0].start.saturating_add(pair[0].length)) {
        return Err(DAMAGED);
    }
    Ok(chunks)
}

/// The text between `open` and `close` after the first of `keys`.
fn field<'a>(dict: &'a str, keys: &[&str], open: &str, close: &str) -> Option<&'a str> {
    let after = keys.iter().filter_map(|key| dict.find(key).map(|at| (at, &dict[at + key.len()..]))).min_by_key(|(at, _)| *at)?.1;
    Some(after.trim_start().strip_prefix(open)?.split_once(close)?.0)
}

fn partitions(plist: &str, data_fork: u64) -> Result<Vec<Partition>, Refusal> {
    let list = plist.split_once("<key>blkx</key>").and_then(|(_, rest)| rest.split_once("<array>")).ok_or(DAMAGED)?.1;
    let mut list = list.split_once("</array>").ok_or(DAMAGED)?.0;
    let mut found = Vec::new();
    while let Some((_, rest)) = list.split_once("<dict>") {
        let (dict, rest) = rest.split_once("</dict>").ok_or(DAMAGED)?;
        list = rest;
        let Some(data) = field(dict, &["<key>Data</key>"], "<data>", "</data>") else { continue };
        let packed: Vec<u8> = data.bytes().filter(|byte| !byte.is_ascii_whitespace()).collect();
        let table = base64::engine::general_purpose::STANDARD.decode(packed).map_err(|_| DAMAGED)?;
        let name = field(dict, &["<key>CFName</key>", "<key>Name</key>"], "<string>", "</string>").unwrap_or_default();
        let name = quick_xml::escape::unescape(name).map_or_else(|_| name.to_string(), Into::into);
        found.push(Partition { name, chunks: chunks(&table, data_fork)? });
    }
    if found.is_empty() { Err(DAMAGED) } else { Ok(found) }
}

/// A partition's bytes, unpacked where they are read.
struct Disk {
    source: Arc<Source>,
    chunks: Vec<Chunk>,
    /// Unpacked chunks by their index, the oldest first.
    cache: Mutex<VecDeque<(usize, Arc<Vec<u8>>)>>,
}

impl Disk {
    fn size(&self) -> u64 {
        self.chunks.last().map_or(0, |chunk| chunk.start + chunk.length)
    }

    fn read(&self, at: u64, length: usize, stop: &AtomicBool) -> Result<Vec<u8>, Refusal> {
        let end = at + length as u64;
        if end > self.size() {
            return Err(DAMAGED);
        }
        let first = self.chunks.partition_point(|chunk| chunk.start + chunk.length <= at);
        let last = self.chunks.partition_point(|chunk| chunk.start < end);
        let held = self.load(first..last, stop)?;
        // Chunks of zeros and free space stay as they are here.
        let mut out = vec![0; length];
        for (index, bytes) in held {
            let chunk = &self.chunks[index];
            let (from, to) = (at.max(chunk.start), end.min(chunk.start + chunk.length));
            out[(from - at) as usize..(to - at) as usize].copy_from_slice(&bytes[(from - chunk.start) as usize..(to - chunk.start) as usize]);
        }
        Ok(out)
    }

    fn load(&self, wanted: Range<usize>, stop: &AtomicBool) -> Result<HashMap<usize, Arc<Vec<u8>>>, Refusal> {
        let mut cache = self.cache.lock().unwrap_or_else(PoisonError::into_inner);
        let mut held: HashMap<usize, Arc<Vec<u8>>> = cache.iter().filter(|(index, _)| wanted.contains(index)).cloned().collect();
        let mut missing: Vec<usize> = wanted.filter(|index| !held.contains_key(index) && !matches!(self.chunks[*index].kind, ZERO | IGNORE)).collect();
        if missing.iter().any(|index| !matches!(self.chunks[*index].kind, RAW | ZLIB | ADC)) {
            return Err(COMPRESSION);
        }
        missing.sort_by_key(|index| self.chunks[*index].packed);
        // Chunks that lie behind one another are read at once.
        let end = |index: usize| self.chunks[index].packed + self.chunks[index].packed_length;
        let mut rest = &missing[..];
        while let Some(start) = rest.first().map(|index| self.chunks[*index].packed) {
            let more = rest.windows(2).take_while(|pair| end(pair[0]) == self.chunks[pair[1]].packed && end(pair[1]) - start <= MAX_REQUEST as u64).count();
            let (group, after) = rest.split_at(more + 1);
            rest = after;
            let bytes = self.source.read(start, usize::try_from(end(group[more]) - start).map_err(|_| TOO_LARGE)?)?;
            for index in group {
                if stop.load(Ordering::Relaxed) {
                    return Err(STOPPED);
                }
                let chunk = &self.chunks[*index];
                let input = &bytes[(chunk.packed - start) as usize..(end(*index) - start) as usize];
                let length = chunk.length as usize;
                let open = match chunk.kind {
                    RAW => (input.len() == length).then(|| input.to_vec()),
                    ADC => adc(input, length),
                    _ => inflate(input, length),
                };
                let open = Arc::new(open.ok_or(DAMAGED)?);
                held.insert(*index, open.clone());
                cache.push_back((*index, open));
                while cache.len() > 1 && cache.iter().map(|(_, bytes)| bytes.len()).sum::<usize>() > CACHE {
                    cache.pop_front();
                }
            }
        }
        Ok(held)
    }
}

#[derive(Clone, Debug, Default)]
struct Fork {
    size: u64,
    blocks: u32,
    /// Where its blocks are: the first and how many.
    extents: Vec<(u32, u32)>,
}

fn extents(data: &[u8], at: usize) -> Result<Vec<(u32, u32)>, Refusal> {
    let mut found = Vec::new();
    for index in 0..8 {
        let count = u32_at(data, at + index * 8 + 4)?;
        if count == 0 {
            break;
        }
        found.push((u32_at(data, at + index * 8)?, count));
    }
    Ok(found)
}

fn fork(data: &[u8], at: usize) -> Result<Fork, Refusal> {
    Ok(Fork { size: u64_at(data, at)?, blocks: u32_at(data, at + 12)?, extents: extents(data, at + 16)? })
}

fn modified(seconds: u32) -> Option<Modified> {
    // HFS counts from 1904.
    (seconds != 0).then(|| Modified::At(i64::from(seconds) - 2_082_844_800))
}

struct Volume {
    disk: Disk,
    block: u64,
    /// The rest of a data fork's extents, by the file.
    overflow: HashMap<u32, Vec<(u32, u32)>>,
}

impl Volume {
    /// The volume and its catalog; None when the partition holds something else.
    fn open(disk: Disk, stop: &AtomicBool) -> Result<Result<(Volume, Fork), Disk>, Refusal> {
        let header = disk.read(1024, SECTOR, stop)?;
        if !header.starts_with(b"H+") && !header.starts_with(b"HX") {
            return Ok(Err(disk));
        }
        let block = u32_at(&header, 40)?;
        if !(512..=1 << 20).contains(&block) || !block.is_power_of_two() {
            return Err(DAMAGED);
        }
        let mut volume = Volume { disk, block: block.into(), overflow: HashMap::new() };
        let list = fork(&header, 192)?;
        if list.size > 0 {
            let (mut overflow, mut count): (HashMap<u32, Vec<(u32, u32)>>, usize) = Default::default();
            volume.leaves(3, &list, stop, |node, at| {
                if u16_at(node, at)? == 10 && node.get(at + 2) == Some(&0) {
                    let more = extents(node, at + 12)?;
                    count += more.len();
                    if count > 100_000 {
                        return Err(DAMAGED);
                    }
                    overflow.entry(u32_at(node, at + 4)?).or_default().extend(more);
                }
                Ok(())
            })?;
            volume.overflow = overflow;
        }
        Ok(Ok((volume, fork(&header, 272)?)))
    }

    fn read(&self, file: u32, fork: &Fork, stop: &AtomicBool) -> Result<Vec<u8>, Refusal> {
        let length = fork.size as usize;
        let listed: u64 = fork.extents.iter().map(|(_, count)| u64::from(*count)).sum();
        let more = self.overflow.get(&file).filter(|_| listed < u64::from(fork.blocks));
        let mut out = Vec::new();
        for (start, count) in fork.extents.iter().chain(more.into_iter().flatten()) {
            if out.len() >= length {
                break;
            }
            let take = (u64::from(*count) * self.block).min((length - out.len()) as u64);
            out.extend(self.disk.read(u64::from(*start) * self.block, take as usize, stop)?);
        }
        if out.len() < length { Err(DAMAGED) } else { Ok(out) }
    }

    /// Every record in the leaves of a B-tree: its node and its place there.
    fn leaves(&self, file: u32, fork: &Fork, stop: &AtomicBool, mut visit: impl FnMut(&[u8], usize) -> Result<(), Refusal>) -> Result<(), Refusal> {
        if fork.size > MAX_CATALOG as u64 {
            return Err(TOO_LARGE);
        }
        let tree = self.read(file, fork, stop)?;
        let size = u16_at(&tree, 32)?;
        if !(512..=32768).contains(&size) {
            return Err(DAMAGED);
        }
        let count = (u32_at(&tree, 36)? as usize).min(tree.len() / size);
        let (mut next, mut seen) = (u32_at(&tree, 24)? as usize, HashSet::new());
        while next != 0 {
            // A chain that comes back would give its records again.
            if next >= count || !seen.insert(next) {
                return Err(DAMAGED);
            }
            let node = &tree[next * size..(next + 1) * size];
            let records = u16_at(node, 10)?;
            if node[8] != 0xff {
                return Err(DAMAGED);
            }
            for index in 1..=records {
                let at = size.checked_sub(2 * index).map_or(Err(DAMAGED), |at| u16_at(node, at))?;
                if at < 14 || at + 2 * records >= size {
                    return Err(DAMAGED);
                }
                visit(node, at)?;
            }
            next = u32_at(node, 0)? as usize;
        }
        Ok(())
    }
}

const PRIVATE: &str = "\0\0\0\0HFS+ Private Data";
const HIDDEN: [&str; 4] = [PRIVATE, ".HFS+ Private Directory Data\r", ".journal", ".journal_info_block"];
const ROOT: u32 = 2;

struct Folder {
    parent: u32,
    name: String,
    modified: Option<Modified>,
}

#[derive(Clone)]
struct File {
    parent: u32,
    name: String,
    id: u32,
    fork: Fork,
    modified: Option<Modified>,
    /// Its type and the app that made it, which mark links.
    kind: [u8; 8],
    link: u32,
    compressed: bool,
}

/// The entries of a volume; reading one goes back to the image.
pub struct Image {
    pub name: String,
    pub entries: Vec<Entry>,
    volume: Volume,
    files: HashMap<String, File>,
}

impl Image {
    pub fn open(size: u64, read: Read, stop: &AtomicBool) -> Result<Image, Refusal> {
        open(Arc::new(Source::new(size, MAX_CATALOG, read)), stop)
    }

    pub fn read(&self, path: &str, stop: &AtomicBool) -> Result<Vec<u8>, Refusal> {
        self.volume.disk.source.limits.lock().unwrap_or_else(PoisonError::into_inner).until = Instant::now() + Duration::from_secs(20);
        let file = self.files.get(path).ok_or("This entry is unavailable.")?;
        if file.compressed {
            return Err("The selected file uses unsupported compression.");
        }
        if file.fork.size > MAX_FILE as u64 {
            return Err("This file is over 16 MiB. Select a smaller file.");
        }
        self.volume.read(file.id, &file.fork, stop)
    }
}

fn open(source: Arc<Source>, stop: &AtomicBool) -> Result<Image, Refusal> {
    let trailer = source.read(source.size.saturating_sub(SECTOR as u64), SECTOR)?;
    if !trailer.starts_with(b"koly") {
        let head = source.read(0, 8.min(source.size) as usize)?;
        return Err(if head == b"encrcdsa" || head == b"cdsaencr" { ENCRYPTED } else { UNSUPPORTED });
    }
    let (at, length) = (u64_at(&trailer, 216)?, u64_at(&trailer, 224)?);
    if length == 0 {
        return Err(UNSUPPORTED);
    }
    if length > MAX_PLIST as u64 {
        return Err("The disk image catalog is too large to preview.");
    }
    let plist = source.read(at, length as usize)?;
    let (mut apfs, mut empty, mut failure, mut catalog_failure) = (false, false, None, None);
    for partition in partitions(&String::from_utf8_lossy(&plist), u64_at(&trailer, 24)?)? {
        // A name ends in "(<type> : <index>)"; one without is only a label, so its partition is looked into.
        let kind = partition.name.trim_end().strip_suffix(')').and_then(|name| name.rsplit_once('(')).and_then(|(_, kind)| kind.split_once(':'));
        let kind = kind.filter(|(_, index)| index.trim().parse::<i64>().is_ok()).map(|(kind, _)| kind.to_lowercase()).unwrap_or_default();
        if kind.contains("apple_apfs") {
            apfs = true;
            continue;
        }
        let word = |word: &str| kind.split(|char: char| !char.is_alphanumeric() && char != '_').any(|part| part == word);
        // Maps of partitions, free space and drivers hold no volume.
        if ["mbr", "gpt", "ddm"].iter().any(|known| word(known)) || ["apple_free", "apple_partition_map", "driver", "patches"].iter().any(|known| kind.contains(known)) {
            continue;
        }
        let disk = Disk { source: source.clone(), chunks: partition.chunks, cache: Mutex::default() };
        if disk.size() < 1536 {
            continue;
        }
        // One partition that cannot be read must not hide a later volume.
        let (volume, catalog) = match Volume::open(disk, stop) {
            Ok(Ok(opened)) => opened,
            Ok(Err(disk)) => {
                match disk.read(0, 64, stop) {
                    Ok(head) => apfs |= head[32..].starts_with(b"NXSB"),
                    Err(problem) => drop(failure.get_or_insert(problem)),
                }
                continue;
            }
            Err(problem) => {
                failure.get_or_insert(problem);
                continue;
            }
        };
        match list(volume, &catalog, stop) {
            Ok(Some(image)) => return Ok(image),
            Ok(None) => empty = true,
            Err(problem) => drop(catalog_failure.get_or_insert(problem)),
        }
    }
    Err(catalog_failure.unwrap_or(if empty {
        EMPTY
    } else if apfs {
        APFS
    } else {
        failure.unwrap_or(UNSUPPORTED)
    }))
}

/// The path of a folder, None for a hidden one and what is in it.
fn folder_path(id: u32, folders: &HashMap<u32, Folder>, known: &mut HashMap<u32, Option<String>>) -> Option<String> {
    let (mut chain, mut next) = (Vec::new(), id);
    while !known.contains_key(&next) {
        let folder = folders.get(&next).filter(|folder| chain.len() <= 512 && !(folder.parent == ROOT && HIDDEN.contains(&folder.name.as_str())));
        let Some(folder) = folder else {
            known.insert(next, None);
            break;
        };
        // A folder in itself ends here as well.
        chain.push(next);
        next = folder.parent;
        if chain.contains(&next) {
            known.insert(next, None);
        }
    }
    while let Some(id) = chain.pop() {
        let folder = &folders[&id];
        let path = known[&folder.parent].as_ref().map(|parent| if parent.is_empty() { folder.name.clone() } else { format!("{parent}/{}", folder.name) });
        known.entry(id).or_insert(path.filter(|path| path.len() <= 4096));
    }
    known[&id].clone()
}

fn list(volume: Volume, catalog: &Fork, stop: &AtomicBool) -> Result<Option<Image>, Refusal> {
    let (mut folders, mut files, mut name, mut records) = (HashMap::new(), Vec::new(), String::new(), 0);
    // Names are stored decomposed; the screen and the search want them as people type them.
    let composed = icu_normalizer::ComposingNormalizerBorrowed::new_nfc();
    volume.leaves(4, catalog, stop, |node, at| {
        records += 1;
        if records > MAX_ENTRIES * 2 {
            return Err(TOO_MANY);
        }
        let (key, parent, length) = (u16_at(node, at)?, u32_at(node, at + 2)?, u16_at(node, at + 6)?);
        if key < 6 || 8 + length * 2 > key + 2 {
            return Err(DAMAGED);
        }
        let units: Vec<u16> = node.get(at + 8..at + 8 + length * 2).ok_or(DAMAGED)?.as_chunks().0.iter().map(|unit| u16::from_be_bytes(*unit)).collect();
        let own = composed.normalize(&String::from_utf16_lossy(&units)).into_owned();
        let data = node.get(at + 2 + key..).ok_or(DAMAGED)?;
        match u16_at(data, 0)? {
            1 if data.len() >= 88 => {
                let id = u32_at(data, 8)?;
                if id == ROOT {
                    name = own.clone();
                }
                folders.insert(id, Folder { parent, name: own, modified: modified(u32_at(data, 16)?) });
            }
            2 if data.len() >= 248 => files.push(File {
                parent,
                name: own,
                id: u32_at(data, 8)?,
                fork: fork(data, 88)?,
                modified: modified(u32_at(data, 16)?),
                kind: data[48..56].try_into().expect("8 bytes"),
                link: u32_at(data, 44)?,
                compressed: data[41] & 0x20 != 0,
            }),
            1 | 2 => return Err(DAMAGED),
            _ => {}
        }
        Ok(())
    })?;

    // Hard links lead to a file kept in the hidden folder.
    let hidden = folders.iter().find(|(_, folder)| folder.parent == ROOT && folder.name == PRIVATE).map(|(id, _)| *id);
    let inodes: HashMap<String, File> = files.iter().filter(|file| Some(file.parent) == hidden && file.name.starts_with("iNode")).map(|file| (file.name.clone(), file.clone())).collect();
    let mut known = HashMap::from([(ROOT, Some(String::new()))]);
    let (mut entries, mut contents) = (Vec::new(), HashMap::new());
    let mut ids: Vec<u32> = folders.keys().copied().filter(|id| *id != ROOT).collect();
    ids.sort_unstable();
    for id in ids {
        if let Some(name) = folder_path(id, &folders, &mut known) {
            entries.push(Entry { name, folder: true, modified: folders[&id].modified, ..Entry::default() });
        }
    }
    for file in files {
        let Some(parent) = folder_path(file.parent, &folders, &mut known) else { continue };
        if parent.is_empty() && HIDDEN.contains(&file.name.as_str()) {
            continue;
        }
        let path = if parent.is_empty() { file.name.clone() } else { format!("{parent}/{}", file.name) };
        let target = if &file.kind == b"hlnkhfs+" { inodes.get(&format!("iNode{}", file.link)).unwrap_or(&file).clone() } else { file.clone() };
        // Where a link at the top leads, such as the usual one to the applications.
        let link = if !path.contains('/') && &target.kind == b"slnkrhap" && (1..=1024).contains(&target.fork.size) {
            Some(String::from_utf8_lossy(&volume.read(target.id, &target.fork, stop)?).into_owned())
        } else {
            None
        };
        entries.push(Entry { name: path.clone(), size: target.fork.size, link, modified: file.modified, ..Entry::default() });
        contents.insert(path, target);
    }
    if entries.len() > MAX_ENTRIES {
        return Err(TOO_MANY);
    }
    Ok((!entries.is_empty()).then_some(Image { name, entries, volume, files: contents }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes(data: Vec<u8>, calls: Arc<Mutex<Vec<(u64, usize)>>>) -> Read {
        Box::new(move |at, length| {
            calls.lock().unwrap().push((at, length));
            Ok(data[at as usize..].iter().copied().take(length).collect())
        })
    }

    #[test]
    fn reads_stop_at_the_end_of_the_image_and_at_the_budget() {
        let calls = Arc::new(Mutex::new(Vec::new()));
        let source = Source::new(2048, 1024, bytes(vec![0; 2048], calls.clone()));
        assert_eq!((source.read(2047, 2), source.read(u64::MAX, 4)), (Err(DAMAGED), Err(DAMAGED)));
        assert!(calls.lock().unwrap().is_empty());
        assert_eq!((source.read(0, 512).unwrap().len(), source.read(512, 512).unwrap().len()), (512, 512));
        assert_eq!(source.read(1024, 1), Err(TOO_LARGE));
        assert_eq!(*calls.lock().unwrap(), [(0, 512), (512, 512)]);
        assert_eq!(Source::new(10, 1024, bytes(vec![0; 1], calls)).read(0, 10), Err(CHANGED));
    }

    #[test]
    fn unknown_and_locked_images_are_told_by_their_ends_only() {
        for (magic, problem) in [(b"encrcdsa", ENCRYPTED), (b"notvalid", UNSUPPORTED)] {
            let calls = Arc::new(Mutex::new(Vec::new()));
            let mut data = vec![0; 1024];
            data[..8].copy_from_slice(magic);
            assert_eq!(Image::open(1024, bytes(data, calls.clone()), &AtomicBool::default()).err(), Some(problem));
            assert_eq!(*calls.lock().unwrap(), [(512, 512), (0, 8)]);
        }
    }

    #[test]
    fn old_images_unpack_text_and_matches_over_themselves() {
        // "ab" as it is, then 6 bytes from 2 back.
        assert_eq!(adc(&[0x81, b'a', b'b', 0x0c, 0x01], 8).as_deref(), Some(&b"abababab"[..]));
        assert_eq!((adc(&[0x0c, 0x01], 6), adc(&[0x81, b'a'], 2)), (None, None));
    }

    /// The image T3 Code tests with, not in this repository: a folder in `ADE_TEST_DOCUMENTS`.
    #[test]
    fn an_image_lists_folders_links_and_files() {
        let Some(folder) = std::env::var_os("ADE_TEST_DOCUMENTS") else { return };
        let data = std::fs::read(std::path::Path::new(&folder).join("disk-images/demo.dmg")).unwrap();
        let image = Image::open(data.len() as u64, bytes(data, Arc::default()), &AtomicBool::default()).unwrap();
        assert_eq!(image.name, "Demo 1.0");
        assert_eq!(image.entries.iter().find(|entry| entry.name == "Applications").unwrap().link.as_deref(), Some("/Applications"));
        assert_eq!(image.read("Demo.app/Contents/MacOS/Demo", &AtomicBool::default()).unwrap(), b"#!/bin/sh\necho demo\n");
    }
}
