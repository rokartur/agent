//! Files a client attaches to a prompt, sent in pieces so a dropped connection resumes where it stopped. A file waits
//! under `<app data>/client-access-uploads/<id>/` with a note of whose it is, so it survives a restart of the app too;
//! once whole it moves into the store's blobs, where a pasted file of the app goes, and only from there a prompt may
//! name it, by the path the upload answers with, as the app's own window names a pasted file. A client reaches only
//! its own unfinished uploads, by the id this module gave it.
//!
//! An upload names the session it is for when it starts, and the caller has checked that session is one a client may
//! see before the first byte is stored: nothing of a private session's draft ever lands here.

use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::io::{Seek as _, Write as _};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::secret;

pub const DIR: &str = "client-access-uploads";
pub const LOCAL_FILE_BYTES: u64 = 2 << 30;
pub const REMOTE_FILE_BYTES: u64 = 50 << 20;
pub const MAX_FILE_BYTES: u64 = 100 * 1024 * 1024;
pub const MAX_CHUNK_BYTES: usize = 4 * 1024 * 1024;
pub const MAX_PER_CLIENT: usize = 32;
pub const MAX_CLIENT_BYTES: u64 = 512 * 1024 * 1024;
/// An upload nobody touched for a day is removed.
const STALE_MS: u64 = 24 * 60 * 60 * 1000;
const NAME_MAX: usize = 200;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Meta {
    client: String,
    /// The session whose prompt it is for; no other prompt takes it.
    session: String,
    name: String,
    size: u64,
    created: u64,
}

struct Entry {
    meta: Meta,
    /// The bytes received.
    offset: u64,
    /// Where the whole file is, in the blobs.
    stored: Option<PathBuf>,
    touched: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// No such upload of this client.
    Missing,
    /// The piece does not start where the file ends; the offset it does end at.
    Offset(u64),
    TooLarge(String),
    TooMany(String),
    Name,
    Failed(String),
}

/// Where an upload stands, as a client reads it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Status {
    pub id: String,
    pub session: String,
    pub name: String,
    pub size: u64,
    pub offset: u64,
    pub complete: bool,
    /// Where the whole file is: what a prompt or a draft names to attach it.
    pub path: Option<String>,
}

impl Status {
    pub fn json(&self) -> Value {
        json!({"id": self.id, "session": self.session, "name": self.name, "size": self.size, "offset": self.offset, "complete": self.complete, "path": self.path})
    }
}

pub struct Uploads {
    dir: PathBuf,
    entries: Mutex<HashMap<String, Entry>>,
}

impl Uploads {
    /// The uploads under `root`. Nothing is read or made until `load` or the first upload.
    pub fn new(root: &Path) -> Uploads {
        Uploads { dir: root.join(DIR), entries: Mutex::default() }
    }

    /// Takes up the unfinished uploads a previous run left, and removes the stale and the unreadable.
    pub fn load(&self, now: u64) {
        let Ok(listed) = fs::read_dir(&self.dir) else { return };
        let mut entries = self.entries.lock().unwrap();
        for dir in listed.flatten() {
            let id = dir.file_name().to_string_lossy().into_owned();
            if entries.contains_key(&id) {
                continue;
            }
            let meta = fs::read(dir.path().join("meta.json")).ok().and_then(|bytes| serde_json::from_slice::<Meta>(&bytes).ok());
            let data = fs::metadata(dir.path().join("data")).ok().filter(|data| data.is_file());
            let touched = data.as_ref().and_then(|data| data.modified().ok()).and_then(|at| at.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |at| at.as_millis() as u64);
            match (meta, data) {
                (Some(meta), Some(data)) if is_id(&id) && data.len() < meta.size && now.saturating_sub(touched) < STALE_MS => {
                    entries.insert(id, Entry { offset: data.len(), meta, stored: None, touched });
                }
                _ => {
                    let _ = fs::remove_dir_all(dir.path());
                }
            }
        }
    }

    /// Starts an upload of `size` bytes named `name`, for a prompt of `session`.
    pub fn create(&self, client: &str, session: &str, name: &str, size: u64, now: u64) -> Result<Status, Refusal> {
        self.create_bounded(client, session, name, size, now, MAX_FILE_BYTES)
    }

    /// The caller determines the limit from the authenticated route. Never accept a client-supplied maximum.
    pub fn create_bounded(&self, client: &str, session: &str, name: &str, size: u64, now: u64, limit: u64) -> Result<Status, Refusal> {
        let name = file_name(name).ok_or(Refusal::Name)?;
        let max_files = if limit == MAX_FILE_BYTES { MAX_PER_CLIENT } else { 100 };
        let quota = MAX_CLIENT_BYTES.max(limit);
        let limit = if ade_core::prompt::is_image(&name) { limit.min(10 << 20) } else { limit };
        if size == 0 {
            return Err(Refusal::TooLarge("An empty file cannot be attached.".into()));
        }
        if size > limit {
            return Err(Refusal::TooLarge(format!("A file is at most {} MB.", limit / (1024 * 1024))));
        }
        let mut entries = self.entries.lock().unwrap();
        let (waiting, bytes) = entries.values().filter(|entry| entry.meta.client == client).fold((0usize, 0u64), |(waiting, bytes), entry| (waiting + 1, bytes.saturating_add(entry.meta.size)));

        if waiting >= max_files {
            return Err(Refusal::TooMany(format!("{max_files} files are waiting to be sent. Send or remove one first.")));
        }

        if bytes.saturating_add(size) > quota {
            return Err(Refusal::TooMany(format!("The files waiting to be sent may take {} MB in all. Send or remove one first.", quota / (1024 * 1024))));
        }
        let id = secret::id().map_err(Refusal::Failed)?;
        let meta = Meta { client: client.to_string(), session: session.to_string(), name, size, created: now };
        let dir = self.staging(&id);
        let made = private_dir(&self.dir)
            .and_then(|_| private_dir(&dir))
            .and_then(|_| private_file(&dir.join("meta.json"), false)?.write_all(&serde_json::to_vec(&meta).unwrap_or_default()))
            .and_then(|_| private_file(&dir.join("data"), false).map(drop));
        if let Err(error) = made {
            let _ = fs::remove_dir_all(&dir);
            return Err(Refusal::Failed(format!("Cannot keep the file on this computer: {error}.")));
        }
        let entry = Entry { meta, offset: 0, stored: None, touched: now };
        let started = status(&id, &entry);
        entries.insert(id, entry);
        Ok(started)
    }

    pub fn status(&self, client: &str, id: &str) -> Result<Status, Refusal> {
        let entries = self.entries.lock().unwrap();
        let entry = entries.get(id).filter(|entry| entry.meta.client == client).ok_or(Refusal::Missing)?;
        Ok(status(id, entry))
    }

    /// Appends `bytes` at `offset`. The last piece moves the file into `blobs`.
    pub fn append(&self, client: &str, id: &str, offset: u64, bytes: &[u8], blobs: &Path, now: u64) -> Result<Status, Refusal> {
        let mut entries = self.entries.lock().unwrap();
        let entry = entries.get_mut(id).filter(|entry| entry.meta.client == client).ok_or(Refusal::Missing)?;
        if entry.stored.is_some() || offset != entry.offset {
            return Err(Refusal::Offset(entry.offset));
        }
        if entry.offset + bytes.len() as u64 > entry.meta.size {
            return Err(Refusal::TooLarge("The piece runs past the size the upload was started with.".into()));
        }
        let data = self.staging(id).join("data");
        let failed = |error: std::io::Error| Refusal::Failed(format!("Cannot keep the file on this computer: {error}."));
        let mut file = private_file(&data, true).map_err(failed)?;
        // The file's own length is the offset: a piece that was cut off by a crash is not counted twice.
        if file.metadata().map_err(failed)?.len() != entry.offset {
            file.set_len(entry.offset).map_err(failed)?;
        }
        file.seek(std::io::SeekFrom::Start(entry.offset)).map_err(failed)?;
        file.write_all(bytes).map_err(failed)?;
        entry.offset += bytes.len() as u64;
        entry.touched = now;
        if entry.offset == entry.meta.size {
            file.sync_all().map_err(failed)?;
            drop(file);
            let folder = blobs.join(secret::id().map_err(Refusal::Failed)?);
            let stored = folder.join(&entry.meta.name);
            fs::create_dir_all(&folder).and_then(|_| fs::rename(&data, &stored)).map_err(failed)?;
            let _ = fs::remove_dir_all(self.staging(id));
            entry.stored = Some(stored);
        }
        Ok(status(id, entry))
    }

    /// Forgets the uploads whose files `paths` name: a prompt or a draft took them, and the files stay in the blobs, as
    /// the session's record names them.
    pub fn taken(&self, paths: &[String]) {
        self.entries.lock().unwrap().retain(|_, entry| !entry.stored.as_ref().is_some_and(|stored| paths.iter().any(|path| Path::new(path) == stored)));
    }

    /// Removes what waits for `session`: it was closed, or is no longer one a client may see.
    pub fn drop_session(&self, session: &str) {
        let mut entries = self.entries.lock().unwrap();
        let ids: Vec<String> = entries.iter().filter(|(_, entry)| entry.meta.session == session).map(|(id, _)| id.clone()).collect();
        for id in ids {
            self.delete(&id, entries.remove(&id));
        }
    }

    /// Removes an upload and its file, whole or not.
    pub fn remove(&self, client: &str, id: &str) -> Result<(), Refusal> {
        let mut entries = self.entries.lock().unwrap();
        if !entries.get(id).is_some_and(|entry| entry.meta.client == client) {
            return Err(Refusal::Missing);
        }
        self.delete(id, entries.remove(id));
        Ok(())
    }

    /// Removes the whole file `path` of `client` that no prompt took.
    pub fn discard(&self, client: &str, path: &str) -> Result<(), Refusal> {
        let id = self.entries.lock().unwrap().iter().find(|(_, entry)| entry.meta.client == client && entry.stored.as_deref() == Some(Path::new(path))).map(|(id, _)| id.clone());
        self.remove(client, &id.ok_or(Refusal::Missing)?)
    }

    /// Removes everything a revoked or expired client left waiting.
    pub fn drop_client(&self, client: &str) {
        let mut entries = self.entries.lock().unwrap();
        let ids: Vec<String> = entries.iter().filter(|(_, entry)| entry.meta.client == client).map(|(id, _)| id.clone()).collect();
        for id in ids {
            self.delete(&id, entries.remove(&id));
        }
    }

    /// Removes the uploads nobody touched for a day.
    pub fn sweep(&self, now: u64) {
        let mut entries = self.entries.lock().unwrap();
        let ids: Vec<String> = entries.iter().filter(|(_, entry)| now.saturating_sub(entry.touched) >= STALE_MS).map(|(id, _)| id.clone()).collect();
        for id in ids {
            self.delete(&id, entries.remove(&id));
        }
    }

    /// Removes the files of an upload taken out of the list: what waits, and the whole file no prompt took.
    fn delete(&self, id: &str, entry: Option<Entry>) {
        let Some(entry) = entry else { return };
        let _ = fs::remove_dir_all(self.staging(id));
        if let Some(stored) = entry.stored.as_deref().and_then(Path::parent) {
            let _ = fs::remove_dir_all(stored);
        }
    }

    /// Where upload `id` waits. Only an id of the list is ever passed: a client's text is looked up, never joined.
    fn staging(&self, id: &str) -> PathBuf {
        self.dir.join(id)
    }
}

fn status(id: &str, entry: &Entry) -> Status {
    Status {
        id: id.to_string(),
        session: entry.meta.session.clone(),
        name: entry.meta.name.clone(),
        size: entry.meta.size,
        offset: entry.offset,
        complete: entry.stored.is_some(),
        path: entry.stored.as_ref().map(|stored| stored.to_string_lossy().into_owned()),
    }
}

/// An id this module made: a folder of any other name under the staging folder is not an upload.
fn is_id(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|byte| byte.is_ascii_hexdigit())
}

/// The file's own name from what a client called it, as `save_attachment` takes one: the last segment, with no
/// character a prompt's attachment list or a file system reads specially.
fn file_name(name: &str) -> Option<String> {
    let name = name.rsplit(['/', '\\']).next()?;
    // Validate the raw segment before Windows can interpret "a:b" as a drive-relative path.
    let plain = !name.is_empty() && !name.contains([':', '\0']) && !name.chars().any(char::is_control) && name.len() <= NAME_MAX && !name.starts_with('.');
    plain.then(|| name.to_string())
}

fn private_dir(path: &Path) -> std::io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt as _;
        builder.mode(0o700);
    }
    builder.create(path)
}

/// To add to a file, `keep` what it holds and write at its end: Windows never shortens a file opened for appending.
fn private_file(path: &Path, keep: bool) -> std::io::Result<fs::File> {
    let mut options = OpenOptions::new();
    options.create(true).write(true).truncate(!keep);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
    }
    options.open(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: u64 = 1_800_000_000_000;

    struct Lab {
        root: tempfile::TempDir,
        uploads: Uploads,
    }

    impl Lab {
        fn new() -> Lab {
            let root = tempfile::tempdir().unwrap();
            let uploads = Uploads::new(root.path());
            Lab { root, uploads }
        }

        fn blobs(&self) -> PathBuf {
            self.root.path().join("blobs")
        }

        fn staged(&self) -> Vec<String> {
            fs::read_dir(self.root.path().join(DIR)).map(|listed| listed.flatten().map(|dir| dir.file_name().to_string_lossy().into_owned()).collect()).unwrap_or_default()
        }
    }

    #[test]
    fn a_file_arrives_in_pieces_and_lands_in_the_blobs_whole() {
        let lab = Lab::new();
        let started = lab.uploads.create("phone", "s1", "photo.png", 10, NOW).unwrap();
        assert_eq!((started.offset, started.complete, started.name.as_str()), (0, false, "photo.png"));
        assert_eq!(lab.uploads.append("phone", &started.id, 0, b"0123", &lab.blobs(), NOW).unwrap().offset, 4);
        assert_eq!(lab.uploads.status("phone", &started.id).unwrap().path, None, "an unfinished file has no path to attach");
        let done = lab.uploads.append("phone", &started.id, 4, b"456789", &lab.blobs(), NOW).unwrap();
        assert_eq!((done.offset, done.complete), (10, true));
        let stored = done.path.clone().unwrap();
        let path = Path::new(&stored);
        assert_eq!(fs::read(path).unwrap(), b"0123456789");
        assert_eq!(path.file_name().unwrap(), "photo.png");
        assert_eq!(path.parent().unwrap().parent().unwrap(), lab.blobs(), "it is where the app keeps a pasted file: blobs/<id>/<name>");
        assert!(lab.staged().is_empty(), "nothing is left waiting");
        assert_eq!(lab.uploads.append("phone", &started.id, 10, b"x", &lab.blobs(), NOW), Err(Refusal::Offset(10)), "a whole file takes no more");
        lab.uploads.taken(std::slice::from_ref(&stored));
        assert_eq!(lab.uploads.status("phone", &started.id), Err(Refusal::Missing));
        assert!(path.is_file(), "the prompt's record names the file, so it stays");
    }

    #[test]
    fn a_piece_goes_where_the_file_ends_so_a_resend_is_harmless() {
        let lab = Lab::new();
        let id = lab.uploads.create("phone", "s1", "notes.txt", 8, NOW).unwrap().id;
        lab.uploads.append("phone", &id, 0, b"abcd", &lab.blobs(), NOW).unwrap();
        // The answer was lost and the client sends the piece again, or skips ahead: it is told where the file ends.
        assert_eq!(lab.uploads.append("phone", &id, 0, b"abcd", &lab.blobs(), NOW), Err(Refusal::Offset(4)));
        assert_eq!(lab.uploads.append("phone", &id, 6, b"gh", &lab.blobs(), NOW), Err(Refusal::Offset(4)));
        assert_eq!(lab.uploads.status("phone", &id).unwrap().offset, 4);
        assert!(matches!(lab.uploads.append("phone", &id, 4, b"efghi", &lab.blobs(), NOW), Err(Refusal::TooLarge(_))), "no more than the size it started with");
        assert!(lab.uploads.append("phone", &id, 4, b"efgh", &lab.blobs(), NOW).unwrap().complete);
        assert_eq!(fs::read(lab.uploads.status("phone", &id).unwrap().path.unwrap()).unwrap(), b"abcdefgh");
    }

    #[test]
    fn what_a_torn_piece_left_is_cut_before_the_next_one() {
        let lab = Lab::new();
        let id = lab.uploads.create("phone", "s1", "a.bin", 6, NOW).unwrap().id;
        lab.uploads.append("phone", &id, 0, b"abc", &lab.blobs(), NOW).unwrap();
        fs::write(lab.uploads.staging(&id).join("data"), b"abcde").unwrap();
        lab.uploads.append("phone", &id, 3, b"def", &lab.blobs(), NOW).unwrap();
        assert_eq!(fs::read(lab.uploads.status("phone", &id).unwrap().path.unwrap()).unwrap(), b"abcdef");
    }

    #[test]
    fn an_unfinished_upload_resumes_after_a_restart_of_the_app() {
        let lab = Lab::new();
        let id = lab.uploads.create("phone", "s1", "video.mov", 6, NOW).unwrap().id;
        lab.uploads.append("phone", &id, 0, b"abc", &lab.blobs(), NOW).unwrap();
        let again = Uploads::new(lab.root.path());
        assert_eq!(again.status("phone", &id), Err(Refusal::Missing), "nothing is read before the listener starts");
        // The day an upload may wait is counted from its file's own time, so the reload gets the real clock.
        again.load(ade_core::store::now_ms());
        assert_eq!(again.status("phone", &id).unwrap(), Status { id: id.clone(), session: "s1".into(), name: "video.mov".into(), size: 6, offset: 3, complete: false, path: None });
        assert_eq!(again.status("tablet", &id), Err(Refusal::Missing), "it is still the same client's");
        assert!(again.append("phone", &id, 3, b"def", &lab.blobs(), NOW + 1000).unwrap().complete);
        assert_eq!(fs::read(again.status("phone", &id).unwrap().path.unwrap()).unwrap(), b"abcdef");
    }

    #[test]
    fn a_restart_drops_what_is_stale_or_not_an_upload() {
        let lab = Lab::new();
        let kept = lab.uploads.create("phone", "s1", "kept.txt", 6, NOW).unwrap().id;
        let stale = lab.uploads.create("phone", "s1", "stale.txt", 6, NOW).unwrap().id;
        let staging = lab.root.path().join(DIR);
        fs::create_dir_all(staging.join("not-an-id")).unwrap();
        fs::write(staging.join("not-an-id").join("meta.json"), r#"{"client":"phone","session":"s1","name":"x","size":6,"created":0}"#).unwrap();
        fs::write(staging.join("not-an-id").join("data"), b"abc").unwrap();
        let broken = "0".repeat(32);
        fs::create_dir_all(staging.join(&broken)).unwrap();
        fs::write(staging.join(&broken).join("meta.json"), "{").unwrap();
        // The day is counted from the file's own time, which is now; the first reload keeps both real uploads.
        let real_now = ade_core::store::now_ms();
        let again = Uploads::new(lab.root.path());
        again.load(real_now);
        assert!(again.status("phone", &kept).is_ok() && again.status("phone", &stale).is_ok());
        let mut left = lab.staged();
        left.sort();
        let mut expected = vec![kept.clone(), stale.clone()];
        expected.sort();
        assert_eq!(left, expected, "the folder that is no upload and the unreadable one are gone");
        let later = Uploads::new(lab.root.path());
        later.load(real_now + STALE_MS + 60_000);
        assert_eq!(later.status("phone", &kept), Err(Refusal::Missing));
        assert!(lab.staged().is_empty());
    }

    #[test]
    fn a_client_reaches_only_its_own_uploads() {
        let lab = Lab::new();
        let id = lab.uploads.create("phone", "s1", "secret.txt", 4, NOW).unwrap().id;
        assert_eq!(lab.uploads.status("tablet", &id), Err(Refusal::Missing));
        assert_eq!(lab.uploads.append("tablet", &id, 0, b"evil", &lab.blobs(), NOW), Err(Refusal::Missing));
        assert_eq!(lab.uploads.remove("tablet", &id), Err(Refusal::Missing));
        lab.uploads.append("phone", &id, 0, b"mine", &lab.blobs(), NOW).unwrap();
        assert_eq!(lab.uploads.status("phone", &id).unwrap().session, "s1");
        // A session that is closed, or turns out private, takes what waited for it along.
        let stored = PathBuf::from(lab.uploads.status("phone", &id).unwrap().path.unwrap());
        let other = lab.uploads.create("phone", "s2", "kept.txt", 4, NOW).unwrap().id;
        lab.uploads.drop_session("s1");
        assert_eq!(lab.uploads.status("phone", &id), Err(Refusal::Missing));
        assert!(!stored.exists());
        assert!(lab.uploads.status("phone", &other).is_ok());
        assert_eq!(lab.uploads.status("phone", "../../etc/passwd"), Err(Refusal::Missing), "an id is looked up, never joined to a path");
    }

    #[test]
    fn revoking_a_client_removes_what_it_left_waiting() {
        let lab = Lab::new();
        let unfinished = lab.uploads.create("phone", "s1", "a.txt", 4, NOW).unwrap().id;
        let whole = lab.uploads.create("phone", "s1", "b.txt", 2, NOW).unwrap().id;
        lab.uploads.append("phone", &whole, 0, b"ok", &lab.blobs(), NOW).unwrap();
        let stored = PathBuf::from(lab.uploads.status("phone", &whole).unwrap().path.unwrap());
        let other = lab.uploads.create("tablet", "s1", "c.txt", 4, NOW).unwrap().id;
        lab.uploads.drop_client("phone");
        assert_eq!(lab.uploads.status("phone", &unfinished), Err(Refusal::Missing));
        assert_eq!(lab.uploads.status("phone", &whole), Err(Refusal::Missing));
        assert!(!stored.exists(), "a whole file no prompt took is removed from the blobs");
        assert_eq!(lab.staged(), [other.as_str()]);
        lab.uploads.remove("tablet", &other).unwrap();
        assert!(lab.staged().is_empty());
        // A day without a touch does the same.
        let idle = lab.uploads.create("tablet", "s1", "d.txt", 4, NOW).unwrap().id;
        lab.uploads.sweep(NOW + STALE_MS - 1);
        assert!(lab.uploads.status("tablet", &idle).is_ok());
        lab.uploads.sweep(NOW + STALE_MS);
        assert_eq!(lab.uploads.status("tablet", &idle), Err(Refusal::Missing));
        assert!(lab.staged().is_empty());
    }

    #[test]
    fn names_and_sizes_have_limits() {
        let lab = Lab::new();
        assert_eq!(lab.uploads.create("phone", "s1", "/Users/someone/Pictures/photo.png", 1, NOW).unwrap().name, "photo.png");
        assert_eq!(lab.uploads.create("phone", "s1", "C:\\Users\\someone\\photo.png", 1, NOW).unwrap().name, "photo.png");
        assert_eq!(lab.uploads.create("phone", "s1", "zażółć gęślą.txt", 1, NOW).unwrap().name, "zażółć gęślą.txt");
        for name in ["", "..", ".", "/", "a:b", "a\0b", "a\nb", ".hidden", "dir/", &"x".repeat(NAME_MAX + 1)] {
            assert_eq!(lab.uploads.create("phone", "s1", name, 1, NOW), Err(Refusal::Name), "{name:?}");
        }
        assert!(matches!(lab.uploads.create("phone", "s1", "a.bin", 0, NOW), Err(Refusal::TooLarge(_))));
        assert!(matches!(lab.uploads.create("phone", "s1", "a.bin", MAX_FILE_BYTES + 1, NOW), Err(Refusal::TooLarge(_))));
        for _ in 0..5 {
            lab.uploads.create("tablet", "s1", "big.bin", MAX_FILE_BYTES, NOW).unwrap();
        }
        assert!(matches!(lab.uploads.create("tablet", "s1", "big.bin", MAX_FILE_BYTES, NOW), Err(Refusal::TooMany(_))), "512 MB wait at most");
        for _ in 3..MAX_PER_CLIENT {
            lab.uploads.create("phone", "s1", "small.txt", 1, NOW).unwrap();
        }
        assert!(matches!(lab.uploads.create("phone", "s1", "small.txt", 1, NOW), Err(Refusal::TooMany(_))));
        assert!(lab.uploads.create("laptop", "s1", "small.txt", 1, NOW).is_ok(), "another client has its own room");
    }

    #[cfg(unix)]
    #[test]
    fn what_waits_is_readable_by_the_user_only() {
        use std::os::unix::fs::PermissionsExt as _;
        let lab = Lab::new();
        let id = lab.uploads.create("phone", "s1", "private.txt", 4, NOW).unwrap().id;
        let mode = |path: PathBuf| fs::metadata(path).unwrap().permissions().mode() & 0o777;
        let staging = lab.root.path().join(DIR);
        assert_eq!(mode(staging.clone()), 0o700);
        assert_eq!(mode(staging.join(&id)), 0o700);
        assert_eq!(mode(staging.join(&id).join("data")), 0o600);
        assert_eq!(mode(staging.join(&id).join("meta.json")), 0o600);
        lab.uploads.append("phone", &id, 0, b"done", &lab.blobs(), NOW).unwrap();
        assert_eq!(mode(PathBuf::from(lab.uploads.status("phone", &id).unwrap().path.unwrap())), 0o600);
    }
}
