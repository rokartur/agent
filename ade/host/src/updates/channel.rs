//! The channel lives where the Agent CLI keeps it, `update_channel` in `~/.agents/settings.json`, so the app and
//! `agent update` follow one channel, each in its own releases. A write changes that key only, under the lock every agent process takes
//! (`<file>.lock`), and keeps every other key, known or not, and the file's private mode.

use std::io::Write as _;
use std::path::{Path, PathBuf};

use serde_json::Value;

use super::state::Channel;
use super::version::is_pre_release;

pub fn settings_path(home: &Path) -> PathBuf {
    home.join(".agents").join("settings.json")
}

/// The saved channel. When the file or the key is missing or holds a value the CLI does not know, `version` decides as
/// in the CLI: a beta or rc follows pre-releases, or it would stay as it is until its release.
pub fn read(home: &Path, version: &str) -> Channel {
    std::fs::read_to_string(settings_path(home))
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .and_then(|settings| settings["update_channel"].as_str().and_then(Channel::parse))
        .unwrap_or(if is_pre_release(version) { Channel::PreRelease } else { Channel::Latest })
}

/// Saves `channel`; a file that is not a JSON object is left alone and reported, never overwritten.
pub fn write(home: &Path, channel: Channel) -> Result<(), String> {
    let path = settings_path(home);
    let dir = path.parent().expect("settings.json sits in ~/.agents");
    std::fs::create_dir_all(dir).map_err(|error| format!("Cannot create {}: {error}. The channel stays as it was.", dir.display()))?;
    let lock_path = path.with_extension("json.lock");
    let lock = private_options().write(true).create(true).truncate(false).open(&lock_path).map_err(|error| format!("Cannot open {}: {error}. The channel stays as it was.", lock_path.display()))?;
    lock.lock().map_err(|error| format!("Cannot lock {}: {error}. The channel stays as it was.", lock_path.display()))?;
    let mut settings = match std::fs::read_to_string(&path) {
        Ok(text) => serde_json::from_str::<Value>(&text)
            .ok()
            .filter(Value::is_object)
            .ok_or_else(|| format!("{} is not a JSON object, so Agent did not change it. Fix the file or set update_channel there by hand; the channel stays as it was.", path.display()))?,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Value::Object(Default::default()),
        Err(error) => return Err(format!("Cannot read {}: {error}. The channel stays as it was.", path.display())),
    };
    settings["update_channel"] = Value::String(channel.as_str().to_string());
    write_private(&path, &format!("{settings:#}\n")).map_err(|error| format!("{error} The channel stays as it was."))
}

#[cfg(unix)]
fn private_options() -> std::fs::OpenOptions {
    let mut options = std::fs::OpenOptions::new();
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options
}

/// Windows has no mode bits: the file inherits the ACL of the user's profile folder, as the CLI's does.
#[cfg(not(unix))]
fn private_options() -> std::fs::OpenOptions {
    std::fs::OpenOptions::new()
}

/// As the CLI writes it: a private temp file renamed over the target, through a symlink to its real path.
fn write_private(path: &Path, text: &str) -> Result<(), String> {
    let path = ade_core::workspace::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let temp = path.with_extension(format!("json.{}.tmp", std::process::id()));
    let written = (|| {
        let mut out = private_options().write(true).create(true).truncate(true).open(&temp)?;
        #[cfg(unix)]
        out.set_permissions(std::os::unix::fs::PermissionsExt::from_mode(0o600))?;
        out.write_all(text.as_bytes())?;
        out.sync_all()?;
        std::fs::rename(&temp, &path)
    })();
    written.map_err(|error| {
        let _ = std::fs::remove_file(&temp);
        format!("Cannot write {}: {error}.", path.display())
    })
}
