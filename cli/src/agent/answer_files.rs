//! Storage for AskUserQuestion. The agent specifies the journal and the result
//! index before asking. An upload never supplies a local path. Generated names
//! make rewind independent of parsing an imported or provider-authored answer.
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

const STORAGE: &str = "Could not store the file. Check free space and permissions on the host, then try again.";
const BUFFER: &str = "Not enough memory to attach this file. Remove a file and try again.";
const LABEL: &str = "[Question attachment ";
const TEMP: &str = ".upload-";

pub(crate) struct Target {
    pub journal: Option<PathBuf>,
    pub at: usize,
}

impl Target {
    pub fn limit(&self) -> usize {
        if self.journal.is_some() { 256 << 20 } else { 64 << 20 }
    }

    pub fn open(&self, name: &str) -> Result<Storage, String> {
        let Some(journal) = &self.journal else { return Ok(Storage::Memory(Vec::new())) };
        let dir = directory(journal)?;
        let temp = dir.join(format!("{TEMP}{}", crate::api::oauth::random_hex(16)));
        // A safe extension helps Read select an image or PDF. The original
        // filename is a label, never a component of a path on the host.
        let mut path = dir.join(format!("{}-{}", self.at, crate::api::oauth::random_hex(16)));
        if let Some(ext) = name.rsplit_once('.').map(|(_, ext)| ext).filter(|ext| !ext.is_empty() && ext.len() <= 16 && ext.bytes().all(|c| c.is_ascii_alphanumeric())) {
            path.set_extension(ext);
        }
        let file = crate::process::private_file().read(true).write(true).create_new(true).open(&temp).map_err(|_| STORAGE)?;
        Ok(Storage::File { file, temp, path })
    }
}

fn directory(path: &Path) -> Result<PathBuf, String> {
    let parent = path.with_extension("");
    let dir = parent.join("answers");
    if !path.symlink_metadata().is_ok_and(|m| m.is_file()) {
        return Err(STORAGE.into());
    }
    // A prior page or workflow can already own the session folder.
    if !parent.symlink_metadata().is_ok_and(|m| m.is_dir()) {
        crate::process::private_dir(&parent).map_err(|_| STORAGE)?;
    }
    crate::process::private_dir(&dir).map_err(|_| STORAGE)?;
    Ok(dir)
}

fn valid_parent(path: &Path) -> bool {
    path.parent().is_some_and(|p| p.symlink_metadata().is_ok_and(|m| m.is_dir())) && path.symlink_metadata().is_ok_and(|m| m.is_dir())
}

pub(crate) enum Storage {
    Memory(Vec<u8>),
    File { file: File, temp: PathBuf, path: PathBuf },
}

impl Drop for Storage {
    fn drop(&mut self) {
        if let Self::File { temp, .. } = self
            && temp.parent().is_some_and(valid_parent)
        {
            let _ = fs::remove_file(temp);
        }
    }
}

/// Published only once the complete answer reaches the waiting agent. If one
/// file fails or the receiver disappears, all links already made roll back.
pub(crate) struct Published(Option<PathBuf>);

impl Published {
    pub fn commit(mut self) {
        self.0 = None;
    }
}

impl Drop for Published {
    fn drop(&mut self) {
        if let Some(path) = &self.0
            && path.parent().is_some_and(valid_parent)
        {
            let _ = fs::remove_file(path);
        }
    }
}

impl Storage {
    pub fn append(&mut self, offset: usize, data: &[u8]) -> Result<(), String> {
        match self {
            Self::Memory(bytes) => {
                bytes.truncate(offset);
                bytes.try_reserve_exact(data.len()).map_err(|_| BUFFER)?;
                bytes.extend_from_slice(data);
            }
            Self::File { file, .. } => {
                let offset = offset as u64;
                // A failed short write may leave a suffix. A retry replaces it.
                file.set_len(offset).and_then(|_| file.seek(SeekFrom::Start(offset))).and_then(|_| file.write_all(data)).map_err(|_| STORAGE)?;
            }
        }
        Ok(())
    }

    pub fn read(&mut self, size: usize) -> Result<std::borrow::Cow<'_, [u8]>, String> {
        match self {
            Self::Memory(bytes) => Ok(std::borrow::Cow::Borrowed(bytes)),
            Self::File { file, .. } => {
                let mut bytes = Vec::new();
                bytes.try_reserve_exact(size).map_err(|_| BUFFER)?;
                bytes.resize(size, 0);
                file.rewind().and_then(|()| file.read_exact(&mut bytes)).map_err(|_| STORAGE)?;
                Ok(std::borrow::Cow::Owned(bytes))
            }
        }
    }

    pub fn publish(&mut self, size: usize, digest: ring::digest::Digest) -> Result<Published, String> {
        let Self::File { file, temp, path } = self else { return Ok(Published(None)) };
        if !path.parent().is_some_and(valid_parent) || !temp.symlink_metadata().is_ok_and(|m| m.is_file() && m.len() == size as u64) {
            return Err(STORAGE.into());
        }
        file.sync_all().map_err(|_| STORAGE)?;
        // Unlike rename, a hard link cannot overwrite a pre-existing path.
        // Keep the staging name until the complete answer is acknowledged.
        fs::hard_link(&*temp, &*path).map_err(|_| STORAGE)?;
        let pending = Published(Some(path.clone()));
        let linked = path.symlink_metadata().map_err(|_| STORAGE)?;
        if !linked.is_file() || linked.len() != size as u64 {
            return Err(STORAGE.into());
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            let source = file.metadata().map_err(|_| STORAGE)?;
            if (source.dev(), source.ino(), source.nlink()) != (linked.dev(), linked.ino(), 2) {
                return Err(STORAGE.into());
            }
        }
        // Verify the exact bytes acknowledged to this client, including when
        // a competing local edit kept the original inode and length.
        file.rewind().map_err(|_| STORAGE)?;
        let mut hash = ring::digest::Context::new(&ring::digest::SHA256);
        let mut buffer = [0; 65536];
        let mut remaining = size;
        while remaining > 0 {
            let count = remaining.min(buffer.len());
            file.read_exact(&mut buffer[..count]).map_err(|_| STORAGE)?;
            hash.update(&buffer[..count]);
            remaining -= count;
        }
        if hash.finish().as_ref() != digest.as_ref() {
            return Err("The uploaded file changed on the host. Remove it and attach it again.".into());
        }
        Ok(pending)
    }

    pub fn description(&self, question: usize, image: bool) -> Result<Value, String> {
        let prefix = format!("{LABEL}{}] ", question + 1);
        let text = match self {
            Self::File { path, .. } => format!("{prefix}{}", path.to_str().ok_or(STORAGE)?),
            Self::Memory(_) if image => format!("{prefix}Image follows."),
            Self::Memory(data) => format!("{prefix}{}", std::str::from_utf8(data).map_err(|_| "Attach UTF-8 text or an image in a private session.")?),
        };
        Ok(json!({"type":"text","text":text}))
    }
}

pub(crate) fn has_attachments(blocks: &Value) -> bool {
    // A script's result holds them after its own value and whatever else its calls returned.
    blocks.as_array().is_some_and(|blocks| blocks.iter().skip(1).any(is_attachment))
}

/// The block that names one attachment, with its path or its private text.
pub(crate) fn is_attachment(block: &Value) -> bool {
    block["text"].as_str().is_some_and(|s| s.starts_with(LABEL))
}

fn generated(name: &str) -> Option<usize> {
    let (at, tail) = name.split_once('-')?;
    let (token, extension) = tail.split_once('.').unwrap_or((tail, ""));
    (token.len() == 32 && token.bytes().all(|b| b.is_ascii_hexdigit()) && extension.len() <= 16 && extension.bytes().all(|b| b.is_ascii_alphanumeric())).then(|| at.parse().ok()).flatten()
}

fn entries(path: &Path) -> impl Iterator<Item = (PathBuf, String)> {
    let dir = path.with_extension("").join("answers");
    valid_parent(&dir).then(|| fs::read_dir(dir).ok()).flatten().into_iter().flatten().flatten().filter_map(|entry| {
        let name = entry.file_name().into_string().ok()?;
        entry.file_type().is_ok_and(|kind| kind.is_file()).then(|| (entry.path(), name))
    })
}

/// The journal lock is held. Remove also abandoned partial uploads from a
/// process that exited before its pending form could be closed.
pub(super) fn clean(path: &Path, from: usize) {
    for (file, name) in entries(path) {
        if generated(&name).is_some_and(|at| at >= from) || name.strip_prefix(TEMP).is_some_and(|id| id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit())) {
            let _ = fs::remove_file(file);
        }
    }
}

/// Keep only references in the journal snapshot. During a fork, the writer
/// may already have published files for a later, still uncommitted answer.
/// Replay the ordinary rewind rules, including old pre-compaction indices,
/// without holding another copy of messages or base64 images in memory.
#[derive(Default)]
pub(super) struct Snapshot {
    positions: super::History,
    files: std::collections::HashMap<String, usize>,
}

impl Snapshot {
    pub fn record(&mut self, entry: Value, names: Vec<String>) -> Result<(), String> {
        match entry["type"].as_str() {
            Some("message") => {
                let at = self.positions.messages.len();
                for name in names {
                    self.files.entry(name).or_insert(at);
                }
                self.positions.messages.push(Value::Null);
            }
            Some("compaction" | "rewind") => {
                self.positions.apply(entry)?;
                self.files.retain(|_, at| *at < self.positions.messages.len());
            }
            _ => {}
        }
        Ok(())
    }

    pub fn copy(&self, from: &Path, to: &Path) -> Result<(), String> {
        if self.files.is_empty() {
            return Ok(());
        }
        let parent = from.with_extension("").join("answers");
        let destination = directory(to)?;
        for name in self.files.keys() {
            let path = parent.join(name);
            if !valid_parent(&parent) || !path.symlink_metadata().is_ok_and(|m| m.is_file()) {
                return Err(STORAGE.into());
            }
            let mut options = File::options();
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
            }
            #[cfg(windows)]
            {
                use std::os::windows::fs::OpenOptionsExt;
                options.custom_flags(0x00200000); // FILE_FLAG_OPEN_REPARSE_POINT
            }
            let mut source = options.read(true).open(path).map_err(|_| STORAGE)?;
            let meta = source.metadata().map_err(|_| STORAGE)?;
            if !meta.is_file() || meta.len() > 50 << 20 {
                return Err(STORAGE.into());
            }
            #[cfg(unix)]
            {
                use std::os::unix::fs::MetadataExt;
                // SAFETY: geteuid has no preconditions and cannot fail.
                if meta.uid() != unsafe { libc::geteuid() } || meta.nlink() != 1 {
                    return Err(STORAGE.into());
                }
            }
            let mut output = crate::process::private_file().create_new(true).write(true).open(destination.join(name)).map_err(|_| STORAGE)?;
            if std::io::copy(&mut Read::by_ref(&mut source).take(meta.len()), &mut output).map_err(|_| STORAGE)? != meta.len() {
                return Err(STORAGE.into());
            }
            output.sync_all().map_err(|_| STORAGE)?;
        }
        Ok(())
    }
}

/// Only the dedicated result blocks can be rewritten. A typed answer, prompt
/// or pasted host path must remain exactly what the user wrote.
pub(super) fn relocate(messages: &mut [Value], from: Option<&Path>, to: Option<&Path>) -> Vec<String> {
    let mut names = Vec::new();
    let (Some(from), Some(to)) = (from, to) else { return names };
    let old = from.with_extension("").join("answers");
    let new = to.with_extension("").join("answers");
    for message in messages {
        for result in message.get_mut("content").and_then(Value::as_array_mut).into_iter().flatten() {
            if result["type"] != "tool_result" || !has_attachments(&result["content"]) {
                continue;
            }
            for block in result["content"].as_array_mut().into_iter().flatten().skip(1) {
                let Some((prefix, source)) = block["text"].as_str().filter(|s| s.starts_with(LABEL)).and_then(|s| s.split_once("] ")) else { continue };
                let path = Path::new(source);
                if path.parent() == Some(old.as_path())
                    && let Some(name) = path.file_name().and_then(|n| n.to_str()).filter(|name| generated(name).is_some())
                {
                    names.push(name.to_owned());
                    block["text"] = json!(format!("{prefix}] {}", new.join(name).display()));
                }
            }
        }
    }
    names
}
