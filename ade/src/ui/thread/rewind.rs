//! Going back to an earlier prompt (`rewind-picker.tsx`): which one, and what of the turn after it to take back.

use std::rc::Rc;

use ade_host::thread::RewindScope;
use gpui_kit::prelude::*;
use gpui_kit::{App, ClickEvent, Context, Entity, FocusHandle, Focusable, KeyDownEvent, Render, Role, ScrollStrategy, SharedString, UniformListScrollHandle, Window, div, px, uniform_list};

use crate::i18n::tr;
use crate::look::{look, radius, text};
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::dialog::{self, Dialog, Handle, Header};
use crate::ui::kit::overlay::Initial;
use crate::ui::kit::{focus_ring, focus_visible};

/// The prompt to go back to: the `nth` of the session's own, which reads `expected`. The host refuses when it reads
/// differently by then.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub nth: usize,
    pub expected: String,
}

/// The place in the list after `key`, which shows the newest prompt first; None for a key that does not move it.
fn moved(active: usize, count: usize, key: &str) -> Option<usize> {
    let last = count.saturating_sub(1);
    match key {
        "down" => Some((active + 1).min(last)),
        "up" => Some(active.saturating_sub(1)),
        "home" => Some(0),
        "end" => Some(last),
        _ => None,
    }
}

fn target(prompts: &[String], ix: usize) -> Option<Target> {
    let nth = prompts.len().checked_sub(ix + 1)?;
    Some(Target { nth, expected: prompts[nth].clone() })
}

type Choose = Rc<dyn Fn(Target, &mut Window, &mut App)>;

struct Prompts {
    prompts: Vec<String>,
    active: usize,
    focus: FocusHandle,
    scroll: UniformListScrollHandle,
    choose: Choose,
}

impl Focusable for Prompts {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Prompts {
    fn pick(&self, ix: usize, window: &mut Window, cx: &mut App) {
        if let Some(target) = target(&self.prompts, ix) {
            (self.choose)(target, window, cx);
        }
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Prompts>) {
        let key = &event.keystroke;
        if key.modifiers.alt || key.modifiers.platform || key.modifiers.control {
            return;
        }
        if key.key == "enter" {
            cx.stop_propagation();
            if !event.is_held {
                self.pick(self.active, window, cx);
            }
        } else if let Some(ix) = moved(self.active, self.prompts.len(), &key.key) {
            cx.stop_propagation();
            self.active = ix;
            self.scroll.scroll_to_item(ix, ScrollStrategy::Nearest);
            cx.notify();
        }
    }

    fn draw(&self, ix: usize, cx: &mut Context<Prompts>) -> impl IntoElement + use<> {
        let look = look(cx);
        let (lit, words) = (look.surface_muted, &self.prompts[self.prompts.len() - 1 - ix]);
        // A prompt is one line here, however many it has.
        let words: SharedString = if words.is_empty() { tr("Attachment", cx) } else { words.split_whitespace().collect::<Vec<_>>().join(" ").into() };
        div()
            .id(ix)
            .role(Role::ListBoxOption)
            .aria_label(words.clone())
            .aria_selected(ix == self.active)
            .w_full()
            .h(px(40.))
            .px(px(8.))
            .flex()
            .items_center()
            .rounded(radius::MD)
            .cursor_pointer()
            .when(ix == self.active, |option| option.bg(lit))
            .hover(move |option| option.bg(lit))
            .child(div().min_w_0().truncate().child(words))
            .on_click(cx.listener(move |this, _, window, cx| this.pick(ix, window, cx)))
    }
}

impl Render for Prompts {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Prompts>) -> impl IntoElement {
        let ring = focus_visible(&self.focus, window).then(|| focus_ring(radius::MD, 0., 1., cx));
        let rows = px(40.) * self.prompts.len() as f32;
        let tall = rows.min(window.viewport_size().height * 0.5);
        let list = uniform_list("prompts", self.prompts.len(), cx.processor(|this, range: std::ops::Range<usize>, _, cx| range.map(|ix| this.draw(ix, cx)).collect::<Vec<_>>()));
        text(div(), 400, 14., 20.)
            .id("rewind-prompts")
            .role(Role::ListBox)
            .aria_label(tr("Prompts", cx))
            .track_focus(&self.focus.clone().tab_stop(true))
            .relative()
            .h(tall)
            .on_key_down(cx.listener(Self::key))
            .child(list.track_scroll(&self.scroll).size_full())
            .children(ring)
    }
}

/// Asks which of `prompts`, oldest first as they were sent, to go back to.
pub fn pick(prompts: Vec<String>, choose: impl Fn(Target, &mut Window, &mut App) + 'static, closed: impl Fn(&mut Window, &mut App) + 'static, window: &mut Window, cx: &mut App) -> Handle {
    let list: Rc<std::cell::RefCell<Option<Handle>>> = Rc::default();
    let choose: Choose = {
        let list = list.clone();
        Rc::new(move |target, window, cx| {
            if let Some(handle) = list.borrow().clone() {
                handle.close(window, cx);
            }
            choose(target, window, cx);
        })
    };
    let view = cx.new(|cx| Prompts { prompts, active: 0, focus: cx.focus_handle(), scroll: UniformListScrollHandle::new(), choose });
    let focus = view.focus_handle(cx);
    let handle = Dialog::new(move |handle, _, cx| {
        let header = Header::new(handle).title(tr("Rewind to a prompt", cx)).description(tr("Choose a prompt to review what will be removed.", cx));
        div().child(header).child(dialog::body().child(view.clone()))
    })
    .name(tr("Rewind to a prompt", cx))
    .initial_focus(Initial::This(focus))
    .on_close(closed)
    .open(window, cx);
    *list.borrow_mut() = Some(handle.clone());
    handle
}

/// How the rewind goes, which its dialog shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Progress {
    pub busy: Option<RewindScope>,
    pub problem: SharedString,
}

impl Progress {
    fn summarizes(&self) -> bool {
        self.busy == Some(RewindScope::Summary)
    }
}

type Restores = Rc<dyn Fn(RewindScope, &mut Window, &mut App)>;
type Stops = Rc<dyn Fn(&mut Window, &mut App)>;

/// Asks what to do from `prompt` on: the terminal's four choices of /rewind. `restore` starts one; `stop` ends a summary
/// the model still writes.
pub fn ask(
    prompt: String,
    progress: Entity<Progress>,
    restore: impl Fn(RewindScope, &mut Window, &mut App) + 'static,
    stop: impl Fn(&mut Window, &mut App) + 'static,
    closed: impl Fn(&mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) -> Handle {
    let restore: Restores = Rc::new(restore);
    let stop: Stops = Rc::new(stop);
    let prompt: SharedString = prompt.into();
    let (shown, stops) = (progress.clone(), stop.clone());
    // The dialog is drawn by its window's root, which does not know of it.
    cx.observe(&progress, |_, cx| cx.refresh_windows()).detach();
    Dialog::new(move |handle, _, cx| {
        let now = shown.read(cx).clone();
        let (busy, summarizing) = (now.busy.is_some(), now.summarizes());
        let choice = |id: &'static str, label: &'static str, variant: Variant, scope: RewindScope| {
            let restore = restore.clone();
            Button::new(id).size_of(Size::Sm).variant(variant).disabled(busy).label(tr(label, cx)).on_click(move |_: &ClickEvent, window, cx| restore(scope, window, cx))
        };
        let (stop, dialog) = (stop.clone(), handle.clone());
        let cancel = Button::new("cancel")
            .size_of(Size::Sm)
            .variant(Variant::Ghost)
            .disabled(busy && !summarizing)
            .label(tr("Cancel", cx))
            .on_click(move |_: &ClickEvent, window, cx| if summarizing { stop(window, cx) } else { dialog.close(window, cx) });
        let look = look(cx);
        let line = |words: SharedString| text(div(), 400, 14., 20.).text_color(look.text_secondary).child(words);
        let buttons = div()
            .flex()
            .flex_wrap()
            .justify_end()
            .gap(px(8.))
            .child(cancel)
            .child(choice("summary", "Summarize from here", Variant::Secondary, RewindScope::Summary))
            .child(choice("code", "Revert only files", Variant::Secondary, RewindScope::Code))
            .child(choice("conversation", "Revert and keep changes", Variant::Secondary, RewindScope::Conversation))
            .child(choice("both", "Revert files too", Variant::Primary, RewindScope::Both));
        let body = dialog::body()
            .child(text(div(), 400, 14., 20.).mb(px(12.)).line_clamp(3).child(prompt.clone()))
            .child(line(tr("Restoring files keeps any later edits to those files.", cx)).mb(px(16.)))
            .when(!now.problem.is_empty(), |body| body.child(line(now.problem.clone()).id("problem").role(Role::Alert).text_color(look.danger)))
            .when(summarizing, |body| body.child(line(tr("Summarizing…", cx)).id("summarizing").role(Role::Status).mb(px(12.))))
            .child(buttons);
        let says =
            "Remove this prompt and everything after it. The prompt will return to the composer. You can also keep the conversation and revert only the files, or replace it from here with a summary.";
        div().child(Header::new(handle).title(tr("Rewind session", cx)).description(tr(says, cx))).child(body)
    })
    .name(tr("Rewind session", cx))
    .w(px(576.))
    .max_w(window.viewport_size().width * 0.94)
    .on_ask(move |_, window, cx| {
        let now = progress.read(cx).clone();
        if now.summarizes() {
            stops(window, cx);
        }
        now.busy.is_none()
    })
    .on_close(closed)
    .open(window, cx)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_newest_prompt_is_first_and_keeps_its_place_in_the_session() {
        let prompts = ["one", "two", "three"].map(String::from);
        assert_eq!(target(&prompts, 0), Some(Target { nth: 2, expected: "three".into() }));
        assert_eq!(target(&prompts, 2), Some(Target { nth: 0, expected: "one".into() }));
        assert_eq!(target(&prompts, 3), None);
    }

    #[test]
    fn the_arrows_stop_at_the_ends() {
        assert_eq!(["down", "up", "home", "end", "a"].map(|key| moved(0, 3, key)), [Some(1), Some(0), Some(0), Some(2), None]);
        assert_eq!(moved(2, 3, "down"), Some(2));
        assert_eq!(moved(0, 0, "end"), Some(0));
    }
}
