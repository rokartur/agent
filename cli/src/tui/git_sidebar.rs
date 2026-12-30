//! /git: a column right of the session listing every repository under the working directory, each of their worktrees,
//! and the files changed in each against HEAD. A file opens its diff in place of the transcript.

use super::*;

/// The sidebar's columns, its separator not included.
const WIDTH: usize = 32;
/// The session keeps this many columns; a narrower terminal hides the sidebar.
const MIN_MAIN: usize = 80;
/// Directories never searched for nested repositories.
const SKIPPED_DIRS: [&str; 3] = ["node_modules", "target", "vendor"];
/// Larger untracked files show without a line count: counting reads the whole file on every refresh.
const COUNTED_BYTES: u64 = 1 << 20;
/// The sidebar runs git in repositories the user never opened, so their config must not start a program. It takes no
/// lock that a `git commit` run meanwhile would fail on.
const GIT_GUARDS: [&str; 4] = ["--no-optional-locks", "-c", "core.fsmonitor=false", "--literal-pathspecs"];
/// Checkouts read at once: each runs two git processes that walk its tree.
const PARALLEL_READS: usize = 8;

#[derive(Default)]
pub(super) struct GitSidebar {
    pub open: bool,
    pub focused: bool,
    /// When to read the checkouts again; None while a read runs or the sidebar is closed.
    pub due: Option<Instant>,
    /// The earlier read while a terminal may have focus.
    pub seen_due: Option<Instant>,
    pub index: usize,
    /// None until the first read after opening.
    pub checkouts: Option<Vec<Checkout>>,
    /// Checkouts whose files are hidden, by path.
    pub collapsed: HashSet<PathBuf>,
    /// The checkout and file whose diff fills the main area.
    pub showing: Option<(PathBuf, Changed)>,
}

/// One worktree of a repository and its changes against HEAD.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Checkout {
    pub repo: String,
    pub branch: String,
    pub path: PathBuf,
    /// A linked worktree, not the repository's main checkout.
    pub linked: bool,
    /// Tells the folder from another one put in its place.
    pub created: Option<SystemTime>,
    pub files: Vec<Changed>,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Changed {
    pub path: String,
    /// The two-letter code from `git status --porcelain`, "??" for an untracked file.
    pub status: String,
    /// Lines added and removed against HEAD; None for a binary file or a large untracked one.
    pub lines: Option<(u64, u64)>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Row {
    Checkout(usize),
    File(usize, usize),
}

/// Every checkout of the repository `cwd` is in and of the repositories up to two levels below it, each repository's
/// main checkout first, then its linked worktrees.
pub(super) fn read_checkouts(cwd: &Path) -> Vec<Checkout> {
    let mut roots = Vec::new();
    if let Some(top) = git_output(cwd, &["rev-parse", "--show-toplevel"]) {
        roots.push(PathBuf::from(top.trim()));
    }
    nested_repos(cwd, 2, &mut roots);
    let mut checkouts: Vec<Checkout> = Vec::new();
    for root in roots {
        let Ok((worktrees, _)) = worktree::list(&root) else { continue };
        let repo = worktrees.first().and_then(|main| main.path.file_name()).map_or_else(String::new, |name| name.to_string_lossy().into_owned());
        for (n, worktree) in worktrees.into_iter().enumerate() {
            if checkouts.iter().any(|checkout| checkout.path == worktree.path) || !worktree.path.is_dir() {
                continue;
            }
            checkouts.push(Checkout { repo: repo.clone(), branch: worktree.branch, created: created(&worktree.path), path: worktree.path, linked: n > 0, files: Vec::new() });
        }
    }
    for batch in checkouts.chunks_mut(PARALLEL_READS) {
        std::thread::scope(|scope| {
            for checkout in batch {
                scope.spawn(|| checkout.files = changed_files(&checkout.path));
            }
        });
    }
    // A worktree or repository inside a checkout shows there as an untracked directory, often a parent such as
    // `.agents/`; it has its own rows.
    let paths: Vec<PathBuf> = checkouts.iter().map(|checkout| checkout.path.clone()).collect();
    for checkout in &mut checkouts {
        checkout.files.retain(|file| !file.path.ends_with('/') || !paths.iter().any(|path| path.starts_with(checkout.path.join(&file.path))));
    }
    checkouts
}

pub(super) fn created(folder: &Path) -> Option<SystemTime> {
    folder.metadata().ok()?.created().ok()
}

/// Directories holding a `.git` under `dir`, `depth` levels down; hidden and dependency directories are skipped.
fn nested_repos(dir: &Path, depth: usize, found: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let mut dirs: Vec<PathBuf> = entries.flatten().filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir())).map(|entry| entry.path()).collect();
    dirs.sort();
    for path in dirs {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        if name.starts_with('.') || SKIPPED_DIRS.contains(&name.as_ref()) {
            continue;
        }
        if path.join(".git").exists() {
            // git reports real paths, so a symlinked folder still matches its worktree list.
            found.push(crate::process::canonicalize(&path).unwrap_or(path));
        } else if depth > 1 {
            nested_repos(&path, depth - 1, found);
        }
    }
}

fn changed_files(checkout: &Path) -> Vec<Changed> {
    // An untracked directory stays one row, so an unignored build folder does not list thousands of files.
    let status = git_output(checkout, &["status", "--porcelain=v1", "-z", "--no-renames", "--untracked-files=normal"]).unwrap_or_default();
    let numstat = git_output(checkout, &["diff", "--no-ext-diff", "--no-textconv", "--numstat", "-z", "--no-renames", "HEAD"]).unwrap_or_default();
    let mut files = parse_status(&status, &numstat);
    for file in files.iter_mut().filter(|file| file.status == "??" && !file.path.ends_with('/')) {
        let path = checkout.join(&file.path);
        if std::fs::metadata(&path).is_ok_and(|meta| meta.len() <= COUNTED_BYTES) {
            file.lines = std::fs::read(&path).ok().filter(|bytes| !bytes.contains(&0)).map(|bytes| (bytes.iter().filter(|&&b| b == b'\n').count() as u64, 0));
        }
    }
    files
}

/// The files `git status --porcelain=v1 -z --no-renames` lists, with their line counts from `git diff --numstat -z`.
pub(super) fn parse_status(status: &str, numstat: &str) -> Vec<Changed> {
    let mut counts = HashMap::new();
    for entry in numstat.split('\0').filter(|entry| !entry.is_empty()) {
        let mut columns = entry.splitn(3, '\t');
        let (Some(added), Some(removed), Some(path)) = (columns.next(), columns.next(), columns.next()) else { continue };
        counts.insert(path, added.parse().ok().zip(removed.parse().ok()));
    }
    let mut files = Vec::new();
    for entry in status.split('\0').filter(|entry| entry.len() > 3) {
        let (code, path) = entry.split_at(3);
        let lines = counts.get(path).copied().flatten();
        files.push(Changed { path: path.to_string(), status: code.trim_end().to_string(), lines });
    }
    files
}

fn git_output(cwd: &Path, args: &[&str]) -> Option<String> {
    let output = crate::process::command("git").args(GIT_GUARDS).args(args).current_dir(cwd).stderr(std::process::Stdio::null()).output().ok()?;
    output.status.success().then(|| String::from_utf8_lossy(&output.stdout).into_owned())
}

/// `file`'s diff against HEAD in `checkout`; an untracked file shows as all added.
pub(super) fn file_diff(checkout: &Path, file: &Changed) -> FileChange {
    let args: &[&str] = if file.status == "??" {
        &["diff", "--no-ext-diff", "--no-textconv", "--no-index", "--", "/dev/null", &file.path]
    } else {
        &["diff", "--no-ext-diff", "--no-textconv", "HEAD", "--", &file.path]
    };
    // --no-index exits 1 when the files differ, so the output counts whatever the status.
    let diff = crate::process::command("git")
        .args(GIT_GUARDS)
        .args(args)
        .current_dir(checkout)
        .stderr(std::process::Stdio::null())
        .output()
        .map(|output| String::from_utf8_lossy(&output.stdout).into_owned())
        .unwrap_or_default();
    FileChange { path: file.path.clone(), diff }
}

pub(super) fn rows(checkouts: &[Checkout], collapsed: &HashSet<PathBuf>) -> Vec<Row> {
    let mut rows = Vec::new();
    for (n, checkout) in checkouts.iter().enumerate() {
        rows.push(Row::Checkout(n));
        if !collapsed.contains(&checkout.path) {
            rows.extend((0..checkout.files.len()).map(|file| Row::File(n, file)));
        }
    }
    rows
}

/// "…/tui/mod.rs": the end of `path` that fits `max` columns, so the file name stays.
fn path_tail(path: &str, max: usize) -> String {
    if width(path) <= max {
        return path.to_string();
    }
    let mut tail: String = path
        .chars()
        .rev()
        .scan(0, |used, c| {
            *used += width(c.encode_utf8(&mut [0; 4]));
            (*used < max).then_some(c)
        })
        .collect();
    tail.push('…');
    tail.chars().rev().collect()
}

/// The checkout the session runs in: the deepest one holding `cwd`, since a worktree or a nested repository can sit
/// inside another checkout.
fn here(checkouts: &[Checkout], cwd: &Path) -> Option<usize> {
    let cwd = crate::process::canonicalize(cwd).ok()?;
    (0..checkouts.len()).filter(|&n| cwd.starts_with(&checkouts[n].path)).max_by_key(|&n| checkouts[n].path.components().count())
}

/// File names come from the disk, so they could carry escape codes.
fn printable(text: &str) -> String {
    text.chars().filter(|c| !c.is_control()).collect()
}

impl App {
    /// Columns the sidebar takes from a frame `width` wide, its separator included; 0 when it does not show.
    pub(super) fn git_sidebar_columns(&self, width: usize) -> usize {
        if self.git_sidebar.open && width >= WIDTH + 1 + MIN_MAIN { WIDTH + 1 } else { 0 }
    }

    /// /git: opens the sidebar with the keys in it, or moves the keys back into it.
    pub(super) fn open_git_sidebar(&mut self) {
        if !self.git_sidebar.open {
            self.git_sidebar.checkouts = None;
            self.git_sidebar.due = Some(Instant::now());
        }
        self.git_sidebar.open = true;
        self.git_sidebar.focused = true;
        if self.size.0 + self.git_sidebar_shown < WIDTH + 1 + MIN_MAIN {
            self.hint = Some((format!("The git sidebar needs a terminal {} columns wide.", WIDTH + 1 + MIN_MAIN), Instant::now()));
        }
    }

    fn close_git_sidebar(&mut self) {
        self.close_git_diff();
        self.git_sidebar = GitSidebar { collapsed: std::mem::take(&mut self.git_sidebar.collapsed), ..Default::default() };
    }

    fn close_git_diff(&mut self) {
        if self.git_sidebar.showing.take().is_some() && matches!(self.panel, Some(Panel::Diff { .. })) {
            self.panel = None;
        }
    }

    /// A new read of the checkouts: the selection stays on its checkout or file, and an open diff is read again.
    pub(super) fn git_sidebar_read(&mut self, checkouts: Vec<Checkout>) {
        let selected = self.git_sidebar_rows().get(self.git_sidebar.index).map(|row| self.git_row_key(*row));
        self.git_sidebar.checkouts = Some(checkouts);
        let rows = self.git_sidebar_rows();
        let kept = selected.and_then(|key| rows.iter().position(|row| self.git_row_key(*row) == key));
        self.git_sidebar.index = kept.unwrap_or(self.git_sidebar.index).min(rows.len().saturating_sub(1));
        if let Some((checkout, file)) = self.git_sidebar.showing.clone() {
            self.request_git_diff(checkout, file);
        }
    }

    /// What a row stands for, which outlives its position: the checkout's path and the file's path in it.
    fn git_row_key(&self, row: Row) -> (PathBuf, Option<String>) {
        let checkouts = self.git_sidebar.checkouts.as_deref().unwrap_or_default();
        match row {
            Row::Checkout(n) => (checkouts[n].path.clone(), None),
            Row::File(n, file) => (checkouts[n].path.clone(), Some(checkouts[n].files[file].path.clone())),
        }
    }

    /// Reads and draws `file`'s diff off the UI thread: a lockfile's diff takes git and the highlighter a while.
    fn request_git_diff(&mut self, checkout: PathBuf, file: Changed) {
        self.git_sidebar.showing = Some((checkout.clone(), file.clone()));
        let events = self.events.clone();
        let codes = hidden::are_shown();
        std::thread::spawn(move || {
            hidden::set_shown(codes);
            let change = file_diff(&checkout, &file);
            let lines = diff::diff_lines(&change);
            let _ = events.send(Msg::GitDiff { checkout, change, lines, codes });
        });
    }

    /// A diff drawn off the UI thread: shown when it is still the selected file and nothing else took the main area.
    pub(super) fn git_diff_drawn(&mut self, checkout: PathBuf, change: FileChange, lines: Vec<Line>, codes: bool) {
        let Some((showing, file)) = &self.git_sidebar.showing else { return };
        if *showing != checkout || file.path != change.path {
            return;
        }
        // The setting changed while it was drawn.
        if codes != hidden::are_shown() {
            let file = file.clone();
            return self.request_git_diff(checkout, file);
        }
        match self.panel.as_mut() {
            Some(Panel::Diff { files, lines: shown, .. }) if files[0].path == change.path => {
                if files[0].diff != change.diff {
                    (files[0], *shown) = (change, lines);
                }
            }
            Some(Panel::Diff { .. }) | None => self.panel = Some(Panel::Diff { files: vec![change], index: 0, scroll: DIFF_TOP, lines }),
            Some(_) => {}
        }
    }

    pub(super) fn git_sidebar_view(&self, height: usize) -> Vec<Line> {
        let sidebar = &self.git_sidebar;
        let title = span(" Changes", if sidebar.focused { BRIGHT.bold() } else { MUTED.bold() });
        let mut lines: Vec<Line> = vec![vec![title]];
        let reveal = self.keymap.keys_label(keybindings::Action::GitReveal).to_lowercase();
        let hint = if sidebar.focused { format!(" enter diff  {reveal} folder  q close") } else { " /git to focus".into() };
        let visible = height.saturating_sub(2).max(1);
        match &sidebar.checkouts {
            None => lines.push(vec![span(" Reading git…", DIM)]),
            Some(checkouts) if checkouts.is_empty() => lines.push(vec![span(" No git repository here.", DIM)]),
            Some(checkouts) => {
                let rows = rows(checkouts, &sidebar.collapsed);
                let here = here(checkouts, &self.cwd);
                let offset = (sidebar.index + 1).saturating_sub(visible);
                for (n, row) in rows.iter().enumerate().skip(offset).take(visible) {
                    let mut line = self.git_sidebar_row(checkouts, *row, here);
                    if sidebar.focused && n == sidebar.index {
                        line.push(span(" ".repeat(WIDTH.saturating_sub(line_width(&line))), PLAIN));
                        for piece in &mut line {
                            piece.style = piece.style.on(238);
                        }
                    }
                    lines.push(line);
                }
            }
        }
        lines.resize(height.saturating_sub(1), Vec::new());
        lines.push(vec![span(hint, DIM)]);
        lines.into_iter().map(|line| truncate(&line, WIDTH)).collect()
    }

    fn git_sidebar_row(&self, checkouts: &[Checkout], row: Row, here: Option<usize>) -> Line {
        let fill = |left: Line, right: Line| {
            let mut line = truncate(&left, WIDTH.saturating_sub(line_width(&right) + 1));
            line.push(span(" ".repeat(WIDTH.saturating_sub(line_width(&line) + line_width(&right)).max(1)), PLAIN));
            line.extend(right);
            line
        };
        match row {
            Row::Checkout(n) => {
                let checkout = &checkouts[n];
                let fold = if checkout.files.is_empty() {
                    " "
                } else if self.git_sidebar.collapsed.contains(&checkout.path) {
                    "▸"
                } else {
                    "▾"
                };
                let mut left = vec![span(if here == Some(n) { "▌" } else { " " }, SYSTEM), span(fold, DIM), span(printable(&checkout.repo), NOTICE_TEXT.bold()), span(" ", PLAIN)];
                left.push(span(printable(&checkout.branch), if checkout.linked { SYSTEM } else { MUTED }));
                let right = if checkout.files.is_empty() { span("clean", DIM) } else { span(checkout.files.len().to_string(), MUTED) };
                fill(left, vec![right])
            }
            Row::File(n, file) => {
                let file = &checkouts[n].files[file];
                let style = match file.status.trim() {
                    "??" | "A" => OK,
                    status if status.contains('D') => ERROR,
                    _ => WARN,
                };
                let right = match file.lines {
                    Some((added, removed)) => vec![span(format!("+{added}"), OK), span(format!(" -{removed}"), ERROR)],
                    None => Vec::new(),
                };
                let room = WIDTH.saturating_sub(line_width(&right) + 6);
                let left = vec![span(format!("  {:>2} ", file.status.trim()), style), span(path_tail(&printable(&file.path), room), PLAIN)];
                fill(left, right)
            }
        }
    }

    pub(super) fn git_sidebar_key(&mut self, key: KeyEvent) {
        let rows = self.git_sidebar_rows();
        let last = rows.len().saturating_sub(1);
        let index = &mut self.git_sidebar.index;
        match key.code {
            KeyCode::Up => *index = index.saturating_sub(1),
            KeyCode::Down => *index = (*index + 1).min(last),
            KeyCode::Home => *index = 0,
            KeyCode::End => *index = last,
            KeyCode::PageUp | KeyCode::PageDown => {
                if let Some(Panel::Diff { scroll, .. }) = self.panel.as_mut() {
                    *scroll = if key.code == KeyCode::PageUp { scroll.saturating_add(10) } else { scroll.saturating_sub(10) };
                }
                return;
            }
            KeyCode::Enter | KeyCode::Right | KeyCode::Left => {
                if let Some(row) = rows.get(*index).copied() {
                    self.pick_git_row(row, key.code);
                }
                return;
            }
            KeyCode::Esc if self.git_sidebar.showing.is_some() => return self.close_git_diff(),
            KeyCode::Esc => {
                self.git_sidebar.focused = false;
                return;
            }
            KeyCode::Char('q') => return self.close_git_sidebar(),
            _ if self.keymap.is_bound(keybindings::Action::GitReveal, key) => return self.reveal_git_row(),
            _ => return,
        }
        // The open diff follows the selection.
        if self.git_sidebar.showing.is_some()
            && let Some(Row::File(..)) = rows.get(self.git_sidebar.index)
        {
            self.show_git_diff(rows[self.git_sidebar.index]);
        }
    }

    fn git_sidebar_rows(&self) -> Vec<Row> {
        rows(self.git_sidebar.checkouts.as_deref().unwrap_or_default(), &self.git_sidebar.collapsed)
    }

    /// Enter on a file shows its diff, on a checkout folds or unfolds it; Left folds and Right unfolds.
    fn pick_git_row(&mut self, row: Row, code: KeyCode) {
        match row {
            Row::File(..) if code == KeyCode::Enter => self.show_git_diff(row),
            Row::File(..) => {}
            Row::Checkout(n) => {
                let path = self.git_sidebar.checkouts.as_ref().expect("rows come from the checkouts")[n].path.clone();
                let collapsed = &mut self.git_sidebar.collapsed;
                let fold = match code {
                    KeyCode::Left => true,
                    KeyCode::Right => false,
                    _ => !collapsed.contains(&path),
                };
                if fold {
                    collapsed.insert(path);
                } else {
                    collapsed.remove(&path);
                }
            }
        }
    }

    /// Opens the selected checkout in the file manager of the terminal's computer, or shows the selected file in its folder.
    pub(super) fn reveal_git_row(&mut self) {
        let Some(row) = self.git_sidebar_rows().get(self.git_sidebar.index).copied() else { return };
        let (Row::Checkout(n) | Row::File(n, _)) = row;
        let checkout = &self.git_sidebar.checkouts.as_ref().expect("rows come from the checkouts")[n];
        if !checkout.path.is_dir() || created(&checkout.path) != checkout.created {
            self.hint = Some((format!("{} was removed or replaced", checkout.path.display()), Instant::now()));
            return;
        }
        let path = match row {
            Row::Checkout(_) => checkout.path.clone(),
            Row::File(_, file) => checkout.path.join(checkout.files[file].path.trim_end_matches('/')),
        };
        // A deleted file's folder can be gone with it.
        let shown = path.ancestors().find(|path| path.symlink_metadata().is_ok()).expect("the checkout is there");
        let select = shown != checkout.path;
        self.ask_terminal(json!({"reveal": shown, "select": select}));
    }

    fn show_git_diff(&mut self, row: Row) {
        let Row::File(n, file) = row else { return };
        let checkout = &self.git_sidebar.checkouts.as_ref().expect("rows come from the checkouts")[n];
        let (path, file) = (checkout.path.clone(), checkout.files[file].clone());
        self.request_git_diff(path, file);
    }

    /// A click or wheel in the sidebar, `mouse.row` counted from its top: focuses it and picks the row.
    pub(super) fn git_sidebar_mouse(&mut self, mouse: MouseEvent) {
        let rows = self.git_sidebar_rows();
        let last = rows.len().saturating_sub(1);
        match mouse.kind {
            MouseEventKind::ScrollUp => self.git_sidebar.index = self.git_sidebar.index.saturating_sub(1),
            MouseEventKind::ScrollDown => self.git_sidebar.index = (self.git_sidebar.index + 1).min(last),
            MouseEventKind::Down(MouseButton::Left) => {
                self.git_sidebar.focused = true;
                let visible = self.size.1.saturating_sub(2).max(1);
                let offset = (self.git_sidebar.index + 1).saturating_sub(visible);
                let Some(n) = usize::from(mouse.row).checked_sub(1).map(|row| row + offset) else { return };
                let Some(row) = rows.get(n).copied() else { return };
                self.git_sidebar.index = n;
                self.pick_git_row(row, KeyCode::Enter);
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_status_pairs_files_with_their_line_counts() {
        let status = " M src/a.rs\0D  old.rs\0?? new file.txt\0M  logo.png\0?? .agents/worktrees/feat/\0";
        let numstat = "3\t1\tsrc/a.rs\x000\t9\told.rs\0-\t-\tlogo.png\0";
        let files = parse_status(status, numstat);
        let changed = |path: &str, status: &str, lines| Changed { path: path.into(), status: status.into(), lines };
        assert_eq!(
            files,
            [
                changed("src/a.rs", " M", Some((3, 1))),
                changed("old.rs", "D", Some((0, 9))),
                changed("new file.txt", "??", None),
                changed("logo.png", "M", None),
                changed(".agents/worktrees/feat/", "??", None)
            ]
        );
    }

    #[test]
    fn path_tail_keeps_the_file_name() {
        assert_eq!(path_tail("src/tui/mod.rs", 20), "src/tui/mod.rs");
        assert_eq!(path_tail("source/src/tui/mod.rs", 12), "…/tui/mod.rs");
    }

    #[test]
    fn a_diff_drawn_off_the_ui_thread_shows_hidden_characters_the_way_the_session_does() {
        let home = std::env::temp_dir().join(format!("agent-git-sidebar-hidden-{}", std::process::id()));
        let mut app = crate::tui::tests::test_app(&home);
        let (events, drawn) = std::sync::mpsc::channel();
        app.events = events;
        std::fs::write(home.join("a.txt"), "run\u{200B}it\n").unwrap();
        for (shown, code) in [(false, "run\u{200B}it"), (true, "runU+200Bit")] {
            app.settings.show_hidden_characters = shown;
            app.frame(80, 20);
            app.request_git_diff(home.clone(), Changed { path: "a.txt".into(), status: "??".into(), lines: None });
            let Ok(Msg::GitDiff { lines, .. }) = drawn.recv_timeout(Duration::from_secs(30)) else { panic!("the diff never came") };
            assert!(lines.iter().any(|line| text_in(line, 0, usize::MAX).ends_with(code)), "{lines:?}");
        }
        // Drawn with the codes and back once they are off: drawn again instead of shown.
        let file = Changed { path: "a.txt".into(), status: "??".into(), lines: None };
        app.git_sidebar.showing = Some((home.clone(), file.clone()));
        app.settings.show_hidden_characters = false;
        app.frame(80, 20);
        app.git_diff_drawn(home.clone(), file_diff(&home, &file), Vec::new(), true);
        assert!(app.panel.is_none());
        assert!(matches!(drawn.recv_timeout(Duration::from_secs(30)), Ok(Msg::GitDiff { codes: false, .. })));
        std::fs::remove_dir_all(&home).ok();
    }

    #[test]
    fn read_checkouts_lists_nested_repositories_and_their_worktrees() {
        let root = std::env::temp_dir().join(format!("agent-git-sidebar-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let git = |cwd: &Path, args: &[&str]| assert!(crate::process::command("git").args(args).current_dir(cwd).output().unwrap().status.success(), "git {args:?}");
        for repo in ["api", "apps/web"] {
            let dir = root.join(repo);
            std::fs::create_dir_all(&dir).unwrap();
            git(&dir, &["init", "-q", "-b", "main"]);
            std::fs::write(dir.join("a.txt"), "one\n").unwrap();
            git(&dir, &["add", "."]);
            git(&dir, &["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-qm", "init"]);
        }
        std::fs::write(root.join("api/a.txt"), "one\ntwo\n").unwrap();
        std::fs::write(root.join("api/b.txt"), "new\n").unwrap();
        std::fs::create_dir_all(root.join("api/dist")).unwrap();
        std::fs::write(root.join("api/dist/x.js"), "x\n").unwrap();
        std::fs::write(root.join("api/dist/y.js"), "y\n").unwrap();
        git(&root.join("api"), &["worktree", "add", "-q", "-b", "feat", "trees/feat"]);
        std::fs::create_dir_all(root.join("node_modules/dep/.git")).unwrap();

        let checkouts = read_checkouts(&root);
        std::fs::remove_dir_all(&root).ok();

        let summary: Vec<(&str, &str, bool, usize)> = checkouts.iter().map(|c| (c.repo.as_str(), c.branch.as_str(), c.linked, c.files.len())).collect();
        assert_eq!(summary, [("api", "main", false, 3), ("api", "feat", true, 0), ("web", "main", false, 0)], "the worktree inside api is no file of api");
        let changed = |path: &str, status: &str, lines| Changed { path: path.into(), status: status.into(), lines };
        assert_eq!(checkouts[0].files, [changed("a.txt", " M", Some((1, 0))), changed("b.txt", "??", Some((1, 0))), changed("dist/", "??", None)], "an untracked directory is one row");
    }
}
