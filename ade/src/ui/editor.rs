//! A file of the session's folder opened from the Files tab, in the kit editor. It saves itself a moment after the
//! last edit and when it loses focus or closes; a file changed on disk while the editor holds unsaved text is never
//! written over: both sides stay until the user picks one.

use std::path::{Path, PathBuf};
use std::time::Duration;

use gpui_kit::component::input::{Editor, EditorState, Input, InputEvent, InputState};
use gpui_kit::component::text::TextView;
use gpui_kit::component::{ActiveTheme as _, IconName, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::review::{self, Comment};
use crate::session::Session;
use crate::ui::arc::{self, TEXT, Tone, Variant};

/// Typing pauses this long before the file is written.
const AUTOSAVE: Duration = Duration::from_millis(800);
/// Larger files open in the system's app: the kit editor holds about 50,000 lines.
const EDITOR_LIMIT: u64 = 4 << 20;

/// Who last changed one line, from `git blame`.
#[derive(Clone, Debug, PartialEq)]
pub struct Blame {
    pub author: String,
    /// Unix seconds.
    pub time: u64,
    pub summary: String,
    /// The line is not committed yet.
    pub uncommitted: bool,
}

/// Each line's last change in `path` of `dir`'s repository, as the working tree holds it.
pub fn blame(dir: &Path, path: &str) -> Result<Vec<Blame>, String> {
    let porcelain = crate::workspace::git(dir, &["blame", "--porcelain", "--", path])?;
    Ok(parse_blame(&porcelain))
}

/// `git blame --porcelain`: a header per line, `<sha> <old line> <new line>`, then the commit's fields the first time
/// the commit shows, then the line after a tab.
fn parse_blame(porcelain: &str) -> Vec<Blame> {
    let mut commits: std::collections::HashMap<&str, Blame> = std::collections::HashMap::new();
    let mut lines = Vec::new();
    let mut sha = "";
    for line in porcelain.lines() {
        if line.starts_with('\t') {
            lines.push(commits.get(sha).cloned().expect("git names a commit before its line"));
            continue;
        }
        let (key, value) = line.split_once(' ').unwrap_or((line, ""));
        if key.len() == 40 && key.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            sha = key;
            let uncommitted = key.bytes().all(|byte| byte == b'0');
            commits.entry(key).or_insert_with(|| Blame { author: String::new(), time: 0, summary: String::new(), uncommitted });
            continue;
        }
        let Some(commit) = commits.get_mut(sha) else { continue };
        match key {
            "author" => commit.author = value.to_string(),
            "author-time" => commit.time = value.parse().unwrap_or_default(),
            "summary" => commit.summary = value.to_string(),
            _ => {}
        }
    }
    lines
}

/// The 0-based first and last line of each Markdown block of `text`: blocks end at a blank line outside a code fence.
pub fn blocks(text: &str) -> Vec<(usize, usize)> {
    let mut blocks = Vec::new();
    let (mut start, mut fenced) = (None, false);
    for (ix, line) in text.lines().enumerate() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            fenced = !fenced;
        }
        match (line.trim().is_empty() && !fenced, start) {
            (true, Some(first)) => {
                blocks.push((first, ix - 1));
                start = None;
            }
            (false, None) => start = Some(ix),
            _ => {}
        }
    }
    if let Some(first) = start {
        blocks.push((first, text.lines().count() - 1));
    }
    blocks
}

/// True for files the viewer shows as an image.
pub fn is_image(path: &str) -> bool {
    let kind = path.rsplit_once('.').map(|(_, kind)| kind.to_lowercase()).unwrap_or_default();
    matches!(kind.as_str(), "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "ico" | "svg")
}

/// File kinds the editor cannot show, opened in the system's app instead.
const SYSTEM_KINDS: [&str; 24] =
    ["pdf", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "key", "pages", "numbers", "mp3", "mp4", "mov", "m4a", "wav", "avi", "mkv", "zip", "gz", "tar", "dmg", "woff", "woff2", "ttf"];

/// True when `path` opens in the editor rather than in the system's app.
pub fn opens_here(path: &Path) -> bool {
    let kind = path.extension().map(|kind| kind.to_string_lossy().to_lowercase()).unwrap_or_default();
    !SYSTEM_KINDS.contains(&kind.as_str()) && std::fs::metadata(path).is_ok_and(|meta| meta.is_file() && meta.len() <= EDITOR_LIMIT)
}

pub struct FileView {
    /// Relative to the session's folder.
    pub path: String,
    file: PathBuf,
    /// Where the editor draws, for a reload the watcher asks for.
    window: AnyWindowHandle,
    pub editor: Entity<EditorState>,
    /// The file as last read or written: a save that finds other text on disk stops there.
    saved: String,
    dirty: bool,
    /// The disk changed under unsaved text.
    conflict: bool,
    error: Option<SharedString>,
    /// Each line's last change, read on open and after each save; empty outside a repository.
    blame: Vec<Blame>,
    /// Its comments join the session's diff comments.
    session: Entity<Session>,
    /// Markdown shows rendered, with comments on its blocks, until switched to the editor.
    preview: bool,
    /// A comment being written on the block that starts at this 0-based line.
    draft: Option<(usize, Entity<InputState>)>,
    _save: Option<Task<()>>,
    _edits: Subscription,
    _cursor: Subscription,
}

impl FileView {
    /// Reads `path` of `root`; text that is not UTF-8 is an error the caller shows.
    pub fn open(root: &Path, path: &str, session: Entity<Session>, window: &mut Window, cx: &mut App) -> Result<Entity<FileView>, String> {
        let file = root.join(path);
        let text = match is_image(path) {
            true => String::new(),
            false => std::fs::read_to_string(&file).map_err(|error| format!("Cannot open {path}: {error}"))?,
        };
        let language = file.extension().map(|kind| kind.to_string_lossy().to_lowercase()).unwrap_or_default();
        Ok(cx.new(|cx| {
            let editor = cx.new(|cx| {
                let mut editor = EditorState::new(window, cx).language(language.clone());
                editor.set_highlighter_factory(crate::highlight::editor(), cx);
                editor.set_value(text.clone(), window, cx);
                editor
            });
            let edits = cx.subscribe(&editor, |this: &mut FileView, _, event: &InputEvent, cx| match event {
                InputEvent::Change => this.edited(cx),
                InputEvent::Blur => this.save(cx),
                _ => {}
            });
            // The blame line follows the cursor.
            let cursor = cx.observe(&editor, |_, _, cx| cx.notify());
            cx.on_release(|this, cx| this.save_in(cx)).detach();
            let mut view = FileView {
                path: path.to_string(),
                file,
                window: window.window_handle(),
                editor,
                saved: text,
                dirty: false,
                conflict: false,
                error: None,
                blame: Vec::new(),
                session,
                preview: language == "md" || language == "markdown",
                draft: None,
                _save: None,
                _edits: edits,
                _cursor: cursor,
            };
            view.read_blame(cx);
            view
        }))
    }

    fn edited(&mut self, cx: &mut Context<FileView>) {
        self.dirty = true;
        self._save = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(AUTOSAVE).await;
            let _ = this.update(cx, |this, cx| this.save(cx));
        }));
        cx.notify();
    }

    pub fn save(&mut self, cx: &mut Context<FileView>) {
        self._save = None;
        let dirty = self.dirty;
        self.save_in(cx);
        if dirty && !self.dirty {
            self.read_blame(cx);
        }
        cx.notify();
    }

    fn read_blame(&mut self, cx: &mut Context<FileView>) {
        let (dir, path) = (self.file.parent().map(Path::to_path_buf).unwrap_or_default(), self.file.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default());
        let read = cx.background_spawn(async move { blame(&dir, &path).unwrap_or_default() });
        cx.spawn(async move |this, cx| {
            let blame = read.await;
            let _ = this.update(cx, |this, cx| {
                this.blame = blame;
                cx.notify();
            });
        })
        .detach();
    }

    /// The status line: the cursor line's last change, then whether the file is saved.
    fn status(&self, cx: &App) -> String {
        let saved = if self.dirty { "Unsaved" } else { "Saved" };
        let line = self.editor.read(cx).cursor_position().line as usize;
        match self.blame.get(line) {
            Some(blame) if blame.uncommitted => format!("Line {}: not committed yet · {saved}", line + 1),
            Some(blame) => format!("Line {}: {}, {} · {} · {saved}", line + 1, blame.author, crate::ui::sidebar::ago(blame.time * 1000), blame.summary),
            None => saved.to_string(),
        }
    }

    /// Writes the editor's text unless the disk no longer holds what was last read or written.
    fn save_in(&mut self, cx: &mut App) {
        if !self.dirty || self.conflict {
            return;
        }
        let text = self.editor.read(cx).value().to_string();
        match std::fs::read_to_string(&self.file) {
            Ok(disk) if disk != self.saved => {
                self.conflict = true;
                return;
            }
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                self.error = Some(format!("Cannot read {}: {error}", self.path).into());
                return;
            }
            _ => {}
        }
        match std::fs::write(&self.file, &text) {
            Ok(()) => (self.saved, self.dirty, self.error) = (text, false, None),
            Err(error) => self.error = Some(format!("Cannot save {}: {error}", self.path).into()),
        }
    }

    /// The watcher saw the file change: a clean editor takes the disk's text, one with unsaved text marks a conflict.
    pub fn disk_changed(&mut self, cx: &mut Context<FileView>) {
        let Ok(disk) = std::fs::read_to_string(&self.file) else { return };
        if disk == self.saved || self.conflict {
            return;
        }
        if self.dirty {
            self.conflict = true;
        } else {
            let (editor, text) = (self.editor.clone(), disk.clone());
            let _ = cx.update_window(self.window, |_, window, cx| editor.update(cx, |editor, cx| editor.set_value(text, window, cx)));
            self.saved = disk;
        }
        cx.notify();
    }

    fn start_comment(&mut self, start: usize, window: &mut Window, cx: &mut Context<FileView>) {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("Comment for the agent"));
        cx.subscribe(&input, move |this: &mut FileView, input, event: &InputEvent, cx| {
            if let InputEvent::PressEnter { .. } = event {
                let text = input.read(cx).value().to_string();
                this.add_comment(start, &text, cx);
            }
        })
        .detach();
        input.update(cx, |input, cx| input.focus(window, cx));
        self.draft = Some((start, input));
        cx.notify();
    }

    /// Adds `text` on the block starting at 0-based `start` to the session's comments, which the diff sends too.
    fn add_comment(&mut self, start: usize, text: &str, cx: &mut Context<FileView>) {
        self.draft = None;
        let source = self.editor.read(cx).value();
        let Some(&(first, last)) = blocks(&source).iter().find(|(first, _)| *first == start) else { return };
        if !text.trim().is_empty() {
            let comment = Comment { path: self.path.clone(), start: first + 1, end: last + 1, removed: false, text: text.trim().to_string() };
            self.session.update(cx, |session, _| session.comments.push(comment));
        }
        cx.notify();
    }

    /// Sends every comment of the session, these and the diff's, as one prompt.
    fn send_comments(&mut self, cx: &mut Context<FileView>) {
        self.session.update(cx, |session, cx| {
            let comments = std::mem::take(&mut session.comments);
            session.send(review::comments_prompt(&comments), Vec::new(), cx);
        });
        cx.notify();
    }

    /// The rendered Markdown, a block per row, each with its comments and a button to add one.
    fn render_preview(&self, cx: &mut Context<FileView>) -> impl IntoElement {
        let source = self.editor.read(cx).value();
        let lines: Vec<&str> = source.lines().collect();
        let comments = self.session.read(cx).comments.clone();
        let muted = cx.theme().muted_foreground;
        let mut list = v_flex().id("markdown-preview").flex_1().min_h_0().overflow_y_scroll().px_3().py_2().gap_2();
        for (first, last) in blocks(&source) {
            let text = lines[first..=last].join("\n");
            let notes = comments
                .iter()
                .filter(|comment| comment.path == self.path && comment.start == first + 1)
                .map(|comment| div().pl_3().text_size(TEXT).text_color(muted).child(format!("Comment: {}", comment.text)));
            let draft = self.draft.as_ref().filter(|(start, _)| *start == first).map(|(_, input)| Input::new(input).small());
            let row = h_flex().id(("markdown-block", first)).group("markdown-block").items_start().gap_1().child(div().flex_1().min_w_0().child(TextView::markdown(("markdown", first), text))).child(
                div().invisible().group_hover("markdown-block", |style| style.visible()).child(
                    arc::icon_button(("comment-block", first), Variant::Ghost, IconName::Plus, "Comment on this block")
                        .xsmall()
                        .on_click(cx.listener(move |this, _, window, cx| this.start_comment(first, window, cx))),
                ),
            );
            list = list.child(v_flex().gap_1().child(row).children(notes).children(draft));
        }
        list
    }

    /// Writes the editor's text over the disk's.
    fn keep_mine(&mut self, cx: &mut Context<FileView>) {
        let Ok(disk) = std::fs::read_to_string(&self.file) else { return };
        (self.saved, self.conflict, self.dirty) = (disk, false, true);
        self.save(cx);
    }

    /// Drops the editor's unsaved text for the disk's.
    fn take_theirs(&mut self, window: &mut Window, cx: &mut Context<FileView>) {
        let Ok(disk) = std::fs::read_to_string(&self.file) else { return };
        self.editor.update(cx, |editor, cx| editor.set_value(disk.clone(), window, cx));
        (self.saved, self.conflict, self.dirty) = (disk, false, false);
        cx.notify();
    }
}

impl Render for FileView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<FileView>) -> impl IntoElement {
        let muted = cx.theme().muted_foreground;
        v_flex()
            .id("file-view")
            .size_full()
            .when(self.conflict, |this| {
                this.child(
                    v_flex().px_2().gap_1().child(arc::Alert::new("file-conflict", Tone::Warning, format!("{} changed on disk while it had unsaved edits here.", self.path))).child(
                        h_flex()
                            .gap_1()
                            .child(arc::button("file-keep-mine", Variant::Ghost, "Keep mine").on_click(cx.listener(|this, _, _, cx| this.keep_mine(cx))))
                            .child(arc::button("file-take-theirs", Variant::Ghost, "Take the disk's").on_click(cx.listener(|this, _, window, cx| this.take_theirs(window, cx)))),
                    ),
                )
            })
            .when_some(self.error.clone(), |this, error| this.child(div().px_2().child(arc::Alert::new("file-error", Tone::Danger, error))))
            .when(self.path.ends_with(".md") || self.path.ends_with(".markdown"), |this| {
                let count = self.session.read(cx).comments.len();
                this.child(
                    h_flex()
                        .px_2()
                        .gap_1()
                        .child(arc::button("markdown-toggle", Variant::Ghost, if self.preview { "Edit" } else { "Preview" }).on_click(cx.listener(|this, _, _, cx| {
                            this.preview = !this.preview;
                            cx.notify();
                        })))
                        .when(count > 0, |this| {
                            this.child(arc::button("markdown-send", Variant::Ghost, format!("Send {count} comment(s)")).on_click(cx.listener(|this, _, _, cx| this.send_comments(cx))))
                        }),
                )
            })
            .map(|this| match (is_image(&self.path), self.preview) {
                (true, _) => this.child(
                    div().id("image-view").flex_1().min_h_0().p_2().flex().items_center().justify_center().child(img(self.file.clone()).max_w_full().max_h_full().object_fit(ObjectFit::Contain)),
                ),
                (false, true) => this.child(self.render_preview(cx)),
                (false, false) => this.child(div().flex_1().min_h_0().child(Editor::new(&self.editor).bordered(false).h_full())),
            })
            .child(div().px_2().py_0p5().text_size(TEXT).text_color(muted).truncate().child(self.status(cx)))
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::{AppContext as _, Entity, TestAppContext, px, size};

    use super::FileView;
    use crate::session::Session;

    fn session(dir: &std::path::Path, cx: &mut gpui_kit::App) -> Entity<Session> {
        let store = std::rc::Rc::new(std::cell::RefCell::new(crate::store::Store::open(&dir.join(".ade-store")).unwrap()));
        cx.new(|cx| Session::open(store, Session::new_meta(&dir.to_string_lossy(), Vec::new()), cx).unwrap())
    }

    fn opened(name: &str, text: &str, cx: &mut TestAppContext) -> (std::path::PathBuf, Entity<FileView>, gpui_kit::AnyWindowHandle) {
        let dir = std::env::temp_dir().join(format!("ade-m11-editor-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.rs"), text).unwrap();
        cx.update(gpui_kit::init);
        let mut view = None;
        let window = cx.open_window(size(px(800.), px(600.)), |window, cx| {
            let session = session(&dir, cx);
            let opened = FileView::open(&dir, "a.rs", session, window, cx).unwrap();
            view = Some(opened.clone());
            gpui_kit::base::Root::new(opened, window, cx)
        });
        (dir, view.unwrap(), window.into())
    }

    fn type_in(view: &Entity<FileView>, window: gpui_kit::AnyWindowHandle, text: &str, cx: &mut TestAppContext) {
        cx.update_window(window, |_, window, cx| view.update(cx, |view, cx| view.editor.update(cx, |editor, cx| editor.set_value(text.to_string(), window, cx)))).unwrap();
        view.update(cx, |view, cx| view.edited(cx));
    }

    #[test]
    fn blame_names_each_line_s_author_and_the_uncommitted_ones() {
        let repo = crate::workspace::tests::repo("m11-blame");
        let git = |args: &[&str]| crate::workspace::git(&repo, args).unwrap();
        std::fs::write(repo.join("a.txt"), "one\ntwo\n").unwrap();
        git(&["add", "a.txt"]);
        git(&["-c", "user.name=Ann", "-c", "user.email=ann@example.com", "commit", "-qm", "Ann's lines"]);
        std::fs::write(repo.join("a.txt"), "one\nTWO\n").unwrap();
        git(&["-c", "user.name=Bob", "-c", "user.email=bob@example.com", "commit", "-qam", "Bob's line"]);
        std::fs::write(repo.join("a.txt"), "one\nTWO\nthree\n").unwrap();
        let lines = super::blame(&repo, "a.txt").unwrap();
        let shown: Vec<(&str, &str, bool)> = lines.iter().map(|line| (line.author.as_str(), line.summary.as_str(), line.uncommitted)).collect();
        assert_eq!(shown[..2], [("Ann", "Ann's lines", false), ("Bob", "Bob's line", false)]);
        assert!(shown[2].2, "the new line is not marked uncommitted");
        assert!(lines[0].time > 0);
        let _ = std::fs::remove_dir_all(repo.parent().unwrap());
    }

    #[gpui_kit::test]
    fn the_status_line_names_the_cursor_line_s_author(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let repo = crate::workspace::tests::repo("m11-blame-status");
        let mut view = None;
        cx.open_window(size(px(800.), px(600.)), |window, cx| {
            let session = session(&repo, cx);
            let opened = FileView::open(&repo, "README.md", session, window, cx).unwrap();
            view = Some(opened.clone());
            gpui_kit::base::Root::new(opened, window, cx)
        });
        let view = view.unwrap();
        cx.run_until_parked();
        let status = view.read_with(cx, |view, cx| view.status(cx));
        assert!(status.starts_with("Line 1: ") && status.contains("first"), "{status}");
        let _ = std::fs::remove_dir_all(repo.parent().unwrap());
    }

    #[gpui_kit::test]
    fn an_edit_is_saved_after_a_pause(cx: &mut TestAppContext) {
        let (dir, view, window) = opened("autosave", "fn a() {}\n", cx);
        type_in(&view, window, "fn b() {}\n", cx);
        assert_eq!(std::fs::read_to_string(dir.join("a.rs")).unwrap(), "fn a() {}\n", "saved before the pause");
        cx.executor().advance_clock(super::AUTOSAVE);
        cx.run_until_parked();
        assert_eq!(std::fs::read_to_string(dir.join("a.rs")).unwrap(), "fn b() {}\n");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    fn a_file_changed_on_disk_under_unsaved_edits_loses_neither_side(cx: &mut TestAppContext) {
        let (dir, view, window) = opened("conflict", "fn a() {}\n", cx);
        type_in(&view, window, "fn mine() {}\n", cx);
        std::fs::write(dir.join("a.rs"), "fn theirs() {}\n").unwrap();
        view.update(cx, |view, cx| view.disk_changed(cx));
        cx.executor().advance_clock(super::AUTOSAVE);
        cx.run_until_parked();
        view.update(cx, |view, cx| view.save(cx));
        assert_eq!(std::fs::read_to_string(dir.join("a.rs")).unwrap(), "fn theirs() {}\n", "the save wrote over the disk's change");
        let (conflict, text) = view.read_with(cx, |view, cx| (view.conflict, view.editor.read(cx).value().to_string()));
        assert!(conflict, "the conflict is not shown");
        assert_eq!(text, "fn mine() {}\n", "the unsaved edit was dropped");
        view.update(cx, |view, cx| view.keep_mine(cx));
        assert_eq!(std::fs::read_to_string(dir.join("a.rs")).unwrap(), "fn mine() {}\n");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    fn a_clean_editor_takes_the_disk_s_change(cx: &mut TestAppContext) {
        let (dir, view, _) = opened("reload", "fn a() {}\n", cx);
        std::fs::write(dir.join("a.rs"), "fn b() {}\n").unwrap();
        view.update(cx, |view, cx| view.disk_changed(cx));
        assert_eq!(view.read_with(cx, |view, cx| view.editor.read(cx).value().to_string()), "fn b() {}\n");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn markdown_blocks_end_at_blank_lines_outside_code_fences() {
        let text = "# Title\n\nOne\ntwo\n\n```\na\n\nb\n```\n";
        assert_eq!(super::blocks(text), [(0, 0), (2, 3), (5, 9)]);
    }

    #[gpui_kit::test]
    fn a_markdown_file_opens_as_a_preview_and_its_comment_joins_the_diff_s(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let dir = std::env::temp_dir().join(format!("ade-m11-markdown-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("plan.md"), "# Plan\n\nShip it\nfast\n").unwrap();
        let mut view = None;
        cx.open_window(size(px(800.), px(600.)), |window, cx| {
            let session = session(&dir, cx);
            let opened = FileView::open(&dir, "plan.md", session, window, cx).unwrap();
            view = Some(opened.clone());
            gpui_kit::base::Root::new(opened, window, cx)
        });
        let view = view.unwrap();
        assert!(view.read_with(cx, |view, _| view.preview), "the markdown file opened in the editor");
        view.update(cx, |view, cx| view.add_comment(2, "too vague", cx));
        let comments = view.read_with(cx, |view, cx| view.session.read(cx).comments.clone());
        assert_eq!(comments, [crate::review::Comment { path: "plan.md".into(), start: 3, end: 4, removed: false, text: "too vague".into() }]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
