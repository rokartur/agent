//! Keys pasted into a message (`pasted-key-dialog.tsx`): each can be kept in a private file, whose name goes into the
//! message in its place.

use std::rc::Rc;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{App, ClickEvent, Context, Entity, Role, SharedString, Subscription, Window, div, px, relative};

use super::pasted_keys::{PastedKey, split_keys};
use super::secret_card;
use crate::host;
use crate::i18n::tr;
use crate::look::{look, radius, text};
use crate::ui::kit::button::{Button, Variant};
use crate::ui::kit::dialog::{Dialog, Handle, Header, body};
use crate::ui::kit::input::Input;

type Insert = Rc<dyn Fn(&str, &mut Window, &mut App)>;

const NAME_MAX: usize = 64;

struct Pending {
    key: PastedKey,
    name: Entity<InputState>,
    _written: Subscription,
}

struct PastedKeys {
    session: String,
    insert: Insert,
    pending: Vec<Pending>,
    revealed: Option<usize>,
    busy: bool,
    error: &'static str,
    /// Asks once more before the keys are pasted as they are.
    confirm: bool,
    dialog: Option<Handle>,
}

/// Whether the pasted text held keys: then it went to their dialog, or to the card that asked for one. `insert` puts
/// what may stand in the message at its caret.
pub fn paste(session: &str, pasted: &str, insert: impl Fn(&str, &mut Window, &mut App) + 'static, window: &mut Window, cx: &mut App) -> bool {
    let (keys, plain) = split_keys(pasted);
    if keys.is_empty() {
        return false;
    }
    // The agent asked for a key: a lone one goes to its card, which the user still has to save.
    let lone = plain.trim().is_empty();
    if lone && keys.len() == 1 && secret_card::fill(session, &keys[0].value, window, cx) {
        return true;
    }
    if !lone {
        insert(&plain, window, cx);
    }
    let session = session.to_string();
    let this = cx.new(|cx| PastedKeys {
        session,
        insert: Rc::new(insert),
        pending: keys.into_iter().map(|key| Pending::new(key, window, cx)).collect(),
        revealed: None,
        busy: false,
        error: "",
        confirm: false,
        dialog: None,
    });
    let (shown, asked) = (this.clone(), this.clone());
    let dialog = Dialog::new(move |dialog, window, cx| shown.update(cx, |this, cx| this.draw(dialog, window, cx).into_any_element()))
        .name(tr("Secure pasted keys", cx))
        .on_ask(move |_, _, cx| !asked.read(cx).busy)
        .open(window, cx);
    this.update(cx, |this, _| this.dialog = Some(dialog));
    true
}

impl Pending {
    fn new(key: PastedKey, window: &mut Window, cx: &mut Context<PastedKeys>) -> Pending {
        let name = SharedString::from(key.name.clone());
        let name = cx.new(|cx| InputState::new(window, cx).default_value(name));
        let written = cx.subscribe_in(&name, window, |this, name, event, window, cx| {
            if let InputEvent::Change = event {
                this.revealed = None;
                let written = name.read(cx).value();
                if let Some((end, _)) = written.char_indices().nth(NAME_MAX) {
                    name.update(cx, |name, cx| name.set_value(written[..end].to_string(), window, cx));
                }
                cx.notify();
            }
        });
        Pending { key, name, _written: written }
    }
}

fn is_name(name: &str) -> bool {
    let mut letters = name.chars();
    letters.next().is_some_and(|first| first.is_ascii_alphabetic() || first == '_') && letters.all(|letter| letter.is_ascii_alphanumeric() || letter == '_') && name.len() <= NAME_MAX
}

impl PastedKeys {
    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(dialog) = self.dialog.take() {
            // It draws this view, which is being changed now.
            window.defer(cx, move |window, cx| dialog.close(window, cx));
        }
    }

    /// Saves these keys one after another; each saved one leaves the list, so a failure keeps the rest.
    fn secure(&mut self, only: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let chosen = |at: usize| only.is_none_or(|only| only == at);
        let keys: Vec<(Entity<InputState>, String, String)> =
            self.pending.iter().enumerate().filter(|(at, _)| chosen(*at)).map(|(_, pending)| (pending.name.clone(), pending.name.read(cx).value().to_string(), pending.key.value.clone())).collect();
        if keys.iter().any(|(_, name, _)| !is_name(name)) {
            self.error = "Use a variable name with up to 64 letters, numbers or underscores. Start with a letter or underscore.";
            cx.notify();
            return;
        }
        (self.busy, self.error, self.revealed) = (true, "", None);
        cx.notify();
        let session = self.session.clone();
        cx.spawn_in(window, async move |this, cx| {
            for (field, name, value) in keys {
                let session = session.clone();
                let saved = this.update(cx, |_, cx| host::blocking(move |app| ade_host::pasted_keys::secure_pasted_key(app.state(), &session, value.as_bytes()), cx));
                let Ok(saved) = saved else { return };
                let saved = saved.await;
                let done = this.update_in(cx, |this, window, cx| {
                    match &saved {
                        Ok(path) => {
                            let insert = this.insert.clone();
                            let line = format!("{name} (saved in `{path}`; read it inside commands and never print it)\n");
                            window.defer(cx, move |window, cx| insert(&line, window, cx));
                            this.pending.retain(|pending| pending.name != field);
                        }
                        Err(_) => this.error = "Could not save this key privately. Secure it on the computer running the agent.",
                    }
                    cx.notify();
                });
                if done.is_err() || saved.is_err() {
                    break;
                }
            }
            let _ = this.update_in(cx, |this, window, cx| {
                this.busy = false;
                if this.pending.is_empty() {
                    this.close(window, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn paste_anyway(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.revealed = None;
        if !self.confirm {
            self.confirm = true;
        } else {
            let (insert, all) = (self.insert.clone(), self.pending.iter().map(|pending| pending.key.original.as_str()).collect::<Vec<_>>().join("\n"));
            window.defer(cx, move |window, cx| insert(&all, window, cx));
            self.close(window, cx);
        }
        cx.notify();
    }

    fn draw(&mut self, dialog: &Handle, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let look = look(cx);
        let (line, danger, mono) = (look.border, look.danger, look.mono.clone());
        let (title, description) = if self.confirm {
            ("Paste unprotected keys?", "Anyone who can read the message or its history can see these values.")
        } else {
            ("Secure pasted keys", "Save each key in a private file on this computer for about 24 hours. Only the file reference goes into your message.")
        };
        let busy = self.busy;
        let button = |id: &'static str, label: &str, cx: &mut Context<Self>, act: fn(&mut Self, &ClickEvent, &mut Window, &mut Context<Self>)| {
            Button::new(id).label(tr(label, cx)).disabled(busy).on_click(cx.listener(act))
        };
        let keys = (!self.confirm).then(|| {
            let rows = self.pending.iter().enumerate().map(|(at, pending)| {
                let revealed = self.revealed == Some(at);
                text(div(), 400, 12., 16.)
                    .id(at)
                    .flex()
                    .flex_none()
                    .flex_wrap()
                    .items_center()
                    .gap(px(8.))
                    .rounded(radius::LG)
                    .border_1()
                    .border_color(line)
                    .p(px(8.))
                    .child(div().flex_1().min_w_0().child(Input::new(&pending.name, tr("Key name", cx)).disabled(busy)))
                    .child(Button::new("preview").variant(Variant::Secondary).label(tr(if revealed { "Hide" } else { "Preview" }, cx)).disabled(busy).on_click(cx.listener(move |this, _, _, cx| {
                        this.revealed = (this.revealed != Some(at)).then_some(at);
                        cx.notify();
                    })))
                    .child(Button::new("secure").label(tr("Secure key", cx)).disabled(busy).on_click(cx.listener(move |this, _, window, cx| this.secure(Some(at), window, cx))))
                    .children(revealed.then(|| div().w(relative(1.)).font(mono.clone()).child(SharedString::from(pending.key.value.clone()))))
            });
            div().id("keys").flex().flex_col().gap(px(8.)).max_h(window.viewport_size().height * 0.45).overflow_y_scroll().children(rows)
        });
        let error = (!self.error.is_empty()).then(|| div().id("error").role(Role::Alert).text_color(danger).child(tr(self.error, cx)));
        let back = button("back", if self.confirm { "Back" } else { "Discard" }, cx, |this, _, window, cx| {
            if this.confirm {
                this.confirm = false;
                cx.notify();
            } else {
                this.close(window, cx);
            }
        });
        let anyway = button("anyway", if self.confirm { "Paste unprotected" } else { "Paste as is" }, cx, |this, _, window, cx| this.paste_anyway(window, cx));
        let all = (!self.confirm && self.pending.len() > 1).then(|| button("all", "Secure all", cx, |this, _, window, cx| this.secure(None, window, cx)));
        let actions = div().flex().flex_wrap().justify_end().gap(px(8.)).mt(px(12.)).child(back.variant(Variant::Secondary)).child(anyway.variant(Variant::Secondary)).children(all);
        div().child(Header::new(dialog).title(tr(title, cx)).description(tr(description, cx))).child(body().children(keys).children(error).child(actions))
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_name_is_a_variable_of_the_shell() {
        for name in ["OPENAI_API_KEY", "_x", "a1"] {
            assert!(super::is_name(name));
        }
        for name in ["", "1a", "a-b", "a b", "ż", &"a".repeat(65)] {
            assert!(!super::is_name(name));
        }
    }
}
