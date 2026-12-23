//! The cookies of Chromium's browsers: a table of values encrypted with a key the system keeps for the browser. macOS and
//! Linux keep the password the key is made from, in the Keychain or the user's keyring; Windows wraps the key itself.

use std::num::NonZeroU32;
use std::path::Path;

use aes::Aes128;
use aes::cipher::{BlockModeDecrypt, KeyIvInit, block_padding::Pkcs7};
use base64::Engine as _;
use ring::{aead, digest, pbkdf2};
use rusqlite::OptionalExtension as _;
use serde::Deserialize;

use super::sources::{Os, Places};
use super::{BrowserImportFailure, BrowserImportSourceId, CHROMIUM_EPOCH_SECONDS, Jar, Row, SameSite, open, read_rows, unreadable};

/// The first bytes of a key Windows wrapped for the user.
const DPAPI: &[u8] = b"DPAPI";

/// The keys a value may open with, tried in turn, by the version its first three bytes name. No `Debug`: they are secrets.
pub(super) struct Keys {
    v10: Vec<Vec<u8>>,
    /// Linux: from the user's keyring, or why it gave none. Values of version 10 open without it.
    v11: Result<Vec<Vec<u8>>, BrowserImportFailure>,
}

fn derived(password: &[u8], iterations: u32) -> Vec<u8> {
    let mut key = vec![0; 16];
    pbkdf2::derive(pbkdf2::PBKDF2_HMAC_SHA1, NonZeroU32::new(iterations).unwrap(), b"saltysalt", password, &mut key);
    key
}

fn mac_keys(password: &[u8]) -> Keys {
    Keys { v10: vec![derived(password, 1003)], v11: Ok(Vec::new()) }
}

/// Without a keyring Chromium's password is a fixed one, and some of its versions wrote with an empty one.
fn linux_keys(password: Result<Vec<u8>, BrowserImportFailure>) -> Keys {
    let empty = derived(b"", 1);
    Keys { v10: vec![derived(b"peanuts", 1), empty.clone()], v11: password.map(|password| vec![derived(&password, 1), empty]) }
}

/// The key in Windows's `Local State`, which `unwrap` opens as the user.
fn windows_keys(local_state: &[u8], unwrap: impl FnOnce(&[u8]) -> Option<Vec<u8>>) -> Result<Keys, BrowserImportFailure> {
    #[derive(Deserialize)]
    struct State {
        os_crypt: OsCrypt,
    }
    #[derive(Deserialize)]
    struct OsCrypt {
        encrypted_key: String,
        app_bound_encrypted_key: Option<serde::de::IgnoredAny>,
    }
    let state: State = serde_json::from_slice(local_state).map_err(|_| BrowserImportFailure::ReadFailed)?;
    // Sealed to the browser's own program: no other gets the key.
    if state.os_crypt.app_bound_encrypted_key.is_some() {
        return Err(BrowserImportFailure::UnsupportedPlatform);
    }
    let wrapped = base64::engine::general_purpose::STANDARD.decode(state.os_crypt.encrypted_key).map_err(|_| BrowserImportFailure::ReadFailed)?;
    let key = wrapped.strip_prefix(DPAPI).and_then(unwrap).filter(|key| key.len() == 32).ok_or(BrowserImportFailure::ReadFailed)?;
    Ok(Keys { v10: vec![key], v11: Ok(Vec::new()) })
}

/// The browser's keys, from this system. macOS and a locked Linux keyring ask the user first, in a window of their own.
pub(super) fn keys(id: BrowserImportSourceId, places: &Places) -> Result<Keys, BrowserImportFailure> {
    match places.os {
        Os::Mac => password(id).map(|password| mac_keys(&password)),
        Os::Linux => match password(id) {
            // The user said no.
            Err(BrowserImportFailure::NeedsKeychainApproval) => Err(BrowserImportFailure::NeedsKeychainApproval),
            password => Ok(linux_keys(password)),
        },
        Os::Windows => {
            let root = places.roots(id).into_iter().next().ok_or(BrowserImportFailure::UnsupportedPlatform)?;
            let state = std::fs::read(root.join("Local State")).map_err(|_| BrowserImportFailure::ReadFailed)?;
            windows_keys(&state, unwrapped)
        }
    }
}

#[cfg(target_os = "macos")]
fn password(id: BrowserImportSourceId) -> Result<Vec<u8>, BrowserImportFailure> {
    let (service, account) = match id {
        BrowserImportSourceId::Helium => ("Helium Storage Key", "Helium"),
        _ => ("Chrome Safe Storage", "Chrome"),
    };
    security_framework::passwords::get_generic_password(service, account).map_err(|error| match error.code() {
        // errSecItemNotFound; then errSecNoDefaultKeychain and errSecNoSuchKeychain.
        -25300 => BrowserImportFailure::KeychainItemMissing,
        -25307 | -25294 => BrowserImportFailure::KeychainUnavailable,
        // Denied, cancelled, or nobody to ask.
        _ => BrowserImportFailure::NeedsKeychainApproval,
    })
}

#[cfg(target_os = "linux")]
fn password(id: BrowserImportSourceId) -> Result<Vec<u8>, BrowserImportFailure> {
    // Helium keeps the name of the browser it is built from.
    let application = if id == BrowserImportSourceId::Helium { "chromium" } else { "chrome" };
    tauri::async_runtime::block_on(async {
        let service = oo7::dbus::Service::new().await.map_err(|_| BrowserImportFailure::KeychainUnavailable)?;
        let collections = service.collections().await.map_err(|_| BrowserImportFailure::KeychainUnavailable)?;
        for collection in collections {
            let items = collection.search_items(&[("application", application)]).await.map_err(|_| BrowserImportFailure::KeychainUnavailable)?;
            let Some(item) = items.into_iter().next() else { continue };
            // Unlocking is the user's to allow, in the keyring's own window.
            if item.is_locked().await.unwrap_or(true) && item.unlock(None).await.is_err() {
                return Err(BrowserImportFailure::NeedsKeychainApproval);
            }
            return item.secret().await.map(|secret| secret.as_bytes().to_vec()).map_err(|_| BrowserImportFailure::NeedsKeychainApproval);
        }
        Err(BrowserImportFailure::KeychainItemMissing)
    })
}

#[cfg(windows)]
fn password(_id: BrowserImportSourceId) -> Result<Vec<u8>, BrowserImportFailure> {
    Err(BrowserImportFailure::UnsupportedPlatform)
}

/// What Windows wrapped for this user.
#[cfg(windows)]
fn unwrapped(wrapped: &[u8]) -> Option<Vec<u8>> {
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptUnprotectData};
    let input = CRYPT_INTEGER_BLOB { cbData: u32::try_from(wrapped.len()).ok()?, pbData: wrapped.as_ptr().cast_mut() };
    let mut output = CRYPT_INTEGER_BLOB { cbData: 0, pbData: std::ptr::null_mut() };
    // SAFETY: the input outlives the call, which only reads it; the output is Windows's own, freed once copied.
    unsafe {
        if CryptUnprotectData(&input, std::ptr::null_mut(), std::ptr::null(), std::ptr::null(), std::ptr::null(), CRYPTPROTECT_UI_FORBIDDEN, &mut output) == 0 {
            return None;
        }
        let key = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
        LocalFree(output.pbData.cast());
        Some(key)
    }
}

#[cfg(not(windows))]
fn unwrapped(_wrapped: &[u8]) -> Option<Vec<u8>> {
    None
}

/// AES-128 in CBC mode, whose vector Chromium fixed at sixteen spaces.
fn open_cbc(sealed: &[u8], key: &[u8]) -> Option<Vec<u8>> {
    cbc::Decryptor::<Aes128>::new_from_slices(key, &[b' '; 16]).ok()?.decrypt_padded_vec::<Pkcs7>(sealed).ok()
}

/// AES-256 in GCM mode: twelve bytes of nonce, the value, its tag.
fn open_gcm(sealed: &[u8], key: &[u8]) -> Option<Vec<u8>> {
    let (nonce, sealed) = sealed.split_at_checked(aead::NONCE_LEN)?;
    let key = aead::LessSafeKey::new(aead::UnboundKey::new(&aead::AES_256_GCM, key).ok()?);
    let mut value = sealed.to_vec();
    let length = key.open_in_place(aead::Nonce::try_assume_unique_for_key(nonce).ok()?, aead::Aad::empty(), &mut value).ok()?.len();
    value.truncate(length);
    Some(value)
}

/// The value of a cookie of `host`, if one of `keys` opens it. Since version 24 of the table the value has the hash of its
/// host before it, so that it cannot be moved to another.
fn opened(sealed: &[u8], keys: &Keys, host: &str, schema: i64, os: Os) -> Option<String> {
    let value = |plain: Vec<u8>| {
        let plain = if schema < 24 { &plain[..] } else { plain.strip_prefix(digest::digest(&digest::SHA256, host.as_bytes()).as_ref())? };
        String::from_utf8(plain.to_vec()).ok()
    };
    let open = |keys: &[Vec<u8>]| {
        let open = if os == Os::Windows { open_gcm } else { open_cbc };
        keys.iter().find_map(|key| open(&sealed[3..], key).and_then(value))
    };
    match sealed.get(..3) {
        Some(b"v10") => open(&keys.v10),
        Some(b"v11") if os == Os::Linux => open(keys.v11.as_deref().unwrap_or_default()),
        // Written before the system had a key to encrypt with. Windows has always had one.
        _ if os != Os::Windows => value(sealed.to_vec()),
        _ => None,
    }
}

pub(super) fn read(store: &Path, copies: &Path, keys: &Keys, os: Os, now: i64) -> Result<Jar, BrowserImportFailure> {
    let database = open(store, copies)?;
    let connection = &database.connection;
    // Chromium empties a store it finds damaged and makes its tables with the next cookie.
    if connection.query_row("select 1 from sqlite_master where type = 'table' and name = 'cookies'", [], |_| Ok(())).optional().map_err(unreadable)?.is_none() {
        return Ok(Jar::default());
    }
    let schema: i64 = connection.query_row("select cast(value as integer) from meta where key = 'version'", [], |row| row.get(0)).map_err(unreadable)?;
    let partition = if schema >= 15 { "top_frame_site_key" } else { "''" };
    let query = format!("select host_key, name, value, encrypted_value, path, expires_utc, is_secure, is_httponly, samesite, {partition} from cookies");
    let mut locked = false;
    let jar = read_rows(connection, &query, |row, jar| {
        let host: String = row.get(0)?;
        // A cookie that counts only under another site: as a plain one it would count everywhere.
        if !row.get::<_, String>(9)?.is_empty() {
            jar.skip(&host);
            return Ok(());
        }
        let sealed = row.get_ref(3)?.as_bytes()?;
        locked |= os == Os::Linux && keys.v11.is_err() && sealed.starts_with(b"v11");
        let value = if sealed.is_empty() { Some(row.get(2)?) } else { opened(sealed, keys, &host, schema, os) };
        let Some(value) = value else {
            jar.skip(&host);
            return Ok(());
        };
        let expires: i64 = row.get(5)?;
        let same_site = match row.get::<_, i64>(8)? {
            0 => SameSite::None,
            1 => SameSite::Lax,
            2 => SameSite::Strict,
            _ => SameSite::Unspecified,
        };
        let expires = (expires > 0).then_some(expires / 1_000_000 - CHROMIUM_EPOCH_SECONDS);
        jar.take(Row { host, name: row.get(1)?, path: row.get(4)?, secure: row.get(6)?, http_only: row.get(7)?, same_site, expires }, value, now);
        Ok(())
    })?;
    match keys.v11 {
        // Nothing could be opened for want of the keyring: that is what the user is told.
        Err(reason) if locked && jar.cookies.is_empty() => Err(reason),
        _ => Ok(jar),
    }
}

#[cfg(test)]
mod tests {
    use aes::cipher::BlockModeEncrypt;

    use super::super::tests::{LATER, NOW, folder, made, shown};
    use super::*;

    const HOST: &str = ".example.test";

    fn cbc_sealed(version: &str, key: &[u8], plain: &[u8]) -> Vec<u8> {
        [version.as_bytes(), &cbc::Encryptor::<Aes128>::new_from_slices(key, &[b' '; 16]).unwrap().encrypt_padded_vec::<Pkcs7>(plain)].concat()
    }

    fn gcm_sealed(key: &[u8], plain: &[u8]) -> Vec<u8> {
        let mut value = plain.to_vec();
        let nonce = [7; aead::NONCE_LEN];
        let key = aead::LessSafeKey::new(aead::UnboundKey::new(&aead::AES_256_GCM, key).unwrap());
        key.seal_in_place_append_tag(aead::Nonce::assume_unique_for_key(nonce), aead::Aad::empty(), &mut value).unwrap();
        [b"v10".as_slice(), &nonce, &value].concat()
    }

    fn bound(host: &str, plain: &str) -> Vec<u8> {
        [digest::digest(&digest::SHA256, host.as_bytes()).as_ref(), plain.as_bytes()].concat()
    }

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|byte| format!("{byte:02x}")).collect()
    }

    /// Host, name, plain value, sealed value, expiry in seconds, partition.
    type Sealed<'a> = (&'a str, &'a str, &'a str, Vec<u8>, i64, &'a str);

    fn read_of(schema: i64, rows: &[Sealed], keys: &Keys, os: Os) -> Result<Jar, BrowserImportFailure> {
        let home = folder();
        let store = home.path().join("Cookies");
        let partition = if schema >= 15 { ", top_frame_site_key text" } else { "" };
        let rows: String = rows
            .iter()
            .map(|(host, name, plain, sealed, expires, site)| {
                let expires = if *expires == 0 { 0 } else { (expires + CHROMIUM_EPOCH_SECONDS) * 1_000_000 };
                let site = if schema >= 15 { format!(", '{site}'") } else { String::new() };
                format!("insert into cookies values ('{host}', '{name}', '{plain}', x'{}', '/', {expires}, 1, 1, 1{site});", hex(sealed))
            })
            .collect();
        made(
            &store,
            &format!(
                "create table meta (key text, value text); insert into meta values ('version', '{schema}');
                create table cookies (host_key text, name text, value text, encrypted_value blob, path text, expires_utc integer, is_secure integer, is_httponly integer, samesite integer{partition}); {rows}"
            ),
        );
        read(&store, home.path(), keys, os, NOW)
    }

    fn line(name: &str, value: &str) -> String {
        format!("https://example.test/ .example.test {name}={value} / secure=true http=true Lax Some({LATER})")
    }

    #[test]
    fn the_key_is_the_one_chromium_makes() {
        // Chromium's own test data for the fixed password, components/os_crypt.
        assert_eq!(hex(&derived(b"peanuts", 1)), "fd621fe5a2b402539dfa147ca9272778");
    }

    #[test]
    fn a_mac_profile_opens_with_the_keychains_password_and_leaves_partitioned_cookies_behind() {
        let keys = mac_keys(b"made-up password");
        let key = &keys.v10[0];
        let rows = [
            (HOST, "sid", "", cbc_sealed("v10", key, &bound(HOST, "made-up")), LATER, ""),
            (HOST, "open", "plain", Vec::new(), LATER, ""),
            (HOST, "old", "", cbc_sealed("v10", key, &bound(HOST, "gone")), NOW - 1, ""),
            (".embed.test", "part", "", cbc_sealed("v10", key, &bound(".embed.test", "left")), LATER, "https://top.test"),
            // Another host's value, moved here; and one another key sealed.
            ("moved.test", "sid", "", cbc_sealed("v10", key, &bound(HOST, "made-up")), LATER, ""),
            ("other.test", "sid", "", cbc_sealed("v10", &[1; 16], &bound("other.test", "made-up")), LATER, ""),
        ];
        let jar = read_of(24, &rows, &keys, Os::Mac).unwrap_or_else(|reason| panic!("{reason:?}"));
        assert_eq!(shown(&jar), [line("sid", "made-up"), line("open", "plain")]);
        assert_eq!(jar.skipped, ["embed.test", "moved.test", "other.test"]);
    }

    #[test]
    fn a_cookie_whose_text_cannot_be_read_stays_behind_alone() {
        let home = folder();
        let store = home.path().join("Cookies");
        let row = |host: &str, name: &str, value: &str, path: &str| format!("insert into cookies values ('{host}', {name}, {value}, x'', {path}, 0, 0, 0, 1, '');");
        let bytes = "cast(x'636166e9' as text)";
        let rows = [row("name.test", bytes, "'1'", "'/'"), row("value.test", "'sid'", bytes, "'/'"), row("path.test", "'sid'", "'1'", bytes), row("good.test", "'sid'", "'made-up'", "'/'")];
        made(
            &store,
            &format!(
                "create table meta (key text, value text); insert into meta values ('version', '24');
                create table cookies (host_key text, name text, value text, encrypted_value blob, path text, expires_utc integer, is_secure integer, is_httponly integer, samesite integer, top_frame_site_key text); {}",
                rows.concat()
            ),
        );
        let jar = read(&store, home.path(), &mac_keys(b"x"), Os::Mac, NOW).unwrap_or_else(|reason| panic!("{reason:?}"));
        assert_eq!(shown(&jar), ["http://good.test/ - sid=made-up / secure=false http=false Lax None"]);
        assert_eq!(jar.skipped, ["name.test", "value.test", "path.test"]);
    }

    #[test]
    fn an_older_table_has_no_hash_and_no_partitions() {
        let keys = mac_keys(b"made-up password");
        for schema in [14, 23] {
            let rows = [(HOST, "sid", "", cbc_sealed("v10", &keys.v10[0], "żółć".as_bytes()), LATER, "")];
            let jar = read_of(schema, &rows, &keys, Os::Mac).unwrap_or_else(|reason| panic!("{reason:?}"));
            assert_eq!(shown(&jar), [line("sid", "żółć")]);
        }
    }

    #[test]
    fn a_linux_profile_opens_with_the_keyrings_password_the_fixed_one_or_none() {
        let sealed = |version, password: &[u8]| cbc_sealed(version, &derived(password, 1), &bound(HOST, "made-up"));
        let keyring = || (HOST, "ring", "", sealed("v11", b"from the keyring"), LATER, "");
        let fixed = || (HOST, "fixed", "", sealed("v10", b"peanuts"), LATER, "");
        let empty = || (HOST, "empty", "", sealed("v10", b""), LATER, "");
        let jar = read_of(24, &[keyring(), fixed(), empty()], &linux_keys(Ok(b"from the keyring".to_vec())), Os::Linux).unwrap_or_else(|reason| panic!("{reason:?}"));
        assert_eq!(shown(&jar), [line("ring", "made-up"), line("fixed", "made-up"), line("empty", "made-up")]);
        // Without a keyring what needs none still comes, and the rest is counted.
        let without = || linux_keys(Err(BrowserImportFailure::KeychainUnavailable));
        let jar = read_of(24, &[keyring(), fixed()], &without(), Os::Linux).unwrap_or_else(|reason| panic!("{reason:?}"));
        assert_eq!((shown(&jar), jar.skipped), (vec![line("fixed", "made-up")], vec!["example.test".to_string()]));
        // When all of it needs the keyring, that is said instead of an import of nothing.
        assert_eq!(read_of(24, &[keyring()], &without(), Os::Linux).err(), Some(BrowserImportFailure::KeychainUnavailable));
    }

    #[test]
    fn a_windows_profile_opens_with_the_key_windows_wrapped_unless_it_is_sealed_to_the_browser() {
        let state = |more: &str| {
            let wrapped = base64::engine::general_purpose::STANDARD.encode([DPAPI, b"wrapped"].concat());
            format!(r#"{{"os_crypt": {{"encrypted_key": "{wrapped}"{more}}}}}"#)
        };
        let keys = windows_keys(state("").as_bytes(), |wrapped| (wrapped == b"wrapped").then(|| vec![9; 32])).unwrap_or_else(|reason| panic!("{reason:?}"));
        let rows = [
            (HOST, "sid", "", gcm_sealed(&[9; 32], &bound(HOST, "made-up")), LATER, ""),
            ("sealed.test", "sid", "", b"v20 only the browser opens this".to_vec(), LATER, ""),
            ("short.test", "sid", "", b"v10 short".to_vec(), LATER, ""),
        ];
        let jar = read_of(24, &rows, &keys, Os::Windows).unwrap_or_else(|reason| panic!("{reason:?}"));
        assert_eq!((shown(&jar), jar.skipped), (vec![line("sid", "made-up")], vec!["sealed.test".to_string(), "short.test".to_string()]));

        let refused = |state: &str, key: Option<Vec<u8>>| windows_keys(state.as_bytes(), |_| key).err();
        assert_eq!(refused(&state(r#", "app_bound_encrypted_key": "QVBQQg==""#), Some(vec![9; 32])), Some(BrowserImportFailure::UnsupportedPlatform));
        for (state, key) in [(state("").as_str(), None), (state("").as_str(), Some(vec![9; 16])), ("{}", Some(vec![9; 32])), (r#"{"os_crypt": {"encrypted_key": "bm90IGl0"}}"#, Some(vec![9; 32]))] {
            assert_eq!(refused(state, key), Some(BrowserImportFailure::ReadFailed), "{state}");
        }
    }

    #[test]
    fn an_emptied_store_has_no_cookies_and_a_broken_one_is_unreadable() {
        let home = folder();
        let store = home.path().join("Cookies");
        std::fs::write(&store, "").unwrap();
        let keys = mac_keys(b"x");
        assert_eq!(read(&store, home.path(), &keys, Os::Mac, NOW).map(|jar| jar.cookies.len()).ok(), Some(0));
        made(&store, "create table cookies (a)");
        assert_eq!(read(&store, home.path(), &keys, Os::Mac, NOW).err(), Some(BrowserImportFailure::ReadFailed));
    }

    /// Windows's own wrapping, both ways, for the user the tests run as.
    #[cfg(windows)]
    #[test]
    fn windows_unwraps_the_key_it_wrapped_for_this_user() {
        use windows_sys::Win32::Foundation::LocalFree;
        use windows_sys::Win32::Security::Cryptography::{CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData};
        let key = [5_u8; 32];
        let input = CRYPT_INTEGER_BLOB { cbData: 32, pbData: key.as_ptr().cast_mut() };
        let mut output = CRYPT_INTEGER_BLOB { cbData: 0, pbData: std::ptr::null_mut() };
        // SAFETY: as in `unwrapped`.
        let wrapped = unsafe {
            assert_ne!(CryptProtectData(&input, std::ptr::null(), std::ptr::null(), std::ptr::null(), std::ptr::null(), CRYPTPROTECT_UI_FORBIDDEN, &mut output), 0);
            let wrapped = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
            LocalFree(output.pbData.cast());
            wrapped
        };
        assert_eq!(unwrapped(&wrapped), Some(key.to_vec()));
        assert_eq!(unwrapped(b"not wrapped"), None);
    }
}
