use std::path::Path;
use std::time::Duration;

use serde_json::Value;

use crate::process;

/// Where people read about a release. Nothing is fetched from here: GitHub limits what one address may ask.
pub const RELEASES: &str = "https://github.com/rokartur/agent/releases";
/// GitHub's releases under the same paths, from the cache of `site/nginx.conf`.
const DOWNLOADS: &str = "https://agent.rokartur.com/releases";
const CURRENT: &str = env!("CARGO_PKG_VERSION");
/// `latest` follows stable releases only, `pre-release` also takes pre-releases, `off` never checks.
pub const CHANNELS: [&str; 3] = ["latest", "pre-release", "off"];
/// The format of the saved sessions this release writes, and the newest it reads. Raise it with a change an older
/// release cannot read, such as a new entry type, which `Session::decode_history` there refuses: a downgrade to a
/// release that reads less is then blocked instead of leaving sessions nobody can open.
const STORE_FORMAT: u64 = 1;
/// Holds the newest format written to this home; without it the format is 1.
const STORE_MARK: &str = "store-format";
/// Above this, an update nobody sits at does not convert the sessions: it would outlast the window or connection that asked.
const LARGE_STORE: u64 = 32 << 30;
pub const USAGE: &str = "Usage: agent update [<version>|--channel latest|pre-release] [--allow-downgrade] [--yes|--unattended|--check].";

/// The channel of a home that names none. A beta or rc looks for the next one, or it would stay as it is until its release.
pub fn default_channel(version: &str) -> &'static str {
    if version.contains('-') { "pre-release" } else { "latest" }
}

/// What an update is doing right now; `agent update` draws it, the start-up check passes `&|_| ()`.
pub enum Progress<'a> {
    Checking,
    Downloading { version: &'a str, received: u64, total: Option<u64> },
    Verifying,
    Installing,
}

/// The arguments of `agent update`.
#[derive(Debug, Default, PartialEq)]
pub struct Request {
    /// An exact version instead of the newest on a channel.
    pub version: Option<String>,
    /// For this update only; `update_channel` stays as it is.
    pub channel: Option<String>,
    pub allow_downgrade: bool,
    /// Restart the listener without asking.
    pub yes: bool,
    /// `--yes` for a caller with no terminal, as ADE is here and over ssh: a store too large to convert meanwhile is
    /// refused before anything changes.
    pub unattended: bool,
    /// Say whether there is a newer release and install nothing.
    pub check: bool,
}

impl Request {
    pub fn parse(args: &[String]) -> Result<Request, String> {
        let mut request = Request::default();
        let mut args = args.iter();
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--allow-downgrade" => request.allow_downgrade = true,
                "--yes" | "-y" => request.yes = true,
                "--check" => request.check = true,
                "--unattended" => (request.yes, request.unattended) = (true, true),
                "--channel" if request.channel.is_none() => match args.next().map(String::as_str) {
                    Some(channel @ ("latest" | "pre-release")) => request.channel = Some(channel.into()),
                    _ => return Err("--channel takes one of: latest, pre-release.".into()),
                },
                flag if flag.starts_with('-') => return Err(USAGE.into()),
                version if request.version.is_none() => {
                    // It goes into a URL and a comparison, so a range, a tag or a word is refused here.
                    let exact = version.strip_prefix('v').unwrap_or(version);
                    if !is_exact(exact) {
                        return Err(format!("'{version}' is not an exact agent version, such as {CURRENT}."));
                    }
                    request.version = Some(exact.into());
                }
                _ => return Err(USAGE.into()),
            }
        }
        let changes = request.version.is_some() || request.allow_downgrade || request.yes;
        if (request.version.is_some() && request.channel.is_some()) || (request.check && changes) { Err(USAGE.into()) } else { Ok(request) }
    }
}

fn is_exact(version: &str) -> bool {
    let (core, pre) = version.split_once('-').map_or((version, None), |(core, pre)| (core, Some(pre)));
    let number = |part: &str| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit());
    let identifier = |part: &str| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-');
    core.split('.').count() == 3 && core.split('.').all(number) && pre.is_none_or(|pre| pre.split('.').all(identifier)) && precedence(version).is_some()
}

/// Only CI release builds update themselves, so a local `cargo build` never gets replaced.
pub fn enabled() -> bool {
    option_env!("AGENT_RELEASE").is_some() || test_releases().is_some()
}

/// A debug build takes its releases from the server a test names. A release build knows only the site.
fn test_releases() -> Option<String> {
    if cfg!(debug_assertions) { std::env::var("AGENT_TEST_RELEASES").ok().filter(|url| !url.is_empty()) } else { None }
}

fn releases() -> String {
    test_releases().unwrap_or_else(|| DOWNLOADS.into())
}

/// Whether a start looks for a newer release on `channel`.
pub fn follows(channel: &str) -> bool {
    channel != "off"
}

/// Replaces the running binary with the newest release on `channel`. Returns the installed version.
pub fn install_latest(channel: &str) -> Result<Option<String>, String> {
    if !follows(channel) {
        return Ok(None);
    }
    // The next start checks again, so a failed check stays quiet here; `agent update` reports it.
    let Ok(Some(latest)) = latest_version(&releases(), channel == "pre-release") else { return Ok(None) };
    if !is_newer(&latest, CURRENT) {
        return Ok(None);
    }
    switch_to(&latest, &|_| (), &|_| Ok(()))?;
    Ok(Some(latest))
}

/// The TUI's `/reload`: checks now, whatever the last check, and reports an offline start as an error.
pub fn install_now(channel: &str, report: &dyn Fn(Progress)) -> Result<Option<String>, String> {
    let Some(version) = resolve(&Request::default(), channel, report)? else { return Ok(None) };
    switch_to(&version, report, &|_| Ok(()))?;
    Ok(Some(version))
}

/// The version `agent update` installs, or None when that one runs already. `channel` is the user's own setting.
/// Only `--allow-downgrade` gives a version older than this one.
pub fn resolve(request: &Request, channel: &str, report: &dyn Fn(Progress)) -> Result<Option<String>, String> {
    report(Progress::Checking);
    let version = match &request.version {
        Some(version) => version.clone(),
        None => latest_version(&releases(), request.channel.as_deref().unwrap_or(channel) == "pre-release")?.ok_or("Cannot reach agent.rokartur.com to check for updates.")?,
    };
    if is_newer(&version, CURRENT) || (request.allow_downgrade && is_newer(CURRENT, &version)) {
        return Ok(Some(version));
    }
    // The newest release of the user's own channel being older is what "up to date" means; a named one was asked for.
    if is_newer(CURRENT, &version) && (request.version.is_some() || request.channel.is_some()) {
        return Err(format!("agent v{version} is older than the installed v{CURRENT}. Pass --allow-downgrade to install it anyway."));
    }
    Ok(None)
}

/// Downloads and checks `version`, then puts it in place of this binary, unless the sessions saved in `home` keep it
/// from running here. A refusal changes nothing.
pub fn install(home: &Path, version: &str, unattended: bool, report: &dyn Fn(Progress)) -> Result<(), String> {
    switch_to(version, report, &|staged| check_store(home, staged, version, unattended))
}

/// `agent update --check-store`: what `store_reads` asks a downloaded release. A release from before it answers any
/// argument of `update` with an error.
pub fn print_store_format() {
    println!("store-format {STORE_FORMAT}");
}

/// The format of the sessions `agents`, a `~/.agents`, holds.
fn store_format(agents: &Path) -> Result<u64, String> {
    let mark = agents.join(STORE_MARK);
    match std::fs::read_to_string(&mark) {
        Ok(text) => text.trim().parse().map_err(|_| {
            format!("Cannot tell the format of the saved sessions: {} holds {:?}. If no agent newer than v{CURRENT} saved sessions here, delete that file and try again.", mark.display(), text.trim())
        }),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(1),
        Err(error) => Err(format!("Cannot read {}: {error}", mark.display())),
    }
}

/// Called before a session is written, so no older release is installed over sessions it cannot read.
pub fn mark_store(agents: &Path) -> Result<(), String> {
    mark_store_as(agents, STORE_FORMAT)
}

fn mark_store_as(agents: &Path, format: u64) -> Result<(), String> {
    if store_format(agents)? >= format {
        return Ok(());
    }
    let mark = agents.join(STORE_MARK);
    // Renamed into place: a session that starts at the same moment never reads a half-written mark.
    let temporary = agents.join(format!("{STORE_MARK}.{}.tmp", crate::api::oauth::random_hex(4)));
    let written = std::fs::write(&temporary, format.to_string()).and_then(|()| std::fs::rename(&temporary, &mark));
    written.or_else(|e| {
        let _ = std::fs::remove_file(&temporary);
        // Another session may have marked it meanwhile.
        if store_format(agents).is_ok_and(|marked| marked >= format) { Ok(()) } else { Err(format!("Cannot write {}: {e}", mark.display())) }
    })
}

/// The newest format the binary at `staged` reads, or None for a release from before the question.
fn store_reads(staged: &Path) -> Result<Option<u64>, String> {
    let output = process::output_within(process::command(staged).args(["update", "--check-store"]), Duration::from_secs(10))
        .map_err(|e| format!("Cannot run the downloaded agent: {e}"))?
        .ok_or("The downloaded agent did not say within 10 s which saved sessions it reads.")?;
    let answer = String::from_utf8_lossy(&output.stdout);
    Ok(output.status.success().then(|| answer.trim().strip_prefix("store-format ")?.parse().ok()).flatten())
}

fn check_store(home: &Path, staged: &Path, version: &str, unattended: bool) -> Result<(), String> {
    let agents = home.join(".agents");
    let format = store_format(&agents)?;
    if is_newer(CURRENT, version) {
        return match store_reads(staged)? {
            Some(reads) if reads >= format => Ok(()),
            Some(reads) => Err(format!("agent v{version} reads saved sessions up to format {reads}, and the ones here are format {format}. Nothing was changed.")),
            None => Err(format!("agent v{version} is from before releases checked saved sessions, so nothing shows that it reads the ones here. Nothing was changed.")),
        };
    }
    let size = store_size(&agents);
    if !unattended || size <= LARGE_STORE || store_reads(staged)? == Some(format) {
        return Ok(());
    }
    Err(format!(
        "The saved sessions here take {} GiB, and agent v{version} converts them, which takes too long for an update nobody watches. Nothing was stopped or changed. On the computer that holds them, close the sessions, then run in a terminal: agent update {version} --yes",
        size >> 30
    ))
}

fn store_size(agents: &Path) -> u64 {
    let entries = std::fs::read_dir(agents.join("sessions")).into_iter().flatten().map_while(Result::ok);
    entries.filter_map(|entry| entry.metadata().ok()).filter(std::fs::Metadata::is_file).map(|meta| meta.len()).sum()
}

/// `check` sees the downloaded binary before it takes this one's place.
fn switch_to(version: &str, report: &dyn Fn(Progress), check: &dyn Fn(&Path) -> Result<(), String>) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| format!("Cannot find the agent binary: {e}"))?;
    let staged = exe.with_file_name(format!(".agent-update-{}{}", std::process::id(), std::env::consts::EXE_SUFFIX));
    let result = download(version, &staged, report)
        .and_then(|()| {
            report(Progress::Verifying);
            verify(&staged, version)
        })
        .and_then(|()| check(&staged))
        .and_then(|()| {
            report(Progress::Installing);
            replace(&staged, &exe).map_err(|e| format!("Cannot replace {}: {e}", exe.display()))
        });
    if result.is_err() {
        let _ = std::fs::remove_file(&staged);
    }
    result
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

/// None is a network failure; a channel without a newer release answers the running version.
fn latest_version(releases: &str, include_prereleases: bool) -> Result<Option<String>, String> {
    let http: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(10))).max_redirects(0).build().into();
    if !include_prereleases {
        // Redirects to GitHub's page of the newest stable release, `<releases>/tag/v<version>`: read, not followed.
        let response = match http.head(format!("{releases}/latest")).call() {
            Ok(response) => response,
            Err(error) => return failed_check(error),
        };
        let page = response.headers().get("location").and_then(|page| page.to_str().ok()).ok_or(format!("Cannot check for updates: {releases}/latest names no release."))?;
        return Ok(Some(page.rsplit_once("/tag/v").map_or(CURRENT, |(_, version)| version).to_owned()));
    }
    // Every tag, not GitHub's feed of the last 10 releases: a week of stable patches would push a beta out of that one.
    let tags = match http.get(format!("{releases}/tags.json")).call().and_then(|mut response| response.body_mut().read_to_string()) {
        Ok(tags) => tags,
        Err(error) => return failed_check(error),
    };
    let tags: Value = serde_json::from_str(&tags).map_err(|_| format!("Cannot check for updates: {releases}/tags.json is not JSON."))?;
    // A tag's release can be still building, or have failed to build.
    for version in newer_versions(&tags) {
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
        ureq::Error::StatusCode(status) => Err(format!("Cannot check for updates: agent.rokartur.com answered {status}.")),
        _ => Ok(None),
    }
}

/// The versions above the running one, newest first. `tags` is GitHub's list of git refs.
fn newer_versions(tags: &Value) -> Vec<&str> {
    let versions = tags.as_array().into_iter().flatten().filter_map(|tag| tag["ref"].as_str()?.strip_prefix("refs/tags/v"));
    let mut versions: Vec<&str> = versions.filter(|version| is_newer(version, CURRENT)).collect();
    versions.sort_by_key(|version| std::cmp::Reverse(precedence(version)));
    versions
}

fn download(version: &str, path: &Path, report: &dyn Fn(Progress)) -> Result<(), String> {
    let asset = format!("agent-{}-{}{}", std::env::consts::OS, std::env::consts::ARCH, std::env::consts::EXE_SUFFIX);
    let releases = releases();
    let url = format!("{releases}/download/v{version}/{asset}");
    let http: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(300))).build().into();
    // Created first, so an unwritable binary directory fails before a transfer of up to 200 MiB.
    let mut file = std::fs::File::create(path).map_err(|e| match e.kind() {
        std::io::ErrorKind::PermissionDenied => {
            let dir = path.parent().unwrap_or(path).display();
            format!("No write access to {dir}, where agent is installed. Reinstall it to a folder you own, or set auto_update to false.")
        }
        _ => format!("Cannot write {}: {e}", path.display()),
    })?;
    let mut response = http.get(&url).call().map_err(|e| match e {
        ureq::Error::StatusCode(404) => format!("There is no release v{version} with {asset}: {url}"),
        e => format!("Cannot download {url}: {e}"),
    })?;
    let total = response.body().content_length();
    let mut body = response.body_mut().with_config().limit(200 << 20).reader();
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
    let sums_url = format!("{releases}/download/v{version}/SHA256SUMS");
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
    fn the_latest_channel_reads_the_newest_stable_release_from_the_redirect() {
        let releases = serve(&[("/releases/latest", 302, "/releases/tag/v9.0.0")]);
        assert_eq!(latest_version(&releases, false), Ok(Some("9.0.0".into())));
        let without_releases = serve(&[("/releases/latest", 302, "/releases")]);
        assert_eq!(latest_version(&without_releases, false), Ok(Some(CURRENT.into())));
        let the_app = serve(&[("/releases/latest", 302, "/releases/tag/ade-v9.0.0")]);
        assert_eq!(latest_version(&the_app, false), Ok(Some(CURRENT.into())));
        let limited = serve(&[("/releases/latest", 429, "")]);
        assert_eq!(latest_version(&limited, false), Err("Cannot check for updates: agent.rokartur.com answered 429.".into()));
        let a_page = serve(&[("/releases/latest", 200, "<!doctype html>")]);
        assert_eq!(latest_version(&a_page, false), Err(format!("Cannot check for updates: {a_page}/latest names no release.")));
    }

    #[test]
    fn the_pre_release_channel_skips_tags_without_a_published_build() {
        const TAGS: &str = r#"[{"ref": "refs/tags/ade-v9.2.0"}, {"ref": "refs/tags/v9.0.0"}, {"ref": "refs/tags/v9.1.0-beta.10"}, {"ref": "refs/tags/v9.1.0-beta.2"}, {"ref": "refs/tags/v9.1.0"}]"#;
        let releases = serve(&[("/releases/tags.json", 200, TAGS), ("/releases/download/v9.1.0-beta.10/SHA256SUMS", 200, ""), ("/releases/download/v9.0.0/SHA256SUMS", 200, "")]);
        assert_eq!(latest_version(&releases, true), Ok(Some("9.1.0-beta.10".into())));
        let unpublished = serve(&[("/releases/tags.json", 200, TAGS)]);
        assert_eq!(latest_version(&unpublished, true), Ok(Some(CURRENT.into())));
        let a_page = serve(&[("/releases/tags.json", 200, "<!doctype html>")]);
        assert_eq!(latest_version(&a_page, true), Err(format!("Cannot check for updates: {a_page}/tags.json is not JSON.")));
    }

    #[test]
    fn a_beta_or_rc_follows_pre_releases_until_the_user_picks_a_channel() {
        assert_eq!(["0.2.0-beta.1", "0.2.0-rc.1", "0.2.0"].map(default_channel), ["pre-release", "pre-release", "latest"]);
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

    #[test]
    fn the_arguments_name_one_exact_version_or_one_channel() {
        let parse = |line: &str| Request::parse(&line.split_whitespace().map(String::from).collect::<Vec<_>>());
        assert_eq!(parse(""), Ok(Request::default()));
        assert_eq!(parse("v0.2.0-beta.1 --allow-downgrade -y"), Ok(Request { version: Some("0.2.0-beta.1".into()), allow_downgrade: true, yes: true, ..Request::default() }));
        assert_eq!(parse("--channel pre-release --unattended"), Ok(Request { channel: Some("pre-release".into()), yes: true, unattended: true, ..Request::default() }));
        for word in ["latest", "0.2", "0.2.0.1", "0.2.x", "^0.2.0", "0.2.0-", "0.2.0+7", "../0.2.0", "0.2.0/../../x"] {
            assert_eq!(parse(word), Err(format!("'{word}' is not an exact agent version, such as {CURRENT}.")));
        }
        for channel in ["--channel", "--channel off", "--channel nightly"] {
            assert_eq!(parse(channel), Err("--channel takes one of: latest, pre-release.".into()));
        }
        for wrong in ["0.2.0 0.3.0", "0.2.0 --channel latest", "--channel latest --channel latest", "--check --yes", "0.2.0 --check", "--force"] {
            assert_eq!(parse(wrong), Err(USAGE.into()));
        }
    }

    #[test]
    fn the_store_mark_only_rises_and_an_unreadable_one_is_an_error() {
        let agents = std::env::temp_dir().join(format!("agent-store-mark-{}", std::process::id()));
        std::fs::create_dir_all(&agents).unwrap();
        mark_store_as(&agents, 1).unwrap();
        assert!(!agents.join(STORE_MARK).exists(), "a home without the mark is format 1 already");
        mark_store_as(&agents, 3).unwrap();
        mark_store_as(&agents, 2).unwrap();
        assert_eq!(store_format(&agents), Ok(3));
        std::fs::write(agents.join(STORE_MARK), "three").unwrap();
        let (read, marked) = (store_format(&agents), mark_store_as(&agents, 4));
        std::fs::remove_dir_all(&agents).unwrap();
        assert!(read.is_err_and(|error| error.contains("holds \"three\"") && error.contains("delete that file")) && marked.is_err());
    }

    #[test]
    fn a_session_starting_beside_another_never_reads_a_half_written_mark() {
        let agents = std::env::temp_dir().join(format!("agent-store-race-{}", std::process::id()));
        std::fs::create_dir_all(&agents).unwrap();
        let read: Vec<_> = std::thread::scope(|scope| {
            let writer = scope.spawn(|| (2..500).for_each(|format| mark_store_as(&agents, format).unwrap()));
            let mut read = Vec::new();
            while !writer.is_finished() {
                read.push(store_format(&agents));
            }
            read
        });
        let left: Vec<_> = std::fs::read_dir(&agents).unwrap().map(|entry| entry.unwrap().file_name()).collect();
        std::fs::remove_dir_all(&agents).unwrap();
        assert_eq!(read.into_iter().find(Result::is_err), None);
        assert_eq!(left, [STORE_MARK]);
    }
}
