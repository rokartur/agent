//! The editor of a memory document or an instructions file a session opened (`memory-document.ts`,
//! `memory-editor.tsx`). It lives as long as its dialog: nothing of the file reaches the saved layout, the drafts, the
//! transcript or another window.

use std::collections::HashMap;
use std::rc::Rc;

use ade_host::ipc::{MemoryDocument, session_save_memory};
use gpui_kit::component::input::InputEvent;
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Entity, FocusHandle, Focusable as _, Global, KeyBinding, Role, SharedString, Subscription, Window, WindowId, actions, div, px};

use crate::clipboard;
use crate::host;
use crate::look::{look, radius, text};
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::dialog::{Dialog, Handle, Header, body};
use crate::ui::kit::overlay::Initial;
use crate::ui::kit::textarea::{Textarea, TextareaState};

actions!(memory, [Save]);

const CONTEXT: &str = "MemoryEditor";

pub fn bind(cx: &mut App) {
    cx.bind_keys([KeyBinding::new(if cfg!(target_os = "macos") { "cmd-s" } else { "ctrl-s" }, Save, Some(CONTEXT)), KeyBinding::new("ctrl-s", Save, Some(CONTEXT))]);
}

/// The document each window has open.
#[derive(Default)]
struct Open(HashMap<WindowId, Entity<Editor>>);

impl Global for Open {}

struct Editor {
    session: String,
    file: Rc<MemoryDocument>,
    /// The text as it was opened, which one without changes is saved as.
    original: String,
    text: Entity<TextareaState>,
    /// The button that keeps the edits, focused by the question.
    keep: FocusHandle,
    asks: bool,
    saving: bool,
    copied: bool,
    /// The last copy did not reach the clipboard.
    uncopied: bool,
    status: SharedString,
    error: SharedString,
    dialog: Option<Handle>,
    _typed: Subscription,
}

/// The text of a file as a field shows it: without its mark of the encoding, and with one kind of line end.
fn shown(source: &str) -> String {
    source.strip_prefix('\u{feff}').unwrap_or(source).replace("\r\n", "\n").replace('\r', "\n")
}

/// The file with `text` in it, its mark and its first kind of line end kept.
fn written(source: &str, text: &str) -> String {
    if text == shown(source) {
        return source.to_string();
    }
    let end = match source.find(['\r', '\n']) {
        Some(at) if source[at..].starts_with("\r\n") => "\r\n",
        Some(at) if source[at..].starts_with('\r') => "\r",
        _ => "\n",
    };
    let mark = if source.starts_with('\u{feff}') { "\u{feff}" } else { "" };
    format!("{mark}{}", text.replace('\n', end))
}

/// Opens the document a session answered with. A window has one at a time.
pub fn open(session: String, file: MemoryDocument, window: &mut Window, cx: &mut App) -> Result<(), String> {
    let id = window.window_handle().window_id();
    if cx.default_global::<Open>().0.contains_key(&id) {
        return Err("A document is already open. Finish editing it, then open this one again.".into());
    }
    let original = shown(&file.content);
    let editor = cx.new(|cx| {
        let text = cx.new(|cx| TextareaState::new(window, cx).default_value(original.clone()));
        let typed = cx.subscribe(&text, |editor: &mut Editor, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                editor.copied = false;
                cx.notify();
            }
        });
        Editor {
            session,
            file: Rc::new(file),
            original,
            text,
            keep: cx.focus_handle(),
            asks: false,
            saving: false,
            copied: false,
            uncopied: false,
            status: SharedString::default(),
            error: SharedString::default(),
            dialog: None,
            _typed: typed,
        }
    });
    cx.global_mut::<Open>().0.insert(id, editor.clone());
    let (content, asked) = (editor.clone(), editor.clone());
    let title = editor.read(cx).title();
    let width = (window.viewport_size().width * 0.94).min(px(704.));
    let first = editor.read(cx).text.focus_handle(cx);
    let dialog = Dialog::new(move |dialog, window, cx| draw(&content, dialog, window, cx))
        .name(title)
        .on_ask(move |_, window, cx| Editor::may_close(&asked, window, cx))
        .on_close(move |_, cx| {
            cx.global_mut::<Open>().0.remove(&id);
        })
        .initial_focus(Initial::This(first))
        .w(width)
        .open(window, cx);
    editor.update(cx, |editor, _| editor.dialog = Some(dialog));
    // A window that is closed with it open keeps no document.
    cx.on_window_closed(move |cx, closed| {
        if closed == id {
            cx.global_mut::<Open>().0.remove(&id);
        }
    })
    .detach();
    Ok(())
}

/// Whether the app may be left: no window edits a document. One that does asks about its edits instead, and one without
/// changes closes. Call it before quitting and before a restart.
pub fn can_leave(cx: &mut App) -> bool {
    let open: Vec<_> = cx.default_global::<Open>().0.iter().map(|(id, editor)| (*id, editor.clone())).collect();
    let mut free = true;
    for (id, editor) in open {
        let Some(window) = cx.windows().into_iter().find(|window| window.window_id() == id) else { continue };
        let closed = window.update(cx, |_, window, cx| {
            let may = Editor::may_close(&editor, window, cx);
            if may {
                let dialog = editor.read(cx).dialog.clone();
                if let Some(dialog) = dialog {
                    dialog.close(window, cx);
                }
            } else {
                window.activate_window();
            }
            may
        });
        // A window that is being updated, as one whose own shortcut quits, cannot be asked now: it keeps the edits.
        free &= closed.unwrap_or(false);
    }
    free
}

/// What a restart that was not let through says.
pub const RESTART_CANCELLED: &str = "Restart cancelled. Save your memory changes and try again.";

impl Editor {
    fn title(&self) -> SharedString {
        self.file.title.clone().unwrap_or_else(|| "Edit memory document".into()).into()
    }

    fn changed(&self, cx: &App) -> bool {
        self.status.is_empty() && self.text.read(cx).value() != self.original.as_str()
    }

    /// Whether the editor may close now; edits that are not saved are asked about.
    fn may_close(editor: &Entity<Editor>, window: &mut Window, cx: &mut App) -> bool {
        editor.update(cx, |editor, cx| {
            if editor.saving {
                return false;
            }
            if editor.changed(cx) {
                editor.asks = true;
                editor.keep.focus(window, cx);
                cx.notify();
                window.refresh();
                return false;
            }
            true
        })
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // One that failed is not sent again: the file may have changed under it, and its ticket is spent.
        if self.saving || self.asks || !self.error.is_empty() || !self.changed(cx) {
            return;
        }
        self.saving = true;
        let (session, ticket) = (self.session.clone(), self.file.ticket);
        let text = written(&self.file.content, self.text.read(cx).value().as_ref());
        let answer = host::call(move |app| session_save_memory(app, session, ticket, text), cx);
        cx.spawn_in(window, async move |editor, cx| {
            let answer = answer.await;
            let _ = editor.update_in(cx, |editor, window, cx| {
                editor.saving = false;
                match answer {
                    Ok(status) => {
                        editor.status = status.into();
                        // The field is gone, and the keys go on to the dialog.
                        editor.keep.focus(window, cx);
                    }
                    Err(error) => editor.error = error.into(),
                }
                cx.notify();
                window.refresh();
            });
        })
        .detach();
        cx.notify();
    }

    fn copy(&mut self, cx: &mut Context<Self>) {
        let copied = clipboard::copy(self.text.read(cx).value().to_string(), cx);
        (self.copied, self.uncopied) = (self.copied || copied, !copied);
        cx.notify();
    }
}

fn draw(editor: &Entity<Editor>, dialog: &Handle, window: &mut Window, cx: &mut App) -> impl IntoElement + use<> {
    let state = editor.read(cx);
    let (asks, saving, done, failed) = (state.asks, state.saving, !state.status.is_empty(), !state.error.is_empty());
    let (changed, copied, uncopied, keep, field) = (state.changed(cx), state.copied, state.uncopied, state.keep.clone(), state.text.clone());
    let (title, path, status, error) = (state.title(), SharedString::from(state.file.path.clone()), state.status.clone(), state.error.clone());
    let label = if state.file.title.is_some() { "Document" } else { "Memory document" };
    let (danger, mono, ground, border) = (look(cx).danger, look(cx).mono.clone(), look(cx).background, look(cx).border);
    let height = window.viewport_size().height * 0.44;
    let small = |id: &'static str, label: &'static str| Button::new(id).size_of(Size::Sm).label(label);
    let act = |act: fn(&mut Editor, &mut Window, &mut Context<Editor>)| {
        let editor = editor.clone();
        move |window: &mut Window, cx: &mut App| editor.update(cx, |editor, cx| act(editor, window, cx))
    };
    let leave = {
        let (editor, dialog) = (editor.clone(), dialog.clone());
        move |window: &mut Window, cx: &mut App| {
            if Editor::may_close(&editor, window, cx) {
                dialog.close(window, cx);
            }
        }
    };
    let buttons = if asks {
        let (stay, dialog) = (
            act(|editor, window, cx| {
                editor.asks = false;
                editor.text.focus_handle(cx).focus(window, cx);
                cx.notify();
                window.refresh();
            }),
            dialog.clone(),
        );
        div()
            .id("unsaved")
            .role(Role::Group)
            .aria_label("Unsaved changes")
            .flex()
            .flex_wrap()
            .items_center()
            .justify_end()
            .gap(px(8.))
            .child(div().id("question").role(Role::Alert).mr_auto().child("Discard your unsaved edits?"))
            .child(small("keep", "Keep editing").variant(Variant::Secondary).track_focus(&keep).on_click(move |_, window, cx| stay(window, cx)))
            .child(small("discard", "Discard changes").on_click(move |_, window, cx| dialog.close(window, cx)))
            .into_any_element()
    } else {
        let (copy, save) = (act(|editor, _, cx| editor.copy(cx)), act(Editor::save));
        div()
            .flex()
            .justify_end()
            .gap(px(8.))
            .when(failed, |row| row.child(small("copy", if copied { "Copied" } else { "Copy edits" }).variant(Variant::Secondary).on_click(move |_, window, cx| copy(window, cx))))
            .child(
                small("leave", if done { "Done" } else { "Cancel" })
                    .variant(Variant::Secondary)
                    .disabled(saving)
                    .when(done, |button| button.track_focus(&keep))
                    .on_click(move |_, window, cx| leave(window, cx)),
            )
            .when(!done, |row| row.child(small("save", "Save").disabled(!changed || saving || failed).on_click(move |_, window, cx| save(window, cx))))
            .into_any_element()
    };
    let save = act(Editor::save);
    div().key_context(CONTEXT).on_action(move |_: &Save, window, cx| save(window, cx)).child(Header::new(dialog).title(title).description(path)).child(
        body().child(
            text(div(), 400, 14., 20.)
                .flex()
                .flex_col()
                .gap(px(12.))
                .child(if done {
                    div().id("status").role(Role::Status).child(status).into_any_element()
                } else {
                    // The engine keeps 10 px beside the text and 8 over it: together the web's 12 px.
                    text(Textarea::new(&field, label), 400, 14., 20.)
                        .read_only(saving || asks)
                        .font(mono)
                        .w_full()
                        .h(height)
                        .rounded(radius::MD)
                        .border_color(border)
                        .bg(ground)
                        .px(px(2.))
                        .py(px(4.))
                        .into_any_element()
                })
                .when(saving, |column| column.child(div().id("saving").role(Role::Status).child("Saving the document…")))
                .when(failed, |column| {
                    let words = format!("{error} Your text is still here. Copy it, reopen the document and compare with the current file.");
                    column.child(div().id("error").role(Role::Alert).text_color(danger).child(words))
                })
                .when(uncopied, |column| column.child(div().id("not-copied").role(Role::Alert).text_color(danger).child("Copy failed. Select the text in the editor and copy it manually.")))
                .child(buttons),
        ),
    )
}

#[cfg(test)]
mod tests {
    use gpui_kit::TestAppContext;

    use super::*;
    use crate::ui::stage;

    #[test]
    fn a_document_keeps_its_line_ends_and_its_mark() {
        let source = "\u{feff}one\r\ntwo\rthree\n";
        assert_eq!(shown(source), "one\ntwo\nthree\n");
        assert_eq!(written(source, "one\ntwo\nthree\n"), source);
        assert_eq!(written(source, "one\ntwo\n"), "\u{feff}one\r\ntwo\r\n");
        assert_eq!(written("a\rb", "a\nc"), "a\rc");
        assert_eq!(written("", "a\nb"), "a\nb");
    }

    #[gpui_kit::test]
    fn edits_are_asked_about_before_the_app_is_left(cx: &mut TestAppContext) {
        let (_home, _, cx) = stage::open(cx, |_, cx| cx.new(|_| stage::Empty));
        let file = || MemoryDocument { ticket: 3, title: None, path: "/home/MEMORY.md".into(), content: "one\r\n".into() };
        cx.update(|window, cx| open("s1".into(), file(), window, cx)).unwrap();
        cx.run_until_parked();
        let refused = cx.update(|window, cx| open("s1".into(), file(), window, cx)).unwrap_err();
        assert!(refused.starts_with("A document is already open."), "{refused}");

        let editor = cx.update(|_, cx| cx.global::<Open>().0.values().next().unwrap().clone());
        let field = editor.read_with(cx, |editor, _| editor.text.clone());
        cx.update(|window, cx| field.update(cx, |field, cx| field.set_value("one\ntwo\n", window, cx)));
        cx.run_until_parked();
        assert!(!cx.cx.update(can_leave));
        cx.run_until_parked();
        assert!(editor.read_with(cx, |editor, _| editor.asks));

        // Back to what the file has, there is nothing to lose.
        cx.update(|window, cx| field.update(cx, |field, cx| field.set_value("one\n", window, cx)));
        assert!(cx.cx.update(can_leave));
        cx.run_until_parked();
        assert!(cx.update(|_, cx| cx.global::<Open>().0.is_empty()));
        assert!(cx.cx.update(can_leave));
    }
}
