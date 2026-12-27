//! This device's own name and icon for a computer, in a dialog: of an environment (`environment-add.tsx`) and of a
//! linked computer (`linked-hosts-settings.tsx`).

use std::rc::Rc;

use gpui_kit::base;
use gpui_kit::component::input::InputEvent;
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Entity, Focusable as _, SharedString, Subscription, Task, Window, div, px};

use super::parts::{ICONS, environment_icon, footer, form, kept_focus, problem, wide};
use crate::look::{look, radius};
use crate::ui::kit::button::{Button, Variant};
use crate::ui::kit::dialog::{Dialog, Handle, Header, Initial, body};
use crate::ui::kit::input::{Input, InputState};
use crate::ui::kit::{focus_ring, focus_visible};

/// What the dialog starts with.
pub struct Naming {
    pub title: SharedString,
    pub about: SharedString,
    /// Under the field.
    pub hint: Option<SharedString>,
    /// The name given here, empty for none.
    pub label: String,
    /// The computer's own name, which it has without one given.
    pub own: SharedString,
    pub icon: String,
    /// The icon it has without one picked.
    pub fallback: &'static str,
    /// In rem.
    pub width: f32,
}

type Save = Rc<dyn Fn(String, String, &mut App) -> Task<Result<(), String>>>;

/// `save` gets the name and the icon; the dialog stays, with the error, when it fails.
pub fn name(naming: Naming, save: impl Fn(String, String, &mut App) -> Task<Result<(), String>> + 'static, window: &mut Window, cx: &mut App) {
    let (title, about, width) = (naming.title.clone(), naming.about.clone(), naming.width);
    let view = cx.new(|cx| Form::new(naming, Rc::new(save), window, cx));
    let (inside, asked, first) = (view.clone(), view.clone(), view.read(cx).label.focus_handle(cx));
    let named = title.clone();
    let content = move |dialog: &Handle, _: &mut Window, _: &mut App| {
        div().child(Header::new(dialog).title(title.clone()).description(about.clone())).child(body().child(inside.clone()))
    };
    let dialog = wide(Dialog::new(content), width, window).name(named).initial_focus(Initial::This(first)).on_ask(move |_, _, cx| !asked.read(cx).saving).open(window, cx);
    view.update(cx, |view, _| view.dialog = Some(dialog));
}

struct Form {
    dialog: Option<Handle>,
    naming: Naming,
    save: Save,
    label: Entity<InputState>,
    saving: bool,
    error: SharedString,
    _enter: Subscription,
}

impl Form {
    fn new(naming: Naming, save: Save, window: &mut Window, cx: &mut Context<Form>) -> Form {
        let (own, given) = (naming.own.clone(), naming.label.clone());
        let label = cx.new(|cx| InputState::new(window, cx).placeholder(own).default_value(given).validate(|text, _| text.encode_utf16().count() <= 64));
        let enter = cx.subscribe_in(&label, window, |this, _, event, window, cx| {
            if let InputEvent::PressEnter { .. } = event {
                this.save(window, cx);
            }
        });
        Form { dialog: None, naming, save, label, saving: false, error: SharedString::default(), _enter: enter }
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Form>) {
        if std::mem::replace(&mut self.saving, true) {
            return;
        }
        cx.notify();
        let label = self.label.read(cx).value().trim().to_string();
        let saved = (self.save.clone())(label, self.naming.icon.clone(), cx);
        cx.spawn_in(window, async move |this, cx| {
            let saved = saved.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.saving = false;
                match saved {
                    Ok(()) => this.close(window, cx),
                    Err(error) => this.error = error.into(),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn close(&self, window: &mut Window, cx: &mut App) {
        if let Some(dialog) = &self.dialog {
            dialog.close(window, cx);
        }
    }
}

impl Render for Form {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Form>) -> impl IntoElement {
        let look = look(cx).tokens.clone();
        let names: Vec<&str> = std::iter::once("").chain(ICONS.iter().map(|(name, _)| *name)).collect();
        let count = names.len();
        let icons = names.into_iter().enumerate().map(|(index, name)| {
            let chosen = self.naming.icon == name;
            let focus = kept_focus(("icon-focus", index), window, cx);
            let ring = focus_visible(&focus, window).then(|| focus_ring(radius::MD, 1., 0., cx));
            let this = cx.weak_entity();
            base::Radio::new(("icon", index))
                .checked(chosen)
                .disabled(self.saving)
                .set_position(index + 1, count)
                .accessibility_label(if name.is_empty() { "Default icon" } else { name })
                .track_focus(&focus)
                .on_change(move |_, _, _, cx| {
                    let _ = this.update(cx, |this, cx| {
                        this.naming.icon = name.into();
                        cx.notify();
                    });
                })
                .relative()
                .rounded(radius::MD)
                .border_1()
                .border_color(if chosen { look.accent } else { gpui_kit::transparent_black() })
                .when(chosen, |icon| icon.bg(look.surface_muted))
                .hover(move |style| style.bg(look.surface_muted))
                // The glyph stands in a line of text there, with room under it.
                .h(px(39.))
                .p(px(8.))
                .child(environment_icon(name, self.naming.fallback, 16.))
                .children(ring)
        });
        let icons: Vec<_> = icons.collect();
        let field = Input::new(&self.label, "Name").labelled().disabled(self.saving);
        let field = match &self.naming.hint {
            Some(hint) => field.description(hint.clone()),
            None => field,
        };
        form()
            .child(field)
            .child(base::RadioGroup::new("icons").aria_label("Icon").flex().flex_wrap().gap(px(4.)).children(icons))
            .children((!self.error.is_empty()).then(|| problem("problem", self.error.clone(), cx)))
            .child(
                footer()
                    .child(Button::new("cancel").variant(Variant::Ghost).label("Cancel").disabled(self.saving).on_click(cx.listener(|this, _, window, cx| this.close(window, cx))))
                    .child(Button::new("save").label(if self.saving { "Saving…" } else { "Save" }).disabled(self.saving).on_click(cx.listener(|this, _, window, cx| this.save(window, cx)))),
            )
    }
}
