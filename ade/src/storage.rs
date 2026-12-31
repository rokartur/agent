//! What the interface kept on this device before it was a page in the system's web view: `window.json` of the versions on
//! GPUI, the `localStorage` in Chromium's profile of those before. The page takes it over once, as it was.

use std::collections::BTreeMap;
use std::path::Path;

const FILE: &str = "window.json";
/// The file under this name has been taken over.
const TAKEN: &str = "window.json.imported";

/// A script that gives the page the values it has none of its own for; None when there is nothing to take over.
pub fn takeover(root: &Path) -> Option<String> {
    let file = root.join(FILE);
    let kept = ade_core::store::read_json::<BTreeMap<String, String>>(&file).unwrap_or_else(|error| {
        eprintln!("ade: {error}");
        None
    });
    let values = match kept {
        Some(values) => values,
        None if root.join(TAKEN).exists() => return None,
        None => chromium::values().unwrap_or_else(|error| {
            eprintln!("ade: the window's earlier choices could not be read: {error}");
            BTreeMap::new()
        }),
    };
    (!values.is_empty()).then(|| script(&values))
}

fn script(values: &BTreeMap<String, String>) -> String {
    let values = serde_json::to_string(values).expect("texts are JSON");
    format!("for (const [key, value] of Object.entries({values})) if (localStorage.getItem(key) === null) localStorage.setItem(key, value);")
}

/// The page has run the script.
pub fn taken(root: &Path) {
    let (file, taken) = (root.join(FILE), root.join(TAKEN));
    if taken.exists() {
        return;
    }
    let done = if file.exists() { std::fs::rename(&file, &taken) } else { std::fs::write(&taken, "{}") };
    if let Err(error) = done {
        eprintln!("ade: {}: {error}", taken.display());
    }
}

/// The page's `localStorage` of the versions on Chromium, in the profile it ran in.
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
            (0, wide) => String::from_utf16(&wide.as_chunks::<2>().0.iter().map(|pair| u16::from_le_bytes([pair[0], pair[1]])).collect::<Vec<_>>()).ok(),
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
    use super::*;

    #[test]
    fn the_windows_file_is_taken_over_once() {
        let root = tempfile::tempdir().unwrap();
        ade_core::store::write_json(&root.path().join(FILE), &serde_json::json!({ "panel:open": "true" })).unwrap();
        assert!(takeover(root.path()).unwrap().contains(r#"{"panel:open":"true"}"#));
        taken(root.path());
        assert!(!root.path().join(FILE).exists());
        assert_eq!(takeover(root.path()), None);
    }
}
