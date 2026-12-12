//! The Files tab of the right panel: every file of the session's folder, tracked or not ignored, as a tree colored by
//! its git status and kept live by a watcher while the tab shows (mechanic 14). A click opens the file in the app the
//! system picks for it, or shows it in its folder when opening would run it; files dropped on the tree are copied in.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

use gpui_kit::base::Disableable as _;
use gpui_kit::component::list::ListItem;
use gpui_kit::component::menu::PopupMenuItem;
use gpui_kit::component::tree::{TreeItem, TreeState, tree};
use gpui_kit::component::{ActiveTheme as _, Icon, IconName, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use notify::Watcher as _;

use crate::session::Session;
use crate::ui::editor::FileView;
use crate::ui::{self, TEXT, Tone, Variant};
use crate::workspace;

/// Folders are tree items too; their id ends in `/` so a file and a folder of one name never share one.
pub fn file_tree(paths: &[String], expanded: &dyn Fn(&str) -> bool) -> Vec<TreeItem> {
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
    fn items(folder: Folder, prefix: &str, expanded: &dyn Fn(&str) -> bool) -> Vec<TreeItem> {
        let mut list = Vec::new();
        for (name, inner) in folder.folders {
            let path = format!("{prefix}{name}/");
            list.push(TreeItem::new(path.clone(), name).expanded(expanded(&path)).children(items(inner, &path, expanded)));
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

/// What Windows runs, or hands to an interpreter that runs it, when opened: PATHEXT's kinds, Windows Script Host's,
/// PowerShell and Python scripts, installers, control panel items and shortcuts.
#[cfg(windows)]
const RUNS_ON_WINDOWS: [&str; 30] = [
    "exe",
    "com",
    "bat",
    "cmd",
    "ps1",
    "psm1",
    "vbs",
    "vbe",
    "js",
    "jse",
    "wsf",
    "wsh",
    "hta",
    "py",
    "pyw",
    "msc",
    "msi",
    "msp",
    "msix",
    "appx",
    "appinstaller",
    "scr",
    "cpl",
    "lnk",
    "pif",
    "reg",
    "url",
    "scf",
    "application",
    "appref-ms",
];

/// Whether the system runs `file` when opened, beyond `RUNS_WHEN_OPENED`: its execute bits on Unix, its kind on Windows.
#[cfg(unix)]
pub fn executable(file: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt as _;
    std::fs::metadata(file).is_ok_and(|meta| meta.permissions().mode() & 0o111 != 0)
}

#[cfg(windows)]
pub fn executable(file: &Path) -> bool {
    let kind = file.extension().map(|kind| kind.to_string_lossy().to_lowercase()).unwrap_or_default();
    RUNS_ON_WINDOWS.contains(&kind.as_str())
}

/// The file manager: Windows' Explorer opens a file in its app as `open` and `xdg-open` do.
const OPEN: &str = if cfg!(target_os = "macos") {
    "open"
} else if cfg!(windows) {
    "explorer"
} else {
    "xdg-open"
};

/// Opens the file, or only shows it in its folder when it is executable or of a kind that runs when opened.
fn opener(file: &Path) -> std::process::Command {
    let kind = file.extension().map(|kind| kind.to_string_lossy().to_lowercase()).unwrap_or_default();
    let runs = executable(file) || RUNS_WHEN_OPENED.contains(&kind.as_str());
    let mut command = std::process::Command::new(OPEN);
    match (runs, cfg!(target_os = "macos")) {
        (false, _) => command.arg(file),
        (true, true) => command.arg("-R").arg(file),
        (true, false) => command.arg(file.parent().unwrap_or(file)),
    };
    command
}

/// Opens `path`, relative to the session's folder, in the Files tab's editor at 0-based `line`.
#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = files, no_json)]
pub struct OpenFile {
    pub path: SharedString,
    pub line: u32,
}

/// A burst of writes (a build, a checkout) becomes one listing.
const SETTLE: Duration = Duration::from_millis(150);
/// The canary's event must come within this, or the folder is polled instead.
const CANARY_WAIT: Duration = Duration::from_secs(2);
const POLL: Duration = Duration::from_secs(3);
/// Written into the folder once the watcher starts, to prove it delivers, and removed when its event comes.
const CANARY: &str = ".ade-watch-canary";

/// A file's state in `git status`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Change {
    Added,
    Modified,
    Deleted,
    Untracked,
    Conflicted,
}

impl Change {
    fn from_xy(x: u8, y: u8) -> Change {
        match (x, y) {
            (b'?', _) => Change::Untracked,
            (b'U', _) | (_, b'U') | (b'A', b'A') | (b'D', b'D') => Change::Conflicted,
            (b'D', _) | (_, b'D') => Change::Deleted,
            (b'A', _) => Change::Added,
            _ => Change::Modified,
        }
    }

    fn letter(self) -> &'static str {
        match self {
            Change::Added => "A",
            Change::Modified => "M",
            Change::Deleted => "D",
            Change::Untracked => "U",
            Change::Conflicted => "!",
        }
    }

    fn color(self, cx: &App) -> Hsla {
        let theme = cx.theme();
        match self {
            Change::Added | Change::Untracked => theme.success,
            Change::Modified => theme.warning,
            Change::Deleted | Change::Conflicted => theme.danger,
        }
    }
}

/// What one read of the folder found.
pub struct Listing {
    pub paths: Vec<String>,
    pub changes: HashMap<String, Change>,
    /// Ignored files and folders (`target/`), whose writes the watcher skips.
    ignored: Vec<String>,
}

pub struct FilesView {
    session: Entity<Session>,
    tree: Entity<TreeState>,
    reading: bool,
    /// A change came while reading: read again when done.
    pending: bool,
    error: Option<SharedString>,
    changes: HashMap<String, Change>,
    ignored: Vec<String>,
    watcher: Option<notify::RecommendedWatcher>,
    /// The canary's event came, so the native watcher delivers.
    proven: bool,
    _canary: Option<Task<()>>,
    /// Without a watcher that delivers, the folder is read on a timer.
    polling: Option<Task<()>>,
    /// The file opened from the tree, shown in its place.
    file: Option<Entity<FileView>>,
}

impl FilesView {
    /// Empty until shown: the window lists and watches the files only while their tab shows.
    pub fn new(session: Entity<Session>, cx: &mut Context<FilesView>) -> FilesView {
        let tree = cx.new(|cx| TreeState::new(cx));
        FilesView { session, tree, reading: false, pending: false, error: None, changes: HashMap::new(), ignored: Vec::new(), watcher: None, proven: false, _canary: None, polling: None, file: None }
    }

    fn cwd(&self, cx: &App) -> PathBuf {
        PathBuf::from(&self.session.read(cx).meta.cwd)
    }

    /// Lists and watches the folder while shown; hidden, it stops watching.
    pub fn set_shown(&mut self, shown: bool, cx: &mut Context<FilesView>) {
        if !shown {
            (self.watcher, self._canary, self.polling) = (None, None, None);
            if let Some(file) = &self.file {
                file.update(cx, |file, cx| file.save(cx));
            }
            return;
        }
        self.refresh(cx);
        if self.watcher.is_none() && self.polling.is_none() {
            self.watch(cx);
        }
    }

    /// One recursive native watcher on the folder; a canary write proves it delivers, else the folder is polled.
    fn watch(&mut self, cx: &mut Context<FilesView>) {
        let Ok(root) = self.cwd(cx).canonicalize() else { return };
        let (sender, events) = async_channel::unbounded();
        let watcher = notify::recommended_watcher(move |event| {
            let _ = sender.send_blocking(event);
        })
        .and_then(|mut watcher| watcher.watch(&root, notify::RecursiveMode::Recursive).map(|()| watcher));
        let Ok(watcher) = watcher else {
            self.poll(cx);
            return;
        };
        self.watcher = Some(watcher);
        self.proven = false;
        let canary = root.join(CANARY);
        // A read-only folder takes no canary: no event comes and the folder is polled, which still works.
        let _ = std::fs::write(&canary, b"");
        self._canary = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(CANARY_WAIT).await;
            let _ = this.update(cx, |this, cx| {
                if !this.proven && this.watcher.is_some() {
                    let _ = std::fs::remove_file(&canary);
                    this.watcher = None;
                    this.poll(cx);
                }
            });
        }));
        cx.spawn(async move |this, cx| {
            // Ends when the watcher drops: its handler holds the only sender.
            while let Ok(event) = events.recv().await {
                cx.background_executor().timer(SETTLE).await;
                let mut batch = vec![event];
                while let Ok(event) = events.try_recv() {
                    batch.push(event);
                }
                if this.update(cx, |this, cx| this.changed(&root, batch, cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    fn poll(&mut self, cx: &mut Context<FilesView>) {
        self.polling = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(POLL).await;
                if this.update(cx, |this, cx| this.refresh(cx)).is_err() {
                    break;
                }
            }
        }));
    }

    fn changed(&mut self, root: &Path, batch: Vec<notify::Result<notify::Event>>, cx: &mut Context<FilesView>) {
        if self.watcher.is_none() {
            return;
        }
        let mut relevant = false;
        for event in batch {
            // An error means events were lost: read the folder again.
            let Ok(event) = event else {
                relevant = true;
                continue;
            };
            for path in event.paths {
                let Ok(relative) = path.strip_prefix(root) else { continue };
                let relative = relative.to_string_lossy();
                if let Some(file) = self.file.clone().filter(|file| file.read(cx).path.as_str() == relative.as_ref()) {
                    file.update(cx, |file, cx| file.disk_changed(cx));
                }
                if relative == CANARY {
                    if !self.proven {
                        self.proven = true;
                        let _ = std::fs::remove_file(&path);
                    }
                } else if !skipped(&relative, &self.ignored) {
                    relevant = true;
                }
            }
        }
        if relevant {
            self.refresh(cx);
        }
    }

    /// Lists the folder's files and their git status off the UI thread, one read at a time.
    pub fn refresh(&mut self, cx: &mut Context<FilesView>) {
        if self.reading {
            self.pending = true;
            return;
        }
        let cwd = self.cwd(cx);
        self.reading = true;
        let read = cx.background_spawn({
            let cwd = cwd.clone();
            async move { read(&cwd) }
        });
        cx.spawn(async move |this, cx| {
            let listed = read.await;
            let _ = this.update(cx, |this, cx| {
                this.reading = false;
                match listed {
                    Ok(listing) => {
                        this.error = None;
                        this.show(listing, cx);
                    }
                    // Dropping the watcher closes its channel, which ends its loop.
                    Err(_) if !cwd.exists() => {
                        (this.watcher, this._canary, this.polling, this.pending) = (None, None, None, false);
                        this.error = Some(format!("{} was removed.", cwd.display()).into());
                        this.tree.update(cx, |tree, cx| tree.set_items(Vec::new(), cx));
                    }
                    Err(error) => this.error = Some(error.into()),
                }
                if std::mem::take(&mut this.pending) {
                    this.refresh(cx);
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Keeps the open folders open and the selected row selected across a new listing.
    fn show(&mut self, listing: Listing, cx: &mut Context<FilesView>) {
        self.tree.update(cx, |tree, cx| {
            let mut open = HashSet::new();
            let mut ix = 0;
            while let Some(entry) = tree.entry(ix) {
                if entry.is_folder() && entry.is_expanded() {
                    open.insert(entry.item().id.to_string());
                }
                ix += 1;
            }
            let selected = tree.selected_item().map(|item| item.id.clone());
            // On the UI thread: a tree item holds an Rc, so it cannot be built on another.
            tree.set_items(file_tree(&listing.paths, &|folder| open.contains(folder)), cx);
            if let Some(selected) = selected {
                let ix = tree.index_of(&selected);
                tree.set_selected_index(ix, cx);
            }
        });
        (self.changes, self.ignored) = (listing.changes, listing.ignored);
    }

    /// Opens `path` in the editor in the tree's place, at 0-based `line`, or in the system's app when the editor cannot
    /// show it.
    pub fn open_file(&mut self, path: &str, line: u32, window: &mut Window, cx: &mut Context<FilesView>) {
        let root = self.cwd(cx);
        if !crate::ui::editor::opens_here(&root.join(path)) {
            open(root.join(path), cx);
            return;
        }
        match FileView::open(&root, path, self.session.clone(), window, cx) {
            Ok(file) => {
                let editor = file.read(cx).editor.clone();
                editor.update(cx, |editor, cx| editor.set_cursor_position(gpui_kit::base::input::Position::new(line, 0), window, cx));
                self.file = Some(file);
            }
            Err(error) => self.error = Some(error.into()),
        }
        cx.notify();
    }

    #[cfg(test)]
    pub fn shown_file(&self, cx: &App) -> Option<String> {
        self.file.as_ref().map(|file| file.read(cx).path.clone())
    }

    /// Back to the tree, with `folder` (`src/ui/`, or empty for the top) revealed.
    fn close_file(&mut self, folder: &str, cx: &mut Context<FilesView>) {
        if let Some(file) = self.file.take() {
            file.update(cx, |file, cx| file.save(cx));
        }
        if !folder.is_empty() {
            let folder = SharedString::from(folder.to_string());
            self.tree.update(cx, |tree, cx| tree.reveal_item(&folder, ScrollStrategy::Top, cx));
        }
        cx.notify();
    }

    /// Copies dropped files and folders into `folder` of the session's folder, never over a file already there.
    fn upload(&mut self, paths: &[PathBuf], folder: &str, cx: &mut Context<FilesView>) {
        let target = self.cwd(cx).join(folder);
        let paths = paths.to_vec();
        let copy = cx.background_spawn(async move {
            let output = std::process::Command::new("cp").arg("-Rn").args(&paths).arg(&target).output().map_err(|error| error.to_string())?;
            if output.status.success() { Ok(()) } else { Err(String::from_utf8_lossy(&output.stderr).trim().to_string()) }
        });
        cx.spawn(async move |this, cx| {
            let copied = copy.await;
            let _ = this.update(cx, |this, cx| {
                match copied {
                    Ok(()) => this.refresh(cx),
                    Err(error) => this.error = Some(format!("Cannot copy the dropped files: {error}").into()),
                }
                cx.notify();
            });
        })
        .detach();
    }
}

/// True for a write the listing cannot show: inside `.git` (but the index and HEAD, which change the status), or in
/// an ignored file or folder.
fn skipped(path: &str, ignored: &[String]) -> bool {
    if let Some(inside) = path.strip_prefix(".git/") {
        return !matches!(inside, "index" | "HEAD");
    }
    path == ".git" || ignored.iter().any(|ignored| path == ignored.trim_end_matches('/') || (ignored.ends_with('/') && path.starts_with(ignored.as_str())))
}

/// The listing, the status of each changed file, and what git ignores. Outside a repository every file under `cwd`.
pub fn read(cwd: &Path) -> Result<Listing, String> {
    let paths = list(cwd)?;
    let Ok(status) = workspace::git(cwd, &["status", "--porcelain=v1", "-z", "--untracked-files=all", "--no-renames"]) else {
        return Ok(Listing { paths, changes: HashMap::new(), ignored: vec!["node_modules/".into()] });
    };
    let changes = status.split('\0').filter(|entry| entry.len() > 3).map(|entry| (entry[3..].to_string(), Change::from_xy(entry.as_bytes()[0], entry.as_bytes()[1]))).collect();
    let ignored = workspace::git(cwd, &["ls-files", "-z", "--others", "--ignored", "--exclude-standard", "--directory"])?;
    Ok(Listing { paths, changes, ignored: ignored.split('\0').filter(|path| !path.is_empty()).map(String::from).collect() })
}

/// Tracked files and untracked ones not ignored, dot folders such as `.claude/` and `.agents/` included. Outside a
/// repository, such as a scratch session's folder, every file under `cwd`.
pub fn list(cwd: &Path) -> Result<Vec<String>, String> {
    let listed = match workspace::git(cwd, &["ls-files", "-z", "--cached", "--others", "--exclude-standard"]) {
        Ok(listed) => listed,
        Err(_) if workspace::repo_of(cwd).is_err() => return walk(cwd),
        Err(error) => return Err(error),
    };
    let mut paths: Vec<String> = listed.split('\0').filter(|path| !path.is_empty() && *path != CANARY).map(String::from).collect();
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
        let cwd = self.cwd(cx);
        let muted = theme.muted_foreground;
        let view = cx.entity().downgrade();
        let changes = self.changes.clone();
        let files = tree(&self.tree, move |ix, entry, selected, _, cx| {
            let item = entry.item();
            let change = changes.get(item.id.as_str()).copied();
            let icon = match (entry.is_folder(), entry.is_expanded()) {
                (true, true) => IconName::FolderOpen,
                (true, false) => IconName::FolderClosed,
                _ if item.id.ends_with(".md") || item.id.ends_with(".txt") => IconName::FileText,
                _ => IconName::File,
            };
            let label = div().flex_1().truncate().when_some(change, |label, change| label.text_color(change.color(cx))).child(item.label.clone());
            let row = ListItem::new(ix).selected(selected).pl(px(10. + 18. * entry.depth() as f32)).child(
                h_flex()
                    .w_full()
                    .gap_2()
                    .min_w_0()
                    .text_size(TEXT)
                    .child(Icon::new(icon).size_4().text_color(muted))
                    .child(label)
                    .when_some(change, |row, change| row.child(div().pr_2().text_xs().text_color(change.color(cx)).child(change.letter()))),
            );
            if entry.is_folder() {
                let (view, folder) = (view.clone(), item.id.to_string());
                return row.on_drop(move |paths: &ExternalPaths, _, cx| {
                    let _ = view.update(cx, |view, cx| view.upload(paths.paths(), &folder, cx));
                    cx.stop_propagation();
                });
            }
            let (view, path) = (view.clone(), item.id.to_string());
            row.on_click(move |_, window, cx| {
                let _ = view.update(cx, |view, cx| view.open_file(&path, 0, window, cx));
            })
        })
        .context_menu({
            move |_, entry, menu, _, _| {
                let relative = entry.item().id.trim_end_matches('/').to_string();
                let path = cwd.join(&relative);
                let copy = |text: String| move |_: &ClickEvent, _: &mut Window, cx: &mut App| cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
                let menu = if entry.is_folder() {
                    menu
                } else {
                    menu.item(PopupMenuItem::new("Open with the default app").icon(IconName::ExternalLink).on_click({
                        let path = path.clone();
                        move |_, _, cx| open(path.clone(), cx)
                    }))
                };
                menu.item(PopupMenuItem::new(if cfg!(target_os = "macos") { "Reveal in Finder" } else { "Show in folder" }).icon(IconName::FolderOpen).on_click({
                    let path = path.clone();
                    move |_, _, cx| reveal(path.clone(), cx)
                }))
                .separator()
                .item(PopupMenuItem::new("Copy path").icon(IconName::Copy).on_click(copy(path.to_string_lossy().into_owned())))
                .item(PopupMenuItem::new("Copy relative path").icon(IconName::Copy).on_click(copy(relative)))
            }
        });
        v_flex()
            .id("files-tab")
            .size_full()
            .child(
                h_flex().px_2().py_1().gap_1().text_size(TEXT).child(self.breadcrumbs(cx)).when(self.file.is_none(), |this| {
                    this.child(ui::button("files-refresh", Variant::Ghost, "Refresh").disabled(self.reading).on_click(cx.listener(|this, _, _, cx| this.refresh(cx))))
                }),
            )
            .when_some(self.error.clone(), |this, error| this.child(div().px_2().child(ui::Alert::new("files-error", Tone::Danger, error))))
            .child(div().flex_1().min_h_0().map(|this| match &self.file {
                Some(file) => this.child(file.clone()),
                None => this.child(files),
            }))
            .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| this.upload(paths.paths(), "", cx)))
    }
}

impl FilesView {
    /// "Files", then each folder of the open file and its name; a click on one goes back to the tree there.
    fn breadcrumbs(&self, cx: &mut Context<FilesView>) -> Div {
        let muted = cx.theme().muted_foreground;
        let crumb = |id: String, label: String, folder: String, cx: &mut Context<FilesView>| {
            div()
                .id(SharedString::from(id))
                .text_color(muted)
                .cursor_pointer()
                .hover(|style| style.text_color(cx.theme().foreground))
                .child(label)
                .on_click(cx.listener(move |this, _, _, cx| this.close_file(&folder, cx)))
        };
        let mut crumbs = h_flex().flex_1().min_w_0().gap_1().overflow_hidden().child(crumb("files-crumb".into(), "Files".into(), String::new(), cx));
        let Some(file) = &self.file else { return crumbs };
        let path = file.read(cx).path.clone();
        let mut parts: Vec<&str> = path.split('/').collect();
        let name = parts.pop().unwrap_or_default().to_string();
        let mut folder = String::new();
        for part in parts {
            folder.push_str(part);
            folder.push('/');
            crumbs = crumbs.child(div().text_color(muted).child("/")).child(crumb(format!("files-crumb-{folder}"), part.to_string(), folder.clone(), cx));
        }
        crumbs.child(div().text_color(muted).child("/")).child(div().truncate().child(name))
    }
}

fn open(file: PathBuf, cx: &mut App) {
    cx.background_spawn(async move {
        if let Err(error) = opener(&file).status() {
            eprintln!("ade: cannot open {}: {error}", file.display());
        }
    })
    .detach();
}

fn reveal(path: PathBuf, cx: &mut App) {
    let mut command = std::process::Command::new(OPEN);
    match cfg!(target_os = "macos") {
        true => command.arg("-R").arg(&path),
        false => command.arg(path.parent().unwrap_or(&path)),
    };
    cx.background_spawn(async move {
        if let Err(error) = command.status() {
            eprintln!("ade: cannot show {}: {error}", path.display());
        }
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use gpui_kit::AppContext as _;

    use super::{Change, FilesView, file_tree, list, opener};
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

    /// A Files view of a fresh repository holding a committed `a.txt`, shown, with its store kept apart from it.
    fn shown_repo(name: &str, cx: &mut gpui_kit::TestAppContext) -> (std::path::PathBuf, gpui_kit::Entity<FilesView>) {
        let base = std::env::temp_dir().join(format!("ade-m11-files-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let repo = base.join("repo");
        std::fs::create_dir_all(&repo).unwrap();
        let git = |args: &[&str]| crate::workspace::git(&repo, args).unwrap();
        git(&["init", "-q"]);
        std::fs::write(repo.join("a.txt"), "a\n").unwrap();
        std::fs::write(repo.join(".gitignore"), "target/\n").unwrap();
        git(&["add", "."]);
        git(&["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-qm", "a"]);
        let store = Rc::new(RefCell::new(Store::open(&base.join("store")).unwrap()));
        let session = cx.new(|cx| Session::open(store, Session::new_meta(&repo.to_string_lossy(), Vec::new()), cx).unwrap());
        let view = cx.new(|cx| FilesView::new(session, cx));
        view.update(cx, |view, cx| view.set_shown(true, cx));
        (repo, view)
    }

    /// Runs the window's tasks against the watcher's real thread until `done` holds.
    fn wait_for(cx: &mut gpui_kit::TestAppContext, done: impl Fn(&mut gpui_kit::TestAppContext) -> bool) -> bool {
        for _ in 0..400 {
            if done(cx) {
                return true;
            }
            cx.executor().advance_clock(std::time::Duration::from_millis(16));
            cx.run_until_parked();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        false
    }

    #[gpui_kit::test]
    fn a_file_written_on_disk_shows_in_the_tree_with_its_git_status(cx: &mut gpui_kit::TestAppContext) {
        cx.executor().allow_parking();
        let (repo, view) = shown_repo("live", cx);
        assert!(wait_for(cx, |cx| view.read_with(cx, |view, cx| view.tree.read(cx).index_of(&"a.txt".into()).is_some())), "the first listing never came");
        std::fs::write(repo.join("new.txt"), "new\n").unwrap();
        std::fs::write(repo.join("a.txt"), "changed\n").unwrap();
        let status = |cx: &mut gpui_kit::TestAppContext, path: &str| view.read_with(cx, |view, _| view.changes.get(path).copied());
        let listed = wait_for(cx, |cx| view.read_with(cx, |view, cx| view.tree.read(cx).index_of(&"new.txt".into()).is_some()) && status(cx, "a.txt").is_some());
        assert!(listed, "the written files never showed");
        assert_eq!((status(cx, "new.txt"), status(cx, "a.txt")), (Some(Change::Untracked), Some(Change::Modified)));
        assert!(!repo.join(super::CANARY).exists(), "the canary was left in the folder");
        let _ = std::fs::remove_dir_all(repo.parent().unwrap());
    }

    #[gpui_kit::test]
    fn removing_the_watched_folder_closes_the_watcher_cleanly(cx: &mut gpui_kit::TestAppContext) {
        cx.executor().allow_parking();
        let (repo, view) = shown_repo("removed", cx);
        assert!(wait_for(cx, |cx| view.read_with(cx, |view, _| view.proven)), "the canary never came through the watcher");
        std::fs::remove_dir_all(&repo).unwrap();
        let closed = wait_for(cx, |cx| view.read_with(cx, |view, _| view.watcher.is_none() && view.polling.is_none() && view.error.is_some()));
        assert!(closed, "the watcher outlived its folder");
        assert!(view.read_with(cx, |view, cx| view.tree.read(cx).entry(0).is_none()), "the removed folder's files are still listed");
        let _ = std::fs::remove_dir_all(repo.parent().unwrap());
    }

    #[test]
    fn writes_in_git_internals_and_ignored_folders_are_skipped() {
        let ignored = ["target/".to_string(), "debug.log".to_string()];
        for path in [".git/objects/ab/cd", ".git", "target/debug/ade", "debug.log"] {
            assert!(super::skipped(path, &ignored), "{path} was not skipped");
        }
        for path in [".git/index", ".git/HEAD", "src/main.rs", "targets.txt"] {
            assert!(!super::skipped(path, &ignored), "{path} was skipped");
        }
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

    #[cfg(unix)]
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
        assert_eq!(shape(&file_tree(&paths, &|_| true)), ["src/", "src/ui/", "src/ui/a.rs", "src/a.rs", "src/b.rs", "README.md", "src"]);
    }
}
