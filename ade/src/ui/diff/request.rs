//! The file an edit of the transcript asks the review for (`diff-request.ts`).

use crate::ui::files::link::{Target, file_link};

/// A tool's path can be relative to the agent's folder, a path of Git or a file URL. Only a file that is in this review
/// is one to show.
pub fn review_path(path: &str, cwd: &str, root: &str, files: &[String]) -> Option<String> {
    let drive = |path: &str| {
        let mut chars = path.chars();
        chars.next().is_some_and(|letter| letter.is_ascii_alphabetic()) && chars.next() == Some(':') && matches!(chars.next(), Some('/' | '\\'))
    };
    let url = path.get(..7).is_some_and(|scheme| scheme.eq_ignore_ascii_case("file://"));
    let relative = !url && !path.starts_with(['/', '\\']) && !drive(path);
    let mut candidates = Vec::new();
    if relative && !cwd.is_empty() {
        candidates.push(format!("{}/{path}", cwd.strip_suffix(['/', '\\']).unwrap_or(cwd)));
    }
    candidates.push(path.to_string());
    candidates.iter().find_map(|candidate| {
        // In a file's name #, ? and % are letters, not parts of an address.
        let link = if url { candidate.clone() } else { candidate.replace('%', "%25").replace('#', "%23").replace('?', "%3F") };
        let Some(Target::Inside(target)) = file_link(root, &link, "") else { return None };
        if target.line.is_some() {
            return None;
        }
        if files.contains(&target.path) {
            return Some(target.path);
        }
        let mut same = files.iter().filter(|name| drive(root) && name.to_lowercase() == target.path.to_lowercase());
        same.next().filter(|_| same.next().is_none()).cloned()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn files(more: &[&str]) -> Vec<String> {
        ["a/readme.md", "b/readme.md", "src/a #1%?.ts", "src/readme.md"].iter().chain(more).map(|name| name.to_string()).collect()
    }

    #[test]
    fn a_path_is_read_from_the_agents_folder_and_shown_from_the_repositorys() {
        let of = |path| review_path(path, "/repo/src", "/repo", &files(&[]));
        assert_eq!(of("readme.md").as_deref(), Some("src/readme.md"));
        assert_eq!(of("../b/readme.md").as_deref(), Some("b/readme.md"));
        assert_eq!(of("/repo/src/a #1%?.ts").as_deref(), Some("src/a #1%?.ts"));
        assert_eq!(of("file:///repo/a/readme.md").as_deref(), Some("a/readme.md"));
        assert_eq!(of("src/readme.md").as_deref(), Some("src/readme.md"));
    }

    #[test]
    fn only_an_exact_path_that_means_one_file_is_shown() {
        let of = |path, cwd| review_path(path, cwd, "/repo", &files(&[]));
        assert_eq!(of("readme.md", "/repo"), None);
        assert_eq!(of("/repo-other/a/readme.md", "/repo"), None);
        assert_eq!(of("../../a/readme.md", "/repo/src"), None);
        assert_eq!(review_path("/repo/a/readme.md", "/repo", "/repo", &[]), None);
        assert_eq!(of("a/Readme.md", "/repo"), None);
        let windows = |more: &[&str]| review_path("D:\\REPO\\A\\Readme.md", "d:\\repo", "d:/repo", &files(more));
        assert_eq!(windows(&[]).as_deref(), Some("a/readme.md"));
        assert_eq!(windows(&["A/readme.md"]), None);
    }
}
