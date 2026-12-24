//! The browsers cookies are imported from: where each keeps its profiles, which ones hold cookies, and whether it runs.
//! A browser counts as installed once it has a profile with cookies; an installer makes the empty folders too.

use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};

use rusqlite::Connection;
use serde::Deserialize;

use super::{BrowserImportFailure, BrowserImportSource, BrowserImportSourceId, BrowserImportSourceProfile, journals, open, safari};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Os {
    Mac,
    Linux,
    Windows,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Engine {
    Chromium,
    Firefox,
    Safari,
}

/// The order the window lists them in.
const ALL: [BrowserImportSourceId; 5] = [BrowserImportSourceId::Chrome, BrowserImportSourceId::Safari, BrowserImportSourceId::Firefox, BrowserImportSourceId::Zen, BrowserImportSourceId::Helium];

impl BrowserImportSourceId {
    fn name(self) -> &'static str {
        match self {
            BrowserImportSourceId::Chrome => "Chrome",
            BrowserImportSourceId::Safari => "Safari",
            BrowserImportSourceId::Firefox => "Firefox",
            BrowserImportSourceId::Zen => "Zen",
            BrowserImportSourceId::Helium => "Helium",
        }
    }

    pub(super) fn engine(self) -> Engine {
        match self {
            BrowserImportSourceId::Chrome | BrowserImportSourceId::Helium => Engine::Chromium,
            BrowserImportSourceId::Firefox | BrowserImportSourceId::Zen => Engine::Firefox,
            BrowserImportSourceId::Safari => Engine::Safari,
        }
    }
}

/// Where this system keeps an app's data. A value, so that every system's paths are tested on any.
pub(super) struct Places {
    pub(super) os: Os,
    pub(super) home: PathBuf,
    /// Linux: `XDG_CONFIG_HOME`, and Chrome's own word for it.
    pub(super) config: PathBuf,
    pub(super) chrome_config: PathBuf,
    /// Windows: the roaming and the local application data.
    pub(super) app_data: PathBuf,
    pub(super) local_app_data: PathBuf,
    /// Where a copy of a database goes while it is read: Agent's own folder.
    pub(super) copies: PathBuf,
}

impl Places {
    pub(super) fn here(copies: PathBuf) -> Places {
        let variable = |name: &str| std::env::var_os(name).map(PathBuf::from).filter(|path| path.is_absolute());
        let home = std::env::home_dir().unwrap_or_default();
        let config = variable("XDG_CONFIG_HOME").unwrap_or_else(|| home.join(".config"));
        Places {
            os: if cfg!(target_os = "macos") {
                Os::Mac
            } else if cfg!(windows) {
                Os::Windows
            } else {
                Os::Linux
            },
            chrome_config: variable("CHROME_CONFIG_HOME").unwrap_or_else(|| config.clone()),
            config,
            home,
            app_data: variable("APPDATA").unwrap_or_default(),
            local_app_data: variable("LOCALAPPDATA").unwrap_or_default(),
            copies,
        }
    }

    /// The folders `id` keeps its profiles under. Chrome on Windows has none here: since version 127 it seals its cookies
    /// so that no other program opens them.
    pub(super) fn roots(&self, id: BrowserImportSourceId) -> Vec<PathBuf> {
        use BrowserImportSourceId as Id;
        let support = || self.home.join("Library").join("Application Support");
        let roots = match (self.os, id) {
            (Os::Mac, Id::Chrome) => vec![support().join("Google").join("Chrome")],
            (Os::Mac, Id::Helium) => vec![support().join("net.imput.helium")],
            (Os::Mac, Id::Firefox) => vec![support().join("Firefox")],
            (Os::Mac, Id::Zen) => vec![support().join("zen")],
            (Os::Mac, Id::Safari) => vec![self.home.join("Library/Containers/com.apple.Safari/Data/Library")],
            (Os::Linux, Id::Chrome) => vec![self.chrome_config.join("google-chrome")],
            (Os::Linux, Id::Helium) => vec![self.config.join("net.imput.helium")],
            // The package's, the newer versions' under the XDG folder, Snap's and Flatpak's.
            (Os::Linux, Id::Firefox) => vec![
                self.home.join(".mozilla/firefox"),
                self.config.join("mozilla/firefox"),
                self.home.join("snap/firefox/common/.mozilla/firefox"),
                self.home.join(".var/app/org.mozilla.firefox/.mozilla/firefox"),
                self.home.join(".var/app/org.mozilla.firefox/config/mozilla/firefox"),
            ],
            (Os::Linux, Id::Zen) => vec![self.config.join("zen"), self.home.join(".zen"), self.home.join(".var/app/app.zen_browser.zen/zen")],
            (Os::Windows, Id::Helium) => vec![self.local_app_data.join("imput").join("Helium").join("User Data")],
            (Os::Windows, Id::Firefox) => vec![self.app_data.join("Mozilla").join("Firefox")],
            (Os::Windows, Id::Zen) => vec![self.app_data.join("zen")],
            (Os::Linux | Os::Windows, Id::Safari) | (Os::Windows, Id::Chrome) => Vec::new(),
        };
        // An unset variable makes a relative one, which would be looked for wherever the app runs.
        roots.into_iter().filter(|root| root.is_absolute()).collect()
    }
}

/// A profile that holds cookies.
pub(super) struct Found {
    pub(super) directory: PathBuf,
    pub(super) name: String,
    /// The file its cookies are in.
    pub(super) store: PathBuf,
}

/// The browsers this computer has, or `only` that one, as the window shows them.
pub(super) fn list(places: &Places, only: Option<BrowserImportSourceId>) -> Vec<BrowserImportSource> {
    ALL.into_iter()
        .filter(|id| only.is_none_or(|only| only == *id))
        .filter_map(|id| {
            let unavailable = unavailable(id, places);
            let found = if unavailable == Some(BrowserImportFailure::NeedsFullDiskAccess) { Vec::new() } else { profiles(id, places) };
            if found.is_empty() && unavailable.is_none() {
                return None;
            }
            let profiles = found
                .into_iter()
                .map(|profile| BrowserImportSourceProfile {
                    cookies: if unavailable.is_none() { count(id, &profile.store, places) } else { None },
                    directory: profile.directory.to_string_lossy().into_owned(),
                    name: profile.name,
                })
                .collect();
            Some(BrowserImportSource { id, name: id.name().into(), profiles, unavailable })
        })
        .collect()
}

/// What stands between the user and the cookies of `id`, as far as it shows before they are read.
pub(super) fn unavailable(id: BrowserImportSourceId, places: &Places) -> Option<BrowserImportFailure> {
    if id.engine() == Engine::Safari {
        let denied = places.roots(id).iter().any(|root| std::fs::File::open(safari_store(&root.join("Cookies"))).is_err_and(|error| safari::is_denied(&error)));
        return denied.then_some(BrowserImportFailure::NeedsFullDiskAccess);
    }
    running(id, places).then_some(BrowserImportFailure::BrowserRunning)
}

/// How many cookies are in `store`, when it can be told without a copy.
fn count(id: BrowserImportSourceId, store: &Path, places: &Places) -> Option<u32> {
    let query = match id.engine() {
        Engine::Chromium => "select count(*) from cookies",
        // Those of a container or of one site under another never come over.
        Engine::Firefox => "select count(*) from moz_cookies where originAttributes = ''",
        Engine::Safari => return None,
    };
    let database = if journals(store).is_empty() { open(store, &places.copies).ok()? } else { return None };
    database.connection.query_row(query, [], |row| row.get(0)).ok()
}

/// The profiles of `id` that hold cookies.
pub(super) fn profiles(id: BrowserImportSourceId, places: &Places) -> Vec<Found> {
    let mut found: Vec<Found> = Vec::new();
    for root in places.roots(id) {
        let of_root = match id.engine() {
            Engine::Chromium => chromium_profiles(&root),
            Engine::Firefox => firefox_profiles(&root, if places.os == Os::Linux { root.clone() } else { root.join("Profiles") }),
            Engine::Safari => safari_profiles(&root, &places.copies),
        };
        for profile in of_root {
            if !found.iter().any(|known| known.directory == profile.directory) {
                found.push(profile);
            }
        }
    }
    found
}

fn folders(root: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(root).into_iter().flatten().flatten().filter(|entry| entry.path().is_dir()).filter_map(|entry| entry.file_name().into_string().ok()).collect();
    names.sort();
    names
}

fn chromium_profiles(root: &Path) -> Vec<Found> {
    #[derive(Default, Deserialize)]
    struct State {
        #[serde(default)]
        profile: Profiles,
    }
    #[derive(Default, Deserialize)]
    struct Profiles {
        #[serde(default)]
        info_cache: BTreeMap<String, Info>,
    }
    #[derive(Deserialize)]
    struct Info {
        name: Option<String>,
    }
    let state: State = std::fs::read(root.join("Local State")).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default();
    let mut named: Vec<(String, String)> = state.profile.info_cache.into_iter().map(|(folder, info)| (folder, info.name.unwrap_or_default().trim().to_string())).collect();
    if named.is_empty() {
        named = folders(root).into_iter().map(|folder| (folder, String::new())).collect();
    }
    named
        .into_iter()
        // The file is anyone's to write: a profile is a folder of the browser's own, never a way out of it.
        .filter(|(folder, _)| matches!(Path::new(folder).components().collect::<Vec<_>>()[..], [Component::Normal(only)] if only == folder.as_str()))
        .filter_map(|(folder, name)| {
            let directory = root.join(&folder);
            // An upgrade to version 96 left the older file behind.
            let store = [directory.join("Network").join("Cookies"), directory.join("Cookies")].into_iter().find(|store| store.is_file())?;
            Some(Found { directory, name: if name.is_empty() { folder } else { name }, store })
        })
        .collect()
}

fn firefox_profiles(root: &Path, fallback: PathBuf) -> Vec<Found> {
    let found = |directory: PathBuf, name: String| {
        let store = directory.join("cookies.sqlite");
        store.is_file().then_some(Found { directory, name, store })
    };
    let declared = std::fs::read_to_string(root.join("profiles.ini")).map(|ini| declared(&ini, root)).unwrap_or_default();
    let declared: Vec<Found> = declared.into_iter().filter_map(|(directory, name)| found(directory, name)).collect();
    if !declared.is_empty() {
        return declared;
    }
    // The file may name only profiles that are gone.
    folders(&fallback).into_iter().filter_map(|folder| found(fallback.join(&folder), folder)).collect()
}

/// The profiles profiles.ini declares: its `[Profile0]` sections, and not the `[Install…]` ones, which choose among them.
fn declared(ini: &str, root: &Path) -> Vec<(PathBuf, String)> {
    let mut sections: Vec<BTreeMap<String, String>> = Vec::new();
    let mut inside = false;
    for line in ini.lines().map(str::trim) {
        if let Some(section) = line.strip_prefix('[') {
            inside = section.strip_suffix(']').and_then(|section| section.strip_prefix("Profile")).is_some_and(|number| !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit()));
            if inside {
                sections.push(BTreeMap::new());
            }
        } else if inside && let (Some((key, value)), Some(section)) = (line.split_once('='), sections.last_mut()) {
            section.insert(key.trim().to_ascii_lowercase(), value.trim().into());
        }
    }
    sections
        .into_iter()
        .filter_map(|mut section| {
            let path = section.remove("path").filter(|path| !path.is_empty() && !path.contains('\0'))?;
            let name = section.remove("name").filter(|name| !name.is_empty()).unwrap_or_else(|| path.clone());
            let directory = PathBuf::from(&path);
            match section.get("isrelative").map(String::as_str) {
                // One under the browser's folder stays there; one the user put elsewhere says where in full.
                None | Some("1") => directory.components().all(|part| matches!(part, Component::Normal(_) | Component::CurDir)).then(|| (root.join(directory), name)),
                Some("0") => directory.is_absolute().then_some((directory, name)),
                Some(_) => None,
            }
        })
        .collect()
}

fn safari_store(directory: &Path) -> PathBuf {
    directory.join("Cookies.binarycookies")
}

/// The first profile's cookies are Safari's own; each further one has a store of its own, by the id Safari's list of tabs
/// gives it.
fn safari_profiles(library: &Path, copies: &Path) -> Vec<Found> {
    let tabs = library.join("Safari").join("SafariTabs.db");
    let declared = if tabs.is_file() { open(&tabs, copies).ok().and_then(|tabs| safari_names(&tabs.connection).ok()).unwrap_or_default() } else { Vec::new() };
    let personal = declared.iter().find(|(id, _)| id == "DefaultProfile").map(|(_, name)| if name.is_empty() { "Personal".into() } else { name.clone() });
    let mut named = vec![(library.join("Cookies"), personal.unwrap_or_else(|| "Safari".into()))];
    let stores = library.join("WebKit").join("WebsiteDataStore");
    let further = if declared.is_empty() { folders(&stores).into_iter().map(|id| (id, String::new())).collect() } else { declared };
    for (id, name) in further.into_iter().filter(|(id, _)| is_uuid(id)) {
        named.push((stores.join(id.to_lowercase()).join("Cookies"), if name.is_empty() { id } else { name }));
    }
    named
        .into_iter()
        .filter_map(|(directory, name)| {
            let store = safari_store(&directory);
            store.is_file().then_some(Found { directory, name, store })
        })
        .collect()
}

fn safari_names(tabs: &Connection) -> rusqlite::Result<Vec<(String, String)>> {
    let mut query = tabs.prepare("select external_uuid, coalesce(title, '') from bookmarks where parent = 0 and type = 1 and subtype = 2 and deleted = 0 order by order_index")?;
    query.query_map([], |row| Ok((row.get(0)?, row.get::<_, String>(1)?.trim().to_string())))?.collect()
}

fn is_uuid(id: &str) -> bool {
    id.len() == 36 && id.bytes().enumerate().all(|(at, byte)| if [8, 13, 18, 23].contains(&at) { byte == b'-' } else { byte.is_ascii_hexdigit() })
}

/// Whether `id` runs, going by the lock it holds. Its cookies are then not all in the file, and some are half written.
/// Safari replaces its file whole, so it may run.
pub(super) fn running(id: BrowserImportSourceId, places: &Places) -> bool {
    match (id.engine(), places.os) {
        (Engine::Safari, _) => false,
        (Engine::Chromium, Os::Windows) => profiles(id, places).iter().any(|profile| is_opened_alone(&profile.store)),
        (Engine::Chromium, _) => places.roots(id).iter().any(|root| chromium_holds(root)),
        (Engine::Firefox, Os::Windows) => profiles(id, places).iter().any(|profile| is_opened_alone(&profile.directory.join("parent.lock"))),
        (Engine::Firefox, _) => profiles(id, places).iter().any(|profile| firefox_holds(&profile.directory)),
    }
}

/// Whether a program has `path` open and lets nobody else open it, as both kinds of browser do on Windows: a sharing or a
/// lock violation. The file itself stays behind when the browser quits.
fn is_opened_alone(path: &Path) -> bool {
    std::fs::File::open(path).is_err_and(|error| matches!(error.raw_os_error(), Some(32 | 33)))
}

/// Chromium's lock is a link to nowhere, named after its owner: `host-pid`. Whatever does not prove the owner gone, such
/// as another computer's name in a shared home, counts as running.
#[cfg(unix)]
fn chromium_holds(root: &Path) -> bool {
    let target = match std::fs::read_link(root.join("SingletonLock")) {
        Ok(target) => target,
        Err(error) => return !matches!(error.kind(), std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory),
    };
    let target = target.to_string_lossy();
    target.rsplit_once('-').is_none_or(|(host, pid)| sysinfo::System::host_name().is_none_or(|here| here != host) || is_alive(pid))
}

/// Firefox locks `.parentlock`, and also makes the link `lock` to `address:pid`, with a plus before the pid when the lock
/// on the file was granted: one that is free then is of a browser that is gone. A folder where files cannot be locked has
/// the link alone.
#[cfg(unix)]
fn firefox_holds(directory: &Path) -> bool {
    use std::os::fd::AsRawFd as _;
    if let Ok(file) = std::fs::File::open(directory.join(".parentlock")) {
        // SAFETY: `flock` is plain data, and the descriptor is open for the length of the call.
        let held = unsafe {
            let mut lock: libc::flock = std::mem::zeroed();
            lock.l_type = libc::F_WRLCK as _;
            lock.l_whence = libc::SEEK_SET as _;
            libc::fcntl(file.as_raw_fd(), libc::F_GETLK, &mut lock) == 0 && lock.l_type != libc::F_UNLCK as libc::c_short
        };
        if held {
            return true;
        }
    }
    let Ok(target) = std::fs::read_link(directory.join("lock")) else { return false };
    let target = target.to_string_lossy();
    let Some((address, pid)) = target.rsplit_once(':') else { return true };
    if pid.starts_with('+') {
        return false;
    }
    // An address this computer has can be bound to.
    let here = std::net::UdpSocket::bind((address, 0)).is_ok();
    !here || is_alive(pid)
}

/// Whether process `pid` runs, or is not a process's number at all.
#[cfg(unix)]
fn is_alive(pid: &str) -> bool {
    let Some(pid) = pid.parse::<libc::pid_t>().ok().filter(|pid| *pid > 0) else { return true };
    // SAFETY: signal 0 is sent to nobody; it only asks.
    unsafe { libc::kill(pid, 0) == 0 || std::io::Error::last_os_error().raw_os_error() != Some(libc::ESRCH) }
}

#[cfg(not(unix))]
fn chromium_holds(_root: &Path) -> bool {
    false
}

#[cfg(not(unix))]
fn firefox_holds(_directory: &Path) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::super::tests::{folder, made, places};
    use super::*;
    use BrowserImportSourceId as Id;

    fn found(id: Id, places: &Places) -> Vec<(String, String)> {
        profiles(id, places).into_iter().map(|found| (found.name, found.store.strip_prefix(&places.home).unwrap().to_string_lossy().replace('\\', "/"))).collect()
    }

    fn pairs(expected: &[(&str, &str)]) -> Vec<(String, String)> {
        expected.iter().map(|(name, store)| ((*name).to_string(), (*store).to_string())).collect()
    }

    fn write(path: &Path, contents: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, contents).unwrap();
    }

    #[test]
    fn each_browser_is_looked_for_where_its_system_keeps_it() {
        let home = folder();
        let under = |os, id| -> Vec<String> { places(home.path(), os).roots(id).iter().map(|root| root.strip_prefix(home.path()).unwrap().to_string_lossy().replace('\\', "/")).collect() };
        assert_eq!(under(Os::Mac, Id::Chrome), ["Library/Application Support/Google/Chrome"]);
        assert_eq!(under(Os::Mac, Id::Safari), ["Library/Containers/com.apple.Safari/Data/Library"]);
        assert_eq!(under(Os::Mac, Id::Firefox), ["Library/Application Support/Firefox"]);
        assert_eq!(under(Os::Mac, Id::Zen), ["Library/Application Support/zen"]);
        assert_eq!(under(Os::Mac, Id::Helium), ["Library/Application Support/net.imput.helium"]);
        assert_eq!(under(Os::Linux, Id::Chrome), [".config/google-chrome"]);
        assert_eq!(under(Os::Linux, Id::Firefox)[..3], [".mozilla/firefox", ".config/mozilla/firefox", "snap/firefox/common/.mozilla/firefox"]);
        assert_eq!(under(Os::Linux, Id::Zen), [".config/zen", ".zen", ".var/app/app.zen_browser.zen/zen"]);
        assert_eq!(under(Os::Linux, Id::Helium), [".config/net.imput.helium"]);
        assert_eq!(under(Os::Windows, Id::Firefox), ["Roaming/Mozilla/Firefox"]);
        assert_eq!(under(Os::Windows, Id::Zen), ["Roaming/zen"]);
        assert_eq!(under(Os::Windows, Id::Helium), ["Local/imput/Helium/User Data"]);
        // There is no Safari outside macOS, and Chrome on Windows opens its cookies to nobody.
        assert!([(Os::Linux, Id::Safari), (Os::Windows, Id::Safari), (Os::Windows, Id::Chrome)].into_iter().all(|(os, id)| under(os, id).is_empty()));
        // Without its variables Windows has no place to look, rather than the folder the app runs in.
        let mut lost = places(home.path(), Os::Windows);
        lost.app_data = PathBuf::new();
        assert!(lost.roots(Id::Firefox).is_empty());
    }

    #[test]
    fn chromiums_profiles_have_the_names_the_user_gave_them() {
        let home = folder();
        let places = places(home.path(), Os::Mac);
        let root = places.roots(Id::Chrome)[0].clone();
        write(&root.join("Default/Network/Cookies"), "");
        write(&root.join("Default/Cookies"), "what version 95 left");
        write(&root.join("Profile 1/Cookies"), "");
        write(&root.join("Profile 2/Preferences"), "never opened a page");
        write(&home.path().join("outside/Cookies"), "");
        let chrome = "Library/Application Support/Google/Chrome";
        // Without the list, by their folders.
        assert_eq!(found(Id::Chrome, &places), pairs(&[("Default", &format!("{chrome}/Default/Network/Cookies")), ("Profile 1", &format!("{chrome}/Profile 1/Cookies"))]));
        let outside = home.path().join("outside").to_string_lossy().replace('\\', "\\\\");
        write(
            &root.join("Local State"),
            &format!(
                r#"{{"profile": {{"info_cache": {{"Default": {{"name": " Work "}}, "Profile 1": {{}}, "Profile 2": {{"name": "Empty"}}, "../../../../outside": {{"name": "a"}}, "{outside}": {{"name": "b"}}, "..": {{}}, "": {{}}}}}}}}"#
            ),
        );
        assert_eq!(found(Id::Chrome, &places), pairs(&[("Work", &format!("{chrome}/Default/Network/Cookies")), ("Profile 1", &format!("{chrome}/Profile 1/Cookies"))]));
    }

    #[test]
    fn firefoxs_profiles_are_those_its_list_declares_and_that_hold_cookies() {
        let home = folder();
        let places = places(home.path(), Os::Mac);
        let root = places.roots(Id::Firefox)[0].clone();
        let elsewhere = home.path().join("elsewhere");
        for profile in [root.join("Profiles/one"), root.join("Profiles/unlisted"), elsewhere.clone(), root.join("../escaped")] {
            write(&profile.join("cookies.sqlite"), "");
        }
        let ini = format!(
            "[Install4F96D1932A9F858E]\nDefault=Profiles/one\n\n[Profile1]\r\nName=Main\r\nIsRelative=1\r\nPath=Profiles/one\r\n\n[Profile0]\nPath={}\nIsRelative=0\n\n[Profile2]\nName=Gone\nPath=Profiles/gone\n\n[Profile3]\nName=Out\nPath=../escaped\n\n[General]\nPath=Profiles/unlisted\n",
            elsewhere.display()
        );
        write(&root.join("profiles.ini"), &ini);
        let firefox = "Library/Application Support/Firefox/Profiles";
        assert_eq!(found(Id::Firefox, &places), pairs(&[("Main", &format!("{firefox}/one/cookies.sqlite")), (&elsewhere.to_string_lossy(), "elsewhere/cookies.sqlite")]));
        // A list of nothing that is there says nothing.
        write(&root.join("profiles.ini"), "[Profile0]\nName=Gone\nPath=Profiles/gone\n");
        assert_eq!(found(Id::Firefox, &places), pairs(&[("one", &format!("{firefox}/one/cookies.sqlite")), ("unlisted", &format!("{firefox}/unlisted/cookies.sqlite"))]));
    }

    #[test]
    fn linux_keeps_firefox_in_more_than_one_place() {
        let home = folder();
        let places = places(home.path(), Os::Linux);
        write(&home.path().join(".mozilla/firefox/a.default/cookies.sqlite"), "");
        write(&home.path().join("snap/firefox/common/.mozilla/firefox/b.default/cookies.sqlite"), "");
        assert_eq!(found(Id::Firefox, &places), pairs(&[("a.default", ".mozilla/firefox/a.default/cookies.sqlite"), ("b.default", "snap/firefox/common/.mozilla/firefox/b.default/cookies.sqlite")]));
    }

    #[test]
    fn safaris_further_profiles_come_from_its_list_of_tabs() {
        const WORK: &str = "0F8FAD5B-D9CB-469F-A165-70867728950E";
        let home = folder();
        let places = places(home.path(), Os::Mac);
        let library = places.roots(Id::Safari)[0].clone();
        assert!(found(Id::Safari, &places).is_empty());
        let further = |id: &str| format!("WebKit/WebsiteDataStore/{}/Cookies/Cookies.binarycookies", id.to_lowercase());
        let old = "11111111-2222-3333-4444-555555555555";
        write(&library.join("Cookies/Cookies.binarycookies"), "");
        write(&library.join(further(WORK)), "");
        write(&library.join(further(old)), "");
        write(&library.join("WebKit/WebsiteDataStore/other/Cookies/Cookies.binarycookies"), "");
        let base = "Library/Containers/com.apple.Safari/Data/Library";
        let stores = [format!("{base}/Cookies/Cookies.binarycookies"), format!("{base}/{}", further(WORK)), format!("{base}/{}", further(old))];
        assert_eq!(found(Id::Safari, &places), pairs(&[("Safari", &stores[0]), (&WORK.to_lowercase(), &stores[1]), (old, &stores[2])]));
        // The list knows their names, and that one was deleted.
        made(
            &library.join("Safari/SafariTabs.db"),
            &format!(
                "create table bookmarks (title text, external_uuid text, parent integer, type integer, subtype integer, deleted integer, order_index integer);
                insert into bookmarks values ('', 'DefaultProfile', 0, 1, 2, 0, 0), ('Work', '{WORK}', 0, 1, 2, 0, 1), ('Old', '{old}', 0, 1, 2, 1, 2), ('A tab group', 'x', 0, 1, 0, 0, 3)"
            ),
        );
        assert_eq!(found(Id::Safari, &places), pairs(&[("Personal", &stores[0]), ("Work", &stores[1])]));
    }

    #[test]
    fn a_browser_shows_once_it_has_cookies_with_how_many_there_are() {
        let home = folder();
        let places = places(home.path(), Os::Mac);
        std::fs::create_dir_all(places.roots(Id::Zen)[0].join("Profiles")).unwrap();
        assert_eq!(list(&places, None), []);
        let profile = places.roots(Id::Zen)[0].join("Profiles").join("abc.Default (release)");
        made(&profile.join("cookies.sqlite"), "create table moz_cookies (originAttributes text); insert into moz_cookies values (''), (''), ('^userContextId=2')");
        let zen = BrowserImportSource {
            id: Id::Zen,
            name: "Zen".into(),
            profiles: vec![BrowserImportSourceProfile { directory: profile.to_string_lossy().into(), name: "abc.Default (release)".into(), cookies: Some(2) }],
            unavailable: None,
        };
        let zen = [zen];
        assert_eq!(list(&places, None), zen);
        assert_eq!(list(&places, Some(Id::Zen)), zen);
        assert_eq!(list(&places, Some(Id::Chrome)), []);
    }

    #[cfg(unix)]
    #[test]
    fn chromium_runs_while_the_owner_of_its_lock_does() {
        let home = folder();
        let places = places(home.path(), Os::Linux);
        let root = places.roots(Id::Chrome)[0].clone();
        write(&root.join("Default/Cookies"), "");
        assert!(!running(Id::Chrome, &places));
        let here = sysinfo::System::host_name().unwrap();
        let mut gone = std::process::Command::new("true").spawn().unwrap();
        gone.wait().unwrap();
        for (target, runs) in [
            (format!("{here}-{}", std::process::id()), true),
            (format!("{here}-{}", gone.id()), false),
            // Another computer's, and one that says nothing.
            (format!("{here}.elsewhere-{}", gone.id()), true),
            (format!("{here}-x"), true),
            ("lock".into(), true),
        ] {
            let lock = root.join("SingletonLock");
            let _ = std::fs::remove_file(&lock);
            std::os::unix::fs::symlink(&target, &lock).unwrap();
            assert_eq!(running(Id::Chrome, &places), runs, "{target}");
            assert_eq!(unavailable(Id::Chrome, &places), runs.then_some(BrowserImportFailure::BrowserRunning));
        }
    }

    /// Runs a test of this file in a process of its own, `wrapper` before it, with `ADE_IMPORT_TEST` naming `folder`.
    #[cfg(unix)]
    fn elsewhere(wrapper: &[&str], test: &str, folder: &Path) -> std::process::Command {
        let program = std::env::current_exe().unwrap();
        let mut words = wrapper.iter().map(std::ffi::OsStr::new).chain([program.as_os_str()]);
        let mut command = std::process::Command::new(words.next().unwrap());
        command.args(words).args(["--exact", &format!("browser::import::sources::tests::{test}"), "--nocapture"]).env("ADE_IMPORT_TEST", folder);
        command
    }

    /// The other half of `firefox_runs_while_its_file_is_locked`: a lock never stands in the way of its own process.
    #[cfg(unix)]
    #[test]
    fn holds_firefoxs_lock_for_another_test() {
        use std::io::{Read as _, Write as _};
        use std::os::fd::AsRawFd as _;
        let Some(folder) = std::env::var_os("ADE_IMPORT_TEST") else { return };
        let file = std::fs::OpenOptions::new().write(true).open(Path::new(&folder).join(".parentlock")).unwrap();
        // SAFETY: as in `firefox_holds`.
        let locked = unsafe {
            let mut lock: libc::flock = std::mem::zeroed();
            lock.l_type = libc::F_WRLCK as _;
            lock.l_whence = libc::SEEK_SET as _;
            libc::fcntl(file.as_raw_fd(), libc::F_SETLK, &lock)
        };
        assert_eq!(locked, 0);
        std::io::stdout().write_all(b"locked\n").unwrap();
        let _ = std::io::stdin().read(&mut [0]);
    }

    #[cfg(unix)]
    #[test]
    fn firefox_runs_while_its_file_is_locked() {
        use std::io::BufRead as _;
        use std::process::Stdio;
        let home = folder();
        let places = places(home.path(), Os::Linux);
        let profile = places.roots(Id::Firefox)[0].join("a.default");
        write(&profile.join("cookies.sqlite"), "");
        assert!(!running(Id::Firefox, &places));
        // The file stays when Firefox quits.
        write(&profile.join(".parentlock"), "");
        assert!(!running(Id::Firefox, &places));
        let mut firefox = elsewhere(&[], "holds_firefoxs_lock_for_another_test", &profile).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
        let mut said = std::io::BufReader::new(firefox.stdout.take().unwrap()).lines();
        assert!(said.any(|line| line.unwrap().ends_with("locked")));
        assert!(running(Id::Firefox, &places));
        drop(firefox.stdin.take());
        assert!(firefox.wait().unwrap().success());
        assert!(!running(Id::Firefox, &places));

        for (target, runs) in [
            // A killed Firefox leaves its link; the plus says the file was locked, and it no longer is.
            (format!("127.0.0.1:+{}", std::process::id()), false),
            // Where the file could not be locked the link is all there is.
            (format!("127.0.0.1:{}", std::process::id()), true),
            (format!("127.0.0.1:{}", firefox.id()), false),
            (format!("203.0.113.7:{}", firefox.id()), true),
            ("lock".into(), true),
        ] {
            let lock = profile.join("lock");
            let _ = std::fs::remove_file(&lock);
            std::os::unix::fs::symlink(&target, &lock).unwrap();
            assert_eq!(running(Id::Firefox, &places), runs, "{target}");
        }
    }

    /// The other half of `safari_asks_for_full_disk_access_when_the_system_refuses_its_file`.
    #[cfg(target_os = "macos")]
    #[test]
    fn meets_a_refusal_for_another_test() {
        let Some(home) = std::env::var_os("ADE_IMPORT_TEST") else { return };
        let places = places(Path::new(&home), Os::Mac);
        assert_eq!(list(&places, None), [BrowserImportSource { id: Id::Safari, name: "Safari".into(), profiles: Vec::new(), unavailable: Some(BrowserImportFailure::NeedsFullDiskAccess) }]);
        let store = places.roots(Id::Safari)[0].join("Cookies").join("Cookies.binarycookies");
        assert_eq!(safari::read(&store, 0).err(), Some(BrowserImportFailure::NeedsFullDiskAccess));
        println!("refused");
    }

    /// The kernel refuses with the same error whether a sandbox or the privacy settings say so.
    #[cfg(target_os = "macos")]
    #[test]
    fn safari_asks_for_full_disk_access_when_the_system_refuses_its_file() {
        let home = folder();
        let root = ade_core::workspace::canonicalize(home.path()).unwrap();
        let library = places(&root, Os::Mac).roots(Id::Safari)[0].clone();
        write(&library.join("Cookies/Cookies.binarycookies"), "");
        // With and without a look at the file's name, which macOS allows or not by version.
        for kind in ["file-read-data", "file-read*"] {
            let rules = format!("(version 1)(allow default)(deny {kind} (subpath \"{}\"))", library.display());
            let output = elsewhere(&["/usr/bin/sandbox-exec", "-p", &rules], "meets_a_refusal_for_another_test", &root).output().unwrap();
            assert!(output.status.success() && String::from_utf8_lossy(&output.stdout).contains("refused"), "{kind}: {}", String::from_utf8_lossy(&output.stdout));
        }
        // What the file's own permissions refuse, the setting would not give.
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(library.join("Cookies/Cookies.binarycookies"), std::fs::Permissions::from_mode(0o0)).unwrap();
        assert_eq!(unavailable(Id::Safari, &places(&root, Os::Mac)), None);
    }

    #[cfg(windows)]
    #[test]
    fn on_windows_a_browser_runs_while_it_lets_nobody_else_open_its_files() {
        use std::os::windows::fs::OpenOptionsExt as _;
        let home = folder();
        let places = places(home.path(), Os::Windows);
        let helium = places.roots(Id::Helium)[0].join("Default").join("Network").join("Cookies");
        let zen = places.roots(Id::Zen)[0].join("Profiles").join("a.default");
        write(&helium, "");
        write(&zen.join("cookies.sqlite"), "");
        // The file stays when the browser quits.
        write(&zen.join("parent.lock"), "");
        for (id, file) in [(Id::Helium, helium.clone()), (Id::Zen, zen.join("parent.lock"))] {
            assert!(!running(id, &places));
            let held = std::fs::OpenOptions::new().read(true).write(true).share_mode(0).open(file).unwrap();
            assert!(running(id, &places));
            assert_eq!(unavailable(id, &places), Some(BrowserImportFailure::BrowserRunning));
            drop(held);
            assert!(!running(id, &places));
        }
    }
}
