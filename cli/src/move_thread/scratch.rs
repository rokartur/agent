//! No-project workspaces have no trusted checkout or .git directory. A sequence
//! of named entries carries empty directories too. There are no links, owner
//! fields, absolute names, archive commands or permission bits other than +x.
use std::collections::HashSet;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use super::{MAX_BYTES, excluded, git_command, reject_secret};

const MAX_ENTRIES: usize = 10_000;
const LARGE: &str = "The No project folder exceeds 10,000 entries or 50 MiB. Move some files out and try again.";
const INVALID: &str = "A No project move cannot include links, special files, nested repositories, or names with colons or backslashes.";
const COLLISION: &str = "Two names in this folder would overwrite each other on the other computer. Rename one and retry.";

pub(super) fn root(home: &Path) -> PathBuf {
    home.join(".agents/app/scratch")
}

/// On macOS, getcwd can return /private/tmp even if HOME starts with /tmp.
/// Only normalize HOME. An alias *inside* the scratch hierarchy is not a root.
pub(crate) fn belongs(home: &Path, cwd: &Path) -> bool {
    cwd.file_name().is_some() && (cwd.parent() == Some(root(home).as_path()) || crate::process::canonicalize(home).is_ok_and(|base| cwd.parent() == Some(root(&base).as_path())))
}

pub(super) fn check(home: &Path, cwd: &Path) -> Result<(), String> {
    if !belongs(home, cwd) {
        return Err("Only a thread's own No project folder can move without a Git checkout.".into());
    }
    for path in cwd.ancestors().take(4) {
        if !fs::symlink_metadata(path).is_ok_and(|info| info.is_dir()) {
            return Err(INVALID.into());
        }
    }
    Ok(())
}

fn name_ok(name: &str) -> bool {
    !name.is_empty() && !matches!(name, "." | "..") && !name.eq_ignore_ascii_case(".git") && !name.contains([':', '\\', '\0', '/'])
}

/// Let Git apply its own per-directory ignore and negation rules. Its empty
/// private git dir stops it discovering a parent repository in a dotfiles home.
fn ignored(root: &Path, staging: &Path, names: &[String]) -> Result<HashSet<String>, String> {
    let repo = staging.join("ignore.git");
    if !repo.exists() && !git_command(staging).args(["init", "--bare", "-q"]).arg(&repo).status().is_ok_and(|exit| exit.success()) {
        return Err("Git is required to apply .gitignore while moving this folder.".into());
    }
    // A file for stdin avoids blocking on a full stdout pipe in a large folder.
    let list = staging.join("paths");
    fs::write(&list, names.join("\0")).map_err(|e| e.to_string())?;
    let result = git_command(root)
        .arg("--git-dir")
        .arg(&repo)
        .arg("--work-tree")
        .arg(root)
        .args(["check-ignore", "--no-index", "--stdin", "-z"])
        .stdin(fs::File::open(&list).map_err(|e| e.to_string())?)
        .output()
        .map_err(|e| e.to_string())?;
    if !matches!(result.status.code(), Some(0 | 1)) {
        return Err("Cannot apply .gitignore to the No project folder.".into());
    }
    Ok(String::from_utf8(result.stdout).map_err(|_| INVALID)?.split_terminator('\0').map(String::from).collect())
}

fn read(path: &Path, remaining: usize) -> Result<Vec<u8>, String> {
    let mut options = fs::File::options();
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    let file = options.read(true).open(path).map_err(|_| INVALID)?;
    let info = file.metadata().map_err(|_| INVALID)?;
    if !info.is_file() {
        return Err(INVALID.into());
    }
    #[cfg(unix)]
    if std::os::unix::fs::MetadataExt::nlink(&info) != 1 {
        return Err(INVALID.into());
    }
    if info.len() > remaining as u64 {
        return Err(LARGE.into());
    }
    let mut bytes = Vec::new();
    file.take(remaining as u64 + 1).read_to_end(&mut bytes).map_err(|e| e.to_string())?;
    if bytes.len() as u64 != info.len() {
        return Err("A file changed during the move. Try again when it has finished saving.".into());
    }
    reject_secret(&bytes)?;
    Ok(bytes)
}

pub(super) fn pack(home: &Path, cwd: &Path, staging: &Path) -> Result<Vec<u8>, String> {
    check(home, cwd)?;
    let mut pending = vec![(String::new(), false)];
    let mut entries = HashSet::new();
    let mut data = Vec::new();
    while let Some((parent, inherited)) = pending.pop() {
        let dir = cwd.join(&parent);
        if !fs::symlink_metadata(&dir).is_ok_and(|meta| meta.is_dir()) {
            return Err(INVALID.into());
        }
        let mut names = Vec::new();
        let mut rules = inherited;
        for item in fs::read_dir(&dir).map_err(|e| e.to_string())? {
            let item = item.map_err(|e| e.to_string())?;
            let name = item.file_name().into_string().map_err(|_| INVALID)?;
            if name == ".gitignore" {
                if !item.file_type().is_ok_and(|t| t.is_file()) || !item.metadata().is_ok_and(|meta| meta.len() <= MAX_BYTES as u64) {
                    return Err(INVALID.into());
                }
                rules = true;
                continue;
            }
            if excluded(&name) {
                continue;
            }
            if !name_ok(&name) {
                return Err(INVALID.into());
            }
            names.push(if parent.is_empty() { name } else { format!("{parent}/{name}") });
        }
        let ignored = if rules && !names.is_empty() { ignored(cwd, staging, &names)? } else { HashSet::new() };
        for name in names {
            if ignored.contains(&name) {
                continue;
            }
            if !entries.insert(name.to_lowercase()) {
                return Err(COLLISION.into());
            }
            let overhead = 9 + name.len();
            if entries.len() > MAX_ENTRIES || data.len() + overhead > MAX_BYTES {
                return Err(LARGE.into());
            }
            let path = cwd.join(&name);
            let info = fs::symlink_metadata(&path).map_err(|e| e.to_string())?;
            let (kind, contents) = if info.is_dir() {
                pending.push((name.clone(), rules));
                (0, Vec::new())
            } else if info.is_file() {
                #[cfg(unix)]
                let executable = std::os::unix::fs::MetadataExt::mode(&info) & 0o111 != 0;
                #[cfg(windows)]
                let executable = false;
                (if executable { 2 } else { 1 }, read(&path, MAX_BYTES - data.len() - overhead)?)
            } else {
                return Err(INVALID.into());
            };
            data.push(kind);
            data.extend((name.len() as u32).to_le_bytes());
            data.extend((contents.len() as u32).to_le_bytes());
            data.extend(name.as_bytes());
            data.extend(contents);
        }
    }
    Ok(data)
}

/// The caller owns a new, empty folder and removes it on any failed import.
pub(super) fn unpack(mut data: &[u8], cwd: &Path) -> Result<(), String> {
    if data.len() > MAX_BYTES {
        return Err(LARGE.into());
    }
    let mut seen = HashSet::new();
    let mut entries = Vec::new();
    while !data.is_empty() {
        let (header, bytes) = data.split_at_checked(9).ok_or(INVALID)?;
        let name_len = u32::from_le_bytes(header[1..5].try_into().unwrap()) as usize;
        let size = u32::from_le_bytes(header[5..9].try_into().unwrap()) as usize;
        let (name, bytes) = bytes.split_at_checked(name_len).ok_or(INVALID)?;
        let name = std::str::from_utf8(name).map_err(|_| INVALID)?;
        if name.split('/').any(|part| !name_ok(part) || excluded(part) || part == ".gitignore") {
            return Err(INVALID.into());
        }
        if !seen.insert(name.to_lowercase()) {
            return Err(COLLISION.into());
        }
        if seen.len() > MAX_ENTRIES {
            return Err(LARGE.into());
        }
        let (contents, rest) = bytes.split_at_checked(size).ok_or(INVALID)?;
        data = rest;
        if !(header[0] == 0 && size == 0 || matches!(header[0], 1 | 2)) {
            return Err(INVALID.into());
        }
        reject_secret(contents)?;
        entries.push((header[0], name, contents));
    }
    for (kind, name, contents) in entries {
        let path = cwd.join(name);
        if kind == 0 {
            fs::create_dir(&path).map_err(|_| COLLISION)?;
        } else {
            let mut out = crate::process::private_file().write(true).create_new(true).open(&path).map_err(|_| COLLISION)?;
            out.write_all(contents).map_err(|e| e.to_string())?;
            if kind == 2 {
                crate::process::make_executable(&path).map_err(|e| e.to_string())?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn example(name: &str) -> (PathBuf, PathBuf, PathBuf) {
        // A per-user Darwin temp path leaves too few bytes for the socket below.
        #[cfg(unix)]
        let temp = PathBuf::from("/tmp");
        #[cfg(windows)]
        let temp = std::env::temp_dir();
        let home = temp.join(format!("agent-test-scratch-{name}-{}", crate::api::oauth::random_hex(6)));
        let cwd = root(&home).join("thread");
        let dest = home.join("received");
        fs::create_dir_all(&cwd).unwrap();
        fs::create_dir(&dest).unwrap();
        (home, cwd, dest)
    }

    #[test]
    fn canonical_working_directory_and_the_host_home_can_use_different_system_aliases() {
        let (home, cwd, _) = example("alias");
        let physical = crate::process::canonicalize(cwd).unwrap();
        assert_eq!(check(&home, &physical), Ok(()));
        fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn no_project_respects_nested_ignore_rules_and_private_files_without_needing_a_checkout() {
        let (home, cwd, dest) = example("rules");
        for directory in ["nested", "empty", "build", "node_modules"] {
            fs::create_dir(cwd.join(directory)).unwrap();
        }
        fs::write(cwd.join(".gitignore"), "*.bin\nbuild/\n").unwrap();
        fs::write(cwd.join("nested/.gitignore"), "!keep.bin\n").unwrap();
        for file in ["ignored.bin", "build/report", ".env", ".env.development", "node_modules/shared", "nested/.netrc", "nested/other.bin", "id_ed25519"] {
            fs::write(cwd.join(file), "secret=never-share").unwrap();
        }
        fs::write(cwd.join("nested/keep.bin"), [0, 1, 255]).unwrap();
        fs::write(cwd.join("a file"), "preserve").unwrap();
        let before = pack(&home, &cwd, &home).unwrap();
        assert!(!String::from_utf8_lossy(&before).contains("never-share"));
        unpack(&before, &dest).unwrap();
        assert_eq!(fs::read(dest.join("nested/keep.bin")).unwrap(), [0, 1, 255]);
        assert_eq!(fs::read_to_string(dest.join("a file")).unwrap(), "preserve");
        assert!(dest.join("empty").is_dir());
        assert_eq!(fs::read_dir(&dest).unwrap().count(), 3);
        assert!(!cwd.join(".git").exists());
        fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn scratch_rejects_oversized_files_and_an_excess_entry_before_writing() {
        let (home, cwd, dest) = example("limits");
        let file = cwd.join("large");
        fs::File::create(&file).unwrap().set_len(MAX_BYTES as u64 + 1).unwrap();
        assert_eq!(pack(&home, &cwd, &home).unwrap_err(), LARGE);
        assert_eq!(fs::metadata(file).unwrap().len(), MAX_BYTES as u64 + 1);
        let mut data = Vec::new();
        for n in 0..=MAX_ENTRIES {
            let name = n.to_string();
            data.push(0);
            data.extend((name.len() as u32).to_le_bytes());
            data.extend(0u32.to_le_bytes());
            data.extend(name.as_bytes());
        }
        assert_eq!(unpack(&data, &dest).unwrap_err(), LARGE);
        assert!(!dest.exists() || fs::read_dir(dest).unwrap().next().is_none());
        fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn a_bad_scratch_payload_never_writes_a_parent_or_colliding_file() {
        let (home, cwd, dest) = example("refuse");
        let entry = |name: &str| {
            let mut line = vec![1];
            line.extend((name.len() as u32).to_le_bytes());
            line.extend(1u32.to_le_bytes());
            line.extend(name.as_bytes());
            line.push(b'a');
            line
        };
        for invalid in ["", "../outside", "/absolute", "./relative", "folder//name", "a\\b", "c:x", ".GIT", "any/.env", "node_modules/foo"] {
            assert!(unpack(&entry(invalid), &dest).is_err(), "{invalid}");
        }
        assert!(!home.join("outside").exists());
        assert!(unpack(&[entry("File"), entry("file")].concat(), &dest).unwrap_err().contains("overwrite"));
        assert!(unpack(&[1, 255, 255, 255, 255, 0, 0, 0, 0], &dest).is_err());
        let mut private = entry("credentials.txt");
        let value = b"api_key=keep-private";
        private[5..9].copy_from_slice(&(value.len() as u32).to_le_bytes());
        private.pop();
        private.extend(value);
        assert_eq!(unpack(&private, &dest).unwrap_err(), super::super::SECRET);
        assert!(pack(&home, &root(&home), &home).is_err());
        assert!(pack(&home, &dest, &home).is_err());
        fs::write(cwd.join("settings.txt"), "api_key=keep-private").unwrap();
        assert_eq!(pack(&home, &cwd, &home).unwrap_err(), super::super::SECRET);
        let file = fs::File::create(cwd.join("settings.txt")).unwrap();
        file.set_len(MAX_BYTES as u64).unwrap();
        drop(file);
        assert_eq!(pack(&home, &cwd, &home).unwrap_err(), LARGE);
        let mut too_many = Vec::new();
        for i in 0..=MAX_ENTRIES {
            too_many.extend(entry(&format!("f{i}")));
        }
        assert_eq!(unpack(&too_many, &dest).unwrap_err(), LARGE);
        assert_eq!(fs::read_dir(&dest).unwrap().count(), 0);
        fs::remove_dir_all(home).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn scratch_rejects_replaced_roots_links_special_files_and_nested_repositories() {
        use std::os::unix::fs::symlink;
        let (home, cwd, dest) = example("links");
        let link = cwd.join("link");
        let file = dest.join("leave");
        fs::write(&file, "keep").unwrap();
        symlink(&file, &link).unwrap();
        assert_eq!(pack(&home, &cwd, &home).unwrap_err(), INVALID);
        fs::remove_file(&link).unwrap();
        fs::hard_link(&file, &link).unwrap();
        assert_eq!(pack(&home, &cwd, &home).unwrap_err(), INVALID);
        fs::remove_file(&link).unwrap();
        let socket = std::os::unix::net::UnixListener::bind(&link).unwrap();
        assert_eq!(pack(&home, &cwd, &home).unwrap_err(), INVALID);
        drop(socket);
        fs::remove_file(&link).unwrap();
        fs::create_dir_all(cwd.join("nested/.git")).unwrap();
        assert_eq!(pack(&home, &cwd, &home).unwrap_err(), INVALID);
        fs::remove_dir_all(&cwd).unwrap();
        symlink(&dest, &cwd).unwrap();
        assert_eq!(pack(&home, &cwd, &home).unwrap_err(), INVALID);
        assert_eq!(fs::read_to_string(file).unwrap(), "keep");
        fs::remove_dir_all(home).unwrap();
    }
}
