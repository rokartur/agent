use std::path::Path;
use std::time::Duration;

use serde_json::Value;

use crate::process;

pub const RELEASES: &str = "https://github.com/rokartur/agent/releases";
const RELEASES_API: &str = "https://api.github.com/repos/rokartur/agent/releases?per_page=20";
const CURRENT: &str = env!("CARGO_PKG_VERSION");
/// `latest` follows stable releases only, `pre-release` also takes pre-releases, `off` never checks.
pub const CHANNELS: [&str; 3] = ["latest", "pre-release", "off"];
/// GitHub allows 60 unauthenticated API calls an hour per IP, and every TUI start would spend one.
const CHECK_EVERY: Duration = Duration::from_secs(24 * 60 * 60);
/// The format of the saved sessions this release writes, and the newest it reads. Raise it with a change an older
/// release cannot read, such as a new entry type, which `Session::decode_history` there refuses: a downgrade to a
/// release that reads less is then blocked instead of leaving sessions nobody can open.
const STORE_FORMAT: u64 = 1;
/// Holds the newest format written to this home; without it the format is 1.
const STORE_MARK: &str = "store-format";
/// Above this, an update nobody sits at does not convert the sessions: it would outlast the window or connection that asked.
const LARGE_STORE: u64 = 32 << 30;
pub const USAGE: &str = "Usage: agent update [<version>|--channel latest|pre-release] [--allow-downgrade] [--yes|--unattended|--check].";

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

/// A debug build takes its releases from the server a test names. A release build knows only GitHub.
fn test_releases() -> Option<String> {
    if cfg!(debug_assertions) { std::env::var("AGENT_TEST_RELEASES").ok().filter(|url| !url.is_empty()) } else { None }
}

fn releases() -> String {
    test_releases().unwrap_or_else(|| RELEASES.into())
}

/// Whether sessions look for a newer release on their own.
pub fn checks_daily(channel: &str) -> bool {
    channel != "off"
}

/// Replaces the running binary with the newest release on `channel`, once a day. Returns the installed version.
pub fn install_latest(home: &Path, channel: &str) -> Result<Option<String>, String> {
    let stamp = home.join(".agents/update-check");
    if !checks_daily(channel) || !due(&stamp, channel) {
        return Ok(None);
    }
    let latest = latest_version(channel == "pre-release");
    // Ok(None) is an offline start, which checks again next start instead of next day.
    if !matches!(latest, Ok(None)) {
        mark_checked(&stamp, channel)?;
    }
    let Some(latest) = latest? else { return Ok(None) };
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
        None => latest_version(request.channel.as_deref().unwrap_or(channel) == "pre-release")?.ok_or("Cannot reach GitHub to check for updates.")?,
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

/// The stamp holds the channel last checked, so switching channels checks at once.
fn due(stamp: &Path, channel: &str) -> bool {
    let Ok(checked) = std::fs::read_to_string(stamp) else { return true };
    let age = std::fs::metadata(stamp).and_then(|meta| meta.modified()).ok().and_then(|modified| modified.elapsed().ok());
    checked != channel || age.is_none_or(|age| age >= CHECK_EVERY)
}

/// A fresh install that never logged in has no `~/.agents` yet.
fn mark_checked(stamp: &Path, channel: &str) -> Result<(), String> {
    let dir = stamp.parent().expect("the stamp sits in ~/.agents");
    std::fs::create_dir_all(dir).map_err(|e| format!("Cannot create {}: {e}", dir.display()))?;
    std::fs::write(stamp, channel).map_err(|e| format!("Cannot write {}: {e}", stamp.display()))
}

/// Offline start is normal, so a network failure means no update; an HTTP error such as a 403 rate limit is reported.
fn latest_version(include_prereleases: bool) -> Result<Option<String>, String> {
    match test_releases() {
        Some(server) => latest_version_from(&format!("{server}/index.json"), include_prereleases),
        None => latest_version_from(RELEASES_API, include_prereleases),
    }
}

fn latest_version_from(api: &str, include_prereleases: bool) -> Result<Option<String>, String> {
    let http: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(10))).build().into();
    let mut request = http.get(api);
    if let Some(token) = github_token() {
        request = request.header("Authorization", format!("Bearer {token}"));
    }
    let mut response = match request.call() {
        Ok(response) => response,
        Err(ureq::Error::StatusCode(status)) => return Err(format!("Cannot check for updates: GitHub answered {status}.")),
        Err(_) => return Ok(None),
    };
    let Ok(body) = response.body_mut().read_to_string() else { return Ok(None) };
    let Ok(releases) = serde_json::from_str::<Value>(&body) else { return Ok(None) };
    // A channel without releases yet counts as up to date.
    Ok(Some(newest(&releases, include_prereleases).unwrap_or(CURRENT).to_owned()))
}

/// GitHub allows a token 5000 API calls an hour instead of 60 per IP. Same order as `gh`: GH_TOKEN, GITHUB_TOKEN, its login.
fn github_token() -> Option<String> {
    if test_releases().is_some() {
        return None;
    }
    let from_env = ["GH_TOKEN", "GITHUB_TOKEN"].into_iter().find_map(|name| std::env::var(name).ok().filter(|token| !token.trim().is_empty()));
    from_env.or_else(|| {
        let output = process::output_within(process::command("gh").args(["auth", "token"]), Duration::from_secs(5)).ok()??;
        let token = String::from_utf8(output.stdout).ok()?.trim().to_owned();
        (output.status.success() && !token.is_empty()).then_some(token)
    })
}

/// A token with access to the repo also lists drafts, whose assets cannot be downloaded.
fn newest(releases: &Value, include_prereleases: bool) -> Option<&str> {
    releases
        .as_array()?
        .iter()
        .filter(|release| release["draft"] != true)
        .filter(|release| include_prereleases || release["prerelease"] == false)
        .filter_map(|release| release["tag_name"].as_str()?.strip_prefix('v'))
        .max_by_key(|version| precedence(version))
}

fn download(version: &str, path: &Path, report: &dyn Fn(Progress)) -> Result<(), String> {
    let asset = format!("agent-{}-{}{}", std::env::consts::OS, std::env::consts::ARCH, std::env::consts::EXE_SUFFIX);
    let releases = releases();
    let url = format!("{releases}/download/v{version}/{asset}");
    let http: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(300))).build().into();
    // Created first, so an unwritable binary directory fails before a transfer of up to 100 MiB.
    let mut file = std::fs::File::create(path).map_err(|e| match e.kind() {
        std::io::ErrorKind::PermissionDenied => {
            let dir = path.parent().unwrap_or(path).display();
            format!("No write access to {dir}, where agent is installed. Reinstall it to a folder you own, or set update_channel to off.")
        }
        _ => format!("Cannot write {}: {e}", path.display()),
    })?;
    let mut response = http.get(&url).call().map_err(|e| match e {
        ureq::Error::StatusCode(404) => format!("There is no release v{version} with {asset}: {url}"),
        e => format!("Cannot download {url}: {e}"),
    })?;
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

    #[test]
    #[cfg(unix)]
    fn release_checks_pick_the_first_available_credential_and_never_select_a_draft() {
        use std::fs;
        use std::io::{BufRead, BufReader, Write};
        use std::net::TcpListener;
        use std::os::unix::fs::PermissionsExt;

        // Each case runs in a separate process with an empty environment and only a fixture gh
        // on PATH. The listener and its URL never leave that process.
        if let Ok(expected) = std::env::var("AGENT_TEST_RELEASE_HEADER") {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let url = format!("http://{}/releases", listener.local_addr().unwrap());
            let status = std::env::var("TEST_HTTP_STATUS").unwrap();
            let code = status.clone();
            let server = std::thread::spawn(move || {
                let mut stream = listener.accept().unwrap().0;
                stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
                let mut headers = BufReader::new(&stream).lines().map(Result::unwrap).take_while(|line| !line.is_empty());
                assert_eq!(headers.next().unwrap(), "GET /releases HTTP/1.1");
                let auth = headers
                    .filter_map(|line| {
                        let (key, value) = line.split_once(':')?;
                        key.eq_ignore_ascii_case("authorization").then(|| value.trim().to_owned())
                    })
                    .collect::<Vec<_>>();
                let body = if code == "200" { r#"[{"tag_name":"v9.0.0","draft":true,"prerelease":false},{"tag_name":"v0.1.1","draft":false,"prerelease":false}]"# } else { "private server detail" };
                write!(stream, "HTTP/1.1 {code} Test\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
                auth
            });
            let checked = latest_version_from(&url, false);
            if status == "200" {
                assert_eq!(checked, Ok(Some("0.1.1".into())));
            } else {
                assert_eq!(checked, Err(format!("Cannot check for updates: GitHub answered {status}.")));
            }
            let headers = server.join().unwrap();
            assert_eq!(headers, if expected.is_empty() { Vec::new() } else { vec![format!("Bearer {expected}")] });
            return;
        }

        let home = std::env::temp_dir().join(format!("agent-release-fixture-{}-{}", std::process::id(), process::now_ms()));
        process::private_dir(&home).unwrap();
        let settings = home.join(".agents/settings.json");
        fs::create_dir(settings.parent().unwrap()).unwrap();
        let old = r#"{"trusted_projects":["/already-trusted"],"other":"preserve"}"#;
        fs::write(&settings, old).unwrap();
        let helper = home.join("gh");
        for (first, second, output, expected, status) in [
            ("fixture-a", "fixture-b", Some("fixture-c"), "fixture-a", "200"),
            ("  ", "fixture-b", Some("fixture-c"), "fixture-b", "200"),
            ("", "  ", Some("  fixture-c  "), "fixture-c", "200"),
            ("", "", Some(" "), "", "200"),
            ("", "", Some("failed-helper-output"), "", "200"),
            ("", "", None, "", "200"),
            ("fixture-invalid", "", None, "fixture-invalid", "401"),
            ("", "", None, "", "403"),
        ] {
            if let Some(output) = output {
                let exit = u8::from(output == "failed-helper-output");
                let script = format!("#!/bin/sh\n[ \"$*\" = \"auth token\" ] || exit 1\n: > invoked\nprintf '%s\\n' '{output}'\nexit {exit}\n");
                fs::write(&helper, script).unwrap();
                fs::set_permissions(&helper, fs::Permissions::from_mode(0o700)).unwrap();
            } else if helper.exists() {
                fs::remove_file(&helper).unwrap();
            }
            let mut probe = process::command(std::env::current_exe().unwrap());
            probe
                .current_dir(&home)
                .args(["--exact", "update::tests::release_checks_pick_the_first_available_credential_and_never_select_a_draft"])
                .env_clear()
                .env("HOME", &home)
                .env("PATH", &home)
                .env("AGENT_TEST_RELEASE_HEADER", expected)
                .env("TEST_HTTP_STATUS", status);
            if output.is_some() || !first.is_empty() || !second.is_empty() {
                probe.env("GH_TOKEN", first).env("GITHUB_TOKEN", second);
            }
            let result = process::output_within(&mut probe, Duration::from_secs(20)).unwrap().expect("timely check");
            let printed = String::from_utf8_lossy(&result.stdout);
            assert!(result.status.success() && printed.contains("1 passed"), "{result:?}");
            assert_eq!(fs::remove_file(home.join("invoked")).is_ok(), output.is_some() && first.trim().is_empty() && second.trim().is_empty());
            assert_eq!(fs::read_to_string(&settings).unwrap(), old);
        }
        fs::remove_dir_all(&home).unwrap();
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
    fn a_start_checks_at_most_once_a_day_per_channel() {
        let home = std::env::temp_dir().join(format!("agent-update-check-{}", std::process::id()));
        let stamp = home.join(".agents/update-check");
        assert!(due(&stamp, "latest"));
        mark_checked(&stamp, "latest").unwrap();
        assert!(!due(&stamp, "latest"));
        assert!(due(&stamp, "pre-release"));
        let file = std::fs::File::options().write(true).open(&stamp).unwrap();
        file.set_modified(std::time::SystemTime::now() - CHECK_EVERY).unwrap();
        assert!(due(&stamp, "latest"));
        std::fs::remove_dir_all(&home).unwrap();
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

    /// A reader takes an empty mark for a broken one, so it must never see the file between truncate and write.
    #[cfg(unix)]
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

    #[test]
    fn channel_picks_the_newest_release_it_follows() {
        let releases = serde_json::json!([
            {"tag_name": "v0.4.0", "prerelease": false, "draft": true},
            {"tag_name": "v0.3.0-beta.1", "prerelease": true},
            {"tag_name": "v0.2.1", "prerelease": false},
            {"tag_name": "v0.2.0", "prerelease": false},
        ]);
        assert_eq!(newest(&releases, false), Some("0.2.1"));
        assert_eq!(newest(&releases, true), Some("0.3.0-beta.1"));
    }
}
