//! The Files tab of the right panel: every file of the session's folder, tracked or not ignored, as a tree; a click
//! opens the file in the app the system picks for it, or shows it in its folder when opening would run it.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use gpui_kit::base::Disableable as _;
use gpui_kit::component::list::ListItem;
use gpui_kit::component::tree::{TreeItem, TreeState, tree};
use gpui_kit::component::{ActiveTheme as _, Icon, IconName, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::session::Session;
use crate::ui::arc::{self, TEXT, Tone, Variant};
use crate::workspace;

/// Folders are tree items too; their id ends in `/` so a file and a folder of one name never share one.
pub fn file_tree(paths: &[String], expanded: bool) -> Vec<TreeItem> {
    #[derive(Default)]
    struct Folder {
        folders: BTreeMap<String, Folder>,
        files: Vec<String>,
    }
    let mut root = Folder::default();
    for path in paths {
        let mut folder = &mut root;
        let mut parts: Vec<&str> = path.split('/').collect();
        let file = parts.pop().expect("split yields one part at least");
        for part in parts {
            folder = folder.folders.entry(part.to_string()).or_default();
        }
        folder.files.push(file.to_string());
    }
    fn items(folder: Folder, prefix: &str, expanded: bool) -> Vec<TreeItem> {
        let mut list = Vec::new();
        for (name, inner) in folder.folders {
            let path = format!("{prefix}{name}/");
            list.push(TreeItem::new(path.clone(), name).expanded(expanded).children(items(inner, &path, expanded)));
        }
        let mut files = folder.files;
        files.sort();
        list.extend(files.into_iter().map(|name| TreeItem::new(format!("{prefix}{name}"), name)));
        list
    }
    items(root, "", expanded)
}

/// File kinds the system runs when opened, or whose target it opens (`.fileloc` naming a `.command` runs it), so a
/// click on one from a cloned repo would run code with no approval; git clones carry no quarantine flag.
const RUNS_WHEN_OPENED: [&str; 21] = [
    "app",
    "command",
    "tool",
    "terminal",
    "sh",
    "scpt",
    "scptd",
    "applescript",
    "workflow",
    "action",
    "pkg",
    "mpkg",
    "jar",
    "mobileconfig",
    "fileloc",
    "inetloc",
    "webloc",
    "prefpane",
    "saver",
    "osax",
    "shortcut",
];

/// Opens the file, or only shows it in its folder when it is executable or of a kind that runs when opened.
fn opener(file: &Path) -> std::process::Command {
    use std::os::unix::fs::PermissionsExt as _;
    let kind = file.extension().map(|kind| kind.to_string_lossy().to_lowercase()).unwrap_or_default();
    let executable = std::fs::metadata(file).is_ok_and(|meta| meta.permissions().mode() & 0o111 != 0);
    let runs = executable || RUNS_WHEN_OPENED.contains(&kind.as_str());
    let mut command = std::process::Command::new(if cfg!(target_os = "macos") { "open" } else { "xdg-open" });
    match (runs, cfg!(target_os = "macos")) {
        (false, _) => command.arg(file),
        (true, true) => command.arg("-R").arg(file),
        (true, false) => command.arg(file.parent().unwrap_or(file)),
    };
    command
}

pub struct FilesView {
    session: Entity<Session>,
    tree: Entity<TreeState>,
    reading: bool,
    error: Option<SharedString>,
}

impl FilesView {
    /// Empty until `refresh`: the window lists the files only while their tab shows.
    pub fn new(session: Entity<Session>, cx: &mut Context<FilesView>) -> FilesView {
        let tree = cx.new(|cx| TreeState::new(cx));
        FilesView { session, tree, reading: false, error: None }
    }

    /// Lists the folder's files off the UI thread.
    pub fn refresh(&mut self, cx: &mut Context<FilesView>) {
        let cwd = PathBuf::from(&self.session.read(cx).meta.cwd);
        self.reading = true;
        let read = cx.background_spawn(async move { list(&cwd) });
        cx.spawn(async move |this, cx| {
            let listed = read.await;
            let _ = this.update(cx, |this, cx| {
                this.reading = false;
                match listed {
                    Ok(paths) => {
                        this.error = None;
                        // On the UI thread: a tree item holds an Rc, so it cannot be built on another.
                        this.tree.update(cx, |tree, cx| tree.set_items(file_tree(&paths, false), cx));
                    }
                    Err(error) => this.error = Some(error.into()),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}

/// Tracked files and untracked ones not ignored, dot folders such as `.claude/` and `.agents/` included. Outside a
/// repository, such as a scratch session's folder, every file under `cwd`.
pub fn list(cwd: &Path) -> Result<Vec<String>, String> {
    let listed = match workspace::git(cwd, &["ls-files", "-z", "--cached", "--others", "--exclude-standard"]) {
        Ok(listed) => listed,
        Err(_) if workspace::repo_of(cwd).is_err() => return walk(cwd),
        Err(error) => return Err(error),
    };
    let mut paths: Vec<String> = listed.split('\0').filter(|path| !path.is_empty()).map(String::from).collect();
    paths.dedup();
    Ok(paths)
}

/// Past this many files a folder outside a repository is listed in part.
const WALK_LIMIT: usize = 10_000;

/// The files under `root`, relative to it, without `.git` and `node_modules` and without following symlinks.
fn walk(root: &Path) -> Result<Vec<String>, String> {
    let mut paths = Vec::new();
    std::fs::read_dir(root).map_err(|error| format!("Cannot read {}: {error}", root.display()))?;
    let mut dirs = vec![root.to_path_buf()];
    while let Some(dir) = dirs.pop() {
        // An unreadable folder inside is left out, not the whole list.
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for entry in entries.flatten() {
            let Ok(kind) = entry.file_type() else { continue };
            if kind.is_dir() {
                if !matches!(entry.file_name().to_str(), Some(".git" | "node_modules")) {
                    dirs.push(entry.path());
                }
            } else {
                paths.push(entry.path().strip_prefix(root).expect("a path under the root").to_string_lossy().into_owned());
                if paths.len() == WALK_LIMIT {
                    dirs.clear();
                    break;
                }
            }
        }
    }
    paths.sort();
    Ok(paths)
}

impl Render for FilesView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<FilesView>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let cwd = PathBuf::from(&self.session.read(cx).meta.cwd);
        let muted = theme.muted_foreground;
        let files = tree(&self.tree, move |ix, entry, selected, _, _| {
            let item = entry.item();
            let icon = if entry.is_folder() { if entry.is_expanded() { IconName::FolderOpen } else { IconName::FolderClosed } } else { IconName::File };
            let row = ListItem::new(ix)
                .selected(selected)
                .pl(px(8. + 12. * entry.depth() as f32))
                .child(h_flex().gap_1p5().min_w_0().text_size(TEXT).child(Icon::new(icon).size_4().text_color(muted)).child(div().truncate().child(item.label.clone())));
            if entry.is_folder() {
                return row;
            }
            let file = cwd.join(item.id.as_str());
            row.on_click(move |_, _, cx| {
                let file = file.clone();
                cx.background_spawn(async move {
                    if let Err(error) = opener(&file).status() {
                        eprintln!("ade: cannot open {}: {error}", file.display());
                    }
                })
                .detach();
            })
        });
        v_flex()
            .id("files-tab")
            .size_full()
            .child(
                h_flex()
                    .px_2()
                    .py_1()
                    .gap_1()
                    .text_size(TEXT)
                    .child(div().flex_1().text_color(muted).child("Files"))
                    .child(arc::button("files-refresh", Variant::Ghost, "Refresh").disabled(self.reading).on_click(cx.listener(|this, _, _, cx| this.refresh(cx)))),
            )
            .when_some(self.error.clone(), |this, error| this.child(div().px_2().child(arc::Alert::new("files-error", Tone::Danger, error))))
            .child(div().flex_1().min_h_0().child(files))
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use gpui_kit::AppContext as _;

    use super::{FilesView, file_tree, list, opener};
    use crate::session::Session;
    use crate::store::Store;

    #[gpui_kit::test]
    fn a_files_view_lists_nothing_until_its_tab_asks(cx: &mut gpui_kit::TestAppContext) {
        let root = std::env::temp_dir().join(format!("ade-m3-files-idle-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let store = Rc::new(RefCell::new(Store::open(&root).unwrap()));
        let session = cx.new(|cx| Session::open(store, Session::new_meta(&root.to_string_lossy(), Vec::new()), cx).unwrap());
        let view = cx.new(|cx| FilesView::new(session, cx));
        assert!(!view.read_with(cx, |view, _| view.reading), "a hidden Files tab listed the folder");
    }

    #[test]
    fn a_folder_outside_a_repository_lists_its_files_without_dependencies() {
        let dir = std::env::temp_dir().join(format!("ade-s-files-walk-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for path in ["a.txt", "sub/b.txt", "node_modules/pkg/index.js"] {
            std::fs::create_dir_all(dir.join(path).parent().unwrap()).unwrap();
            std::fs::write(dir.join(path), "x").unwrap();
        }
        assert!(crate::workspace::repo_of(&dir).is_err(), "the temp dir sits in a repository");
        assert_eq!(list(&dir).unwrap(), ["a.txt", "sub/b.txt"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_file_that_would_run_is_shown_in_its_folder_not_opened() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = std::env::temp_dir().join(format!("ade-m3-files-open-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let script = dir.join("build");
        std::fs::write(&script, "#!/bin/sh").unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        let args = |name: &str| opener(&dir.join(name)).get_args().map(|arg| arg.to_string_lossy().into_owned()).collect::<Vec<_>>();
        let opens = |args: &[String], name: &str| args == [dir.join(name).to_string_lossy().into_owned()];
        assert!(!opens(&args("build"), "build") && !opens(&args("Run.COMMAND"), "Run.COMMAND") && !opens(&args("go.fileloc"), "go.fileloc"), "a file that runs was opened");
        assert!(opens(&args("notes.md"), "notes.md"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn memory_files_and_dot_folders_are_listed() {
        let dir = std::env::temp_dir().join(format!("ade-m11-files-memory-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(".claude")).unwrap();
        crate::workspace::git(&dir, &["init", "-q"]).unwrap();
        for file in ["AGENTS.md", "CLAUDE.md", ".claude/settings.json"] {
            std::fs::write(dir.join(file), "{}").unwrap();
        }
        let mut listed = list(&dir).unwrap();
        listed.sort();
        assert_eq!(listed, [".claude/settings.json", "AGENTS.md", "CLAUDE.md"]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    fn shape(items: &[gpui_kit::component::tree::TreeItem]) -> Vec<String> {
        items.iter().flat_map(|item| std::iter::once(item.id.to_string()).chain(shape(&item.children))).collect()
    }

    #[test]
    fn paths_become_folders_first_then_files_each_level_by_name() {
        let paths = ["src/b.rs", "README.md", "src/ui/a.rs", "src/a.rs", "src"].map(String::from);
        assert_eq!(shape(&file_tree(&paths, true)), ["src/", "src/ui/", "src/ui/a.rs", "src/a.rs", "src/b.rs", "README.md", "src"]);
    }
}
