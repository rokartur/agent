//! A remote file preview is a private reply, never a tool call or part of the transcript.
//! Re-enumerating on read enforces the current ignore rules, even for a stale selection.
use super::*;
use crate::agent::permissions::{self, Verdict};
use crate::move_thread::{excluded, git_command, listing_command};
use std::fs::{self, File};
use std::io::Read;
use std::process::Stdio;
pub(in crate::tui::controls) mod write;

const MAX_FILES: usize = 5_000;
const MAX_NAMES: usize = 768 * 1024;
const MAX_SCAN: usize = 4 * 1024 * 1024;
const PREVIEW: u64 = 256 * 1024;
const MAX_BYTES: u64 = 1024 * 1024;
pub(super) const DENIED: &str = "That file is unavailable for remote preview. Check Read permissions, ignore rules and the project folder.";
const UNTRUSTED: &str = "Remote files require a trusted project. Review the project on its host before granting trust.";
const FAILED: &str = "Cannot list files in this project. Check its permissions and ignore rules on the host.";

impl App {
    pub(in crate::tui) fn check_file_request(&self, client: u64, cwd: Option<&str>) -> Result<(), String> {
        if !self.stream.watcher(client).is_some_and(|watcher| watcher.workspace_files) {
            return Err("Reconnect with workspace_files to preview files on the host.".into());
        }
        self.check_window_mode(client)?;
        if let Some(reason) = self.stream.read_only() {
            return Err(reason);
        }
        if cwd.is_none() || cwd != self.cwd.to_str() {
            return Err("The host folder changed. Refresh files and try again.".into());
        }
        if !self.settings.trusts(&self.cwd) {
            return Err(UNTRUSTED.into());
        }
        Ok(())
    }

    pub(super) fn workspace_files(&self, client: u64, control: &Value) -> Result<Action, String> {
        self.check_file_request(client, control["cwd"].as_str())?;
        if control["operation"] == "write" {
            return self.prepare_workspace_write(client, control);
        }
        let path = match control["operation"].as_str() {
            Some("list") => None,
            Some("read") => Some(control["path"].as_str().filter(|name| safe_name(name)).ok_or(DENIED)?.to_owned()),
            _ => return Err("Select list or read to preview host files.".into()),
        };
        let allow_large = control["allow_large"] == true;
        let access = self.workspace_grant(client);
        let (home, cwd, settings, trust) = (self.home.clone(), self.cwd.clone(), self.settings.clone(), self.trust_for_run.clone());
        Ok(Action::Background(Box::new(move || {
            let trust = trust.as_ref() == Some(&crate::agent::prompt::trust_root(&cwd));
            let load = || {
                let fresh = settings::load_in(&home, &cwd, trust).map_err(|_| UNTRUSTED)?;
                if !trust && !fresh.trusts(&cwd) {
                    return Err(UNTRUSTED);
                }
                Ok(fresh)
            };
            let current = load()?;
            let folder = Folder { cwd: &cwd, settings: [&settings, &current] };
            let mut list = folder.entries()?;
            let mut result = if let Some(name) = path {
                if !list.paths.iter().any(|entry| entry == &name) {
                    return Err(DENIED.into());
                }
                let mut content = preview(&cwd, &name, allow_large)?;
                let fresh = load()?;
                if !allowed(&fresh, &cwd, &name) {
                    return Err(DENIED.into());
                }
                if let Some(grant) = &access
                    && let Some(text) = content["text"].as_str()
                    && write::eligible(&cwd, &name, &[&settings, &current, &fresh])
                    && let Some(revision) = grant.revision(&cwd, &name, text)
                {
                    content["revision"] = json!(revision);
                }
                content
            } else {
                let fresh = load()?;
                list.paths.retain(|name| allowed(&fresh, &cwd, name));
                list.changes.retain(|name, _| allowed(&fresh, &cwd, name));
                let mut value = json!({"cwd":cwd,"paths":list.paths,"changes":list.changes});
                if list.truncated {
                    value["truncated"] = json!(true);
                }
                value
            };
            if access.is_some() && (result.get("path").is_none() || result.get("revision").is_some()) {
                result["permissions"] = json!(["filesystem:write"]);
            }
            Ok(json!({"workspace_files":result}))
        })))
    }
}

pub(super) fn safe_name(path: &str) -> bool {
    path.len() <= 4096
        && !path.contains([':', '\\'])
        && !path.chars().any(char::is_control)
        && !privacy::sensitive(path)
        && path.split('/').all(|name| !matches!(name, "" | "." | "..") && !name.eq_ignore_ascii_case(".git") && !excluded(name))
}

/// A preview cannot approve a tool prompt or run a before_tool command on the user's behalf.
pub(super) fn allowed(settings: &Settings, cwd: &Path, name: &str) -> bool {
    tool_allowed(settings, cwd, name, "Read")
}

fn tool_allowed(settings: &Settings, cwd: &Path, name: &str, tool: &str) -> bool {
    if settings.permissions.deny.is_empty() && settings.permissions.ask.is_empty() && settings.before_tool.is_empty() {
        return true;
    }
    let path = cwd.join(name);
    let paths = permissions::subjects(tool, &json!({"file_path":path}), std::slice::from_ref(&path), cwd);
    !matches!(permissions::verdict(&settings.permissions, tool, &paths, cwd), Some(Verdict::Deny(_) | Verdict::Ask))
        && !settings.before_tool.iter().any(|hook| permissions::rule_matches(&hook.matches, tool, &paths, cwd, false))
}

struct Folder<'a> {
    cwd: &'a Path,
    settings: [&'a Settings; 2],
}

#[derive(Default)]
struct Listing {
    paths: Vec<String>,
    changes: HashMap<String, String>,
    truncated: bool,
    bytes: usize,
}

/// Reuse preview visibility for mentions, without collecting Git status on each keystroke.
pub(super) fn mention_paths(cwd: &Path, settings: [&Settings; 2]) -> Result<Vec<String>, String> {
    Ok(Folder { cwd, settings }.collect_entries(false)?.paths)
}

impl Folder<'_> {
    fn entries(&self) -> Result<Listing, String> {
        self.collect_entries(true)
    }

    fn collect_entries(&self, include_changes: bool) -> Result<Listing, String> {
        let cwd = self.cwd;
        if crate::process::canonicalize(cwd).ok().as_deref() != Some(cwd) {
            return Err(DENIED.into());
        }
        let mut listing = Listing::default();
        if cwd.ancestors().any(|dir| dir.join(".git").symlink_metadata().is_ok()) {
            let mut files = listing_command(cwd);
            files.args(["ls-files", "--cached", "--others", "--exclude-standard", "-z", "--", "."]);
            let (names, cut) = scan(&mut files)?;
            listing.truncated = cut;
            self.include(&mut listing, &names);
            if include_changes && let Ok((changes, cut)) = scan(listing_command(cwd).args(["status", "--porcelain=v1", "--untracked-files=all", "--no-renames", "-z", "--", "."])) {
                let prefix = git_command(cwd).args(["rev-parse", "--show-prefix"]).output().ok().filter(|output| output.status.success()).and_then(|output| String::from_utf8(output.stdout).ok());
                if let Some(prefix) = prefix {
                    listing.truncated |= cut;
                    let known: HashSet<_> = listing.paths.iter().map(String::as_str).collect();
                    for entry in changes.split(|byte| *byte == 0).filter_map(|s| std::str::from_utf8(s).ok()) {
                        if let Some((code, file)) = entry.split_at_checked(2)
                            && let Some(file) = file.strip_prefix(' ').and_then(|name| name.strip_prefix(prefix.trim_end_matches(['\n', '\r'])))
                            && known.contains(file)
                        {
                            listing.changes.insert(file.to_owned(), code.to_owned());
                        }
                    }
                }
            }
        } else {
            // rg understands per-folder ignore files even outside a checkout.
            let mut rg = crate::process::tool_command("rg");
            rg.current_dir(cwd).args(["--files", "--hidden", "--no-config", "--no-require-git", "--no-ignore-parent", "-0"]);
            match scan(&mut rg) {
                Ok((names, cut)) => {
                    listing.truncated = cut;
                    self.include(&mut listing, &names);
                }
                Err(_) => self.plain_files(&mut listing)?,
            }
        }
        listing.paths.sort_unstable();
        listing.paths.dedup();
        Ok(listing)
    }

    fn include(&self, listing: &mut Listing, names: &[u8]) {
        for file in names.split(|byte| *byte == 0).filter_map(|s| std::str::from_utf8(s).ok()) {
            let file = file.strip_prefix("./").unwrap_or(file);
            #[cfg(windows)]
            let file = &file.replace('\\', "/");
            if !self.add(listing, file) {
                break;
            }
        }
    }

    fn add(&self, listing: &mut Listing, file: &str) -> bool {
        if !safe_name(file) || !regular(&self.cwd.join(file)) || !self.settings.iter().all(|rules| allowed(rules, self.cwd, file)) {
            return true;
        }
        if listing.paths.len() >= MAX_FILES || listing.bytes + file.len() > MAX_NAMES {
            listing.truncated = true;
            return false;
        }
        listing.bytes += file.len();
        listing.paths.push(file.to_owned());
        true
    }

    // Plain folders also work without Git or ripgrep. Skip any subtree with
    // ignore rules rather than guessing which files its author meant to hide.
    fn plain_files(&self, listing: &mut Listing) -> Result<(), String> {
        let mut dirs = vec![self.cwd.to_path_buf()];
        while let Some(dir) = dirs.pop() {
            if [".git", ".ignore", ".rgignore", ".gitignore"].iter().any(|name| dir.join(name).symlink_metadata().is_ok()) {
                listing.truncated = true;
                continue;
            }
            for entry in fs::read_dir(&dir).map_err(|_| FAILED)?.flatten() {
                let full = entry.path();
                let Some(name) = full.strip_prefix(self.cwd).ok().and_then(Path::to_str) else { continue };
                let name = name.replace(std::path::MAIN_SEPARATOR, "/");
                if !safe_name(&name) {
                    continue;
                }
                if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                    if dirs.len() >= MAX_FILES {
                        listing.truncated = true;
                        return Ok(());
                    }
                    dirs.push(full);
                } else if !self.add(listing, &name) {
                    return Ok(());
                }
            }
        }
        Ok(())
    }
}

/// A huge repo cannot allocate an unbounded line in the event stream or keep the panel open forever.
pub(super) fn scan(command: &mut std::process::Command) -> Result<(Vec<u8>, bool), String> {
    let mut child = command.stdout(Stdio::piped()).stderr(Stdio::null()).stdin(Stdio::null()).spawn().map_err(|_| FAILED)?;
    let stdout = child.stdout.take().ok_or(FAILED)?;
    let (send, recv) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        if stdout.take(MAX_SCAN as u64 + 1).read_to_end(&mut bytes).is_ok() {
            let _ = send.send(bytes);
        }
    });
    let outcome = crate::process::wait_within(&mut child, Duration::from_secs(5)).ok().flatten().ok_or(FAILED)?;
    let mut bytes = recv.recv_timeout(Duration::from_secs(1)).map_err(|_| FAILED)?;
    let cut = bytes.len() > MAX_SCAN;
    if cut {
        bytes.truncate(bytes.iter().rposition(|b| *b == 0).unwrap_or_default());
    } else if !outcome.success() {
        return Err(FAILED.into());
    }
    Ok((bytes, cut))
}

fn regular(path: &Path) -> bool {
    let Ok(meta) = path.symlink_metadata() else { return false };
    #[cfg(unix)]
    let single = std::os::unix::fs::MetadataExt::nlink(&meta) == 1;
    #[cfg(not(unix))]
    let single = true;
    single && meta.is_file()
}

#[cfg(unix)]
fn open(cwd: &Path, name: &str) -> Option<File> {
    let file = open_component(cwd, name, false)?;
    let meta = file.metadata().ok()?;
    (meta.is_file() && std::os::unix::fs::MetadataExt::nlink(&meta) == 1).then_some(file)
}

#[cfg(unix)]
fn open_component(cwd: &Path, name: &str, directory: bool) -> Option<File> {
    use std::os::fd::{AsRawFd, FromRawFd};
    // Pin each directory, including the project itself. A renamed parent or
    // a symlink installed between listing and opening cannot redirect a read.
    let mut file = File::open("/").ok()?;
    let project = cwd.to_str()?.strip_prefix('/')?;
    let mut parts = project.split('/').filter(|s| !s.is_empty()).chain(name.split_terminator('/')).peekable();
    while let Some(part) = parts.next() {
        if matches!(part, "." | ".." | "") {
            return None;
        }
        let name = std::ffi::CString::new(part).ok()?;
        let mut flags = libc::O_RDONLY | libc::O_CLOEXEC | libc::O_NOFOLLOW | libc::O_NONBLOCK;
        if directory || parts.peek().is_some() {
            flags |= libc::O_DIRECTORY;
        }
        // SAFETY: name is NUL terminated, file owns the live directory fd, and no create flag is set.
        let fd = unsafe { libc::openat(file.as_raw_fd(), name.as_ptr(), flags) };
        if fd < 0 {
            return None;
        }
        // SAFETY: openat returned a new descriptor. This File is its sole owner.
        file = unsafe { File::from_raw_fd(fd) };
    }
    Some(file)
}

#[cfg(windows)]
fn open(cwd: &Path, name: &str) -> Option<File> {
    use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
    let mut path = cwd.to_path_buf();
    for component in name.split('/') {
        path.push(component);
        if path.symlink_metadata().ok()?.file_attributes() & 0x400 != 0 {
            return None;
        }
    }
    // Without FILE_SHARE_DELETE each open directory stays in place, so none becomes a junction before the file opens.
    // FILE_TRAVERSE | FILE_READ_ATTRIBUTES: a folder the user may pass through but not list still opens, and Windows
    // ignores the share mode of a handle that asks for attributes alone.
    let mut parents = Vec::new();
    for dir in path.parent()?.ancestors() {
        let dir = File::options().access_mode(0x20 | 0x80).share_mode(3).custom_flags(0x0220_0000).open(dir).ok()?;
        let meta = dir.metadata().ok()?;
        if !meta.is_dir() || meta.file_attributes() & 0x400 != 0 {
            return None;
        }
        parents.push(dir);
    }
    if crate::process::canonicalize(&path).ok()? != path {
        return None;
    }
    let file = File::options().read(true).custom_flags(0x00200000).open(&path).ok()?;
    let meta = file.metadata().ok()?;
    (meta.is_file() && meta.file_attributes() & 0x400 == 0).then_some(file)
}

fn preview(cwd: &Path, name: &str, allow_large: bool) -> Result<Value, String> {
    let mut file = open(cwd, name).ok_or(DENIED)?;
    let size = file.metadata().map_err(|_| DENIED)?.len();
    if size > MAX_BYTES {
        return Err("Remote previews are limited to 1 MiB. Open this file on the host.".into());
    }
    if size > PREVIEW && !allow_large {
        return Ok(json!({"cwd":cwd,"path":name,"size":size,"large":true}));
    }
    let mut text = String::new();
    (&mut file).take(MAX_BYTES + 1).read_to_string(&mut text).map_err(|_| "Only UTF-8 text files can be previewed.")?;
    if text.len() as u64 != size || !regular(&cwd.join(name)) || file.metadata().map_err(|_| DENIED)?.len() != size {
        return Err("The file changed. Refresh and try again.".into());
    }
    if privacy::sensitive(&text) {
        return Err("Cannot preview binary files or text containing possible credentials.".into());
    }
    Ok(json!({"cwd":cwd,"path":name,"size":size,"text":text}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remote_lists_stop_on_the_first_entry_past_either_budget() {
        let cwd = std::env::temp_dir().join(format!("agent-test-ade-list-{}", crate::api::oauth::random_hex(6)));
        fs::create_dir(&cwd).unwrap();
        let settings = settings::load(&cwd).unwrap();
        let folder = Folder { cwd: &cwd, settings: [&settings, &settings] };
        fs::write(cwd.join("a"), "apple").unwrap();
        for mut listing in [Listing { paths: vec!["x".into(); MAX_FILES - 1], ..Default::default() }, Listing { bytes: MAX_NAMES - 1, ..Default::default() }] {
            assert!(folder.add(&mut listing, "a"));
            assert!(!listing.truncated);
            assert!(!folder.add(&mut listing, "a"));
            assert!(listing.truncated);
            assert!(listing.bytes <= MAX_NAMES && listing.paths.len() <= MAX_FILES);
        }
        #[cfg(unix)]
        {
            let link = cwd.join("redirect");
            std::os::unix::fs::symlink(&cwd, &link).unwrap();
            assert!(open(&link, "a").is_none());
            fs::remove_file(link).unwrap();
        }
        fs::remove_dir_all(cwd).unwrap();
    }
}
