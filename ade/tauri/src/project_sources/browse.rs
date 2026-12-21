//! One folder's subfolders for the palette's path browser, as T3 Code lists them: folders and links to folders, hidden
//! ones too (the palette filters), no name that ends in whitespace (a project path cannot keep it), an unreadable
//! folder as empty and a missing one as missing.

use std::path::Path;
use std::sync::mpsc;
use std::time::Duration;

use serde::Serialize;

/// How long one link may take to say whether it leads to a folder (a stalled network mount), and how many such
/// stalls end the checking of links in this folder.
const LINK_TIMEOUT: Duration = Duration::from_secs(1);
const LINK_STALLS: usize = 2;

#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct BrowseEntry {
    pub name: String,
    pub full_path: String,
}

#[derive(Debug, Serialize, specta::Type)]
#[serde(rename = "BrowseListing")]
pub struct Listing {
    /// The folder listed, as typed paths resolve.
    pub parent_path: String,
    pub entries: Vec<BrowseEntry>,
    /// The folder is not there (or is not a folder): the palette offers to create it.
    pub missing: bool,
}

pub fn list(dir: &Path) -> Result<Listing, String> {
    let parent_path = super::paths::display(dir);
    let read = match std::fs::read_dir(dir) {
        Ok(read) => read,
        Err(error) => {
            return match error.kind() {
                std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory => Ok(Listing { parent_path, entries: Vec::new(), missing: true }),
                std::io::ErrorKind::PermissionDenied => Ok(Listing { parent_path, entries: Vec::new(), missing: false }),
                _ => Err(format!("Could not read {parent_path}: {error}")),
            };
        }
    };
    let mut entries = Vec::new();
    let mut stalls = 0;
    for entry in read.flatten() {
        let Ok(name) = entry.file_name().into_string() else { continue };
        if name.trim_end() != name || name.is_empty() {
            continue;
        }
        let Ok(kind) = entry.file_type() else { continue };
        let folder = if kind.is_dir() {
            true
        } else if kind.is_symlink() && stalls < LINK_STALLS {
            match leads_to_folder(entry.path()) {
                Some(folder) => folder,
                None => {
                    stalls += 1;
                    false
                }
            }
        } else {
            false
        };
        if folder {
            entries.push(BrowseEntry { full_path: super::paths::display(&dir.join(&name)), name });
        }
    }
    entries.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(Listing { parent_path, entries, missing: false })
}

/// Whether the link at `path` leads to a folder; None when asking took longer than [`LINK_TIMEOUT`].
fn leads_to_folder(path: std::path::PathBuf) -> Option<bool> {
    let (sender, answer) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = sender.send(std::fs::metadata(&path).is_ok_and(|meta| meta.is_dir()));
    });
    answer.recv_timeout(LINK_TIMEOUT).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(listing: &Listing) -> Vec<&str> {
        listing.entries.iter().map(|entry| entry.name.as_str()).collect()
    }

    #[test]
    fn folders_only_hidden_ones_included_whitespace_names_skipped() {
        let temp = tempfile::tempdir().unwrap();
        for folder in ["beta", "Alpha", ".hidden", "v10", "v2"] {
            std::fs::create_dir(temp.path().join(folder)).unwrap();
        }
        if cfg!(unix) {
            std::fs::create_dir(temp.path().join("trailing ")).unwrap();
        }
        std::fs::write(temp.path().join("file.txt"), "x").unwrap();
        let listing = list(temp.path()).unwrap();
        assert!(!listing.missing);
        assert_eq!(names(&listing), [".hidden", "Alpha", "beta", "v10", "v2"]);
        assert_eq!(listing.entries[1].full_path, super::super::paths::display(&temp.path().join("Alpha")));
    }

    #[cfg(unix)]
    #[test]
    fn links_count_when_they_lead_to_a_folder() {
        let temp = tempfile::tempdir().unwrap();
        std::fs::create_dir(temp.path().join("real")).unwrap();
        std::fs::write(temp.path().join("file"), "x").unwrap();
        std::os::unix::fs::symlink(temp.path().join("real"), temp.path().join("link")).unwrap();
        std::os::unix::fs::symlink(temp.path().join("file"), temp.path().join("file-link")).unwrap();
        std::os::unix::fs::symlink(temp.path().join("gone"), temp.path().join("dangling")).unwrap();
        assert_eq!(names(&list(temp.path()).unwrap()), ["link", "real"]);
    }

    #[test]
    fn a_missing_folder_or_a_file_is_missing() {
        let temp = tempfile::tempdir().unwrap();
        let listing = list(&temp.path().join("nope")).unwrap();
        assert!(listing.missing && listing.entries.is_empty());
        std::fs::write(temp.path().join("file"), "x").unwrap();
        assert!(list(&temp.path().join("file")).unwrap().missing);
    }

    #[cfg(unix)]
    #[test]
    fn an_unreadable_folder_is_empty() {
        use std::os::unix::fs::PermissionsExt;
        let temp = tempfile::tempdir().unwrap();
        let locked = temp.path().join("locked");
        std::fs::create_dir_all(locked.join("inner")).unwrap();
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000)).unwrap();
        let listing = list(&locked);
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755)).unwrap();
        let listing = listing.unwrap();
        // Root reads any folder; everyone else gets an empty, present listing.
        assert!(!listing.missing);
    }
}
