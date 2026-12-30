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
