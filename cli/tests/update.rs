//! `agent update` at the process boundary, between real binaries: a copy of this build is the installed agent, and the
//! releases are copies whose version bytes were changed, on a loopback server only a debug build takes releases from.
//! Each copy answers `--version` and `update --check-store` with this build's own code.
#![cfg(debug_assertions)]
// The test plays the shell; no TUI shares its terminal, which is what process::command guards.
#![allow(clippy::disallowed_methods)]

use std::collections::BTreeMap;
use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};

const CURRENT: &str = env!("CARGO_PKG_VERSION");
const EXE: &str = std::env::consts::EXE_SUFFIX;

/// This version with another first or second number of the same length, so the bytes fit in place.
fn version(newer: bool) -> String {
    let mut parts: Vec<String> = CURRENT.split('.').map(String::from).collect();
    if newer {
        parts[0] = "9".repeat(parts[0].len());
    } else {
        let part = parts.iter_mut().find(|part| **part != "0").expect("a version above 0.0.0");
        *part = "0".repeat(part.len());
    }
    parts.join(".")
}

fn replace_bytes(bytes: &mut [u8], from: &str, to: &str) {
    assert_eq!(from.len(), to.len());
    let mut at = 0;
    let mut found = false;
    while let Some(next) = bytes[at..].windows(from.len()).position(|window| window == from.as_bytes()) {
        at += next;
        bytes[at..at + to.len()].copy_from_slice(to.as_bytes());
        at += to.len();
        found = true;
    }
    assert!(found, "{from} is in the binary");
}

/// This build as `version`; `predates` makes it a release that does not know `--check-store`.
fn release(version: &str, predates: bool) -> Vec<u8> {
    let mut bytes = fs::read(env!("CARGO_BIN_EXE_agent")).unwrap();
    replace_bytes(&mut bytes, CURRENT, version);
    if predates {
        replace_bytes(&mut bytes, "--check-store", "--check-nosuc");
    }
    if cfg!(target_os = "macos") {
        // The change broke the ad-hoc signature, and macOS kills a binary whose signature is broken.
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!("agent-update-sign-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        fs::write(&path, &bytes).unwrap();
        let signed = Command::new("codesign").args(["--force", "--sign", "-"]).arg(&path).output().unwrap();
        assert!(signed.status.success(), "{}", String::from_utf8_lossy(&signed.stderr));
        bytes = fs::read(&path).unwrap();
        fs::remove_file(&path).unwrap();
    }
    bytes
}

fn asset() -> String {
    format!("agent-{}-{}{EXE}", std::env::consts::OS, std::env::consts::ARCH)
}

struct Scratch {
    root: PathBuf,
    server: String,
}

impl Scratch {
    /// A home, an installed copy of this build and a server with `releases`: version, whether it is a pre-release, bytes.
    fn new(name: &str, releases: &[(String, bool, Vec<u8>)]) -> Scratch {
        let root = std::env::temp_dir().join(format!("agent-update-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("home/.agents/sessions")).unwrap();
        fs::create_dir_all(root.join("bin")).unwrap();
        fs::copy(env!("CARGO_BIN_EXE_agent"), root.join("bin").join(format!("agent{EXE}"))).unwrap();
        let mut files = BTreeMap::new();
        // The site's list names every tag, and the newest stable release has a page of its own.
        let tags: Vec<String> = releases.iter().map(|(version, ..)| format!(r#"{{"ref": "refs/tags/v{version}"}}"#)).collect();
        files.insert("/releases/tags.json".to_string(), format!("[{}]", tags.join(",")).into_bytes());
        // Named, because a build that is a pre-release itself would follow pre-releases.
        fs::write(root.join("home/.agents/settings.json"), r#"{"update_channel": "latest"}"#).unwrap();
        files.insert("/releases".to_string(), Vec::new());
        let stable = releases.iter().find(|(_, pre, _)| !pre).map(|(version, ..)| format!("/releases/tag/v{version}"));
        files.extend(stable.iter().map(|page| (page.clone(), Vec::new())));
        for (version, _, bytes) in releases {
            let digest: String = ring::digest::digest(&ring::digest::SHA256, bytes).as_ref().iter().map(|byte| format!("{byte:02x}")).collect();
            files.insert(format!("/releases/download/v{version}/{}", asset()), bytes.clone());
            files.insert(format!("/releases/download/v{version}/SHA256SUMS"), format!("{digest}  {}\n", asset()).into_bytes());
        }
        Scratch { root, server: serve(files, stable.unwrap_or_else(|| "/releases".into())) }
    }

    fn agents(&self) -> PathBuf {
        self.root.join("home/.agents")
    }

    fn exe(&self) -> PathBuf {
        self.root.join("bin").join(format!("agent{EXE}"))
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new(self.exe());
        command.args(args).env("HOME", self.root.join("home")).env("USERPROFILE", self.root.join("home")).env("AGENT_TEST_RELEASES", &self.server);
        command.env_remove("XDG_CONFIG_HOME").stdin(Stdio::null());
        command
    }

    /// The exit code, and stdout and stderr as one text.
    fn update(&self, args: &[&str]) -> (Option<i32>, String) {
        let all: Vec<&str> = std::iter::once("update").chain(args.iter().copied()).collect();
        text(&self.command(&all).output().unwrap())
    }

    fn installed(&self) -> String {
        let (code, version) = text(&self.command(&["--version"]).output().unwrap());
        assert_eq!(code, Some(0), "{version}");
        version.trim().strip_prefix("agent ").unwrap().to_string()
    }

    /// The names beside the installed binary: a refusal leaves nothing staged.
    fn beside(&self) -> Vec<String> {
        fs::read_dir(self.root.join("bin")).unwrap().map(|entry| entry.unwrap().file_name().into_string().unwrap()).filter(|name| !name.starts_with(".agent-old-")).collect()
    }

    fn refused(&self, args: &[&str], because: &str) {
        let before = fs::read(self.exe()).unwrap();
        let (code, output) = self.update(args);
        assert_eq!(code, Some(1), "{output}");
        assert!(output.contains(because), "{output}");
        assert!(fs::read(self.exe()).unwrap() == before, "the installed binary stays as it was");
        assert_eq!(self.beside(), [format!("agent{EXE}")]);
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn text(output: &Output) -> (Option<i32>, String) {
    (output.status.code(), format!("{}{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr)))
}

/// Serves `files` and sends `/releases/latest` on to `latest`.
fn serve(files: BTreeMap<String, Vec<u8>>, latest: String) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/releases", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { return };
            let mut request = Vec::new();
            let mut byte = [0];
            while !request.ends_with(b"\r\n\r\n") && stream.read(&mut byte).is_ok_and(|read| read == 1) {
                request.push(byte[0]);
            }
            let request = String::from_utf8_lossy(&request).to_string();
            let mut words = request.split_whitespace();
            let (method, path) = (words.next().unwrap_or_default(), words.next().unwrap_or_default());
            if path == "/releases/latest" {
                let _ = write!(stream, "HTTP/1.1 302 Found\r\nLocation: {latest}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                continue;
            }
            let (status, body): (&str, &[u8]) = match files.get(path) {
                Some(body) => ("200 OK", body),
                None => ("404 Not Found", b""),
            };
            let _ = write!(stream, "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
            if method != "HEAD" {
                let _ = stream.write_all(body);
            }
        }
    });
    url
}

/// A file of `size` bytes that takes no disk space.
fn sparse(path: &Path, size: u64) {
    let file = fs::File::create(path).unwrap();
    #[cfg(windows)]
    {
        drop(file);
        assert!(Command::new("fsutil").args(["sparse", "setflag"]).arg(path).status().unwrap().success());
        fs::File::options().write(true).open(path).unwrap().set_len(size).unwrap();
    }
    #[cfg(not(windows))]
    file.set_len(size).unwrap();
}

#[test]
fn a_named_version_or_channel_is_installed_and_an_older_one_only_with_the_flag() {
    let (newer, older) = (version(true), version(false));
    let scratch = Scratch::new("switch", &[(newer.clone(), true, release(&newer, false)), (older.clone(), false, release(&older, false))]);

    let (code, output) = scratch.update(&[]);
    assert!(code == Some(0) && output.contains(&format!("agent v{CURRENT} is up to date.")), "the stable channel has only an older one: {output}");
    scratch.refused(&["--channel", "latest"], &format!("agent v{older} is older than the installed v{CURRENT}. Pass --allow-downgrade to install it anyway."));
    scratch.refused(&[&older, "--yes"], &format!("agent v{older} is older than the installed v{CURRENT}. Pass --allow-downgrade"));
    scratch.refused(&["1.2"], "'1.2' is not an exact agent version");
    scratch.refused(&["9.9.9999"], "There is no release v9.9.9999 with agent-");

    let (code, output) = scratch.update(&["--check", "--channel", "pre-release"]);
    assert!(code == Some(0) && output.contains(&format!("agent v{newer} is available.")), "{output}");
    assert_eq!(scratch.installed(), CURRENT, "a check installs nothing");
    let (code, output) = scratch.update(&["--channel", "pre-release"]);
    assert_eq!(code, Some(0), "{output}");
    assert!(output.contains(&format!("agent v{CURRENT} → v{newer}")) && !output.contains("auto_update"), "{output}");
    assert_eq!(scratch.installed(), newer);
    let (code, output) = scratch.update(&[&newer]);
    assert!(code == Some(0) && output.contains(&format!("agent v{newer} is up to date.")), "{output}");

    let (code, output) = scratch.update(&["--channel", "latest", "--allow-downgrade", "--yes"]);
    assert_eq!(code, Some(0), "{output}");
    assert!(output.contains(&format!("agent v{newer} → v{older}")) && output.contains(&format!("To stay on v{older}, set auto_update to false")), "{output}");
    assert_eq!(scratch.installed(), older);
}

#[test]
fn a_downgrade_that_cannot_read_the_saved_sessions_is_blocked() {
    let (newer, older) = (version(true), version(false));
    let scratch = Scratch::new("format", &[(older.clone(), false, release(&older, false)), (newer.clone(), true, release(&newer, true))]);
    let mark = scratch.agents().join("store-format");
    fs::write(&mark, "7").unwrap();
    scratch.refused(&[&older, "--allow-downgrade", "--yes"], &format!("agent v{older} reads saved sessions up to format 1, and the ones here are format 7. Nothing was changed."));
    fs::write(&mark, "seven").unwrap();
    scratch.refused(&[&older, "--allow-downgrade"], "Cannot tell the format of the saved sessions");
    fs::remove_file(&mark).unwrap();
    let (code, output) = scratch.update(&[&older, "--allow-downgrade"]);
    assert_eq!((code, scratch.installed()), (Some(0), older), "{output}");
}

#[test]
fn a_release_from_before_the_check_is_no_downgrade_target() {
    let older = version(false);
    let scratch = Scratch::new("predates", &[(older.clone(), false, release(&older, true))]);
    scratch.refused(&[&older, "--allow-downgrade"], &format!("agent v{older} is from before releases checked saved sessions"));
}

#[test]
fn a_download_that_is_not_what_was_published_leaves_the_binary() {
    let newer = version(true);
    // The server's sums are of these bytes, so the file passes them and fails what comes after: it is another version.
    let scratch = Scratch::new("wrong", &[(newer.clone(), false, release(&version(false), false))]);
    scratch.refused(&[], "The downloaded agent reports");
}

#[test]
fn a_large_store_that_needs_converting_is_left_for_a_terminal_on_that_computer() {
    let newer = version(true);
    let scratch = Scratch::new("large", &[(newer.clone(), false, release(&newer, false))]);
    sparse(&scratch.agents().join("sessions/large.jsonl"), (32 << 30) + 1);
    // Below the release's own format 1: it converts what it finds.
    fs::write(scratch.agents().join("store-format"), "0").unwrap();
    scratch.refused(
        &["--unattended"],
        &format!("The saved sessions here take 32 GiB, and agent v{newer} converts them, which takes too long for an update nobody watches. Nothing was stopped or changed."),
    );
    scratch.refused(&["--unattended"], &format!("then run in a terminal: agent update {newer} --yes"));
    // The command it names works there.
    let (code, output) = scratch.update(&[&newer, "--yes"]);
    assert_eq!((code, scratch.installed()), (Some(0), newer), "{output}");
}

#[test]
fn a_large_store_in_the_format_the_release_reads_updates_unattended() {
    let newer = version(true);
    let scratch = Scratch::new("large-same", &[(newer.clone(), false, release(&newer, false))]);
    sparse(&scratch.agents().join("sessions/large.jsonl"), (32 << 30) + 1);
    let (code, output) = scratch.update(&["--unattended"]);
    assert_eq!((code, scratch.installed()), (Some(0), newer), "{output}");
}

/// The question only a person sees: `n` leaves the listener on the old release and says so, `--yes` never asks.
#[test]
#[cfg(target_os = "macos")]
fn a_terminal_is_asked_before_the_listener_restarts() {
    use std::os::fd::FromRawFd;
    use std::os::unix::fs::PermissionsExt;

    let newer = version(true);
    let scratch = Scratch::new("ask", &[(newer.clone(), false, release(&newer, false))]);
    let tools = scratch.root.join("tools");
    fs::create_dir(&tools).unwrap();
    fs::write(tools.join("launchctl"), "#!/bin/sh\necho \"$*\" >> \"${0%/*}/calls\"\n").unwrap();
    fs::set_permissions(tools.join("launchctl"), fs::Permissions::from_mode(0o755)).unwrap();
    let calls = || fs::read_to_string(tools.join("calls")).unwrap_or_default();
    let plist = scratch.root.join("home/Library/LaunchAgents/com.rokartur.agent.tailnet.plist");
    fs::create_dir_all(plist.parent().unwrap()).unwrap();
    fs::write(&plist, "").unwrap();
    let in_terminal = |args: &[&str], answer: &str| {
        let (mut ours, mut theirs) = (0, 0);
        // SAFETY: openpty fills the two descriptors, which are owned below.
        let opened = unsafe { libc::openpty(&mut ours, &mut theirs, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut()) };
        assert_eq!(opened, 0);
        // SAFETY: both descriptors are new and owned by nothing else.
        let (mut ours, theirs) = unsafe { (fs::File::from_raw_fd(ours), fs::File::from_raw_fd(theirs)) };
        ours.write_all(answer.as_bytes()).unwrap();
        let reading = std::thread::spawn({
            let mut ours = ours.try_clone().unwrap();
            move || {
                let mut seen = Vec::new();
                let _ = ours.read_to_end(&mut seen);
                String::from_utf8_lossy(&seen).to_string()
            }
        });
        let status = scratch.command(args).env("PATH", &tools).stdin(theirs.try_clone().unwrap()).stdout(theirs.try_clone().unwrap()).stderr(theirs).status().unwrap();
        (status.code(), reading.join().unwrap())
    };

    let (code, seen) = in_terminal(&["update"], "n\n");
    assert_eq!((code, scratch.installed()), (Some(0), newer.clone()), "{seen}");
    assert!(seen.contains("Restart the listener once the download is verified?") && seen.contains("Run agent service restart when you are ready."), "{seen}");
    assert_eq!(calls(), "");
    assert!(scratch.agents().join("service-restart-pending").exists());

    let (code, seen) = in_terminal(&["update", "--yes"], "");
    assert_eq!(code, Some(0), "{seen}");
    assert!(seen.contains("is up to date.") && !seen.contains("[Y/n]"), "{seen}");
    assert!(calls().starts_with("kickstart -k gui/"), "an update that was put off is finished: {}", calls());
    assert!(!scratch.agents().join("service-restart-pending").exists());
}
