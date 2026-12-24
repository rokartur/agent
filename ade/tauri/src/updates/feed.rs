//! Where updates come from: the GitHub releases of rokartur/agent, the same feed and channels as the Agent CLI. The
//! feed only names a download; what makes it trusted is the signature `verify` checks after it lands, so a forged
//! feed can point only at a build that check refuses.
//!
//! `ADE_UPDATE_FEED_DIR`, an absolute folder with `releases.json` (the GitHub API's list) and the assets it names by
//! bare file name, replaces GitHub for isolated tests. It changes where the bytes come from, never which key or which
//! Developer ID they must be signed by.
//!
//! curl is the system's (`tools.rs`), with Agent's environment: the user's proxy settings reach it. Its first argument,
//! `-q`, keeps a `.curlrc` out, so no file of the user's turns off its TLS check or adds to what it is asked.

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::Value;

use super::state::ReleaseNote;
use super::tools;
use super::version::{is_newer, is_valid};

pub const RELEASES_API: &str = "https://api.github.com/repos/rokartur/agent/releases?per_page=30";
/// Every download URL starts here: a feed that names another host is not followed.
pub const DOWNLOADS: &str = "https://github.com/rokartur/agent/releases/download/";
/// The notes shown for an update; older ones are counted, not shown.
const NOTES_SHOWN: usize = 5;
/// One release body in the pill, at most.
const NOTE_CHARS: usize = 4000;
/// A package bigger than this is no Agent build: the macOS one is about 140 MB.
pub const MAX_PACKAGE: u64 = 1 << 30;
pub const FEED_ENV: &str = "ADE_UPDATE_FEED_DIR";

/// The package this build of Agent updates from, as `scripts/package-tauri.sh` names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Platform {
    /// The release asset.
    pub asset: &'static str,
    /// The target the signed manifest names (Windows and Linux).
    pub target: &'static str,
    /// What the asset unpacks to: the app bundle or the folder that holds the binary and CEF.
    pub folder: &'static str,
}

/// None on a platform no release carries a package for.
pub fn platform() -> Option<Platform> {
    if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        Some(Platform { asset: "ADE-macos-arm64.zip", target: "macos-arm64", folder: "Agent.app" })
    } else if cfg!(all(windows, target_arch = "x86_64")) {
        Some(Platform { asset: "ADE-windows-x86_64.zip", target: "windows-x86_64", folder: "ADE" })
    } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        Some(Platform { asset: "ADE-linux-x86_64.tar.gz", target: "linux-x86_64", folder: "ADE" })
    } else {
        None
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    /// Administrator-selected HTTPS directory with releases.json and signed v<version>/ packages.
    Mirror(String),
    Github,
    /// A folder standing in for the releases, for tests.
    Local(PathBuf),
}

impl Source {
    /// GitHub, unless `ADE_UPDATE_FEED_DIR` names an absolute folder.
    pub fn from_env() -> Source {
        match std::env::var_os(FEED_ENV).map(PathBuf::from) {
            Some(dir) if dir.is_absolute() => Source::Local(dir),
            _ => Source::Github,
        }
    }
}

/// An update this build can take: the newest release on the channel above the running version with this platform's package.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer {
    pub version: String,
    /// An `https://github.com/rokartur/agent/releases/download/` URL, or a file in the local feed.
    pub location: String,
    /// The size the feed declares; the download must have exactly this many bytes.
    pub size: u64,
    /// Newest first.
    pub notes: Vec<ReleaseNote>,
    pub omitted: u32,
    pub pre_release: bool,
}

/// Why a check found nothing to offer.
#[derive(Debug, PartialEq, Eq)]
pub enum CheckError {
    /// No network, DNS or a timeout: the next check may succeed by itself.
    Offline(String),
    /// The feed answered, but not with releases: a rate limit or a server error.
    Refused(String),
    /// The feed's content is not a release list.
    Malformed(String),
}

impl CheckError {
    pub fn message(&self) -> &str {
        match self {
            CheckError::Offline(message) | CheckError::Refused(message) | CheckError::Malformed(message) => message,
        }
    }
}

/// The release list as JSON.
pub fn fetch(source: &Source) -> Result<Value, CheckError> {
    let text = match source {
        Source::Local(dir) => std::fs::read_to_string(dir.join("releases.json")).map_err(|error| CheckError::Offline(format!("Cannot read the test feed in {}: {error}.", dir.display())))?,
        Source::Github | Source::Mirror(_) => {
            let endpoint = match source {
                Source::Mirror(base) => format!("{base}releases.json"),
                _ => RELEASES_API.to_string(),
            };
            let output = tools::tool("curl")
                .map_err(CheckError::Offline)?
                .command()
                .args(["-q", "-sS", "-f", "-L", "--proto", "=https", "--proto-redir", "=https", "--max-time", "20", "--max-filesize", "5000000"])
                .args(["-H", "Accept: application/vnd.github+json", "-H", concat!("User-Agent: Agent/", env!("CARGO_PKG_VERSION")), &endpoint])
                .output()
                .map_err(|error| CheckError::Offline(format!("Cannot run curl to check for updates: {error}.")))?;
            if !output.status.success() {
                return Err(curl_error(source, output.status.code(), &String::from_utf8_lossy(&output.stderr), "check for updates"));
            }
            String::from_utf8(output.stdout).map_err(|_| CheckError::Malformed("GitHub answered the update check with text that is not UTF-8.".into()))?
        }
    };
    serde_json::from_str(&text).map_err(|error| CheckError::Malformed(format!("The release list is not JSON: {error}.")))
}

/// curl's exit code in words, for `doing` ("check for updates"): 6, 7 and 28 mean no connection, 22 an HTTP error.
pub fn curl_error(source: &Source, code: Option<i32>, stderr: &str, doing: &str) -> CheckError {
    let mirror = matches!(source, Source::Mirror(_));
    let line = stderr.lines().find(|line| !line.trim().is_empty()).unwrap_or("").trim().trim_start_matches("curl: ");
    // `(22) The requested URL returned error: 403` without curl's own number.
    let detail = line.strip_prefix('(').and_then(|rest| rest.split_once(") ")).filter(|(number, _)| number.chars().all(|c| c.is_ascii_digit())).map_or(line, |(_, text)| text);
    match code {
        Some(6 | 7 | 28 | 35 | 52 | 56) => CheckError::Offline(format!(
            "Cannot reach {} to {doing} ({detail}). Agent keeps running this version; try again when you are online.",
            if mirror { "your organization's release feed" } else { "GitHub" }
        )),
        Some(22) if !mirror && (detail.contains("403") || detail.contains("429")) => {
            CheckError::Refused(format!("GitHub refused to let Agent {doing} ({detail}). It allows 60 requests an hour per address without a login; try again later."))
        }
        _ => CheckError::Refused(format!("Could not {doing} ({detail}). Agent keeps running this version; try again later.")),
    }
}

/// The newest release `channel` follows that is newer than `current` and carries `platform`'s package, with the notes
/// of every release between. A draft is never offered: its assets cannot be downloaded.
pub fn offer(releases: &Value, include_pre_releases: bool, current: &str, platform: &Platform, source: &Source) -> Result<Option<Offer>, CheckError> {
    let releases = releases.as_array().ok_or_else(|| CheckError::Malformed("The release list is not a list.".into()))?;
    let mut newer: Vec<(&str, &Value)> = releases
        .iter()
        .filter(|release| release["draft"] != true)
        .filter(|release| include_pre_releases || release["prerelease"] != true)
        .filter_map(|release| Some((release["tag_name"].as_str()?.strip_prefix('v')?, release)))
        .filter(|(version, _)| is_valid(version) && (include_pre_releases || !super::version::is_pre_release(version)) && is_newer(version, current))
        .collect();
    newer.sort_by(|(a, _), (b, _)| {
        if is_newer(a, b) {
            std::cmp::Ordering::Less
        } else if is_newer(b, a) {
            std::cmp::Ordering::Greater
        } else {
            std::cmp::Ordering::Equal
        }
    });
    // The newest with this platform's package; a release still building its packages is skipped, not offered.
    let Some((index, version, asset)) = newer.iter().enumerate().find_map(|(index, (version, release))| Some((index, *version, package(release, platform, source)?))) else {
        return Ok(None);
    };
    let notes: Vec<ReleaseNote> = newer[index..].iter().take(NOTES_SHOWN).map(|(version, release)| ReleaseNote { version: version.to_string(), body: note(release) }).collect();
    let omitted = (newer.len() - index).saturating_sub(notes.len()) as u32;
    Ok(Some(Offer { version: version.to_string(), location: asset.0, size: asset.1, notes, omitted, pre_release: newer[index].1["prerelease"] == true }))
}

/// The release's package for `platform`: its location and declared size, when it is where `source` allows.
fn package(release: &Value, platform: &Platform, source: &Source) -> Option<(String, u64)> {
    let asset = release["assets"].as_array()?.iter().find(|asset| asset["name"] == platform.asset)?;
    let size = asset["size"].as_u64().filter(|size| (1..=MAX_PACKAGE).contains(size))?;
    let url = asset["browser_download_url"].as_str().unwrap_or_default();
    let location = match source {
        // Pins the host and keeps a value curl would read as an option out of its arguments.
        Source::Github => url.strip_prefix(DOWNLOADS).filter(|rest| !rest.contains("..") && !rest.contains('?') && !rest.contains('#')).map(|_| url.to_string())?,
        Source::Mirror(base) => {
            let tag = release["tag_name"].as_str()?;
            if !tag.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'-' | b'+')) {
                return None;
            }
            format!("{base}{tag}/{}", platform.asset)
        }
        Source::Local(dir) => (!url.is_empty() && !url.contains(['/', '\\', ':']) && url != "..").then(|| dir.join(url).to_string_lossy().into_owned())?,
    };
    Some((location, size))
}

fn note(release: &Value) -> String {
    let body = release["body"].as_str().unwrap_or_default().trim();
    match body.char_indices().nth(NOTE_CHARS) {
        Some((cut, _)) => format!("{}…", &body[..cut]),
        None => body.to_string(),
    }
}

/// Copies or downloads `offer` to `to`, calling `progress(received)` as bytes land and stopping when `cancelled()`
/// turns true. The result has exactly the declared size or is an error; `to` is the caller's to remove on an error.
pub fn download(source: &Source, offer: &Offer, to: &Path, progress: &dyn Fn(u64), cancelled: &dyn Fn() -> bool) -> Result<(), String> {
    match source {
        Source::Local(_) => {
            std::fs::copy(&offer.location, to).map_err(|error| format!("Cannot copy the update from the test feed: {error}."))?;
        }
        Source::Github | Source::Mirror(_) => {
            let mut child = tools::tool("curl")?
                .command()
                .args(["-q", "-sS", "-f", "-L", "--proto", "=https", "--proto-redir", "=https", "--max-time", "1800", "--speed-limit", "1024", "--speed-time", "60"])
                .args(["--max-filesize", &offer.size.to_string(), "-o"])
                .arg(to)
                .arg(&offer.location)
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::piped())
                .spawn()
                .map_err(|error| format!("Cannot run curl to download the update: {error}."))?;
            let status = loop {
                if cancelled() {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(CANCELLED.into());
                }
                if let Some(status) = child.try_wait().map_err(|error| format!("Lost the download: {error}."))? {
                    break status;
                }
                progress(std::fs::metadata(to).map(|meta| meta.len()).unwrap_or(0));
                std::thread::sleep(Duration::from_millis(200));
            };
            if !status.success() {
                let mut stderr = String::new();
                if let Some(mut pipe) = child.stderr.take() {
                    let _ = std::io::Read::read_to_string(&mut pipe, &mut stderr);
                }
                return Err(curl_error(source, status.code(), &stderr, "download the update").message().to_string());
            }
        }
    }
    if cancelled() {
        return Err(CANCELLED.into());
    }
    let received = std::fs::metadata(to).map(|meta| meta.len()).map_err(|error| format!("Cannot read the download: {error}."))?;
    progress(received);
    if received != offer.size {
        return Err(format!("The download has {received} bytes, the release declares {}. It was removed; try again.", offer.size));
    }
    Ok(())
}

pub const CANCELLED: &str = "The download was cancelled. Nothing was installed.";

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{CheckError, Platform, Source, curl_error, offer};

    const MAC: Platform = Platform { asset: "ADE-macos-arm64.zip", target: "macos-arm64", folder: "Agent.app" };

    fn release(tag: &str, pre: bool, assets: &[&str]) -> serde_json::Value {
        json!({
            "tag_name": tag,
            "prerelease": pre,
            "draft": false,
            "body": format!("notes {tag}"),
            "assets": assets.iter().map(|name| json!({"name": name, "size": 10, "browser_download_url": format!("https://github.com/rokartur/agent/releases/download/{tag}/{name}")})).collect::<Vec<_>>(),
        })
    }

    #[test]
    fn managed_feed_uses_the_mirror_even_when_the_index_names_github() {
        let releases = json!([release("v0.1.152", false, &[MAC.asset]), release("v0.1.153-beta.1", false, &[MAC.asset])]);
        let source = Source::Mirror("https://example.org/agent/".into());
        let next = offer(&releases, false, "0.1.149", &MAC, &source).unwrap().unwrap();
        assert_eq!(next.location, "https://example.org/agent/v0.1.152/ADE-macos-arm64.zip");
    }

    #[test]
    fn a_channel_offers_its_newest_release_with_this_platforms_package() {
        let releases = json!([
            release("v0.1.153", false, &["agent-linux-x86_64"]),
            release("v0.1.152-beta.1", true, &["ADE-macos-arm64.zip"]),
            release("v0.1.151", false, &["ADE-macos-arm64.zip"]),
            release("v0.1.150", false, &["ADE-macos-arm64.zip"]),
            release("v0.1.149", false, &["ADE-macos-arm64.zip"]),
            {"tag_name": "v0.2.0", "draft": true, "prerelease": false, "assets": [{"name": "ADE-macos-arm64.zip", "size": 1, "browser_download_url": "https://github.com/rokartur/agent/releases/download/v0.2.0/ADE-macos-arm64.zip"}]},
        ]);
        let stable = offer(&releases, false, "0.1.149", &MAC, &Source::Github).unwrap().unwrap();
        assert_eq!(stable.version, "0.1.151");
        assert_eq!(stable.location, "https://github.com/rokartur/agent/releases/download/v0.1.151/ADE-macos-arm64.zip");
        assert_eq!(stable.notes.iter().map(|note| note.version.as_str()).collect::<Vec<_>>(), ["0.1.151", "0.1.150"]);
        assert!(!stable.pre_release);
        let pre = offer(&releases, true, "0.1.149", &MAC, &Source::Github).unwrap().unwrap();
        assert_eq!((pre.version.as_str(), pre.pre_release), ("0.1.152-beta.1", true));
        assert_eq!(offer(&releases, false, "0.1.151", &MAC, &Source::Github).unwrap(), None);
        // A pre-release user switching to stable is not offered an older stable build: no downgrade.
        assert_eq!(offer(&releases, false, "0.1.152-beta.1", &MAC, &Source::Github).unwrap(), None);
    }

    #[test]
    fn a_package_elsewhere_or_of_a_wrong_size_is_not_offered() {
        let mut elsewhere = release("v0.1.150", false, &["ADE-macos-arm64.zip"]);
        elsewhere["assets"][0]["browser_download_url"] = json!("https://example.com/ADE-macos-arm64.zip");
        assert_eq!(offer(&json!([elsewhere]), false, "0.1.149", &MAC, &Source::Github).unwrap(), None);
        let mut dashed = release("v0.1.150", false, &["ADE-macos-arm64.zip"]);
        dashed["assets"][0]["browser_download_url"] = json!("-o/etc/passwd");
        assert_eq!(offer(&json!([dashed]), false, "0.1.149", &MAC, &Source::Github).unwrap(), None);
        let mut empty = release("v0.1.150", false, &["ADE-macos-arm64.zip"]);
        empty["assets"][0]["size"] = json!(0);
        assert_eq!(offer(&json!([empty]), false, "0.1.149", &MAC, &Source::Github).unwrap(), None);
        let local = Source::Local("/feed".into());
        let mut escaping = release("v0.1.150", false, &["ADE-macos-arm64.zip"]);
        escaping["assets"][0]["browser_download_url"] = json!("../secret.zip");
        assert_eq!(offer(&json!([escaping]), false, "0.1.149", &MAC, &local).unwrap(), None);
        let mut bare = release("v0.1.150", false, &["ADE-macos-arm64.zip"]);
        bare["assets"][0]["browser_download_url"] = json!("ADE-macos-arm64.zip");
        assert_eq!(offer(&json!([bare]), false, "0.1.149", &MAC, &local).unwrap().unwrap().location, std::path::Path::new("/feed").join("ADE-macos-arm64.zip").to_string_lossy());
    }

    #[test]
    fn long_histories_show_five_notes_and_count_the_rest() {
        let releases: Vec<_> = (150..160).map(|patch| release(&format!("v0.1.{patch}"), false, &["ADE-macos-arm64.zip"])).collect();
        let offered = offer(&json!(releases), false, "0.1.149", &MAC, &Source::Github).unwrap().unwrap();
        assert_eq!(offered.version, "0.1.159");
        assert_eq!(offered.notes.len(), 5);
        assert_eq!(offered.omitted, 5);
        assert!(matches!(offer(&json!({"message": "rate limited"}), false, "0.1.149", &MAC, &Source::Github), Err(CheckError::Malformed(_))));
    }

    #[test]
    fn curl_failures_say_whether_to_wait_or_retry() {
        assert!(
            matches!(curl_error(&Source::Github, Some(6), "curl: (6) Could not resolve host: api.github.com", "check for updates"), CheckError::Offline(message) if message.contains("Could not resolve host"))
        );
        assert!(
            matches!(curl_error(&Source::Github, Some(22), "curl: (22) The requested URL returned error: 403", "check for updates"), CheckError::Refused(message) if message.contains("60 requests an hour"))
        );
        // Nothing the organization's own feed answers is put on GitHub.
        let mirror = Source::Mirror("https://example.org/agent/".into());
        for (code, stderr) in [(7, "curl: (7) Failed to connect"), (22, "curl: (22) The requested URL returned error: 403")] {
            assert!(!curl_error(&mirror, Some(code), stderr, "check for updates").message().contains("GitHub"));
        }
        assert_eq!(
            curl_error(&Source::Github, Some(22), "curl: (22) The requested URL returned error: 500\n", "download the update"),
            CheckError::Refused("Could not download the update (The requested URL returned error: 500). Agent keeps running this version; try again later.".into())
        );
    }
}
