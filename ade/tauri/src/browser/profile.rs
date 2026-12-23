//! The profiles a browser tab keeps its cookies, storage and cache in. Each is a directory of its own beside the app's
//! in CEF's cache, so what one profile is signed in to never meets another's or the app's own; an incognito tab has no
//! directory and keeps nothing past its closing. Which profiles there are and what they are called is the window's to
//! keep: it names the profile a tab opens in, and this module turns the name into a directory.
//!
//! A removed profile's directory is deleted only while Chromium does not hold it: at once when no tab opened in it
//! during this run of the app, and the next time the app runs otherwise. Until then the name is kept here, and no tab
//! opens in it again.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::{Path, PathBuf};

use ade_core::store;
use serde::{Deserialize, Serialize};

const FILE: &str = "browser-profiles.json";
/// The default profile's directory, which it had before there were others.
const DEFAULT_DIRECTORY: &str = "browser";
const DIRECTORY_PREFIX: &str = "browser-profile-";
const DEFAULT_ID: &str = "default";
const INCOGNITO_ID: &str = "incognito";
const ID_MAX_LENGTH: usize = 64;

/// Where a tab keeps what its pages store.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Profile {
    Default,
    /// In memory, and the tab's alone: gone when the tab closes.
    Incognito,
    /// A profile the user made, by the name the window gave it.
    Named(String),
}

impl Profile {
    /// The profile the window names: the default one for none. A name of the user's profile is one the app made, of
    /// lowercase letters, digits and hyphens: it becomes a directory's name, so anything else is refused.
    pub fn parse(id: Option<&str>) -> Result<Profile, String> {
        match id {
            None | Some(DEFAULT_ID) => Ok(Profile::Default),
            Some(INCOGNITO_ID) => Ok(Profile::Incognito),
            Some(id) if is_name(id) => Ok(Profile::Named(id.into())),
            Some(_) => Err("This is not a browser profile of Agent's.".into()),
        }
    }

    /// The profile's directory under CEF's cache; none for incognito.
    pub fn directory(&self) -> Option<String> {
        match self {
            Profile::Default => Some(DEFAULT_DIRECTORY.into()),
            Profile::Incognito => None,
            Profile::Named(id) => Some(format!("{DIRECTORY_PREFIX}{id}")),
        }
    }

    /// The name of a profile the user made.
    pub fn name(&self) -> Option<&str> {
        match self {
            Profile::Named(id) => Some(id),
            _ => None,
        }
    }

    /// What the file keeps the profile's directory under; nothing for incognito, which has none.
    fn key(&self) -> Option<&str> {
        match self {
            Profile::Default => Some(DEFAULT_ID),
            Profile::Incognito => None,
            Profile::Named(id) => Some(id),
        }
    }
}

fn is_name(id: &str) -> bool {
    let plain = |byte: u8| byte.is_ascii_lowercase() || byte.is_ascii_digit();
    !id.is_empty() && id.len() <= ID_MAX_LENGTH && id.bytes().all(|byte| plain(byte) || byte == b'-') && plain(id.as_bytes()[0])
}

/// What the file keeps: where CEF put each profile a tab opened in, and which of the user's were removed since.
#[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
struct Kept {
    #[serde(default)]
    directories: BTreeMap<String, PathBuf>,
    #[serde(default)]
    removed: BTreeSet<String>,
}

fn read(root: &Path) -> Result<Kept, String> {
    Ok(store::read_json(&root.join(FILE))?.unwrap_or_default())
}

fn write(root: &Path, kept: &Kept) -> Result<(), String> {
    store::write_json(&root.join(FILE), &serde_json::to_value(kept).map_err(|error| error.to_string())?)
}

/// Remembers where CEF keeps `profile`, as CEF itself said when a tab opened in it.
pub fn located(root: &Path, profile: &Profile, directory: &Path) -> Result<(), String> {
    let Some(key) = profile.key() else { return Ok(()) };
    let mut kept = read(root)?;
    if kept.directories.get(key).is_some_and(|known| known == directory) {
        return Ok(());
    }
    kept.directories.insert(key.into(), directory.into());
    write(root, &kept)
}

/// Where CEF keeps `profile`, once a tab has opened in it.
pub fn directory(root: &Path, profile: &Profile) -> Result<Option<PathBuf>, String> {
    let Some(key) = profile.key() else { return Ok(None) };
    Ok(read(root)?.directories.get(key).filter(|directory| is_directory_of(directory, profile)).cloned())
}

/// Whether profile `id` was removed: no tab opens in it again.
pub fn is_removed(root: &Path, id: &str) -> Result<bool, String> {
    Ok(read(root)?.removed.contains(id))
}

/// Removes profile `id`. Its directory goes with the next `sweep` that finds it unused.
pub fn remove(root: &Path, id: &str) -> Result<(), String> {
    let mut kept = read(root)?;
    if !kept.removed.insert(id.into()) {
        return Ok(());
    }
    write(root, &kept)
}

/// Chromium on Linux and Windows opens the last active profile, and re-creates it if its directory no longer exists.
/// Run only before CEF starts. The cache root comes from the runtime configuration, never the registry.
#[cfg(any(test, target_os = "linux", windows))]
pub fn forget_startup_profile(root: &Path, cache: &Path) -> Result<(), String> {
    let kept = read(root)?;
    if kept.removed.is_empty() || cache.is_symlink() {
        return Ok(());
    }
    let path = cache.join("Local State");
    if path.is_symlink() {
        return Err("Refusing to edit a linked Chromium Local State file.".into());
    }
    let Some(mut state) = store::read_json::<serde_json::Value>(&path)? else { return Ok(()) };
    let Some(last) = state.pointer_mut("/profile/last_used") else { return Ok(()) };
    let Some(name) = last.as_str() else { return Ok(()) };
    let Some(id) = name.strip_prefix(DIRECTORY_PREFIX) else { return Ok(()) };
    if kept.removed.contains(id) && matches!(Profile::parse(Some(id)), Ok(Profile::Named(_))) && kept.directories.get(id).is_some_and(|dir| dir == &cache.join(name) && !dir.is_symlink()) {
        // Chromium's global profile, distinct from the browser tab profile called "browser".
        *last = serde_json::Value::from("Default");
        store::write_json(&path, &state)?;
    }
    Ok(())
}

/// Deletes the directories of removed profiles that no tab opened in during this run, `loaded` being those one did,
/// and forgets them. The names it deleted for.
pub fn sweep(root: &Path, loaded: &HashSet<String>) -> Result<Vec<String>, String> {
    let mut kept = read(root)?;
    let due: Vec<String> = kept.removed.iter().filter(|id| !loaded.contains(*id)).cloned().collect();
    let mut swept = Vec::new();
    for id in due {
        match kept.directories.get(&id) {
            // Never opened, so never made; or the file names a place that is not this profile's, which is left alone.
            None => {}
            Some(directory) if !is_name(&id) || !is_directory_of(directory, &Profile::Named(id.clone())) => {}
            Some(directory) => match std::fs::remove_dir_all(directory) {
                Ok(()) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                // Kept for the next sweep.
                Err(error) => {
                    eprintln!("ade: a removed browser profile's data stays for now: {error}");
                    continue;
                }
            },
        }
        kept.directories.remove(&id);
        kept.removed.remove(&id);
        swept.push(id);
    }
    if !swept.is_empty() {
        write(root, &kept)?;
    }
    Ok(swept)
}

/// Whether `directory` is the one `profile` has: its own name under some absolute place, and a real directory rather
/// than a link to one. Nothing else is ever cleared or deleted, whatever the file says.
fn is_directory_of(directory: &Path, profile: &Profile) -> bool {
    let Some(name) = profile.directory() else { return false };
    directory.is_absolute()
        && directory.file_name().and_then(|found| found.to_str()) == Some(name.as_str())
        // One that is not there is as good: there is then nothing to delete.
        && std::fs::symlink_metadata(directory).map(|found| found.is_dir()).unwrap_or(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "profile-0f8fad5b-d9cb-469f-a165-70867728950e";

    fn home(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("ade-t3-6517-browser-profile-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        root
    }

    fn named(id: &str) -> Profile {
        Profile::Named(id.into())
    }

    /// A profile's directory as CEF makes it, with something in it.
    fn made(root: &Path, id: &str) -> PathBuf {
        let directory = root.join("cef").join(format!("{DIRECTORY_PREFIX}{id}"));
        std::fs::create_dir_all(directory.join("Network")).unwrap();
        std::fs::write(directory.join("Network").join("Cookies"), "made up").unwrap();
        directory
    }

    #[test]
    fn only_a_removed_profile_in_this_cache_loses_its_startup_selection() {
        let root = home("startup");
        let cache = root.join("cef");
        let dir = made(&root, ID);
        let path = cache.join("Local State");
        let mut state = serde_json::json!({"profile":{"last_used": named(ID).directory(), "other": true}, "unknown": [42]});
        store::write_json(&path, &state).unwrap();
        located(&root, &named(ID), &dir).unwrap();
        forget_startup_profile(&root, &cache).unwrap();
        assert_eq!(store::read_json(&path).unwrap(), Some(state.clone()));
        remove(&root, ID).unwrap();
        located(&root, &named(ID), &root.join("other").join(dir.file_name().unwrap())).unwrap();
        forget_startup_profile(&root, &cache).unwrap();
        assert_eq!(store::read_json(&path).unwrap(), Some(state.clone()));
        located(&root, &named(ID), &dir).unwrap();
        forget_startup_profile(&root, &cache).unwrap();
        state["profile"]["last_used"] = "Default".into();
        assert_eq!(store::read_json(&path).unwrap(), Some(state));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_profile_is_the_default_one_incognito_or_a_name_the_app_made() {
        assert_eq!(Profile::parse(None), Ok(Profile::Default));
        assert_eq!(Profile::parse(Some("default")), Ok(Profile::Default));
        assert_eq!(Profile::parse(Some("incognito")), Ok(Profile::Incognito));
        assert_eq!(Profile::parse(Some(ID)), Ok(Profile::Named(ID.into())));
        // The default profile keeps the directory it always had; incognito has none.
        assert_eq!(Profile::Default.directory().as_deref(), Some("browser"));
        assert_eq!(Profile::Incognito.directory(), None);
        assert_eq!(Profile::Named(ID.into()).directory(), Some(format!("browser-profile-{ID}")));
        assert_eq!((Profile::Default.name(), Profile::Named(ID.into()).name()), (None, Some(ID)));
    }

    #[test]
    fn a_name_that_could_leave_the_cache_is_refused() {
        let long = "a".repeat(ID_MAX_LENGTH + 1);
        for id in ["", "..", "../browser", "a/b", "a\\b", "a.b", "Work", "work profile", "-work", "prøve", "a\0b", long.as_str()] {
            assert!(Profile::parse(Some(id)).is_err(), "{id:?} was taken for a profile");
        }
        assert!(Profile::parse(Some(&"a".repeat(ID_MAX_LENGTH))).is_ok());
    }

    #[test]
    fn a_removed_profile_never_opened_in_this_run_loses_its_directory_at_once() {
        let root = home("unused");
        let directory = made(&root, ID);
        located(&root, &named(ID), &directory).unwrap();
        assert_eq!(super::directory(&root, &named(ID)).unwrap(), Some(directory.clone()));
        assert!(!is_removed(&root, ID).unwrap());
        remove(&root, ID).unwrap();
        assert!(is_removed(&root, ID).unwrap());
        assert_eq!(sweep(&root, &HashSet::new()).unwrap(), [ID]);
        assert!(!directory.exists());
        // Its neighbours stay, and nothing is left to remember.
        assert!(root.join("cef").exists());
        assert_eq!(read(&root).unwrap(), Kept::default());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn one_a_tab_opened_in_during_this_run_keeps_its_directory_until_the_next() {
        let root = home("loaded");
        let directory = made(&root, ID);
        located(&root, &named(ID), &directory).unwrap();
        remove(&root, ID).unwrap();
        let loaded = HashSet::from([ID.to_string()]);
        assert!(sweep(&root, &loaded).unwrap().is_empty());
        assert!(directory.join("Network").join("Cookies").exists());
        // No tab opens in it meanwhile, and the next run deletes it.
        assert!(is_removed(&root, ID).unwrap());
        assert_eq!(sweep(&root, &HashSet::new()).unwrap(), [ID]);
        assert!(!directory.exists());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn only_the_profiles_own_directory_is_ever_deleted() {
        let root = home("stray");
        let other = "profile-other";
        let elsewhere = root.join("documents");
        std::fs::create_dir_all(&elsewhere).unwrap();
        std::fs::write(elsewhere.join("kept.txt"), "kept").unwrap();
        // A file that names another place for the profile, a relative one, another profile's, or a link to one.
        let neighbour = made(&root, other);
        let link = root.join("cef").join(format!("{DIRECTORY_PREFIX}linked"));
        std::os::unix::fs::symlink(&elsewhere, &link).unwrap();
        for (id, directory) in [(ID, elsewhere.clone()), ("relative", PathBuf::from(format!("{DIRECTORY_PREFIX}relative"))), ("mine", neighbour.clone()), ("linked", link.clone())] {
            located(&root, &named(id), &directory).unwrap();
            assert_eq!(super::directory(&root, &named(id)).unwrap(), None);
            remove(&root, id).unwrap();
        }
        let mut swept = sweep(&root, &HashSet::new()).unwrap();
        swept.sort();
        assert_eq!(swept, ["linked", "mine", ID, "relative"]);
        assert!(elsewhere.join("kept.txt").exists());
        assert!(neighbour.join("Network").join("Cookies").exists());
        assert!(link.exists());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn the_default_profile_is_found_for_clearing_and_never_deleted() {
        let root = home("default");
        let directory = root.join("cef").join(DEFAULT_DIRECTORY);
        std::fs::create_dir_all(&directory).unwrap();
        assert_eq!(super::directory(&root, &Profile::Default).unwrap(), None);
        located(&root, &Profile::Default, &directory).unwrap();
        located(&root, &Profile::Default, &directory).unwrap();
        assert_eq!(super::directory(&root, &Profile::Default).unwrap(), Some(directory.clone()));
        // Incognito has no place, and is told of none.
        located(&root, &Profile::Incognito, &directory).unwrap();
        assert_eq!(super::directory(&root, &Profile::Incognito).unwrap(), None);
        // A file that calls the default profile removed deletes nothing: its directory is not a removed profile's.
        remove(&root, DEFAULT_ID).unwrap();
        assert_eq!(sweep(&root, &HashSet::new()).unwrap(), [DEFAULT_ID]);
        assert!(directory.exists());
        // Nor is another place taken for the default profile's.
        located(&root, &Profile::Default, &root.join("cef")).unwrap();
        assert_eq!(super::directory(&root, &Profile::Default).unwrap(), None);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_profile_no_tab_ever_opened_in_has_nothing_to_delete() {
        let root = home("never");
        remove(&root, ID).unwrap();
        remove(&root, ID).unwrap();
        assert_eq!(sweep(&root, &HashSet::new()).unwrap(), [ID]);
        assert!(!is_removed(&root, ID).unwrap());
        // Nothing removed, nothing to do: the file is not even written.
        std::fs::remove_file(root.join(FILE)).unwrap();
        assert!(sweep(&root, &HashSet::new()).unwrap().is_empty());
        assert!(!root.join(FILE).exists());
        std::fs::remove_dir_all(root).unwrap();
    }
}
