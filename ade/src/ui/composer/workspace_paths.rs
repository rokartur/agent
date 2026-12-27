//! Folders for `/workspace add` and `/workspace remove` (`workspace-completion.tsx`): the host of the conversation finds
//! them, by its own rules for what can be added and removed.

use std::rc::Rc;
use std::time::Duration;

use ade_host::ipc::{SessionAction, session_action};
use gpui_kit::base::ScrollbarAxis;
use gpui_kit::prelude::*;
use gpui_kit::{
    App, Bounds, Context, Entity, FocusHandle, Keystroke, MouseButton, Pixels, Role, ScrollStrategy, SharedString, Task, UniformListScrollHandle, WeakEntity, Window, div, px, uniform_list,
};

use super::actions::share_of_window;
use super::field::Field;
use super::markdown::Edit;
use crate::host;
use crate::i18n::tr;
use crate::look::{look, radius, text};
use crate::ui::kit::popover::{Align, Initial, Popover, Side};
use crate::ui::kit::scroll_area::{Kind, Scrollbars};

/// The list and its rows, as the message field names them.
pub const FOLDERS: &str = "folders";
pub const FOLDER: &str = "folder";
const ROW: f32 = 32.;

pub struct WorkspacePaths {
    session: String,
    field: Entity<Field>,
    /// The composer's form, which the list stands on.
    pub anchor: Bounds<Pixels>,
    /// A served session takes text now, with no file in its message.
    offered: bool,
    /// The text the rows are for.
    query: String,
    found: Result<Vec<SharedString>, SharedString>,
    dismissed: Option<String>,
    picked: usize,
    scroll: UniformListScrollHandle,
    /// The list's own place among the Tab stops: the focus goes on to the field, which steers the list.
    entry: FocusHandle,
    asking: Option<Task<()>>,
    _heard: gpui_kit::Subscription,
}

/// The command at the start of `text` that takes a folder.
pub fn prefix(text: &str) -> Option<&'static str> {
    ["/workspace add ", "/workspace remove "].into_iter().find(|prefix| text.starts_with(prefix))
}

impl WorkspacePaths {
    pub fn new(session: &str, field: &Entity<Field>, cx: &mut Context<WorkspacePaths>) -> WorkspacePaths {
        let heard = cx.observe(field, |this, _, cx| this.follow(cx));
        WorkspacePaths {
            session: session.into(),
            field: field.clone(),
            anchor: Bounds::default(),
            offered: false,
            query: String::new(),
            found: Ok(Vec::new()),
            dismissed: None,
            picked: 0,
            scroll: UniformListScrollHandle::new(),
            entry: cx.focus_handle(),
            asking: None,
            _heard: heard,
        }
    }

    pub fn offer(&mut self, offered: bool, cx: &mut Context<Self>) {
        if self.offered != offered {
            self.offered = offered;
            self.follow(cx);
        }
    }

    fn follow(&mut self, cx: &mut Context<Self>) {
        let (text, selection) = self.field.read(cx).text(cx);
        if self.dismissed.as_deref() != Some(&*text) {
            self.dismissed = None;
        }
        let wanted = self.offered && prefix(&text).is_some() && selection == (text.len()..text.len()) && self.dismissed.is_none() && !text.contains('\n');
        if !wanted {
            if !self.query.is_empty() || self.asking.is_some() {
                (self.query, self.found, self.asking) = (String::new(), Ok(Vec::new()), None);
                self.tell(cx);
            }
            return;
        }
        if self.query == *text {
            return;
        }
        (self.query, self.found) = (text.to_string(), Ok(Vec::new()));
        self.tell(cx);
        let (session, query) = (self.session.clone(), text.to_string());
        self.asking = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(100)).await;
            let asked = query.clone();
            let Ok(reply) = this.update(cx, |_, cx| host::call(move |app| session_action(app, session, SessionAction::WorkspacePaths, asked), cx)) else { return };
            let reply = reply.await;
            let _ = this.update(cx, |this, cx| {
                let start = prefix(&query).unwrap_or_default();
                let fits = |command: &str, label: &str| command.strip_prefix(start) == Some(label) && !label.contains(['\n', '\r', '\0']);
                this.found = reply.map(|reply| reply.choices.into_iter().filter(|row| fits(&row.command, &row.label)).map(|row| row.label.into()).collect()).map_err(SharedString::from);
                this.picked = 0;
                this.asking = None;
                this.scroll.scroll_to_item(0, ScrollStrategy::Nearest);
                this.tell(cx);
            });
        }));
    }

    /// Draws the list again and tells the field about it.
    fn tell(&mut self, cx: &mut Context<Self>) {
        let row = (!self.rows().is_empty()).then_some(self.picked);
        self.field.update(cx, |field, cx| field.lists(row, cx));
        cx.notify();
    }

    fn rows(&self) -> &[SharedString] {
        self.found.as_deref().unwrap_or_default()
    }

    fn dismiss(&mut self, cx: &mut Context<Self>) {
        self.dismissed = Some(self.query.clone());
        self.follow(cx);
    }

    fn accept(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(row) = self.rows().get(at) else { return };
        let command = format!("{}{row}", prefix(&self.query).unwrap_or_default());
        self.dismissed = Some(command.clone());
        let end = command.len();
        self.field.clone().update(cx, |field, cx| {
            field.apply(Edit::at(command, end), window, cx);
            field.focus(window, cx);
        });
    }

    /// A key of the message field while folders are listed; true when it was the list's.
    pub fn key(&mut self, stroke: &Keystroke, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let count = self.rows().len();
        if count == 0 || stroke.modifiers.modified() {
            return false;
        }
        match stroke.key.as_str() {
            "tab" => self.accept(self.picked, window, cx),
            "escape" => self.dismiss(cx),
            "down" | "up" => {
                self.picked = (self.picked + if stroke.key == "down" { 1 } else { count - 1 }) % count;
                self.scroll.scroll_to_item(self.picked, ScrollStrategy::Nearest);
                self.tell(cx);
            }
            _ => return false,
        }
        true
    }
}

impl Render for WorkspacePaths {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let error = self.found.as_ref().err().cloned();
        if self.rows().is_empty() && error.is_none() {
            // It takes no place in the composer's column, and so no gap.
            return div().absolute().into_any_element();
        }
        if self.entry.is_focused(window) {
            let field = self.field.clone();
            window.defer(cx, move |window, cx| field.update(cx, |field, cx| field.focus(window, cx)));
        }
        let (rows, picked, scroll, entry) = (Rc::new(self.rows().to_vec()), self.picked, self.scroll.clone(), self.entry.clone().tab_stop(true));
        let most = share_of_window(0.4, 224., window);
        let this = cx.weak_entity();
        let draw = move |_: &Entity<_>, _: &mut Window, cx: &mut App| {
            if let Some(error) = &error {
                return text(div(), 400, 12., 16.).id("folders-error").role(Role::Alert).p(px(8.)).text_color(look(cx).danger).child(error.clone()).into_any_element();
            }
            let count = rows.len();
            let (rows, this) = (rows.clone(), this.clone());
            let list = uniform_list("rows", count, move |range, _, cx| range.map(|at| row(&this, rows[at].clone(), at, count, at == picked, cx)).collect::<Vec<_>>());
            let bars = scroll.0.borrow().base_handle.clone();
            div()
                .id(FOLDERS)
                .role(Role::ListBox)
                .aria_label(tr("Workspace directories", cx))
                .track_focus(&entry)
                .relative()
                .child(list.track_scroll(&scroll).h(px(count as f32 * ROW).min(most - px(8.))))
                .child(Scrollbars::new("folders-bars", &bars, ScrollbarAxis::Vertical, Kind::System))
                .into_any_element()
        };
        Popover::new("workspace-paths")
            .open(true)
            .anchor(self.anchor)
            .side(Side::Top)
            .align(Align::Start)
            .initial_focus(Initial::None)
            .name(tr("Workspace directory suggestions", cx))
            .w(self.anchor.size.width)
            .p(px(4.))
            .on_change({
                let this = Rc::new(cx.weak_entity());
                move |open, _, cx| {
                    if !open {
                        let _ = this.update(cx, |this, cx| this.dismiss(cx));
                    }
                }
            })
            .content(draw)
            .into_any_element()
    }
}

fn row(this: &WeakEntity<WorkspacePaths>, name: SharedString, at: usize, count: usize, picked: bool, cx: &App) -> impl IntoElement + use<> {
    let (hover, take, over) = (this.clone(), this.clone(), look(cx).surface_muted);
    div()
        .id((FOLDER, at))
        .role(Role::ListBoxOption)
        .aria_selected(picked)
        .aria_position_in_set(at + 1)
        .aria_size_of_set(count)
        .h(px(ROW))
        .w_full()
        .px(px(8.))
        .rounded(radius::LG)
        .line_height(px(ROW))
        .cursor_pointer()
        .truncate()
        .when(picked, |row| row.bg(over))
        .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
        .on_mouse_move(move |_, _, cx| {
            let _ = hover.update(cx, |this, cx| {
                if this.picked != at {
                    this.picked = at;
                    this.tell(cx);
                }
            });
        })
        .on_click(move |_, window, cx| drop(take.update(cx, |this, cx| this.accept(at, window, cx))))
        .child(name)
}

#[cfg(test)]
mod tests {
    use super::prefix;

    #[test]
    fn only_the_two_commands_complete_folders() {
        assert_eq!(prefix("/workspace add ../x"), Some("/workspace add "));
        assert_eq!(prefix("/workspace remove "), Some("/workspace remove "));
        assert_eq!((prefix("/workspace"), prefix(" /workspace add x")), (None, None));
    }
}
