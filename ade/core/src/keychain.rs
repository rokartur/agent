//! The one place the app writes a secret of the user's: the system's own keychain. The settings keep only the
//! reference `keychain:<service>`, which `agents::secrets` reads back. A value is handed over on standard input or
//! through the system's API, never as an argument other processes can list, and no error here names one.

#[cfg(not(windows))]
use std::process::{Command, Output};
#[cfg(not(windows))]
use std::time::Duration;

/// A locked keychain asks the user first, so this waits longer than any tool needs.
#[cfg(not(windows))]
const LIMIT: Duration = Duration::from_secs(60);
/// The longest value taken: the longest key of any provider is far shorter.
const LONGEST: usize = 4096;

/// A service's name becomes an argument, and on macOS a word of a command line, so it is plain.
fn named(service: &str) -> Result<(), String> {
    let plain = !service.is_empty() && service.len() <= 64 && !service.starts_with('-') && service.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-');
    if plain { Ok(()) } else { Err("A keychain item needs a plain name.".into()) }
}

/// One line of printable ASCII without spaces: what every provider's key is, and what no quoting can go wrong with.
fn storable(secret: &str) -> Result<(), String> {
    if secret.is_empty() || secret.len() > LONGEST || !secret.bytes().all(|byte| byte.is_ascii_graphic()) {
        return Err("Only a key of printable characters without spaces can be kept in the keychain.".into());
    }
    Ok(())
}

/// Keeps `secret` as the item `service`, in place of what it held, and reads it back: a store that took it silently
/// and lost it is an error here, not at the next use.
pub fn write(service: &str, secret: &str) -> Result<(), String> {
    named(service)?;
    storable(secret)?;
    system::write(service, secret)?;
    match system::read(service) {
        Ok(kept) if kept == secret => Ok(()),
        _ => Err(system::REFUSED.into()),
    }
}

/// Whether this system has a store to read: on Linux it is reached through a tool the user may not have.
pub fn available() -> bool {
    !cfg!(target_os = "linux") || crate::agents::program_on_path("secret-tool")
}

/// The value of the item `service`.
pub fn read(service: &str) -> Result<String, String> {
    system::read(service)
}

/// Removes the item `service`; one that is not there is removed already.
pub fn remove(service: &str) -> Result<(), String> {
    named(service)?;
    system::remove(service)
}

#[cfg(not(windows))]
fn run(program: &str, args: &[&str], input: Option<&[u8]>) -> Result<Output, String> {
    let mut command = Command::new(program);
    command.args(args);
    crate::workspace::run(command, input, LIMIT)
}

#[cfg(target_os = "macos")]
mod system {
    use super::run;

    pub(super) const REFUSED: &str = "The login keychain did not keep the key. Unlock it in Keychain Access and try again.";
    /// `errSecItemNotFound` as the tool exits with it.
    const MISSING: i32 = 44;

    /// `security -i` reads the command from its standard input, so the value is in no argument. It exits with 0
    /// whatever the command did, which is why the caller reads the item back.
    pub(super) fn write(service: &str, secret: &str) -> Result<(), String> {
        let secret = secret.replace('\\', "\\\\").replace('"', "\\\"");
        run("security", &["-i"], Some(format!("add-generic-password -U -a agent -s \"{service}\" -w \"{secret}\"\n").as_bytes())).map(drop)
    }

    pub(super) fn read(service: &str) -> Result<String, String> {
        let output = run("security", &["find-generic-password", "-s", service, "-w"], None)?;
        if !output.status.success() {
            return Err(format!("security exited with {}", output.status));
        }
        Ok(String::from_utf8_lossy(&output.stdout).trim_end_matches('\n').to_string())
    }

    pub(super) fn remove(service: &str) -> Result<(), String> {
        let output = run("security", &["delete-generic-password", "-s", service], None)?;
        if output.status.success() || output.status.code() == Some(MISSING) { Ok(()) } else { Err("The login keychain did not remove the key. Unlock it in Keychain Access and try again.".into()) }
    }
}

/// The Secret Service of the desktop, through libsecret's own tool.
#[cfg(all(unix, not(target_os = "macos")))]
mod system {
    use super::run;

    pub(super) const REFUSED: &str = "The system keyring did not keep the key. Unlock it and try again.";
    const MISSING_TOOL: &str = "Keeping a key needs secret-tool and a system keyring. Install libsecret-tools (libsecret on Fedora and Arch).";

    pub(super) fn write(service: &str, secret: &str) -> Result<(), String> {
        let output = run("secret-tool", &["store", "--label=Agent", "service", service], Some(secret.as_bytes())).map_err(|_| MISSING_TOOL)?;
        if output.status.success() { Ok(()) } else { Err(REFUSED.into()) }
    }

    pub(super) fn read(service: &str) -> Result<String, String> {
        let output = run("secret-tool", &["lookup", "service", service], None).map_err(|_| MISSING_TOOL)?;
        if !output.status.success() {
            return Err(format!("secret-tool exited with {}", output.status));
        }
        Ok(String::from_utf8_lossy(&output.stdout).trim_end_matches('\n').to_string())
    }

    /// `clear` exits with 1 when nothing matched, as when the keyring is closed: an item still there tells them apart.
    pub(super) fn remove(service: &str) -> Result<(), String> {
        let output = run("secret-tool", &["clear", "service", service], None).map_err(|_| MISSING_TOOL)?;
        if output.status.success() || read(service).is_err() { Ok(()) } else { Err("The system keyring did not remove the key. Unlock it and try again.".into()) }
    }
}

/// Credential Manager, as a generic credential of this user on this computer.
#[cfg(windows)]
mod system {
    use windows_sys::Win32::Foundation::{ERROR_NOT_FOUND, GetLastError};
    use windows_sys::Win32::Security::Credentials::{CRED_MAX_CREDENTIAL_BLOB_SIZE, CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC, CREDENTIALW, CredDeleteW, CredFree, CredReadW, CredWriteW};

    pub(super) const REFUSED: &str = "Windows Credential Manager did not keep the key.";

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain([0]).collect()
    }

    pub(super) fn write(service: &str, secret: &str) -> Result<(), String> {
        if secret.len() > CRED_MAX_CREDENTIAL_BLOB_SIZE as usize {
            return Err("The key is longer than Windows Credential Manager keeps.".into());
        }
        let (mut target, mut user, mut blob) = (wide(service), wide("agent"), secret.as_bytes().to_vec());
        // SAFETY: an all-zero CREDENTIALW is a valid empty one: null pointers and zero sizes.
        let mut credential: CREDENTIALW = unsafe { std::mem::zeroed() };
        credential.Type = CRED_TYPE_GENERIC;
        credential.TargetName = target.as_mut_ptr();
        credential.UserName = user.as_mut_ptr();
        credential.CredentialBlobSize = blob.len() as u32;
        credential.CredentialBlob = blob.as_mut_ptr();
        credential.Persist = CRED_PERSIST_LOCAL_MACHINE;
        // SAFETY: the names are zero-terminated and, like the blob of the size given, outlive the call.
        if unsafe { CredWriteW(&credential, 0) } == 0 { Err(REFUSED.into()) } else { Ok(()) }
    }

    pub(super) fn read(service: &str) -> Result<String, String> {
        let target = wide(service);
        let mut found: *mut CREDENTIALW = std::ptr::null_mut();
        // SAFETY: the name is zero-terminated and `found` takes the credential Windows allocates.
        if unsafe { CredReadW(target.as_ptr(), CRED_TYPE_GENERIC, 0, &mut found) } == 0 || found.is_null() {
            return Err("Windows Credential Manager has no such item.".into());
        }
        // SAFETY: a successful CredReadW gave a credential whose blob has the size it says; it is freed once copied.
        let secret = unsafe {
            let credential = &*found;
            let secret = if credential.CredentialBlob.is_null() { Vec::new() } else { std::slice::from_raw_parts(credential.CredentialBlob, credential.CredentialBlobSize as usize).to_vec() };
            CredFree(found.cast());
            secret
        };
        // `write` stores UTF-8. `cmdkey` and Credential Manager's own window store UTF-16, whose letters have zero bytes.
        let text = if secret.contains(&0) {
            let units: Vec<u16> = secret.chunks_exact(2).map(|pair| u16::from_le_bytes([pair[0], pair[1]])).collect();
            String::from_utf16(&units).ok()
        } else {
            String::from_utf8(secret).ok()
        };
        text.ok_or("The item in Windows Credential Manager is not text.".into())
    }

    pub(super) fn remove(service: &str) -> Result<(), String> {
        let target = wide(service);
        // SAFETY: the name is zero-terminated.
        if unsafe { CredDeleteW(target.as_ptr(), CRED_TYPE_GENERIC, 0) } != 0 || unsafe { GetLastError() } == ERROR_NOT_FOUND {
            return Ok(());
        }
        Err("Windows Credential Manager did not remove the key.".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_plain_name_and_a_one_line_key_are_taken() {
        for service in ["", "-s", "a b", "a\"b", "a\nb", "ą"] {
            assert!(write(service, "sk-1").is_err() && remove(service).is_err(), "{service:?}");
        }
        for secret in ["", "two words", "line\nbreak", "kłucz", &"k".repeat(LONGEST + 1)] {
            let refused = write("agent-voice-test", secret).unwrap_err();
            assert!(secret.is_empty() || !refused.contains(secret), "{refused}");
        }
    }

    /// The system's real store: the item is this run's own and is removed, whatever the checks say. A test run outside
    /// Windows may have no unlocked store, or the user's own, so there it is asked for by name.
    #[test]
    #[cfg_attr(not(windows), ignore = "writes to the keychain of HOME: run it with --ignored on a throwaway one")]
    fn the_system_store_keeps_replaces_and_forgets_a_key() {
        let service = format!("agent-test-{}-{}", std::process::id(), crate::store::now_ms());
        let kept = std::panic::catch_unwind(|| {
            assert!(read(&service).is_err());
            write(&service, "sk-first\\\"$`1").unwrap();
            assert_eq!(read(&service).as_deref(), Ok("sk-first\\\"$`1"));
            write(&service, "sk-second").unwrap();
            assert_eq!(read(&service).as_deref(), Ok("sk-second"));
            let reference = [("KEY".to_string(), format!("keychain:{service}"))];
            assert_eq!(crate::agents::secrets(&reference).unwrap()[0].1, "sk-second");
        });
        remove(&service).unwrap();
        assert!(read(&service).is_err());
        remove(&service).expect("removing it again changes nothing");
        kept.unwrap();
    }
}
