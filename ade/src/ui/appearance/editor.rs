//! The editor of a theme's colors (`ThemeEditor` of `appearance-themes-panel.tsx`): what is typed shows on the
//! interface at once and is kept by "Save colors". On macOS a color can be picked off the screen to learn which of the
//! theme's colors it is, where the web page asked the browser what paints an element.

use std::collections::{BTreeMap, BTreeSet};

use gpui_kit::component::input::InputEvent;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Entity, FocusHandle, Hsla, Role, SharedString, Subscription, WeakEntity, Window, div, px};

use super::controls::{Lines, aside, card, chip, chip_color, choice, columns, plain_row, words};
use super::model::Settings;
use super::page::AppearancePage;
use super::themes::{Mode, Palette, TOKENS, Theme, is_color};
use super::{appearance, change};
use crate::i18n::tr;
use crate::look::{color, look, radius, text};
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::input::{Input, InputState};
use crate::ui::settings::layout::{Frame, NAVIGATION, RAIL, problem};

pub(super) struct Editor {
    pub theme: String,
    page: WeakEntity<AppearancePage>,
    mode: Mode,
    saved: Palette,
    draft: Palette,
    inputs: Vec<(Entity<InputState>, Subscription)>,
    /// What each color was as the editor opened, for the field that sets none.
    inherited: BTreeMap<&'static str, String>,
    error: SharedString,
    picking: bool,
    /// The color picked off the screen, and the tokens that are it.
    picked: Option<(SharedString, BTreeSet<&'static str>)>,
    heading: FocusHandle,
}

/// What a variable of the interface is now, as a color that says itself.
fn inherited(cx: &App) -> BTreeMap<&'static str, String> {
    let (dark, choice, accent) = (look(cx).dark, look(cx).choice.clone(), crate::look::accent_text(cx));
    let over = if dark { choice.darks } else { choice.light };
    let value = |name: &str| crate::look::variable(dark, &over, &accent, name);
    let said = |variable: &str| {
        let text = value(variable)?;
        if text.contains("var(") { color::parse(&text, &value).map(color::hex) } else { Some(text) }
    };
    TOKENS.iter().filter_map(|(token, variable, _)| Some((*token, said(variable)?))).collect()
}

impl Editor {
    pub fn new(theme: String, page: WeakEntity<AppearancePage>, window: &mut Window, cx: &mut Context<Editor>) -> Editor {
        let now = appearance(cx).effective.mode;
        let known = appearance(cx).store.find(&theme).cloned().unwrap_or_default();
        let mode = if known.supports(now) { now } else { now.other() };
        let saved = known.palette(mode).cloned().unwrap_or_default();
        let inputs = TOKENS
            .iter()
            .map(|(token, ..)| {
                let input = cx.new(|cx| InputState::new(window, cx).default_value(saved.get(*token).cloned().unwrap_or_default()));
                let typed = cx.subscribe_in(&input, window, |editor: &mut Editor, input, event: &InputEvent, _, cx| {
                    if matches!(event, InputEvent::Change) {
                        let value = input.read(cx).value().to_string();
                        editor.set(token, value, cx);
                    }
                });
                (input, typed)
            })
            .collect();
        let heading = cx.focus_handle();
        heading.focus(window, cx);
        let editor = Editor { theme, page, mode, draft: saved.clone(), saved, inputs, inherited: inherited(cx), error: SharedString::default(), picking: false, picked: None, heading };
        editor.show(cx);
        editor
    }

    fn set(&mut self, token: &str, value: String, cx: &mut Context<Self>) {
        if self.draft.get(token).map(String::as_str).unwrap_or_default() == value {
            return;
        }
        if value.is_empty() {
            drop(self.draft.remove(token))
        } else {
            drop(self.draft.insert(token.into(), value))
        }
        self.show(cx);
        cx.notify();
    }

    /// Shows the theme in its slot, with the colors typed so far.
    fn show(&self, cx: &mut Context<Self>) {
        let valid: Palette = self.draft.iter().filter(|(_, value)| is_color(value)).map(|(token, value)| (token.clone(), value.clone())).collect();
        let (theme, mode) = (self.theme.clone(), self.mode);
        cx.defer(move |cx| {
            change(cx, |store| {
                store.preview_edit(&theme, mode, valid);
                store.preview(Some(|settings: &mut Settings| settings.set_theme(mode, &theme)));
            });
        });
    }

    fn write(&mut self, palette: Palette, window: &mut Window, cx: &mut Context<Self>) {
        self.draft = palette;
        for ((token, ..), (input, _)) in TOKENS.iter().zip(&self.inputs) {
            let value = self.draft.get(*token).cloned().unwrap_or_default();
            if *input.read(cx).value() != *value {
                input.update(cx, |input, cx| input.set_value(value, window, cx));
            }
        }
        self.show(cx);
        cx.notify();
    }

    fn switch(&mut self, mode: Mode, window: &mut Window, cx: &mut Context<Self>) {
        self.mode = mode;
        self.saved = appearance(cx).store.find(&self.theme).and_then(|theme| theme.palette(mode).cloned()).unwrap_or_default();
        self.write(self.saved.clone(), window, cx);
    }

    fn close(&self, said: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        let page = self.page.clone();
        // The page holds this editor, and is drawing it.
        window.defer(cx, move |window, cx| {
            let _ = page.update(cx, |page, cx| {
                page.edit(None, window, cx);
                if let Some(said) = said {
                    page.say(said, cx);
                }
            });
        });
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (id, mode, palette) = (self.theme.clone(), self.mode, self.draft.clone());
        let Some((own, name)) = appearance(cx).store.find(&id).map(|theme| (theme.own(), theme.name.clone())) else { return };
        match change(cx, |store| store.save_edit(&id, mode, palette, true)) {
            Ok(_) => self.close(Some(if own { format!("Saved {name}.") } else { format!("Saved your copy of {name}.") }), window, cx),
            Err(error) => {
                self.error = error.into();
                cx.notify();
            }
        }
    }

    #[cfg(target_os = "macos")]
    fn pick(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (sender, picked) = async_channel::bounded(1);
        sampler::show(sender);
        self.picking = true;
        cx.notify();
        cx.spawn_in(window, async move |editor, cx| {
            let color = picked.recv().await.ok().flatten();
            let _ = editor.update(cx, |editor, cx| {
                editor.picking = false;
                if let Some(color) = color {
                    let found = tokens_of(color, cx);
                    editor.picked = Some((color::hex([color[0], color[1], color[2], 1.]).into(), found));
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn field(&self, at: usize, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let (token, _, label) = TOKENS[at];
        let input = self.inputs[at].0.clone();
        let value = self.draft.get(token).cloned().unwrap_or_default();
        let inherited = self.inherited.get(token).cloned().unwrap_or_default();
        let invalid = !value.is_empty() && !is_color(&value);
        let shown = chip_color(if value.is_empty() { &inherited } else { &value }, cx);
        let picked = self.picked.as_ref().is_some_and(|(_, tokens)| tokens.contains(token));
        input.update(cx, |input, cx| input.set_placeholder(if inherited.is_empty() { "inherited".to_string() } else { inherited }, window, cx));
        let editor = cx.weak_entity();
        let write = move |value: String, window: &mut Window, cx: &mut App| {
            let _ = editor.update(cx, |editor, cx| {
                let palette = editor.draft.iter().map(|(token, value)| (token.clone(), value.clone())).chain([(token.to_string(), value)]).collect();
                editor.write(palette, window, cx);
            });
        };
        let look = look(cx);
        let field = Input::new(&input, label)
            .invalid(invalid)
            .h(px(28.))
            .min_h(px(28.))
            .px(px(8.))
            .rounded(radius::MD)
            .border_color(if invalid { look.danger } else { look.border_strong })
            .bg(look.background)
            .font(look.mono.clone());
        let name = text(div(), 400, 12., 18.).text_color(look.text_secondary).child(label);
        let outline = picked.then(|| div().absolute().inset(px(-3.)).rounded(px(11.)).border_2().border_color(look.accent));
        div()
            .id(token)
            .relative()
            .flex()
            .items_center()
            .gap(px(10.))
            .p(px(4.))
            .min_w_0()
            .children(outline)
            .child(chip(token, label, shown, write, cx))
            .child(div().flex().flex_col().flex_1().min_w_0().child(name).child(text(field, 400, 12., 16.)))
            .into_any_element()
    }
}

/// The tokens whose color on screen is `color`, within what a display's own profile rounds away.
fn tokens_of(color: [f32; 3], cx: &App) -> BTreeSet<&'static str> {
    let look = look(cx);
    let value = |name: &str| {
        let over = if look.dark { &look.choice.darks } else { &look.choice.light };
        crate::look::variable(look.dark, over, &crate::look::accent_text(cx), name)
    };
    let near = |variable: &str| {
        let own = color::parse(&format!("var({variable})"), &value)?;
        (0..3).all(|at| (own[at] - color[at]).abs() < 2.5 / 255.).then_some(())
    };
    TOKENS.iter().filter(|(_, variable, _)| near(variable).is_some()).map(|(token, ..)| *token).collect()
}

impl Render for Editor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = appearance(cx).store.find(&self.theme).cloned().unwrap_or_default();
        let changed = self.draft != self.saved;
        let invalid = self.draft.values().any(|value| !is_color(value));
        let title = if theme.own() { format!("Edit {}", theme.name) } else { format!("Customize {}", theme.name) };
        let both = Mode::ALL.iter().all(|mode| theme.supports(*mode));
        let editor = cx.weak_entity();
        let modes = both.then(|| {
            let switch = move |mode: Mode, window: &mut Window, cx: &mut App| drop(editor.update(cx, |editor, cx| editor.switch(mode, window, cx)));
            choice("Palette being edited", &[(Mode::Light, "Light"), (Mode::Dark, "Dark")], self.mode, switch, cx)
        });
        #[cfg(target_os = "macos")]
        let pick = {
            let label = if self.picking { "Click the interface… (Esc cancels)" } else { "Pick from the interface" };
            Some(Button::new("pick").variant(Variant::Secondary).size_of(Size::Sm).label(label).disabled(self.picking).on_click(cx.listener(|editor, _, window, cx| editor.pick(window, cx))))
        };
        #[cfg(not(target_os = "macos"))]
        let pick: Option<Button> = None;
        let head = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(12.))
            .child(text(div(), 500, 16., 24.).id("title").track_focus(&self.heading).role(Role::Heading).aria_level(3).aria_label(title.clone()).child(title.clone()))
            .children(modes)
            .child(div().flex().gap(px(8.)).ml_auto().children(pick));
        let mut about = String::new();
        if theme.builtin {
            about += "Saving makes a copy of your own; the built-in theme stays as it is. ";
        } else if theme.published {
            about += &format!("{} ", tr("Saving makes a copy of your own; the published theme stays as it is.", cx));
        }
        about += "Colors show on the interface as you type. Literal colors only: #rrggbb, rgb(), oklch(), color-mix() of those, or ACCENT for the system accent.";
        let picked = self.picked.as_ref().map(|(color, tokens)| {
            let names: Vec<&str> = TOKENS.iter().filter(|(token, ..)| tokens.contains(token)).map(|(.., label)| *label).collect();
            let said = if names.is_empty() { "painted by no token of the theme.".to_string() } else { names.join(", ") };
            text(div(), 400, 14., 20.)
                .id("picked")
                .role(Role::Status)
                .aria_label(format!("{color}: {said}"))
                .flex()
                .child(text(div(), 700, 14., 20.).child(color.clone()))
                .child(div().min_w_0().flex_1().child(format!(": {said}")))
        });
        let frame = Frame::of(window, cx);
        let room = (frame.page - if frame.narrow { RAIL } else { NAVIGATION } - 32.).min(760.) - 2. - 32.;
        // 280 px at least, and 16 px between two.
        let across = columns(room - 4., 276.);
        let fields: Vec<AnyElement> = (0..TOKENS.len()).map(|at| self.field(at, window, cx)).collect();
        let palette = div()
            .id("palette")
            .role(Role::Group)
            .aria_label(if self.mode == Mode::Dark { "Dark palette" } else { "Light palette" })
            .grid()
            .grid_cols(across)
            .gap_x(px(16.))
            .gap_y(px(10.))
            .p(px(16.))
            .children(fields);
        let buttons = div()
            .flex()
            .flex_wrap()
            .gap(px(4.))
            .px(px(16.))
            .pt(px(4.))
            .pb(px(14.))
            .child(Button::new("save").label("Save colors").disabled(invalid || (!changed && theme.own())).on_click(cx.listener(|editor, _, window, cx| editor.save(window, cx))))
            .child(
                Button::new("reset").variant(Variant::Ghost).label("Reset to saved").disabled(!changed).on_click(cx.listener(|editor, _, window, cx| editor.write(editor.saved.clone(), window, cx))),
            )
            .child(Button::new("cancel").variant(Variant::Ghost).label("Cancel").on_click(cx.listener(|editor, _, window, cx| editor.close(None, window, cx))));
        let css = words("Custom CSS", css_words(&theme), cx);
        let lines = Lines::default()
            .row(plain_row(true).child(head).child(aside(about, cx)).children(picked))
            .other(palette)
            .other(div().px(px(16.)).children((!self.error.is_empty()).then(|| problem(self.error.clone(), cx).pb(px(8.)))))
            .other(buttons)
            .row(plain_row(false).child(css));
        card(lines, cx).id("theme editor").data("testid", "theme-editor").role(Role::Group).aria_label(title)
    }
}

/// What the page says of a theme's CSS, which only a web page can use.
fn css_words(theme: &Theme) -> &'static str {
    if theme.css.is_some() {
        "This theme carries CSS. It is kept and exported with the theme, and not applied: this version of Agent is not a web page."
    } else {
        "Not available: this version of Agent is not a web page. CSS a theme brings is kept and exported with it."
    }
}

/// The system's magnifier, which gives the color under it without asking for any permission.
#[cfg(target_os = "macos")]
mod sampler {
    use objc2_app_kit::{NSColor, NSColorSampler, NSColorSpace};

    pub fn show(answer: async_channel::Sender<Option<[f32; 3]>>) {
        let picked = block2::RcBlock::new(move |color: *mut NSColor| {
            // SAFETY: the system hands over a color or null, alive for the call.
            let color = unsafe { color.as_ref() }.and_then(|color| color.colorUsingColorSpace(&NSColorSpace::sRGBColorSpace()));
            let _ = answer.try_send(color.map(|color| [color.redComponent(), color.greenComponent(), color.blueComponent()].map(|part| part as f32)));
        });
        // SAFETY: the main thread is the one views run on, and the sampler keeps itself and the block until it is done.
        unsafe { NSColorSampler::new().showSamplerWithSelectionHandler(&picked) };
    }
}
