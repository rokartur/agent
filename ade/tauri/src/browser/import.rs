//! Imports the cookies of another browser's profile into one of Agent's: a one-time copy the user starts from the wizard
//! in Settings → Browser, after choosing the browser, its profile and where the cookies go. What is read stays in this
//! process's memory until Chromium takes it: a cookie's value is never logged, sent to the window or put in an error,
//! which is why `Cookie` has no `Debug`. The other browser's files are only read (`open`).
//!
//! The behaviour is T3 Code's, apps/desktop/src/preview/BrowserImport at 3f4e5a218213c8885d9fe10f2c4478829385e5fc.
//! Copyright (c) 2026 T3 Tools Inc. MIT license in ade/web/public/licenses/t3-code-MIT.txt.

mod chromium;
mod firefox;
mod safari;
mod sources;

use std::ffi::OsString;
use std::path::Path;
use std::sync::Mutex;

use ade_core::policy::Policy;
use ade_core::store::{self, Store};
use rusqlite::{Connection, OpenFlags};
use serde::{Deserialize, Serialize};
use tauri::{Manager, State, Url, Webview};
use tauri_runtime_cef::WebviewCefExt;
use tauri_runtime_cef::cef::{self, *};
use tempfile::TempDir;

use super::profile::Profile;
use super::{Browsers, hidden_view, load, locate, store_root};
use crate::local_page::own_window;
use sources::{Engine, Places};

/// The folder a copy of another browser's cookies is made in, beside the store.
const COPY_PREFIX: &str = "cookie-import-";
/// How many sites the summary can name; the count is of every cookie.
const MAX_SKIPPED_SITES: usize = 20;
/// 1601-01-01, where Chromium's clock starts, to 1970-01-01.
const CHROMIUM_EPOCH_SECONDS: i64 = 11_644_473_600;

/// A browser cookies are imported from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "lowercase")]
pub enum BrowserImportSourceId {
    Chrome,
    Safari,
    Firefox,
    Zen,
    Helium,
}

/// Why nothing can be, or was, imported.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub enum BrowserImportFailure {
    BrowserRunning,
    NeedsFullDiskAccess,
    NeedsKeychainApproval,
    KeychainItemMissing,
    KeychainUnavailable,
    UnsupportedPlatform,
    UnknownSourceProfile,
    SessionUnavailable,
    ReadFailed,
}

#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct BrowserImportSourceProfile {
    /// What names the profile to `browser_import_cookies`: its folder.
    pub directory: String,
    pub name: String,
    /// How many cookies it holds, when they can be counted without its key.
    pub cookies: Option<u32>,
}

/// A browser this computer has.
#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct BrowserImportSource {
    pub id: BrowserImportSourceId,
    pub name: String,
    pub profiles: Vec<BrowserImportSourceProfile>,
    /// What stands in the way now; its profiles are not listed until then.
    pub unavailable: Option<BrowserImportFailure>,
}

#[derive(Clone, Debug, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct BrowserImportSources {
    /// Who forbids the import with a managed policy; no browser is looked for then.
    pub denied_by: Option<String>,
    pub sources: Vec<BrowserImportSource>,
}

#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum BrowserImportOutcome {
    Imported {
        imported: u32,
        /// The cookies left behind: partitioned ones, those of a container, and those that could not be read or that
        /// Chromium refused.
        skipped: u32,
        /// The sites of the skipped ones, the first few.
        skipped_domains: Vec<String>,
    },
    Blocked {
        reason: BrowserImportFailure,
    },
}

#[derive(Clone, Copy, PartialEq, Eq)]
#[cfg_attr(test, derive(Debug))]
enum SameSite {
    Unspecified,
    None,
    Lax,
    Strict,
}

/// A cookie as Chromium takes it. No `Debug`, so that its value cannot end up in a log.
struct Cookie {
    url: String,
    /// Without a leading dot.
    host: String,
    /// With its leading dot; none for a cookie of its host alone, which naming the host would widen.
    domain: Option<String>,
    name: String,
    value: String,
    path: String,
    secure: bool,
    http_only: bool,
    same_site: SameSite,
    /// In seconds since 1970; none for a cookie of the session.
    expires: Option<i64>,
}

impl Cookie {
    fn for_cef(&self) -> cef::Cookie {
        cef::Cookie {
            name: self.name.as_str().into(),
            value: self.value.as_str().into(),
            domain: self.domain.as_deref().unwrap_or_default().into(),
            path: self.path.as_str().into(),
            secure: self.secure.into(),
            httponly: self.http_only.into(),
            has_expires: self.expires.is_some().into(),
            expires: chromium_time(self.expires.unwrap_or_default()),
            same_site: match self.same_site {
                SameSite::Unspecified => CookieSameSite::UNSPECIFIED,
                SameSite::None => CookieSameSite::NO_RESTRICTION,
                SameSite::Lax => CookieSameSite::LAX_MODE,
                SameSite::Strict => CookieSameSite::STRICT_MODE,
            },
            ..Default::default()
        }
    }
}

/// What a browser's store says of a cookie beside its value.
struct Row {
    /// With a leading dot for a cookie of the whole domain.
    host: String,
    name: String,
    path: String,
    secure: bool,
    http_only: bool,
    same_site: SameSite,
    expires: Option<i64>,
}

/// What was read from a browser's store.
#[derive(Default)]
struct Jar {
    cookies: Vec<Cookie>,
    /// The host of each cookie left behind.
    skipped: Vec<String>,
}

impl Jar {
    fn skip(&mut self, host: &str) {
        self.skipped.push(bare(host).into());
    }

    /// Takes a cookie. One that expired is no cookie any more: importing it would delete a live one of the same name.
    fn take(&mut self, row: Row, value: String, now: i64) {
        if row.expires.is_some_and(|expires| expires <= now) {
            return;
        }
        let host = bare(&row.host).to_string();
        let authority = if host.contains(':') && !host.starts_with('[') { format!("[{host}]") } else { host.clone() };
        self.cookies.push(Cookie {
            url: format!("{}://{authority}{}", if row.secure { "https" } else { "http" }, row.path),
            host,
            domain: row.host.starts_with('.').then_some(row.host),
            name: row.name,
            value,
            path: row.path,
            // Chromium takes None only of a secure cookie. On another one it is how older stores write "not said".
            same_site: if row.same_site == SameSite::None && !row.secure { SameSite::Unspecified } else { row.same_site },
            secure: row.secure,
            http_only: row.http_only,
            expires: row.expires,
        });
    }
}

/// Seconds since 1970 on Chromium's clock.
fn chromium_time(seconds: i64) -> Basetime {
    Basetime { val: seconds.saturating_add(CHROMIUM_EPOCH_SECONDS).saturating_mul(1_000_000) }
}

fn bare(host: &str) -> &str {
    host.strip_prefix('.').unwrap_or(host)
}

/// A browser's database, and the copy it is read from when there is one, which goes with it.
struct Database {
    connection: Connection,
    _copy: Option<TempDir>,
}

fn beside(database: &Path, suffix: &str) -> OsString {
    let mut name = OsString::from(database);
    name.push(suffix);
    name
}

/// The journals a database still has something in, by what they add to its name.
fn journals(database: &Path) -> Vec<&'static str> {
    ["-wal", "-journal"].into_iter().filter(|suffix| std::fs::metadata(beside(database, suffix)).is_ok_and(|file| file.len() > 0)).collect()
}

/// Where SQLite finds the file at `file`, to read it as one that does not change. It takes no server in an address, so a
/// Windows share is written as the path it is: `file:////server/share/…`.
fn unchanging(file: &Url) -> String {
    let server = file.host_str().map(|host| format!("//{host}")).unwrap_or_default();
    format!("file://{server}{}?immutable=1", file.path())
}

/// Opens a browser's database without writing beside it. One the browser closed is read where it is, as a file that does
/// not change. One with a journal needs the journal played back: a crash left the cookies with it, and the list of tabs
/// that names Safari's profiles has one whenever Safari runs. That happens to a copy, in a folder of its own under
/// `copies` that only the user can open and that is deleted with the result.
fn open(path: &Path, copies: &Path) -> Result<Database, BrowserImportFailure> {
    let failed = |error: String| {
        eprintln!("ade: a browser's cookies could not be read: {error}");
        BrowserImportFailure::ReadFailed
    };
    let journals = journals(path);
    if journals.is_empty() {
        let file = Url::from_file_path(path).map_err(|()| failed("not an absolute path".into()))?;
        let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI | OpenFlags::SQLITE_OPEN_NO_MUTEX;
        let connection = Connection::open_with_flags(unchanging(&file), flags).map_err(|error| failed(error.to_string()))?;
        return Ok(Database { connection, _copy: None });
    }
    let copied = || -> std::io::Result<TempDir> {
        let mut builder = tempfile::Builder::new();
        #[cfg(unix)]
        builder.permissions(std::os::unix::fs::PermissionsExt::from_mode(0o700));
        let copy = builder.prefix(COPY_PREFIX).tempdir_in(copies)?;
        std::fs::copy(path, copy.path().join("cookies"))?;
        for suffix in &journals {
            std::fs::copy(beside(path, suffix), copy.path().join(format!("cookies{suffix}")))?;
        }
        Ok(copy)
    };
    let copy = copied().map_err(|error| failed(error.to_string()))?;
    let connection = Connection::open(copy.path().join("cookies")).map_err(|error| failed(error.to_string()))?;
    Ok(Database { connection, _copy: Some(copy) })
}

/// What a query on a browser's database went wrong with. SQLite's message names the schema, never a row's contents.
fn unreadable(error: rusqlite::Error) -> BrowserImportFailure {
    eprintln!("ade: a browser's cookies could not be read: {error}");
    BrowserImportFailure::ReadFailed
}

/// The cookies `query` finds, its first column the host of each. `take` reads one row and hands it to the jar last. A row
/// it cannot read, such as one with a name a site sent in another encoding, is left behind alone.
fn read_rows(connection: &Connection, query: &str, mut take: impl FnMut(&rusqlite::Row<'_>, &mut Jar) -> rusqlite::Result<()>) -> Result<Jar, BrowserImportFailure> {
    let mut jar = Jar::default();
    let mut statement = connection.prepare(query).map_err(unreadable)?;
    let mut rows = statement.query([]).map_err(unreadable)?;
    while let Some(row) = rows.next().map_err(unreadable)? {
        if take(row, &mut jar).is_err() {
            let host = row.get_ref(0).ok().and_then(|host| host.as_bytes().ok()).unwrap_or_default();
            jar.skip(&String::from_utf8_lossy(host));
        }
    }
    Ok(jar)
}

/// Deletes the copies an import that was killed left. Called once, when the app starts.
pub(super) fn forget_copies(root: &Path) {
    for entry in std::fs::read_dir(root).into_iter().flatten().flatten() {
        if entry.file_name().to_string_lossy().starts_with(COPY_PREFIX) && entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

/// Who forbids the import. A policy that cannot be read never gets this far: the store does not open on one.
fn denied_by(policy: &Policy) -> Option<String> {
    (policy.browser_cookie_import == Some(false)).then(|| policy.owner())
}

/// Reads the profile of `id` in `directory`, which has to be one the browser lists: the window names it, and nothing else
/// is opened. `key` gives Chromium's key for the browser's cookies.
fn read(
    id: BrowserImportSourceId,
    directory: &str,
    places: &Places,
    key: impl FnOnce(BrowserImportSourceId, &Places) -> Result<chromium::Keys, BrowserImportFailure>,
) -> Result<Jar, BrowserImportFailure> {
    if let Some(reason) = sources::unavailable(id, places) {
        return Err(reason);
    }
    let profile = sources::profiles(id, places).into_iter().find(|profile| profile.directory.to_string_lossy() == directory).ok_or(BrowserImportFailure::UnknownSourceProfile)?;
    let now = i64::try_from(store::now_ms() / 1000).unwrap_or(i64::MAX);
    let jar = match id.engine() {
        Engine::Safari => safari::read(&profile.store, now)?,
        Engine::Firefox => firefox::read(&profile.store, &places.copies, now)?,
        // The key first: the user may take a while to answer for it, and nothing is held open meanwhile.
        Engine::Chromium => {
            let keys = key(id, places)?;
            chromium::read(&profile.store, &places.copies, &keys, places.os, now)?
        }
    };
    // Started while its files were read: what they said is not to be trusted.
    if sources::running(id, places) { Err(BrowserImportFailure::BrowserRunning) } else { Ok(jar) }
}

/// The browsers this computer has, or the one asked for, with their profiles.
#[tauri::command]
pub async fn browser_import_sources(webview: Webview, store: State<'_, Mutex<Store>>, only: Option<BrowserImportSourceId>) -> Result<BrowserImportSources, String> {
    own_window(&webview)?;
    let (root, denied_by) = {
        let store = store.lock().unwrap();
        (store.root.clone(), denied_by(&store.policy))
    };
    if denied_by.is_some() {
        return Ok(BrowserImportSources { denied_by, sources: Vec::new() });
    }
    let sources = tauri::async_runtime::spawn_blocking(move || sources::list(&Places::here(root), only)).await.map_err(|error| error.to_string())?;
    Ok(BrowserImportSources { denied_by: None, sources })
}

/// Copies the cookies of profile `directory` of `source` into Agent's browser profile `profile`.
#[tauri::command]
pub async fn browser_import_cookies(
    webview: Webview,
    browsers: State<'_, Browsers>,
    store: State<'_, Mutex<Store>>,
    source: BrowserImportSourceId,
    directory: String,
    profile: String,
) -> Result<BrowserImportOutcome, String> {
    own_window(&webview)?;
    if let Some(owner) = denied_by(&store.lock().unwrap().policy) {
        return Err(format!("{owner}'s policy does not allow importing browser cookies."));
    }
    let profile = Profile::parse(Some(&profile))?;
    if profile == Profile::Incognito {
        return Err("An incognito tab keeps nothing once it is closed.".into());
    }
    let app = webview.app_handle().clone();
    let root = store_root(&app).ok_or("Agent's store is not open.")?;
    let read = tauri::async_runtime::spawn_blocking(move || read(source, &directory, &Places::here(root), chromium::keys)).await;
    let jar = match read.map_err(|_| "The browser's cookies could not be read.".to_string())? {
        Ok(jar) => jar,
        Err(reason) => return Ok(BrowserImportOutcome::Blocked { reason }),
    };
    let mut skipped = jar.skipped;
    let found = jar.cookies.len();
    let mut refused = Vec::new();
    // Nothing to store opens no profile: the wizard's new one would be made for nothing.
    if found > 0 {
        let stored = match load(&app, &browsers, profile) {
            Ok(profile) => write(&webview, &browsers, &profile, jar.cookies).await,
            Err(error) => Err(error),
        };
        match stored {
            Ok(hosts) => refused = hosts,
            Err(error) => {
                eprintln!("ade: imported cookies could not be stored: {error}");
                return Ok(BrowserImportOutcome::Blocked { reason: BrowserImportFailure::SessionUnavailable });
            }
        }
    }
    let imported = found - refused.len();
    skipped.extend(refused);
    Ok(imported_as(imported, &skipped))
}

/// What the user is told of an import; `skipped` is the host of each cookie left behind.
fn imported_as(imported: usize, skipped: &[String]) -> BrowserImportOutcome {
    let count = |number: usize| u32::try_from(number).unwrap_or(u32::MAX);
    let mut sites: Vec<String> = Vec::new();
    for host in skipped {
        if sites.len() < MAX_SKIPPED_SITES && !sites.contains(host) {
            sites.push(host.clone());
        }
    }
    BrowserImportOutcome::Imported { imported: count(imported), skipped: count(skipped.len()), skipped_domains: sites }
}

/// Stores `cookies` in `profile`, through a view nobody sees, and answers with the host of each one Chromium refused. The
/// view stays until the app ends: Chromium drops the cookies of a session with the last view of their profile, so the
/// user would find some sites signed out. An error is of the profile, never of a cookie.
async fn write(owner: &Webview, browsers: &Browsers, profile: &Profile, cookies: Vec<Cookie>) -> Result<Vec<String>, String> {
    let kept = browsers.imported.lock().unwrap().get(profile).and_then(|label| owner.get_webview(label));
    let child = match kept {
        Some(child) => child,
        None => {
            let child = hidden_view(owner, profile)?;
            // So that the profile is cleared and removed like one a tab opened in.
            locate(owner.app_handle(), profile, &child).await;
            browsers.imported.lock().unwrap().insert(profile.clone(), child.label().into());
            child
        }
    };
    store_in(&child, cookies).await
}

wrap_completion_callback! {
    struct Completed { done: async_channel::Sender<()> }
    impl CompletionCallback {
        fn on_complete(&self) {
            let _ = self.done.try_send(());
        }
    }
}

wrap_set_cookie_callback! {
    struct Stored { host: String, refused: async_channel::Sender<String> }
    impl SetCookieCallback {
        fn on_complete(&self, success: std::ffi::c_int) {
            if success == 0 {
                let _ = self.refused.try_send(self.host.clone());
            }
        }
    }
}

async fn store_in(child: &Webview, cookies: Vec<Cookie>) -> Result<Vec<String>, String> {
    // A profile that has just been opened takes cookies once its store is.
    let (ready, opened) = async_channel::bounded(1);
    let (reply, managers) = async_channel::bounded(1);
    child
        .with_cef_webview(move |view| {
            let context = view.browser().host().and_then(|host| host.request_context());
            if let Some(manager) = context.and_then(|context| context.cookie_manager(Some(&mut Completed::new(ready)))) {
                let _ = reply.try_send(manager);
            }
        })
        .map_err(|error| error.to_string())?;
    let manager = managers.recv().await.map_err(|_| "the profile did not open")?;
    opened.recv().await.map_err(|_| "the profile's cookie store did not open")?;
    let (refused, refusals) = async_channel::unbounded();
    let (flushed, done) = async_channel::bounded(1);
    child
        .with_cef_webview(move |_| {
            for cookie in cookies {
                let host = cookie.host.clone();
                let mut stored = Stored::new(host.clone(), refused.clone());
                if manager.set_cookie(Some(&CefString::from(cookie.url.as_str())), Some(&cookie.for_cef()), Some(&mut stored)) == 0 {
                    let _ = refused.try_send(host);
                }
            }
            manager.flush_store(Some(&mut Completed::new(flushed)));
        })
        .map_err(|error| error.to_string())?;
    // Every callback holds a sender, so this ends with the last of them.
    let mut hosts = Vec::new();
    while let Ok(host) = refusals.recv().await {
        hosts.push(host);
    }
    done.recv().await.map_err(|_| "the profile's cookie store is gone")?;
    Ok(hosts)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    /// Long after 2001 and before every date the tests give a cookie that lives.
    pub(super) const NOW: i64 = 1_790_000_000;
    pub(super) const LATER: i64 = NOW + 86_400;

    /// A folder of the test's own, gone with it.
    pub(super) fn folder() -> TempDir {
        tempfile::Builder::new().prefix("ade-w2-cookies-").tempdir().unwrap()
    }

    pub(super) fn places(home: &Path, os: sources::Os) -> Places {
        let copies = home.join("agent");
        std::fs::create_dir_all(&copies).unwrap();
        let [config, chrome_config, app_data, local_app_data] = [".config", ".config", "Roaming", "Local"].map(|name| home.join(name));
        Places { os, home: home.into(), config, chrome_config, app_data, local_app_data, copies }
    }

    pub(super) fn made(path: &Path, sql: &str) -> Connection {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let connection = Connection::open(path).unwrap();
        connection.execute_batch(sql).unwrap();
        connection
    }

    /// What a test compares: every field of a cookie, in the order it was read.
    pub(super) fn shown(jar: &Jar) -> Vec<String> {
        jar.cookies
            .iter()
            .map(|cookie| {
                let Cookie { url, host: _, domain, name, value, path, secure, http_only, same_site, expires } = cookie;
                format!("{url} {} {name}={value} {path} secure={secure} http={http_only} {same_site:?} {expires:?}", domain.as_deref().unwrap_or("-"))
            })
            .collect()
    }

    fn files(folder: &Path) -> Vec<(PathBuf, Vec<u8>)> {
        let mut files: Vec<_> = std::fs::read_dir(folder).unwrap().map(|entry| entry.unwrap().path()).map(|path| (path.clone(), std::fs::read(path).unwrap_or_default())).collect();
        files.sort();
        files
    }

    const FIREFOX: &str =
        "create table moz_cookies (originAttributes text not null default '', name text, value text, host text, path text, expiry integer, isSecure integer, isHttpOnly integer, sameSite integer);
        pragma user_version = 17;";

    fn firefox(places: &Places) -> PathBuf {
        let profile = places.roots(BrowserImportSourceId::Firefox)[0].join("Profiles").join("abcd.default-release");
        made(&profile.join("cookies.sqlite"), &format!("{FIREFOX} insert into moz_cookies values ('', 'sid', 'made-up', '.example.test', '/', {}, 1, 1, 1)", 4_000_000_000_000_i64));
        profile
    }

    #[test]
    fn only_a_policy_that_says_no_forbids_the_import_and_names_who_did() {
        for allowed in [None, Some(true)] {
            assert_eq!(denied_by(&Policy { browser_cookie_import: allowed, ..Default::default() }), None);
        }
        let denied = Policy { browser_cookie_import: Some(false), ..Default::default() };
        assert_eq!(denied_by(&denied), Some(denied.owner()));
    }

    #[test]
    fn a_closed_browsers_database_is_read_in_place_and_left_as_it_was() {
        let home = folder();
        let places = places(home.path(), sources::Os::Mac);
        let profile = firefox(&places);
        let before = files(&profile);
        let jar = read(BrowserImportSourceId::Firefox, &profile.to_string_lossy(), &places, |_, _| unreachable!()).unwrap_or_else(|reason| panic!("{reason:?}"));
        assert_eq!(shown(&jar), ["https://example.test/ .example.test sid=made-up / secure=true http=true Lax Some(4000000000)"]);
        assert!(files(&profile) == before, "reading changed the browser's own files");
        assert_eq!(files(&places.copies).len(), 0);
    }

    #[test]
    fn a_database_is_found_under_any_name_and_on_a_share() {
        let address = |url: &str| unchanging(&Url::parse(url).unwrap());
        assert_eq!(address("file:///C:/Users/x/cookies.sqlite"), "file:///C:/Users/x/cookies.sqlite?immutable=1");
        assert_eq!(address("file://server/share/a%20b"), "file:////server/share/a%20b?immutable=1");

        let home = folder();
        let named = home.path().join("50% #1 żółć");
        let store = named.join("cookies.sqlite");
        drop(made(&store, "create table a (b); insert into a values (7)"));
        let read = |store: &Path| open(store, home.path()).unwrap_or_else(|reason| panic!("{reason:?}")).connection.query_row("select b from a", [], |row| row.get(0));
        assert_eq!(read(&store), Ok(7));
        #[cfg(windows)]
        {
            // The same file, through the share Windows has for each drive.
            let store = store.to_string_lossy().into_owned();
            let (drive, rest) = store.split_once(':').unwrap();
            assert_eq!(read(Path::new(&format!(r"\\127.0.0.1\{drive}${rest}"))), Ok(7));
        }
    }

    #[test]
    fn one_a_crash_left_with_a_journal_is_read_from_a_copy_that_goes_at_once() {
        let home = folder();
        let places = places(home.path(), sources::Os::Mac);
        let profile = firefox(&places);
        let store = profile.join("cookies.sqlite");
        // Written and not yet moved into the file: what a killed browser leaves.
        let writer = made(&store, "pragma journal_mode = wal; insert into moz_cookies values ('', 'late', 'made-up', 'example.test', '/', 0, 0, 0, 0)");
        let crashed = profile.with_file_name("crashed");
        std::fs::create_dir(&crashed).unwrap();
        for name in ["cookies.sqlite", "cookies.sqlite-wal"] {
            std::fs::copy(profile.join(name), crashed.join(name)).unwrap();
        }
        drop(writer);
        let before = files(&crashed);
        {
            let database = open(&crashed.join("cookies.sqlite"), &places.copies).unwrap_or_else(|reason| panic!("{reason:?}"));
            assert_eq!(database.connection.query_row("select count(*) from moz_cookies", [], |row| row.get(0)), Ok(2));
            let copy = files(&places.copies).remove(0).0;
            assert!(copy.file_name().unwrap().to_string_lossy().starts_with(COPY_PREFIX));
            #[cfg(unix)]
            assert_eq!(std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(copy).unwrap().permissions()) & 0o777, 0o700);
        }
        assert_eq!(files(&places.copies).len(), 0);
        assert!(files(&crashed) == before, "reading changed the browser's own files");
    }

    #[test]
    fn a_copy_an_import_was_killed_with_goes_when_the_app_starts() {
        let home = folder();
        let left = home.path().join(format!("{COPY_PREFIX}abc"));
        std::fs::create_dir(&left).unwrap();
        std::fs::write(left.join("cookies"), "made up").unwrap();
        std::fs::write(home.path().join("cookie-import-notes.txt"), "kept").unwrap();
        std::fs::create_dir(home.path().join("sessions")).unwrap();
        forget_copies(home.path());
        let names: Vec<_> = files(home.path()).into_iter().map(|(path, _)| path.file_name().unwrap().to_owned()).collect();
        assert_eq!(names, ["cookie-import-notes.txt", "sessions"]);
    }

    #[test]
    fn only_a_profile_the_browser_lists_is_read() {
        let home = folder();
        let places = places(home.path(), sources::Os::Mac);
        let profile = firefox(&places);
        let elsewhere = home.path().join("elsewhere");
        std::fs::create_dir(&elsewhere).unwrap();
        std::fs::copy(profile.join("cookies.sqlite"), elsewhere.join("cookies.sqlite")).unwrap();
        for directory in [elsewhere.to_string_lossy().into_owned(), profile.join("..").join("abcd.default-release").to_string_lossy().into_owned(), String::new()] {
            assert_eq!(read(BrowserImportSourceId::Firefox, &directory, &places, |_, _| unreachable!()).err(), Some(BrowserImportFailure::UnknownSourceProfile), "{directory}");
        }
    }

    #[test]
    fn an_expired_cookie_is_dropped_and_a_host_only_one_stays_its_hosts() {
        let row = |host: &str, secure, same_site, expires| Row { host: host.into(), name: "a".into(), path: "/p".into(), secure, http_only: false, same_site, expires };
        let mut jar = Jar::default();
        jar.take(row(".example.test", true, SameSite::None, Some(NOW)), "old".into(), NOW);
        jar.take(row("example.test", true, SameSite::None, Some(LATER)), "1".into(), NOW);
        jar.take(row(".example.test", false, SameSite::None, None), "2".into(), NOW);
        jar.take(row("::1", false, SameSite::Strict, None), "3".into(), NOW);
        assert_eq!(
            shown(&jar),
            [
                format!("https://example.test/p - a=1 /p secure=true http=false None Some({LATER})"),
                "http://example.test/p .example.test a=2 /p secure=false http=false Unspecified None".into(),
                "http://[::1]/p - a=3 /p secure=false http=false Strict None".into(),
            ]
        );
        // Expired is not skipped: there was nothing to bring.
        assert!(jar.skipped.is_empty());
    }

    #[test]
    fn the_summary_counts_every_cookie_and_names_each_site_once() {
        let skipped: Vec<String> = (0..30).flat_map(|site| [format!("site{site}.test"), format!("site{site}.test")]).collect();
        let BrowserImportOutcome::Imported { imported, skipped, skipped_domains } = imported_as(7, &skipped) else { panic!("nothing was in the way") };
        assert_eq!((imported, skipped, skipped_domains.len()), (7, 60, MAX_SKIPPED_SITES));
        assert_eq!(skipped_domains[..2], ["site0.test", "site1.test"]);
        assert_eq!(serde_json::to_value(imported_as(0, &["a.test".into()])).unwrap(), serde_json::json!({ "kind": "imported", "imported": 0, "skipped": 1, "skippedDomains": ["a.test"] }));
        assert_eq!(
            serde_json::to_value(BrowserImportOutcome::Blocked { reason: BrowserImportFailure::NeedsFullDiskAccess }).unwrap(),
            serde_json::json!({ "kind": "blocked", "reason": "needsFullDiskAccess" })
        );
    }

    // The rest of a cookie's way into Chromium needs CEF, which this binary does not load: browser-import.e2e.ts.
    #[test]
    fn a_date_is_counted_from_where_chromiums_clock_starts() {
        assert_eq!(chromium_time(0).val, 11_644_473_600_000_000);
        assert_eq!(chromium_time(LATER).val, (LATER + CHROMIUM_EPOCH_SECONDS) * 1_000_000);
        assert_eq!(chromium_time(i64::MAX).val, i64::MAX);
    }
}
