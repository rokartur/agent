use std::path::Path;
use std::time::Duration;

use ureq::ResponseExt;

use crate::process;

pub const RELEASES: &str = "https://github.com/rokartur/agent/releases";
const CURRENT: &str = env!("CARGO_PKG_VERSION");
/// `latest` follows stable releases only, `pre-release` also takes pre-releases, `off` never checks.
pub const CHANNELS: [&str; 3] = ["latest", "pre-release", "off"];

/// What an update is doing right now; `agent update` draws it, the start-up check passes `&|_| ()`.
pub enum Progress<'a> {
    Checking,
    Downloading { version: &'a str, received: u64, total: Option<u64> },
    Verifying,
    Installing,
}

/// Only CI release builds update themselves, so a local `cargo build` never gets replaced.
pub fn enabled() -> bool {
    option_env!("AGENT_RELEASE").is_some()
}

/// Replaces the running binary with the newest release on `channel`. Returns the installed version.
pub fn install_latest(channel: &str) -> Result<Option<String>, String> {
    if channel == "off" {
        return Ok(None);
    }
    // The next start checks again, so a failed check stays quiet here; `agent update` reports it.
    let Ok(Some(latest)) = latest_version(RELEASES, channel == "pre-release") else { return Ok(None) };
    install_if_newer(latest, &|_| ())
}

/// `agent update`: checks now, whatever the channel, and reports an offline start as an error.
pub fn install_now(channel: &str, report: &dyn Fn(Progress)) -> Result<Option<String>, String> {
    report(Progress::Checking);
    let latest = latest_version(RELEASES, channel == "pre-release")?.ok_or("Cannot reach GitHub to check for updates.")?;
    install_if_newer(latest, report)
}

fn install_if_newer(latest: String, report: &dyn Fn(Progress)) -> Result<Option<String>, String> {
    if !is_newer(&latest, CURRENT) {
        return Ok(None);
    }
    let exe = std::env::current_exe().map_err(|e| format!("Cannot find the agent binary: {e}"))?;
    let staged = exe.with_file_name(format!(".agent-update-{}{}", std::process::id(), std::env::consts::EXE_SUFFIX));
    let result = download(&latest, &staged, report)
        .and_then(|()| {
            report(Progress::Verifying);
            verify(&staged, &latest)
        })
        .and_then(|()| {
            report(Progress::Installing);
            replace(&staged, &exe).map_err(|e| format!("Cannot replace {}: {e}", exe.display()))
        });
    if let Err(error) = result {
        let _ = std::fs::remove_file(&staged);
        return Err(error);
    }
    Ok(Some(latest))
}

#[cfg(unix)]
fn replace(staged: &Path, exe: &Path) -> std::io::Result<()> {
    std::fs::rename(staged, exe)
}

/// Windows cannot overwrite a running binary but can rename it, so the running one moves aside first. A binary moved
/// aside by an earlier update is removed once no agent runs it.
#[cfg(windows)]
fn replace(staged: &Path, exe: &Path) -> std::io::Result<()> {
    let dir = exe.parent().expect("a binary sits in a directory");
    for old in std::fs::read_dir(dir)?.map_while(Result::ok) {
        if old.file_name().to_string_lossy().starts_with(".agent-old-") {
            let _ = std::fs::remove_file(old.path());
        }
    }
    let aside = dir.join(format!(".agent-old-{}.exe", std::process::id()));
    std::fs::rename(exe, &aside)?;
    std::fs::rename(staged, exe).map_err(|e| match std::fs::rename(&aside, exe) {
        Ok(()) => e,
        Err(_) => std::io::Error::new(e.kind(), format!("{e}; the previous binary is at {}", aside.display())),
    })
}

/// Reads GitHub's release pages, not its API, which allows 60 calls an hour per IP. None is a network failure; a
/// channel without a newer release answers the running version.
fn latest_version(releases: &str, include_prereleases: bool) -> Result<Option<String>, String> {
    let http: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(10))).build().into();
    if !include_prereleases {
        // Redirects to the page of the newest stable release, `<releases>/tag/v<version>`.
        return match http.head(format!("{releases}/latest")).call() {
            Ok(response) => Ok(Some(response.get_uri().path().rsplit_once("/tag/v").map_or(CURRENT, |(_, version)| version).to_owned())),
            Err(error) => failed_check(error),
        };
    }
    let feed = match http.get(format!("{releases}.atom")).call().and_then(|mut response| response.body_mut().read_to_string()) {
        Ok(feed) => feed,
        Err(error) => return failed_check(error),
    };
    // The feed also lists tags whose release is still building or failed to build.
    for version in newer_versions(&feed) {
        match http.head(format!("{releases}/download/v{version}/SHA256SUMS")).call() {
            Ok(_) => return Ok(Some(version.to_owned())),
            Err(ureq::Error::StatusCode(404)) => {}
            Err(error) => return failed_check(error),
        }
    }
    Ok(Some(CURRENT.to_owned()))
}

fn failed_check(error: ureq::Error) -> Result<Option<String>, String> {
    match error {
        ureq::Error::StatusCode(status) => Err(format!("Cannot check for updates: GitHub answered {status}.")),
        _ => Ok(None),
    }
}

/// The versions above the running one, newest first. An entry's id reads `tag:github.com,2008:Repository/<id>/v<version>`.
fn newer_versions(feed: &str) -> Vec<&str> {
    let ids = feed.split("<id>").skip(1).filter_map(|entry| entry.split_once("</id>"));
    let mut versions: Vec<&str> = ids.filter_map(|(id, _)| id.rsplit_once("/v")).map(|(_, version)| version).filter(|version| is_newer(version, CURRENT)).collect();
    versions.sort_by_key(|version| std::cmp::Reverse(precedence(version)));
    versions
}

fn download(version: &str, path: &Path, report: &dyn Fn(Progress)) -> Result<(), String> {
    let asset = format!("agent-{}-{}{}", std::env::consts::OS, std::env::consts::ARCH, std::env::consts::EXE_SUFFIX);
    let url = format!("{RELEASES}/download/v{version}/{asset}");
    let http: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(300))).build().into();
    // Created first, so an unwritable binary directory fails before a transfer of up to 100 MiB.
    let mut file = std::fs::File::create(path).map_err(|e| match e.kind() {
        std::io::ErrorKind::PermissionDenied => {
            let dir = path.parent().unwrap_or(path).display();
            format!("No write access to {dir}, where agent is installed. Reinstall it to a folder you own, or set auto_update to false.")
        }
        _ => format!("Cannot write {}: {e}", path.display()),
    })?;
    let mut response = http.get(&url).call().map_err(|e| format!("Cannot download {url}: {e}"))?;
    let total = response.body().content_length();
    let mut body = response.body_mut().with_config().limit(100 << 20).reader();
    let mut received = 0;
    let mut chunk = [0u8; 64 << 10];
    report(Progress::Downloading { version, received, total });
    loop {
        let read = std::io::Read::read(&mut body, &mut chunk).map_err(|e| format!("Cannot download {url}: {e}"))?;
        if read == 0 {
            break;
        }
        std::io::Write::write_all(&mut file, &chunk[..read]).map_err(|e| format!("Cannot write {}: {e}", path.display()))?;
        received += read as u64;
        report(Progress::Downloading { version, received, total });
    }
    drop(file);
    let sums_url = format!("{RELEASES}/download/v{version}/SHA256SUMS");
    let sums = http.get(&sums_url).call().and_then(|mut response| response.body_mut().with_config().limit(64 << 10).read_to_string()).map_err(|e| format!("Cannot download {sums_url}: {e}"))?;
    let bytes = std::fs::read(path).map_err(|e| format!("Cannot read {}: {e}", path.display()))?;
    check_sum(&sums, &asset, &bytes)?;
    process::make_executable(path).map_err(|e| format!("Cannot make {} executable: {e}", path.display()))
}

/// `sums` is the release's SHA256SUMS, one `<hex digest>  <name>` line per asset, as sha256sum prints.
fn check_sum(sums: &str, asset: &str, bytes: &[u8]) -> Result<(), String> {
    let line = |line: &str| {
        let mut parts = line.split_whitespace();
        let (digest, name) = (parts.next()?, parts.next()?);
        // sha256sum marks binary mode with a leading star.
        (name.strip_prefix('*').unwrap_or(name) == asset).then(|| digest.to_lowercase())
    };
    let published = sums.lines().find_map(line).ok_or(format!("SHA256SUMS of the release does not list {asset}."))?;
    let digest = ring::digest::digest(&ring::digest::SHA256, bytes);
    let actual: String = digest.as_ref().iter().map(|byte| format!("{byte:02x}")).collect();
    if published != actual {
        return Err(format!("The downloaded {asset} does not match its published SHA-256."));
    }
    Ok(())
}

/// A truncated or wrong download must never replace a working binary.
fn verify(path: &Path, version: &str) -> Result<(), String> {
    let output = process::output_within(process::command(path).arg("--version"), Duration::from_secs(10))
        .map_err(|e| format!("Cannot run the downloaded agent: {e}"))?
        .ok_or("The downloaded agent did not answer --version within 10 s.")?;
    let reported = String::from_utf8_lossy(&output.stdout);
    if reported.trim() != format!("agent {version}") {
        return Err(format!("The downloaded agent reports {:?}, expected {version}.", reported.trim()));
    }
    Ok(())
}

pub fn is_newer(latest: &str, current: &str) -> bool {
    match (precedence(latest), precedence(current)) {
        (Some(latest), Some(current)) => latest > current,
        _ => false,
    }
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum Identifier {
    Number(u64),
    Text(String),
}

/// Semver order: 0.3.0-beta.2 < 0.3.0-beta.10 < 0.3.0-rc.1 < 0.3.0.
fn precedence(version: &str) -> Option<(Vec<u64>, bool, Vec<Identifier>)> {
    // Build metadata (`+1`) does not take part in semver precedence.
    let version = version.split_once('+').map_or(version, |(version, _)| version);
    let (core, pre) = match version.split_once('-') {
        Some((core, pre)) => (core, Some(pre)),
        None => (version, None),
    };
    let core = core.split('.').map(|n| n.parse().ok()).collect::<Option<Vec<u64>>>()?;
    let identifiers = pre.into_iter().flat_map(|pre| pre.split('.')).map(|id| id.parse().map_or_else(|_| Identifier::Text(id.to_string()), Identifier::Number)).collect();
    Some((core, pre.is_none(), identifiers))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Answers each request with the status and the Location or body its path has in `pages`, 404 for the rest.
    fn serve(pages: &'static [(&str, u16, &str)]) -> String {
        use std::io::{BufRead, BufReader, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let releases = format!("http://{}/releases", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let head: Vec<String> = BufReader::new(&stream).lines().map(Result::unwrap).take_while(|line| !line.is_empty()).collect();
                let path = head[0].split(' ').nth(1).unwrap();
                let (_, status, text) = pages.iter().find(|page| page.0 == path).unwrap_or(&("", 404, ""));
                let (location, body) = if *status == 302 { (format!("Location: {text}\r\n"), "") } else { (String::new(), *text) };
                write!(stream, "HTTP/1.1 {status} Test\r\n{location}Content-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
            }
        });
        releases
    }

    #[test]
    fn the_latest_channel_follows_the_redirect_to_the_newest_stable_release() {
        let releases = serve(&[("/releases/latest", 302, "/releases/tag/v9.0.0"), ("/releases/tag/v9.0.0", 200, "")]);
        assert_eq!(latest_version(&releases, false), Ok(Some("9.0.0".into())));
        let without_releases = serve(&[("/releases/latest", 302, "/releases"), ("/releases", 200, "")]);
        assert_eq!(latest_version(&without_releases, false), Ok(Some(CURRENT.into())));
        let limited = serve(&[("/releases/latest", 429, "")]);
        assert_eq!(latest_version(&limited, false), Err("Cannot check for updates: GitHub answered 429.".into()));
    }

    #[test]
    fn the_pre_release_channel_skips_tags_without_a_published_build() {
        const FEED: &str = "<id>tag:github.com,2008:https://github.com/rokartur/agent/releases</id>
            <id>tag:github.com,2008:Repository/1/v9.0.0</id><id>tag:github.com,2008:Repository/1/v9.1.0-beta.2</id>
            <id>tag:github.com,2008:Repository/1/v9.1.0-beta.10</id><id>tag:github.com,2008:Repository/1/v9.1.0</id>";
        let releases = serve(&[("/releases.atom", 200, FEED), ("/releases/download/v9.1.0-beta.10/SHA256SUMS", 200, ""), ("/releases/download/v9.0.0/SHA256SUMS", 200, "")]);
        assert_eq!(latest_version(&releases, true), Ok(Some("9.1.0-beta.10".into())));
        let unpublished = serve(&[("/releases.atom", 200, FEED)]);
        assert_eq!(latest_version(&unpublished, true), Ok(Some(CURRENT.into())));
    }

    #[test]
    #[cfg(windows)]
    fn replace_puts_the_new_binary_in_place_and_clears_older_leftovers() {
        let dir = std::env::temp_dir().join(format!("agent-replace-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (exe, staged, leftover) = (dir.join("agent.exe"), dir.join(".agent-update-1.exe"), dir.join(".agent-old-1.exe"));
        std::fs::write(&exe, "old").unwrap();
        std::fs::write(&staged, "new").unwrap();
        std::fs::write(&leftover, "older").unwrap();

        replace(&staged, &exe).unwrap();

        let installed = std::fs::read_to_string(&exe).unwrap();
        let mut left: Vec<_> = std::fs::read_dir(&dir).unwrap().map(|entry| entry.unwrap().file_name().into_string().unwrap()).collect();
        left.sort();
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(installed, "new");
        let aside = format!(".agent-old-{}.exe", std::process::id());
        assert_eq!(left, [aside.as_str(), "agent.exe"]);
    }

    #[test]
    fn a_download_that_differs_from_the_published_sum_is_refused() {
        let hex = |bytes: &[u8]| ring::digest::digest(&ring::digest::SHA256, bytes).as_ref().iter().map(|byte| format!("{byte:02x}")).collect::<String>();
        let asset = "agent-linux-x86_64";
        let sums = format!("{}  agent-macos-aarch64\n{}  *{asset}\n", hex(b"mac"), hex(b"binary").to_uppercase());
        assert_eq!(check_sum(&sums, asset, b"binary"), Ok(()));
        assert_eq!(check_sum(&sums, asset, b"other"), Err("The downloaded agent-linux-x86_64 does not match its published SHA-256.".into()));
        let only_exe = format!("{}  {asset}.exe\n", hex(b"binary"));
        assert_eq!(check_sum(&only_exe, asset, b"binary"), Err("SHA256SUMS of the release does not list agent-linux-x86_64.".into()));
    }

    #[test]
    fn only_a_higher_release_counts_as_newer() {
        assert!(is_newer("0.2.0", "0.1.9"));
        assert!(is_newer("0.10.0", "0.9.0"));
        assert!(!is_newer("0.1.0", "0.1.0"));
        assert!(!is_newer("0.1.0", "0.2.0"));
        assert!(!is_newer("0.1.x", "0.1.0"));
    }

    #[test]
    fn pre_releases_sort_below_their_release() {
        assert!(is_newer("0.3.0-beta.1", "0.2.0"));
        assert!(is_newer("0.3.0-beta.10", "0.3.0-beta.2"));
        assert!(is_newer("0.3.0-rc.1", "0.3.0-beta.10"));
        assert!(is_newer("0.3.1+7", "0.3.0+9") && !is_newer("0.3.0+9", "0.3.0"));
        assert!(is_newer("0.3.0", "0.3.0-rc.1"));
        assert!(!is_newer("0.3.0-rc.1", "0.3.0"));
    }
}
