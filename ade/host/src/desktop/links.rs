//! What a launch, a later launch or the OS hands the app: links and folders. A link is an `agent://` one, or a web page
//! or HTML file, which macOS hands the app chosen as the default browser. Links wait here, in arrival order, until the
//! page takes them; the page reads them, since only it knows what a draft or a session is.

use std::path::Path;
use std::sync::Mutex;

/// What one launch's arguments ask for.
#[derive(Debug, Default, PartialEq)]
pub struct Asked {
    /// `agent://`, http and https links and the `file:` URLs of HTML files, as given.
    pub links: Vec<String>,
    /// Folders, as absolute paths.
    pub folders: Vec<String>,
}

fn is_link(argument: &str) -> bool {
    argument.get(..6).is_some_and(|scheme| scheme.eq_ignore_ascii_case("agent:")) || is_web_page(argument)
}

/// An http or https address, or the `file:` URL of an HTML file. A folder's URL ends in a slash, whatever its name.
fn is_web_page(argument: &str) -> bool {
    crate::shell::Url::parse(argument).is_ok_and(|url| match url.scheme() {
        "http" | "https" => true,
        "file" => {
            let path = url.path().to_ascii_lowercase();
            [".html", ".htm", ".xhtml", ".xhtm"].iter().any(|extension| path.ends_with(extension))
        }
        _ => false,
    })
}

/// The folder a `file:` URL names, as Finder and `open` hand one over.
fn file_url(argument: &str) -> Option<String> {
    let url = crate::shell::Url::parse(argument).ok().filter(|url| url.scheme() == "file")?;
    Some(url.to_file_path().ok()?.to_string_lossy().into_owned())
}

/// Sorts a launch's arguments: links, folders (relative ones against the launch's `cwd`), and flags such as
/// `--remote-debugging-port=`, which are the launch's own. A URL of another scheme is nothing this app opens.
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
            ["--remote-debugging-port=9333", "agent://new?prompt=fix+it", "AGENT://thread/7", "agent:pair?x=1", "project", "", "https://example.com/x", "ssh://example.com/x", "-psn_0_1", absolute]
                .map(String::from);
        let asked = asked(&arguments, cwd);
        assert_eq!(asked.links, ["agent://new?prompt=fix+it", "AGENT://thread/7", "agent:pair?x=1", "https://example.com/x"]);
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

    /// WEB-08: what macOS hands its default browser.
    #[test]
    fn web_pages_and_html_files_are_links_and_never_folders() {
        let pages = ["http://127.0.0.1:8080/", "HTTPS://example.com/a.html?x=1#y", "file:///Users/me/My%20Page.html", "file:///tmp/a.HTM", "file:///tmp/a.xhtml"].map(String::from);
        assert_eq!(asked(&pages, Path::new("/")), Asked { links: pages.to_vec(), folders: Vec::new() });
        let folder = asked(&["file:///tmp/site.html/".to_string()], Path::new("/"));
        assert_eq!(folder.links, [""; 0]);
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
