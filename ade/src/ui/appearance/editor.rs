//! The editor of a theme's colors (`ThemeEditor` of `appearance-themes-panel.tsx`): what is typed shows on the
//! interface at once and is kept by "Save colors". A color can be picked off the screen to learn which of the theme's
//! colors it is, where the web page asked the browser what paints an element.

use std::collections::{BTreeMap, BTreeSet};

use gpui_kit::component::input::InputEvent;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Entity, FocusHandle, Role, SharedString, Subscription, WeakEntity, Window, div};

use super::controls::{Lines, aside, card, chip, chip_color, choice, columns, plain_row, toggle, words};
use super::css::{self, Cleaned};
use super::model::Settings;
use super::page::AppearancePage;
use super::themes::{Mode, Palette, TOKENS, Theme, is_color};
use super::{Appearance, appearance, change, dressed, page_of, written_over};
use crate::look::page::{px, text};
use crate::i18n::tr;
use crate::look::{color, elements, look, radius};
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::input::{Input, InputState};
use crate::ui::kit::textarea::{Textarea, TextareaState};
use crate::ui::settings::layout::{Frame, NAVIGATION, RAIL, problem};

pub(super) struct Editor {
    pub theme: String,
    page: WeakEntity<AppearancePage>,
    /// How the interface looked when it opened.
    pub opened: Mode,
    mode: Mode,
    saved: Palette,
    draft: Palette,
    inputs: Vec<(Entity<InputState>, Subscription)>,
    /// What each color was as the editor opened, for the field that sets none.
    inherited: BTreeMap<&'static str, String>,
    error: SharedString,
    css: Entity<TextareaState>,
    /// What of the CSS typed so far is kept, and what the page says of it.
    read: Read,
    _typed: Subscription,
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
        let written = known.css.clone().unwrap_or_default();
        let css = cx.new(|cx| TextareaState::new(window, cx).placeholder(":root { --radius-md: 2px; }").default_value(written.clone()));
        let typed = cx.subscribe(&css, |editor: &mut Editor, css, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                editor.read = read_css(&css.read(cx).value(), cx);
                cx.notify();
            }
        });
        let read = read_css(&written, cx);
        let editor = Editor {
            theme,
            page,
            opened: now,
            mode,
            draft: saved.clone(),
            saved,
            inputs,
            inherited: inherited(cx),
            error: SharedString::default(),
            css,
            read,
            _typed: typed,
            picking: false,
            picked: None,
            heading,
        };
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

    fn save_css(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (id, written) = (self.theme.clone(), self.css.read(cx).value().to_string());
        match change(cx, |store| store.save_css(&id, &written)) {
            Ok(left_out) => {
                self.error = SharedString::default();
                let text = css::sanitize(&written).css;
                self.css.update(cx, |css, cx| css.set_value(text, window, cx));
                let left_out = if left_out > 0 { format!("; {} left out", css::items(left_out)) } else { String::new() };
                let on = if appearance(cx).shown.allow_custom_css { "." } else { ", and off until you allow custom CSS." };
                let page = self.page.clone();
                // The page holds this editor, and is drawing it.
                cx.defer(move |cx| drop(page.update(cx, |page, cx| page.say(format!("CSS saved{left_out}{on}"), cx))));
            }
            Err(error) => self.error = error.into(),
        }
        cx.notify();
    }

    /// The field of the theme's CSS, what of it is left out and what of it does not apply.
    fn css(&self, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let row = plain_row(true);
        let look = look(cx);
        let bullets = |name: &'static str, items: Vec<String>| {
            let items = items
                .into_iter()
                .take(12)
                .enumerate()
                .map(|(at, words)| div().id(at).role(Role::ListItem).aria_label(words.clone()).flex().gap(gpui_kit::px(8.)).pl(gpui_kit::px(8.)).child("•").child(div().min_w_0().flex_1().child(words)));
            crate::look::text(div(), 400, 12., 16.).text_color(look.text_secondary).id(name).role(Role::List).aria_label(name).children(items)
        };
        let Read { cleaned, note, skipped } = &self.read;
        let does_not = (!skipped.is_empty()).then(|| {
            let count = css::items(skipped.len());
            let about = format!(
                "{count} of this CSS {} here. Colors, backgrounds, borders, corners, outlines, opacity and fonts apply to the elements the theme guide names.",
                if skipped.len() == 1 { "does not apply" } else { "do not apply" }
            );
            div().flex().flex_col().gap(gpui_kit::px(4.)).child(aside(about, cx).id("css not applied").role(Role::Note)).child(bullets("Not applied from the CSS", skipped.clone()))
        });
        let note = (does_not.is_some() || note.is_some()).then(|| div().flex().flex_col().gap(gpui_kit::px(8.)).children(does_not).children(note.map(|note| aside(note, cx).id("css note").role(Role::Note))));
        if !theme.own() {
            let words = if theme.published {
                tr("The CSS of a published theme is in its file. Save a copy of the colors, then edit the copy.", cx)
            } else {
                "A built-in theme has no CSS of its own. Save a copy of the colors, then edit the copy to add CSS.".into()
            };
            return row.child(crate::look::text(div(), 400, 14., 20.).text_color(look.text_secondary).child(words)).children(note).into_any_element();
        }
        let (removed, empty) = (&cleaned.removed, self.css.read(cx).value().is_empty());
        let about = match removed.len() {
            0 if empty => "Selectors such as :root[data-theme=dark] work.".to_string(),
            0 => "Nothing will be left out.".into(),
            count => format!("{} will be left out.", css::items(count)),
        };
        let field = Textarea::new(&self.css, "CSS of this theme")
            .labelled()
            .description(about)
            .w_full()
            .h(px(160.))
            .p(px(10.))
            .rounded(radius::LG)
            .border_color(look.border_strong)
            .bg(look.background)
            .font(look.mono.clone());
        let left = (!removed.is_empty()).then(|| {
            let words = |item: &css::Removed| if item.text.is_empty() { item.reason.label().to_string() } else { format!("{}: {}", item.reason.label(), item.text) };
            bullets("Left out of the CSS", removed.iter().map(words).collect())
        });
        let off = (!appearance(cx).shown.allow_custom_css && !empty).then(|| aside("Saved CSS stays off until custom CSS is allowed.", cx).self_center());
        let save = Button::new("save css").variant(Variant::Secondary).size_of(Size::Sm).label("Save CSS").on_click(cx.listener(|editor, _, window, cx| editor.save_css(window, cx)));
        row.child(text(field, 400, 12., 18.)).children(left).children(note).child(div().flex().gap(px(8.)).child(save).children(off)).into_any_element()
    }

    fn pick(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (sender, picked) = async_channel::bounded(1);
        sampler::show(sender);
        self.picking = true;
        cx.notify();
        cx.spawn_in(window, async move |editor, cx| {
            let color = picked.recv().await;
            let _ = editor.update(cx, |editor, cx| {
                editor.picking = false;
                editor.error = if color.is_err() { "This desktop has no color picker.".into() } else { SharedString::default() };
                if let Ok(Some(color)) = color {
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
        let pick = {
            let label = if self.picking { "Click the interface… (Esc cancels)" } else { "Pick from the interface" };
            Button::new("pick").variant(Variant::Secondary).size_of(Size::Sm).label(label).disabled(self.picking).on_click(cx.listener(|editor, _, window, cx| editor.pick(window, cx)))
        };
        let head = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(gpui_kit::px(12.))
            .child(crate::look::text(div(), 500, 16., 24.).id("title").track_focus(&self.heading).role(Role::Heading).aria_level(3).aria_label(title.clone()).child(title.clone()))
            .children(modes)
            .child(div().flex().gap(gpui_kit::px(8.)).ml_auto().child(pick));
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
            crate::look::text(div(), 400, 14., 20.)
                .id("picked")
                .role(Role::Status)
                .aria_label(format!("{color}: {said}"))
                .flex()
                .child(crate::look::text(div(), 700, 14., 20.).child(color.clone()))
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
        let key = if cfg!(target_os = "macos") { "⌘" } else { "Ctrl" };
        let about_css = format!(
            "Off until you allow it. It cannot load anything from outside the app, and text its variables would make unreadable is corrected. Rules for single elements are paused while Agent asks you something: an approval, a question, a secret or a dialog. If the interface becomes hard to use, press {key}+Alt+A to turn it off."
        );
        let allow = toggle("Allow custom CSS", appearance(cx).shown.allow_custom_css, |on, settings| settings.allow_custom_css = on);
        let allow = plain_row(false).child(words("Custom CSS", about_css, cx)).child(allow);
        let paused = (elements::paused(cx) && !look(cx).choice.elements.is_empty())
            .then(|| aside("Custom CSS is paused while Agent is asking you something. It comes back when the approval, question or dialog is closed.", cx).id("css paused").role(Role::Status));
        let css = self.css(&theme, cx);
        let lines = Lines::default()
            .row(plain_row(true).child(head).child(aside(about, cx)).children(picked))
            .other(palette)
            .other(div().px(gpui_kit::px(16.)).children((!self.error.is_empty()).then(|| problem(self.error.clone(), cx).pb(gpui_kit::px(8.)))))
            .other(buttons)
            .row(div().flex().flex_col().child(allow).children(paused.map(|paused| div().px(px(16.)).pb(px(12.)).child(paused))))
            .row(css);
        card(lines, cx).id("theme editor").data("testid", "theme-editor").role(Role::Group).aria_label(title)
    }
}

/// What the page says of the CSS typed so far: what of it is kept, and what of that does not apply.
struct Read {
    cleaned: Cleaned,
    note: Option<&'static str>,
    skipped: Vec<String>,
}

fn read_css(text: &str, cx: &App) -> Read {
    let Appearance { store, shown, effective, .. } = appearance(cx);
    let (cleaned, mode, accent) = (css::sanitize(text), effective.mode, crate::look::accent_text(cx));
    let applied = css::applied(&cleaned.css, &page_of(shown, effective, mode));
    let skipped = applied.skipped(&dressed(&applied, &written_over(store, shown, effective, mode, &accent), mode, &accent, cx));
    Read { cleaned, note: applied.note(), skipped }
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

/// The desktop's own picker, through its portal. A desktop without one drops `answer`.
#[cfg(target_os = "linux")]
mod sampler {
    use ashpd::desktop::{Color, ResponseError};

    pub fn show(answer: async_channel::Sender<Option<[f32; 3]>>) {
        std::thread::spawn(move || {
            let picked = async_io::block_on(async { Color::pick().send().await?.response() });
            let color = match picked {
                Ok(color) => Some([color.red(), color.green(), color.blue()].map(|part| part as f32)),
                Err(ashpd::Error::Response(ResponseError::Cancelled)) => None,
                Err(error) => return eprintln!("ade: no color was picked: {error}"),
            };
            let _ = answer.try_send(color);
        });
    }
}

/// Windows has no picker for programs. While one picks here, a layer over the whole screen that cannot be seen takes
/// the click, so that nothing under it is pressed, and the color is read where the pointer is.
#[cfg(windows)]
mod sampler {
    use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, WPARAM};
    use windows::Win32::Graphics::Gdi::{CLR_INVALID, GetDC, GetPixel, ReleaseDC};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::Input::KeyboardAndMouse::{SetFocus, VK_ESCAPE};
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetCursorPos, GetMessageW, GetSystemMetrics, IDC_CROSS, LWA_ALPHA, LoadCursorW, MSG, PostQuitMessage, RegisterClassW,
        SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SetForegroundWindow, SetLayeredWindowAttributes, WM_KEYDOWN, WM_KILLFOCUS, WM_LBUTTONDOWN, WM_RBUTTONDOWN,
        WNDCLASSW, WS_EX_LAYERED, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP, WS_VISIBLE,
    };
    use windows::core::w;

    pub fn show(answer: async_channel::Sender<Option<[f32; 3]>>) {
        // Its messages are read here and not by gpui's loop.
        std::thread::spawn(move || {
            if let Ok(color) = pick() {
                let _ = answer.try_send(color);
            }
        });
    }

    fn pick() -> windows::core::Result<Option<[f32; 3]>> {
        // SAFETY: the window lives and dies on this thread, and gets only what each call names.
        unsafe {
            let class =
                WNDCLASSW { lpfnWndProc: Some(hear), hInstance: GetModuleHandleW(None)?.into(), hCursor: LoadCursorW(None, IDC_CROSS)?, lpszClassName: w!("AgentColorPicker"), ..Default::default() };
            // A second time it is there already.
            RegisterClassW(&class);
            let [left, top, width, height] = [SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN].map(|which| GetSystemMetrics(which));
            let layer = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
                class.lpszClassName,
                w!(""),
                WS_POPUP | WS_VISIBLE,
                left,
                top,
                width,
                height,
                None,
                None,
                Some(class.hInstance),
                None,
            )?;
            // At 0 Windows would let the click through; 1 of 255 cannot be seen.
            SetLayeredWindowAttributes(layer, COLORREF(0), 1, LWA_ALPHA)?;
            let _ = SetForegroundWindow(layer);
            let _ = SetFocus(Some(layer));
            let mut message = MSG::default();
            while GetMessageW(&mut message, None, 0, 0).0 > 0 {
                DispatchMessageW(&message);
            }
            let _ = DestroyWindow(layer);
            if message.wParam.0 == 0 {
                return Ok(None);
            }
            let mut at = POINT::default();
            GetCursorPos(&mut at)?;
            let screen = GetDC(None);
            let color = GetPixel(screen, at.x, at.y);
            ReleaseDC(None, screen);
            // COLORREF is 0x00bbggrr.
            Ok((color.0 != CLR_INVALID).then(|| [0, 8, 16].map(|shift| (color.0 >> shift & 0xFF) as f32 / 255.)))
        }
    }

    /// Ends with 1 for a click, and with 0 for Escape, the other button or another window in front.
    unsafe extern "system" fn hear(window: HWND, message: u32, one: WPARAM, two: LPARAM) -> LRESULT {
        // SAFETY: Windows calls this with a message of its own.
        unsafe {
            match message {
                WM_LBUTTONDOWN => PostQuitMessage(1),
                WM_RBUTTONDOWN | WM_KILLFOCUS => PostQuitMessage(0),
                WM_KEYDOWN if one.0 == usize::from(VK_ESCAPE.0) => PostQuitMessage(0),
                _ => return DefWindowProcW(window, message, one, two),
            }
            LRESULT(0)
        }
    }
}
