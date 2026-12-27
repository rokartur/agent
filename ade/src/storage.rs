//! What this device alone keeps of the interface, by key: which panels are open, widths, preferences, a page's last
//! view. The keys and their JSON are those the interface always had, since it was a web page with `localStorage`; the
//! first launch without one takes them over from there (`chromium`). Every window shares one store.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use gpui_kit::{App, AppContext as _, Context, Entity, EventEmitter, Global, Subscription, Task};
use serde::{Serialize, de::DeserializeOwned};

const FILE: &str = "window.json";
/// A drag writes a width many times a second; the disk hears of the last.
const SETTLE: Duration = Duration::from_millis(250);

pub struct Storage {
    /// None keeps everything in memory: a bench or a test.
    file: Option<PathBuf>,
    values: BTreeMap<String, String>,
    /// Gone when the window closes, as `sessionStorage` was.
    passing: BTreeMap<String, String>,
    saving: Option<Task<()>>,
}

/// The value of this key changed.
pub struct Changed(pub String);

impl EventEmitter<Changed> for Storage {}

struct Shared(Entity<Storage>);

impl Global for Shared {}

/// Reads the store in `root`, None for one that only this process keeps.
pub fn install(root: Option<&Path>, cx: &mut App) {
    let file = root.map(|root| root.join(FILE));
    let values = file.as_deref().map(read).unwrap_or_default();
    let kept = cx.new(|_| Storage { file, values, passing: BTreeMap::new(), saving: None });
    cx.on_app_quit(|cx| {
        storage(cx).update(cx, |storage, _| storage.save());
        async {}
    })
    .detach();
    cx.set_global(Shared(kept));
}

fn read(file: &Path) -> BTreeMap<String, String> {
    match ade_core::store::read_json::<BTreeMap<String, String>>(file) {
        Ok(Some(values)) => values,
        Ok(None) => {
            let values = chromium::values().unwrap_or_else(|error| {
                eprintln!("ade: the window's earlier choices could not be read: {error}");
                BTreeMap::new()
            });
            // Written even when empty: the import happens once.
            write(file, &values);
            values
        }
        Err(error) => {
            // The broken file stays for whoever repairs it, under another name: the next change writes a new one.
            eprintln!("ade: {error}");
            let _ = std::fs::rename(file, file.with_extension("json.broken"));
            BTreeMap::new()
        }
    }
}

fn write(file: &Path, values: &BTreeMap<String, String>) {
    let written = serde_json::to_value(values).map_err(|error| error.to_string()).and_then(|values| ade_core::store::write_json(file, &values));
    if let Err(error) = written {
        eprintln!("ade: {error}");
    }
}

/// The value kept in `root` as the app starts, for what has to be known before anything of gpui runs.
pub fn peek(root: &Path, key: &str) -> Option<String> {
    ade_core::store::read_json::<BTreeMap<String, String>>(&root.join(FILE)).ok()??.remove(key)
}

pub fn storage(cx: &App) -> Entity<Storage> {
    cx.global::<Shared>().0.clone()
}

pub fn get(key: &str, cx: &App) -> Option<String> {
    cx.global::<Shared>().0.read(cx).values.get(key).cloned()
}

#[cfg(feature = "driver")]
pub fn all(cx: &App) -> BTreeMap<String, String> {
    cx.global::<Shared>().0.read(cx).values.clone()
}

/// The value as JSON of `T`; None for none, or one another build wrote in a way this one cannot read.
pub fn load<T: DeserializeOwned>(key: &str, cx: &App) -> Option<T> {
    serde_json::from_str(&get(key, cx)?).ok()
}

pub fn set(key: &str, value: impl Into<String>, cx: &mut App) {
    let value = value.into();
    storage(cx).update(cx, |storage, cx| {
        if storage.values.get(key) != Some(&value) {
            storage.values.insert(key.into(), value);
            storage.changed(key, cx);
        }
    });
}

pub fn save<T: Serialize>(key: &str, value: &T, cx: &mut App) {
    match serde_json::to_string(value) {
        Ok(value) => set(key, value, cx),
        Err(error) => eprintln!("ade: {key}: {error}"),
    }
}

pub fn remove(key: &str, cx: &mut App) {
    storage(cx).update(cx, |storage, cx| {
        if storage.values.remove(key).is_some() {
            storage.changed(key, cx);
        }
    });
}

/// Until the app quits: what a view keeps between two showings and no later run needs.
pub fn passing(key: &str, cx: &App) -> Option<String> {
    cx.global::<Shared>().0.read(cx).passing.get(key).cloned()
}

pub fn set_passing(key: &str, value: Option<String>, cx: &mut App) {
    storage(cx).update(cx, |storage, _| match value {
        Some(value) => drop(storage.passing.insert(key.into(), value)),
        None => drop(storage.passing.remove(key)),
    });
}

/// Calls `changed` whenever a key that starts with `prefix` changes.
pub fn observe<V: 'static>(prefix: &'static str, cx: &mut Context<V>, mut changed: impl FnMut(&mut V, &str, &mut Context<V>) + 'static) -> Subscription {
    let storage = storage(cx);
    cx.subscribe(&storage, move |view, _, Changed(key), cx| {
        if key.starts_with(prefix) {
            changed(view, key, cx);
        }
    })
}

impl Storage {
    fn changed(&mut self, key: &str, cx: &mut Context<Storage>) {
        cx.emit(Changed(key.into()));
        if self.file.is_none() || self.saving.is_some() {
            return;
        }
        self.saving = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SETTLE).await;
            let _ = this.update(cx, |storage, _| storage.save());
        }));
    }

    fn save(&mut self) {
        if self.saving.take().is_some()
            && let Some(file) = &self.file
        {
            write(file, &self.values);
        }
    }
}

/// The page's `localStorage` of the versions before, in the profile of the Chromium they ran in.
mod chromium {
    use std::collections::BTreeMap;
    use std::path::{Path, PathBuf};

    use rusty_leveldb::{DB, LdbIterator as _, Options};

    /// The pages of a release, as Chromium names their origins.
    const ORIGINS: [&str; 2] = ["http://tauri.localhost", "tauri://localhost"];

    fn folder() -> Option<PathBuf> {
        Some(dirs::cache_dir()?.join(ade_host::shell::IDENTIFIER).join("cef/Default/Local Storage/leveldb"))
    }

    pub fn values() -> Result<BTreeMap<String, String>, String> {
        let Some(folder) = folder().filter(|folder| folder.join("CURRENT").is_file()) else { return Ok(BTreeMap::new()) };
        // A copy: opening a database writes to it, and the version it is of may still run or be gone back to.
        let copy = tempfile::tempdir().map_err(|error| error.to_string())?;
        for entry in std::fs::read_dir(&folder).map_err(|error| error.to_string())? {
            let entry = entry.map_err(|error| error.to_string())?;
            if entry.file_name() != "LOCK" && entry.path().is_file() {
                std::fs::copy(entry.path(), copy.path().join(entry.file_name())).map_err(|error| error.to_string())?;
            }
        }
        read(copy.path())
    }

    fn read(folder: &Path) -> Result<BTreeMap<String, String>, String> {
        let options = Options { create_if_missing: false, ..Options::default() };
        let mut database = DB::open(folder, options).map_err(|error| error.to_string())?;
        let mut entries = database.new_iter().map_err(|error| error.to_string())?;
        let mut values = BTreeMap::new();
        while let Some((key, value)) = entries.next() {
            if let Some((key, value)) = entry(&key, &value) {
                values.insert(key, value);
            }
        }
        Ok(values)
    }

    /// `_<origin>\0<key>` and its value, each text behind a byte that says how it is written.
    pub(super) fn entry(key: &[u8], value: &[u8]) -> Option<(String, String)> {
        let rest = ORIGINS.iter().find_map(|origin| key.strip_prefix(b"_")?.strip_prefix(origin.as_bytes())?.strip_prefix(b"\0"))?;
        Some((text(rest)?, text(value)?))
    }

    fn text(bytes: &[u8]) -> Option<String> {
        match bytes.split_first()? {
            (0, wide) => String::from_utf16(&wide.chunks_exact(2).map(|pair| u16::from_le_bytes([pair[0], pair[1]])).collect::<Vec<_>>()).ok(),
            (1, latin) => Some(latin.iter().copied().map(char::from).collect()),
            _ => None,
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn the_pages_own_values_are_read_and_no_other_origins() {
            let folder = tempfile::tempdir().unwrap();
            let mut database = DB::open(folder.path(), Options::default()).unwrap();
            let wide: Vec<u8> = std::iter::once(0).chain("zażółć".encode_utf16().flat_map(u16::to_le_bytes)).collect();
            database.put(b"_http://tauri.localhost\0\x01sidebar:open", b"\x01true").unwrap();
            database.put(b"_http://tauri.localhost\0\x01name", &wide).unwrap();
            database.put(b"_https://example.com\0\x01secret", b"\x01no").unwrap();
            database.put(b"META:http://tauri.localhost", b"\x08\x01").unwrap();
            database.put(b"VERSION", b"1").unwrap();
            database.flush().unwrap();
            drop(database);
            let values = read(folder.path()).unwrap();
            assert_eq!(values, BTreeMap::from([("name".to_string(), "zażółć".to_string()), ("sidebar:open".into(), "true".into())]));
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use gpui_kit::TestAppContext;

    use super::*;

    #[gpui_kit::test]
    fn a_change_is_heard_and_reaches_the_disk(cx: &mut TestAppContext) {
        let root = tempfile::tempdir().unwrap();
        ade_core::store::write_json(&root.path().join(FILE), &serde_json::json!({ "kept": "1" })).unwrap();
        cx.update(|cx| install(Some(root.path()), cx));
        let heard = Rc::new(RefCell::new(Vec::new()));
        let log = heard.clone();
        let listener = cx.new(|cx| observe("panel:", cx, move |_: &mut Subscription, key, _| log.borrow_mut().push(key.to_string())));
        cx.update(|cx| {
            assert_eq!(get("kept", cx).as_deref(), Some("1"));
            save("panel:a", &vec![1, 2], cx);
            set("panel:a", "[1,2]", cx);
            set("other", "x", cx);
            assert_eq!(load::<Vec<u8>>("panel:a", cx), Some(vec![1, 2]));
            assert_eq!(load::<bool>("panel:a", cx), None);
            set_passing("p", Some("y".into()), cx);
        });
        cx.run_until_parked();
        assert_eq!(*heard.borrow(), ["panel:a"]);
        cx.executor().advance_clock(SETTLE * 2);
        cx.run_until_parked();
        let saved: BTreeMap<String, String> = ade_core::store::read_json(&root.path().join(FILE)).unwrap().unwrap();
        assert_eq!(saved.keys().collect::<Vec<_>>(), ["kept", "other", "panel:a"]);
        drop(listener);
    }

    #[test]
    fn a_broken_file_is_set_aside() {
        let root = tempfile::tempdir().unwrap();
        let file = root.path().join(FILE);
        std::fs::write(&file, "{").unwrap();
        assert!(read(&file).is_empty());
        assert_eq!(std::fs::read_to_string(root.path().join("window.json.broken")).unwrap(), "{");
    }
}
