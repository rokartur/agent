//! Windows tool discovery is also tested on Unix with temporary files and a local search path.
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

pub(super) fn find_tool(binary: &str, beside: Option<&Path>, path: Option<&OsStr>) -> Option<PathBuf> {
    let name = format!("{binary}.exe");
    beside.into_iter().map(Path::to_path_buf).chain(path.into_iter().flat_map(std::env::split_paths)).filter(|dir| dir.is_absolute()).map(|dir| dir.join(&name)).find(|file| file.is_file())
}

#[test]
fn an_adjacent_tool_precedes_path_even_when_the_path_update_is_pending() {
    let root = std::env::temp_dir().join(format!("agent-tool-search-{}", std::process::id()));
    let adjacent = root.join("agent files");
    let other = root.join("other");
    std::fs::create_dir(&root).unwrap();
    std::fs::create_dir(&adjacent).unwrap();
    std::fs::create_dir(&other).unwrap();
    for dir in [&adjacent, &other] {
        std::fs::write(dir.join("pdftotext.exe"), "").unwrap();
    }
    let path = Some(other.as_os_str());
    for env in [None, path] {
        assert_eq!(find_tool("pdftotext", Some(&adjacent), env), Some(adjacent.join("pdftotext.exe")));
    }
    std::fs::remove_file(adjacent.join("pdftotext.exe")).unwrap();
    assert_eq!(find_tool("pdftotext", Some(&adjacent), path), Some(other.join("pdftotext.exe")));
    assert_eq!(find_tool("pdftotext", Some(&adjacent), None), None);
    std::fs::remove_dir_all(root).unwrap();
}
