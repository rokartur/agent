//! A local preview reads resources relative to an open directory handle. Each browser tab has its own grants.
use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex};

use cap_std::{ambient_authority, fs::Dir};
use percent_encoding::percent_decode_str;
use tauri::{
    Url,
    http::{Method, Request, Response},
};
use uuid::Uuid;

const HOST: &str = "adefile.localhost";

struct Folder {
    window: String,
    key: String,
    path: PathBuf,
    dir: Dir,
}

#[derive(Default)]
pub struct LocalPages(Mutex<HashMap<String, Arc<Folder>>>);

pub fn is_local(url: &Url) -> bool {
    url.scheme() == "http" && url.host_str() == Some(HOST) && url.port().is_none()
}

fn file_address(address: &str) -> Result<Option<Url>, String> {
    if Path::new(address).is_absolute() {
        return Url::from_file_path(address).map(Some).map_err(|_| "Invalid local path".into());
    }
    // Recent addresses saved by the gpui ADE use adefile://localhost.
    let file = address.strip_prefix("adefile://localhost/").map(|path| format!("file:///{path}"));
    let address = file.as_deref().unwrap_or(address);
    if !address.starts_with("file:") {
        return Ok(None);
    }
    let url = Url::parse(address).map_err(|e| e.to_string())?;
    if url.host_str().is_some() {
        return Err("Choose a local file".into());
    }
    Ok(Some(url))
}

impl LocalPages {
    pub fn open(&self, window: &str, tab: &str, address: &str) -> Result<Option<Url>, String> {
        let Some(file) = file_address(address)? else { return Ok(None) };
        let path = file.to_file_path().map_err(|_| "Invalid local file address")?;
        let root = path.parent().ok_or("Choose a file")?;
        let name = path.file_name().and_then(|name| name.to_str()).ok_or("Invalid file name")?;
        let dir = Dir::open_ambient_dir(root, ambient_authority()).map_err(|e| e.to_string())?;
        if !dir.is_file(name) {
            return Err("The selected file is unavailable".into());
        }
        let mut folders = self.0.lock().unwrap();
        let folder = folders.entry(tab.to_owned());
        let folder = match folder {
            std::collections::hash_map::Entry::Occupied(entry) if entry.get().path == root => entry.into_mut(),
            entry => entry.insert_entry(Arc::new(Folder { window: window.into(), key: Uuid::new_v4().to_string(), path: root.to_owned(), dir })).into_mut(),
        };
        let mut url = Url::parse("http://adefile.localhost").unwrap();
        url.path_segments_mut().unwrap().push(&folder.key).push(name);
        url.set_query(file.query());
        url.set_fragment(file.fragment());
        Ok(Some(url))
    }

    fn resource(&self, tab: &str, path: &str) -> Option<(Arc<Folder>, PathBuf)> {
        let (key, tail) = path.strip_prefix('/')?.split_once('/')?;
        let folder = self.0.lock().unwrap().get(tab)?.clone();
        if folder.key != key {
            return None;
        }
        let mut relative = PathBuf::new();
        for part in tail.split('/') {
            let name = percent_decode_str(part).decode_utf8().ok()?;
            if !matches!(Path::new(name.as_ref()).components().next(), Some(Component::Normal(_))) || name.contains(['/', '\\']) {
                return None;
            }
            relative.push(name.as_ref());
        }
        Some((folder, relative))
    }

    pub fn address(&self, tab: &str, url: &Url) -> Option<String> {
        let (folder, relative) = self.resource(tab, url.path())?;
        let mut file = Url::from_file_path(folder.path.join(relative)).ok()?;
        file.set_query(url.query());
        file.set_fragment(url.fragment());
        Some(file.into())
    }

    pub fn close(&self, tab: &str) {
        self.0.lock().unwrap().remove(tab);
    }

    pub fn close_window(&self, window: &str) {
        self.0.lock().unwrap().retain(|_, f| f.window != window);
    }

    pub fn serve(&self, tab: &str, request: &Request<Vec<u8>>) -> Response<Vec<u8>> {
        let response = Response::builder()
            .header("Cache-Control", "no-store")
            .header("X-Content-Type-Options", "nosniff")
            .header("Referrer-Policy", "no-referrer")
            .header("Cross-Origin-Resource-Policy", "same-origin")
            .header("X-Frame-Options", "SAMEORIGIN");
        if request.headers().contains_key("Service-Worker") {
            return response.status(403).body(Vec::new()).unwrap();
        }
        if request.method() != Method::GET && request.method() != Method::HEAD {
            return response.status(405).header("Allow", "GET, HEAD").body(Vec::new()).unwrap();
        }
        if let Some((folder, relative)) = self.resource(tab, request.uri().path())
            && folder.dir.is_file(&relative)
            && let Ok(bytes) = folder.dir.read(&relative)
        {
            return response
                .header("Content-Type", mime_guess::from_path(relative).first_or_octet_stream().as_ref())
                .header("Content-Length", bytes.len())
                .body(if request.method() == Method::HEAD { Vec::new() } else { bytes })
                .unwrap();
        }
        response.status(404).body(Vec::new()).unwrap()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resources_belong_to_the_open_tab_and_folder() {
        let home = std::env::temp_dir().join(format!("ade-local-page-{}", Uuid::new_v4()));
        let root = home.join("site");
        std::fs::create_dir_all(&root).unwrap();
        let page = root.join("index.html");
        std::fs::write(&page, "site").unwrap();
        let outside = home.join("notes.txt");
        std::fs::write(&outside, "notes").unwrap();

        let pages = LocalPages::default();
        let url = pages.open("main", "preview", page.to_str().unwrap()).unwrap().unwrap();
        let status = |tab, url: &Url| pages.serve(tab, &Request::get(url.as_str()).body(Vec::new()).unwrap()).status();
        assert_eq!(status("preview", &url), 200);
        assert_eq!(status("other", &url), 404);
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&outside, root.join("notes.txt")).unwrap();
            assert_eq!(status("preview", &url.join("notes.txt").unwrap()), 404);
        }
        let next = pages.open("main", "preview", outside.to_str().unwrap()).unwrap().unwrap();
        assert_eq!(status("preview", &url), 404);
        assert_eq!(status("preview", &next), 200);
        pages.close_window("main");
        assert_eq!(status("preview", &next), 404);
        std::fs::remove_dir_all(&home).unwrap();
    }
}
