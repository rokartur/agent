//! What a launch, a later launch or the OS hands the app: `agent://` links and folders. Links wait here, in arrival
//! order, until the page takes them; the page reads them, since only it knows what a draft or a session is.

use std::path::Path;
use std::sync::Mutex;

/// What one launch's arguments ask for.
#[derive(Debug, Default, PartialEq)]
pub struct Asked {
    /// `agent://` links, as given.
    pub links: Vec<String>,
    /// Folders, as absolute paths.
    pub folders: Vec<String>,
}

fn is_link(argument: &str) -> bool {
    argument.get(..6).is_some_and(|scheme| scheme.eq_ignore_ascii_case("agent:"))
}

/// The folder a `file:` URL names, as Finder and `open` hand one over.
fn file_url(argument: &str) -> Option<String> {
    let url = tauri::Url::parse(argument).ok().filter(|url| url.scheme() == "file")?;
    Some(url.to_file_path().ok()?.to_string_lossy().into_owned())
}

/// Sorts a launch's arguments: links, folders (relative ones against the launch's `cwd`), and flags such as
/// `--remote-debugging-port=`, which are the launch's own. Another program's URL is nothing this app opens.
pub fn asked(arguments: &[String], cwd: &Path) -> Asked {
    let mut asked = Asked::default();
    for argument in arguments {
        if is_link(argument) {
            asked.links.push(argument.clone());
        } else if let Some(folder) = file_url(argument) {
            asked.folders.push(folder);
        } else if !argument.starts_with('-') && !argument.contains("://") && !argument.is_empty() {
            asked.folders.push(cwd.join(argument).to_string_lossy().into_owned());
        }
    }
    asked
}

/// Links the page has not taken yet. One that arrives before the page loads, or while it reloads, waits.
#[derive(Default)]
pub struct Links(Mutex<Vec<String>>);

impl Links {
    pub fn new(links: Vec<String>) -> Links {
        Links(Mutex::new(links))
    }

    pub fn push(&self, links: Vec<String>) {
        self.0.lock().unwrap().extend(links);
    }

    /// Everything that waits, oldest first; the buffer is empty afterwards.
    pub fn take(&self) -> Vec<String> {
        std::mem::take(&mut *self.0.lock().unwrap())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_launch_asks_for_its_links_and_folders() {
        // A relative folder starts at the launch's directory and an absolute one stays as given, in each system's own form.
        let (cwd, absolute, joined) = if cfg!(windows) { (r"C:\home\me", r"D:\work\app", r"C:\home\me\project") } else { ("/home/me", "/work/app", "/home/me/project") };
        let cwd = Path::new(cwd);
        let arguments =
            ["--remote-debugging-port=9333", "agent://new?prompt=fix+it", "AGENT://thread/7", "agent:pair?x=1", "project", "", "https://example.com/x", "-psn_0_1", absolute].map(String::from);
        let asked = asked(&arguments, cwd);
        assert_eq!(asked.links, ["agent://new?prompt=fix+it", "AGENT://thread/7", "agent:pair?x=1"]);
        assert_eq!(asked.folders, [joined, absolute]);
        // A link is passed on as it came, a malformed one too: the page says what is wrong with it.
        assert_eq!(super::asked(&["agent://%zz".to_string()], cwd).links, ["agent://%zz"]);
        assert_eq!(super::asked(&["agentx://new".to_string(), "agen".to_string()], cwd).links, [""; 0]);
    }

    #[cfg(unix)]
    #[test]
    fn a_folder_opened_from_the_file_manager_is_its_path() {
        let asked = asked(&["file:///Users/me/My%20Project/".to_string(), "/abs/dir".to_string()], Path::new("/"));
        assert_eq!(asked, Asked { links: Vec::new(), folders: vec!["/Users/me/My Project/".into(), "/abs/dir".into()] });
    }

    #[test]
    fn links_wait_in_arrival_order_until_taken() {
        let links = Links::new(vec!["agent://new?prompt=1".into()]);
        links.push(vec!["agent://new?prompt=2".into(), "agent://new?prompt=3".into()]);
        links.push(Vec::new());
        links.push(vec!["agent://thread/9".into()]);
        assert_eq!(links.take(), ["agent://new?prompt=1", "agent://new?prompt=2", "agent://new?prompt=3", "agent://thread/9"]);
        assert_eq!(links.take(), [""; 0]);
        links.push(vec!["agent://new".into()]);
        assert_eq!(links.take(), ["agent://new"]);
    }
}
