//! What changed in the folders a session works in, of `/git` (`session-git.tsx`). All paths are the attached agent's,
//! which may run on another computer: only its own read-only `/git diff` opens a file.

use std::collections::HashSet;
use std::ops::Range;
use std::rc::Rc;
use std::time::{Duration, Instant};

use ade_host::ipc::{SessionGit, SessionGitCheckout, SessionGitFile, SessionReply};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Bounds, Context, DispatchPhase, FocusHandle, HitboxBehavior, KeyDownEvent, Pixels, Render, Role, ScrollEvent, ScrollHandle, ScrollStrategy, SharedString, Task,
    UniformListScrollHandle, Window, canvas, div, px, relative, uniform_list,
};
use serde_json::json;

use super::Page;
use super::parts::{Desk, alert, copy, mono, pane, plain_key, small, status};
use crate::look::{look, radius, text};
use crate::ui::icons::icon;
use crate::ui::kit::button::Variant;
use crate::ui::kit::overlay::Reason;
use crate::ui::kit::selectable::selectable;
use crate::ui::kit::tooltip::tip;
use crate::ui::kit::{focus_ring, focus_visible, tabular};
use crate::ui::thread::prose::plain;

const HEIGHT: f32 = 34.;
const LEAST: Duration = Duration::from_secs(3);

/// A line of the tree: a checkout, or one of its files.
#[derive(Clone, Debug, PartialEq)]
struct Row {
    key: String,
    checkout: usize,
    file: Option<usize>,
}

fn visible(git: &SessionGit, folded: &HashSet<String>) -> Vec<Row> {
    let mut rows = Vec::new();
    for (at, checkout) in git.checkouts.iter().enumerate() {
        // Private paths all read the same, so their place tells them apart.
        let key = if checkout.path == "[private path]" { json!([checkout.path, at]) } else { json!([checkout.path]) }.to_string();
        rows.push(Row { key: key.clone(), checkout: at, file: None });
        if !folded.contains(&key) {
            rows.extend(checkout.files.iter().enumerate().map(|(nth, file)| Row { key: file.command.clone().unwrap_or_else(|| json!([key, nth]).to_string()), checkout: at, file: Some(nth) }));
        }
    }
    rows
}

fn name(checkout: &SessionGitCheckout) -> String {
    format!("{} · {} · {}", checkout.repo, if checkout.branch.is_empty() { "HEAD" } else { &checkout.branch }, if checkout.linked { "worktree" } else { "repository" })
}

#[derive(Default)]
struct Preview {
    words: Option<String>,
    error: Option<SharedString>,
}

pub struct Git {
    desk: Desk,
    listing: Rc<SessionReply>,
    error: Option<SharedString>,
    folded: HashSet<String>,
    rows: Vec<Row>,
    selected: (String, usize),
    /// The file whose changes show, by the command that reads them, and its path.
    opened: Option<(String, SharedString)>,
    preview: Preview,
    /// The agent answers one panel command of a window at a time and refuses the next: a file pressed while the list is
    /// read waits for it, and the other way round.
    asking: Option<Asked>,
    listed: bool,
    previewed: bool,
    copied: bool,
    tree: FocusHandle,
    scroll: UniformListScrollHandle,
    patch: (FocusHandle, ScrollHandle),
    _next: Option<Task<()>>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Asked {
    List,
    Preview,
}

impl Git {
    pub fn new(desk: Desk, listing: Rc<SessionReply>, cx: &mut Context<Git>) -> Git {
        let mut this = Git {
            desk,
            listing,
            error: None,
            folded: HashSet::new(),
            rows: Vec::new(),
            selected: Default::default(),
            opened: None,
            preview: Preview::default(),
            asking: None,
            listed: false,
            previewed: false,
            copied: false,
            tree: cx.focus_handle(),
            scroll: UniformListScrollHandle::new(),
            patch: (cx.focus_handle(), ScrollHandle::new()),
            _next: None,
        };
        this.lay();
        this.again(LEAST, cx);
        this
    }

    fn lay(&mut self) {
        self.rows = self.listing.git.as_ref().map(|git| visible(git, &self.folded)).unwrap_or_default();
    }

    fn checkout(&self, row: &Row) -> &SessionGitCheckout {
        &self.listing.git.as_ref().expect("a row is one of the listing's").checkouts[row.checkout]
    }

    fn file(&self, row: &Row) -> Option<&SessionGitFile> {
        Some(&self.checkout(row).files[row.file?])
    }

    /// The chosen row, which keeps its place when the list has moved, else the one that stands there now.
    fn active(&self) -> Option<usize> {
        let last = self.rows.len().checked_sub(1)?;
        Some(self.rows.iter().position(|row| row.key == self.selected.0).unwrap_or(self.selected.1.min(last)))
    }

    /// Reads the list again after `wait`.
    fn again(&mut self, wait: Duration, cx: &mut Context<Git>) {
        self._next = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(wait).await;
            let _ = this.update(cx, |this, cx| {
                this.listed = true;
                this.pump(cx);
            });
        }));
    }

    fn pump(&mut self, cx: &mut Context<Git>) {
        if self.asking.is_some() {
            return;
        }
        let (what, command) = if std::mem::take(&mut self.previewed)
            && let Some((command, _)) = self.opened.clone()
        {
            (Asked::Preview, command)
        } else if std::mem::take(&mut self.listed) {
            (Asked::List, "/git".to_string())
        } else {
            return;
        };
        self.asking = Some(what);
        cx.notify();
        let (asked, began) = (self.desk.ask(command.clone(), cx), Instant::now());
        cx.spawn(async move |this, cx| {
            let answer = asked.await;
            let _ = this.update(cx, |this, cx| {
                this.asking = None;
                match what {
                    Asked::List => this.heard(answer, began.elapsed(), cx),
                    Asked::Preview if this.opened.as_ref().is_some_and(|(open, _)| *open == command) => this.read(answer),
                    Asked::Preview => {}
                }
                this.pump(cx);
                cx.notify();
            });
        })
        .detach();
    }

    fn heard(&mut self, answer: Result<SessionReply, String>, took: Duration, cx: &mut Context<Git>) {
        match answer.and_then(|reply| if reply.git.is_some() { Ok(reply) } else { Err("Close this panel and run /git again.".into()) }) {
            Ok(reply) => {
                self.copied &= reply.text == self.listing.text;
                (self.listing, self.error) = (Rc::new(reply), None);
                self.lay();
                let offered = |command: &String| self.listing.git.iter().flat_map(|git| &git.checkouts).flat_map(|checkout| &checkout.files).any(|file| file.command.as_ref() == Some(command));
                if self.opened.as_ref().is_some_and(|(command, _)| !offered(command)) {
                    self.shut();
                }
                // What it shows may have changed with the list.
                self.previewed |= self.opened.is_some() && self.preview.error.is_none();
                // As the terminal's sidebar: three seconds at least, and longer where the repository is slow.
                self.again(LEAST.max(took * 20), cx);
            }
            Err(error) => self.error = Some(error.into()),
        }
    }

    fn read(&mut self, answer: Result<SessionReply, String>) {
        match answer {
            Ok(reply) => {
                self.copied &= self.preview.words.as_ref() == Some(&reply.text);
                self.preview = Preview { words: Some(reply.text), error: None };
            }
            Err(error) => self.preview.error = Some(error.into()),
        }
    }

    fn shut(&mut self) {
        (self.opened, self.preview, self.copied) = (None, Preview::default(), false);
    }

    fn open(&mut self, file: SessionGitFile, cx: &mut Context<Git>) {
        let Some(command) = file.command.filter(|command| command.starts_with("/git diff ")) else { return };
        if self.opened.as_ref().is_some_and(|(open, _)| *open == command) {
            return;
        }
        self.shut();
        self.opened = Some((command, file.path.into()));
        self.patch.1.set_offset(Default::default());
        self.previewed = true;
        self.pump(cx);
    }

    fn mark(&mut self, at: isize, cx: &mut Context<Git>) -> Option<Row> {
        let at = at.clamp(0, self.rows.len() as isize - 1).max(0) as usize;
        let row = self.rows.get(at)?.clone();
        self.selected = (row.key.clone(), at);
        self.scroll.scroll_to_item(at, ScrollStrategy::Nearest);
        cx.notify();
        Some(row)
    }

    fn choose(&mut self, at: isize, act: bool, window: &mut Window, cx: &mut Context<Git>) {
        let Some(row) = self.mark(at, cx) else { return };
        self.tree.focus(window, cx);
        if let Some(file) = self.file(&row).cloned() {
            if act || self.opened.is_some() {
                self.open(file, cx);
            }
        } else if act && !self.checkout(&row).files.is_empty() {
            if !self.folded.remove(&row.key) {
                self.folded.insert(row.key);
            }
            self.lay();
        }
    }

    fn tree_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Git>) -> bool {
        let at = self.active().map_or(-1, |at| at as isize);
        match event.keystroke.key.as_str() {
            "home" => self.choose(0, false, window, cx),
            "end" => self.choose(self.rows.len() as isize - 1, false, window, cx),
            "up" => self.choose(at - 1, false, window, cx),
            "down" => self.choose(at + 1, false, window, cx),
            key @ ("left" | "right") => {
                if self.active().and_then(|at| self.rows.get(at)).is_some_and(|row| row.file.is_none() && self.folded.contains(&row.key) == (key == "right")) {
                    self.choose(at, true, window, cx);
                }
            }
            "enter" => {
                if !event.is_held {
                    self.choose(at, true, window, cx);
                }
            }
            key @ ("pageup" | "pagedown") => {
                let way = if key == "pageup" { -1. } else { 1. };
                if self.preview.words.is_some() {
                    super::parts::scroll(&self.patch.1, way * f32::from(self.patch.1.bounds().size.height));
                    cx.notify();
                } else {
                    let page = (f32::from(self.scroll.0.borrow().base_handle.bounds().size.height) / HEIGHT).floor().max(1.);
                    self.choose(at + (way * page) as isize, false, window, cx);
                }
            }
            _ => return false,
        }
        true
    }

    fn draw(&self, at: usize, cx: &mut Context<Git>) -> AnyElement {
        let (row, look) = (&self.rows[at], look(cx));
        let (lit, secondary, chosen) = (look.surface_muted, look.text_secondary, self.active() == Some(at));
        let (checkout, file) = (self.checkout(row), self.file(row));
        let count = |words: String| div().flex_none().text_color(secondary).font_features(tabular()).child(words);
        let unfolded = (file.is_none() && !checkout.files.is_empty()).then(|| !self.folded.contains(&row.key));
        let label = file.map_or_else(|| name(checkout), |file| file.path.clone());
        let files = if checkout.files.is_empty() { "Clean".to_string() } else { checkout.files.len().to_string() };
        let changed = file.and_then(|file| file.added.zip(file.removed)).map(|(added, removed)| format!("+{added} −{removed}"));
        // Named by all it says, as on the web.
        let says = match file {
            Some(file) => [Some(file.status.trim().to_string()), Some(label.clone()), changed.clone()].into_iter().flatten().collect::<Vec<_>>().join(" "),
            None => format!("{label} {files}"),
        };
        let line = text(div(), if chosen { 500 } else { 400 }, 12., 16.)
            .id(("git-row", at))
            .role(Role::TreeItem)
            .aria_label(says)
            .aria_level(if file.is_some() { 2 } else { 1 })
            .aria_selected(chosen)
            .when_some(unfolded, |line, open| line.aria_expanded(open))
            .aria_disabled(file.is_some_and(|file| file.command.is_none()))
            .w_full()
            .h(px(HEIGHT))
            .flex()
            .items_center()
            .gap(px(6.))
            .px(px(8.))
            .cursor_pointer()
            .hover(move |line| line.bg(lit))
            .when(chosen, |line| line.bg(lit))
            .on_click(cx.listener(move |this, _, window, cx| this.choose(at as isize, true, window, cx)));
        let line = match file {
            Some(file) => {
                let both = changed.map(|changed| count(changed).font_family(crate::look::mono_family(cx)));
                line.child(mono(cx).line_height(px(16.)).ml(px(16.)).flex_none().min_w(px(16.)).text_color(secondary).child(file.status.trim().to_string()))
                    .child(div().flex_1().min_w_0().truncate().child(label))
                    .children(both)
            }
            None => {
                let glyph = unfolded.map_or("git-branch", |open| if open { "chevron-down" } else { "chevron-right" });
                line.child(div().flex_none().child(icon(glyph, 14.))).child(text(div(), 500, 12., 16.).flex_1().min_w_0().truncate().child(label)).child(count(files))
            }
        };
        tip(line, SharedString::from(file.map_or(&checkout.path, |file| &file.path).clone())).into_any_element()
    }

    /// One turn of the wheel moves the choice by one row, as in the terminal.
    fn wheel(&self, cx: &mut Context<Git>) -> impl IntoElement + use<> {
        let this = cx.weak_entity();
        canvas(
            |bounds: Bounds<Pixels>, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
            move |_, hitbox, window, _| {
                window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
                    let delta = event.delta.pixel_delta(px(20.));
                    let held = event.modifiers;
                    if phase != DispatchPhase::Capture || !hitbox.should_handle_scroll(window) || delta.y == px(0.) || held.control || held.shift || held.platform || delta.x.abs() > delta.y.abs() {
                        return;
                    }
                    cx.stop_propagation();
                    let _ = this.update(cx, |this, cx| {
                        if let Some(at) = this.active() {
                            this.mark(at as isize + if delta.y < px(0.) { 1 } else { -1 }, cx);
                        }
                    });
                });
            },
        )
        .absolute()
        .inset_0()
    }

    /// What the panes copy: the open file's changes, or the list as text.
    fn content(&self) -> Option<&String> {
        if self.opened.is_some() { self.preview.words.as_ref() } else { Some(&self.listing.text) }.filter(|words| !words.is_empty())
    }
}

impl Page for Git {
    const WIDTH: f32 = 960.;
    const PADDED: bool = false;

    fn title(&self) -> SharedString {
        "/git".into()
    }

    fn first(&self, _: &App) -> Option<FocusHandle> {
        Some(self.tree.clone())
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Git>) -> bool {
        if !plain_key(event) {
            return false;
        }
        if event.keystroke.key == "q" {
            if !event.is_held {
                self.desk.close(window, cx);
            }
            return true;
        }
        self.tree.is_focused(window) && self.tree_key(event, window, cx)
    }

    fn ask(&mut self, reason: Reason, window: &mut Window, cx: &mut Context<Git>) -> bool {
        if reason != Reason::Escape || self.opened.is_none() {
            return true;
        }
        self.shut();
        self.tree.focus(window, cx);
        cx.notify();
        false
    }
}

impl Render for Git {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Git>) -> impl IntoElement {
        let (look, view) = (look(cx), window.viewport_size());
        let (border, secondary, background) = (look.border, look.text_secondary, look.background);
        let beside = view.width >= px(640.);
        let ring = focus_visible(&self.tree, window).then(|| focus_ring(radius::MD, 0., 1., cx));
        let list =
            uniform_list("git-rows", self.rows.len(), cx.processor(|this, range: Range<usize>, _, cx| range.map(|at| this.draw(at, cx)).collect::<Vec<_>>())).track_scroll(&self.scroll).size_full();
        let tree = div()
            .id("git-tree")
            .role(Role::Tree)
            .aria_label("Repositories and worktrees")
            .track_focus(&self.tree.clone().tab_stop(true))
            .relative()
            .flex_none()
            .overflow_hidden()
            .border_color(border)
            .bg(background)
            .map(|tree| if beside { tree.h_full().w(relative(0.35)).min_w(px(256.)).border_r_1() } else { tree.w_full().h(relative(0.5)).border_b_1() })
            .child(list)
            .child(self.wheel(cx))
            .children(ring);
        let side = match &self.opened {
            Some((_, path)) => {
                let head = tip(
                    text(div(), 500, 12., 16.).id("git-path").role(Role::Heading).aria_level(3).border_b_1().border_color(border).px(px(16.)).py(px(8.)).child(div().truncate().child(path.clone())),
                    path.clone(),
                );
                let words = match &self.preview.words {
                    None if self.preview.error.is_none() => status("git-reading", "Reading diff…").m_auto().text_color(secondary).into_any_element(),
                    // Long lines are not folded; the pane moves sideways too.
                    words => pane(
                        "git-patch",
                        true,
                        &self.patch.0,
                        &self.patch.1,
                        window,
                        cx,
                        mono(cx).p(px(16.)).whitespace_nowrap().child(selectable("git-patch-text", plain(words.clone().unwrap_or_default()))),
                    )
                    .flex_1()
                    .into_any_element(),
                };
                div().id("git-diff").role(Role::Region).aria_label(format!("Diff for {path}")).flex_1().min_w_0().min_h_0().flex().flex_col().child(head).child(words).into_any_element()
            }
            None => {
                let withheld = self.active().and_then(|at| self.file(&self.rows[at])).is_some_and(|file| file.command.is_none());
                let words = if self.rows.is_empty() {
                    self.listing.text.clone()
                } else if withheld {
                    "This file name was withheld.".into()
                } else {
                    "Select a changed file to see its diff.".into()
                };
                div().flex_1().min_w_0().flex().items_center().justify_center().px(px(24.)).text_center().text_color(secondary).child(words).into_any_element()
            }
        };
        let asking = self.asking.is_some();
        let refresh = small(
            "refresh",
            Variant::Ghost,
            "Refresh",
            asking,
            cx.listener(|this, _, _, cx| {
                this.listed = true;
                this.previewed = this.opened.is_some() && this.preview.error.take().is_some();
                this.pump(cx);
            }),
        );
        let copies = small(
            "copy",
            Variant::Secondary,
            if self.copied { "Copied" } else { "Copy" },
            self.content().is_none(),
            cx.listener(|this, _, _, cx| {
                if let Some(words) = this.content().cloned() {
                    copy(words, cx);
                    this.copied = true;
                    cx.notify();
                }
            }),
        );
        let done = small("done", Variant::Primary, "Done", false, cx.listener(|this, _, window, cx| this.desk.close(window, cx)));
        let error = self.error.clone().or_else(|| self.preview.error.clone()).unwrap_or_default();
        div()
            .child(div().flex().when(!beside, |panes| panes.flex_col()).h((view.height * 0.6).min(px(512.))).min_h_0().child(tree).child(side))
            .children(alert(error, cx).map(|alert| alert.px(px(16.)).py(px(8.))))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(8.))
                    .border_t_1()
                    .border_color(border)
                    .p(px(12.))
                    .child(text(div(), 400, 12., 16.).mr_auto().text_color(secondary).child("← → Fold · Enter Open · Q Close"))
                    .child(refresh)
                    .child(copies)
                    .child(done),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn git() -> SessionGit {
        serde_json::from_value(json!({"checkouts": [
            {"path": "/a", "repo": "a", "branch": "main", "linked": false, "files": [
                {"path": "one", "status": " M", "added": 1, "removed": 2, "command": "/git diff [\"/a\",\"one\"]"},
                {"path": "[private]", "status": "??", "added": null, "removed": null, "command": null}
            ]},
            {"path": "[private path]", "repo": "b", "branch": "", "linked": true, "files": []},
            {"path": "[private path]", "repo": "c", "branch": "x", "linked": true, "files": []}
        ]}))
        .unwrap()
    }

    #[test]
    fn every_row_has_a_key_of_its_own() {
        let rows = visible(&git(), &HashSet::new());
        assert_eq!(rows.len(), 5);
        assert_eq!(rows.iter().map(|row| &row.key).collect::<HashSet<_>>().len(), 5);
        let folded = HashSet::from([rows[0].key.clone()]);
        assert_eq!(visible(&git(), &folded).iter().map(|row| row.checkout).collect::<Vec<_>>(), [0, 1, 2]);
    }

    #[test]
    fn a_checkout_says_its_branch_and_what_it_is() {
        let git = git();
        assert_eq!([name(&git.checkouts[0]), name(&git.checkouts[1])], ["a · main · repository", "b · HEAD · worktree"]);
    }
}
