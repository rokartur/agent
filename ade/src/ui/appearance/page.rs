//! The appearance page (`appearance-page.tsx`): color scheme and themes, contrast and glass, layout and motion,
//! typography. Every control previews as it moves and commits as one undo step; `store.rs` has the state.
//!
//! A row a link or a result of the settings' search asks for opens the fold that holds it, and the composer's and the
//! terminal's font rows turn "Separate fonts" on, since they are only there with it.

use std::time::Duration;

use gpui_kit::component::scroll::ScrollbarAxis;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Entity, FocusHandle, KeyDownEvent, Role, ScrollHandle, SharedString, Subscription, Window, div};

use super::cards::Cards;
use super::controls::{FontField, Lines, Range, Sample, aside, choice, fold, milliseconds, panel_demo, percent, pixels, plain_row, row, sample, section, toggle, words};
use super::editor::Editor;
use super::icon_picker::Picker;
use super::model::{self, ChatWidth, Fold, Forced, Identification, Limits, PreviewWidth, Scheme, Settings, Status, reveal_of, rows};
use super::themes::Mode;
use super::{Appearance, appearance, change, dialogs, set};
use crate::look::look;
use crate::look::page::px;
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::scroll_area::ScrollArea;
use crate::ui::kit::select::{Choice, Select};
use crate::ui::settings::Place;
use crate::ui::settings::layout::{self, Frame, NAVIGATION, RAIL, anchor, problem};

const SANS: [&str; 8] = ["Inter", "SF Pro Text", "Segoe UI", "Roboto", "Helvetica Neue", "Arial", "Noto Sans", "Georgia"];
const MONO: [&str; 9] = ["JetBrains Mono", "Fira Code", "SF Mono", "Menlo", "Consolas", "Cascadia Code", "Source Code Pro", "IBM Plex Mono", "Hack"];

/// The widest the page's sections are.
const BODY: f32 = 760.;

pub fn settings_page(place: &Place, window: &mut Window, cx: &mut App) -> AnyElement {
    let page = window.use_keyed_state("appearance page", cx, |window, cx| AppearancePage::new(place.clone(), window, cx));
    page.update(cx, |page, _| page.place = place.clone());
    page.into_any_element()
}

pub(super) struct AppearancePage {
    place: Place,
    focus: FocusHandle,
    heading: FocusHandle,
    scroll: ScrollHandle,
    message: SharedString,
    pub(super) cards: Cards,
    pub(super) icons: Picker,
    pub(super) editor: Option<Entity<Editor>>,
    /// What had the focus when the editor opened: it has it back.
    opener: Option<FocusHandle>,
    fonts: [Entity<FontField>; 4],
    demo: bool,
    layout_open: bool,
    typography_open: bool,
    /// The row that was asked for last, and has opened its fold.
    asked: SharedString,
    _gone: Subscription,
}

impl AppearancePage {
    fn new(place: Place, window: &mut Window, cx: &mut Context<Self>) -> AppearancePage {
        let heading = cx.focus_handle();
        heading.focus(window, cx);
        let mut font = |title: &str, field: fn(&mut Settings) -> &mut String, suggestions: &'static [&'static str]| {
            let label = format!("{title} font family");
            cx.new(|cx| FontField::new(label, field, suggestions, window, cx))
        };
        let fonts = [
            font("Interface", |settings| &mut settings.font_family_sans, &SANS),
            font("Code", |settings| &mut settings.font_family_code, &MONO),
            font("Composer", |settings| &mut settings.font_family_composer, &SANS),
            font("Terminal", |settings| &mut settings.font_family_terminal, &MONO),
        ];
        // What was only tried on goes with the page.
        let gone = cx.on_release(|_, cx| {
            cx.defer(|cx| {
                change(cx, |store| {
                    store.end_edit();
                    store.preview(None::<fn(&mut Settings)>)
                });
            })
        });
        AppearancePage {
            place,
            focus: cx.focus_handle(),
            heading,
            scroll: ScrollHandle::new(),
            message: SharedString::default(),
            cards: Cards::new(window, cx),
            icons: Picker::new(cx),
            editor: None,
            opener: None,
            fonts,
            demo: true,
            layout_open: false,
            typography_open: appearance(cx).shown.separate_fonts,
            asked: SharedString::default(),
            _gone: gone,
        }
    }

    pub(super) fn say(&mut self, words: String, cx: &mut Context<Self>) {
        self.message = words.into();
        cx.notify();
    }

    /// Opens the editor on a theme, or closes it.
    pub(super) fn edit(&mut self, id: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        if id.is_some() && self.editor.is_none() {
            self.opener = window.focused(cx);
        }
        let closed = id.is_none() && self.editor.is_some();
        self.editor = id.map(|id| {
            let page = cx.weak_entity();
            cx.new(|cx| Editor::new(id, page, window, cx))
        });
        if closed {
            // The editor took what had the focus with it.
            self.opener.take().unwrap_or_else(|| self.heading.clone()).focus(window, cx);
            cx.defer(|cx| {
                change(cx, |store| {
                    store.end_edit();
                    store.preview(None::<fn(&mut Settings)>)
                });
            });
        }
        cx.notify();
    }

    fn toggle_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Appearance { shown, effective, .. } = appearance(cx);
        let id = self.editor.is_none().then(|| shown.theme(effective.mode).to_string());
        self.edit(id, window, cx);
    }

    fn undo(&mut self, redo: bool, cx: &mut Context<Self>) {
        change(cx, |store| if redo { store.redo() } else { store.undo() });
        self.say(if redo { "Redone." } else { "Undone." }.into(), cx);
    }

    fn pressed(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let (key, keys) = (&*event.keystroke.key, event.keystroke.modifiers);
        let ours = keys.secondary(cx) && !(keys.control && keys.platform);
        let typing = window.context_stack().iter().any(|context| context.contains("Input"));
        match key {
            // Escape leaves the editor first, then the page.
            "escape" if !event.is_held => {
                if self.editor.is_some() {
                    self.edit(None, window, cx);
                } else {
                    let place = self.place.clone();
                    window.defer(cx, move |window, cx| place.close(window, cx));
                }
            }
            "z" if ours && !keys.alt && !typing => self.undo(keys.shift, cx),
            "y" if ours && !keys.alt && !typing && !cfg!(target_os = "macos") => self.undo(true, cx),
            "t" if ours && keys.alt && keys.shift => self.toggle_editor(window, cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    /// Opens what holds the row a link asks for.
    fn reveal(&mut self, window: &Window, cx: &mut Context<Self>) {
        let wanted = layout::wanted(window, cx);
        if wanted == self.asked {
            return;
        }
        let (fold, separate) = reveal_of(&wanted);
        self.asked = wanted;
        match fold {
            Some(Fold::Layout) => self.layout_open = true,
            Some(Fold::Typography) => self.typography_open = true,
            None => {}
        }
        // The setting is saved: the terminal reads it, and a font chosen without it would change nothing.
        if separate && !appearance(cx).store.settings().separate_fonts {
            cx.defer(|cx| drop(set(cx, |settings| settings.separate_fonts = true)));
        }
    }

    fn reset(id: &'static str, label: &'static str, said: &'static str, reset: fn(&mut Settings, Settings), cx: &mut Context<Self>) -> Button {
        Button::new(id).variant(Variant::Ghost).label(label).on_click(cx.listener(move |page, _, _, cx| {
            let _ = set(cx, |settings| reset(settings, Settings::default()));
            page.say(said.into(), cx);
        }))
    }

    fn color(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let (shown, effective) = (appearance(cx).shown.clone(), appearance(cx).effective.clone());
        let known = appearance(cx).store.known();
        let theme = |mode: Mode, label: &'static str, description: &'static str, window: &mut Window, cx: &mut Context<Self>| {
            let options = known.iter().filter(|theme| theme.supports(mode)).map(|theme| Choice::new(theme.id.clone(), theme.name.clone()));
            let select = Select::new(label, label, shown.theme(mode).to_string())
                .options(options.collect::<Vec<_>>())
                .on_change(move |id, _, cx| {
                    let id = id.clone();
                    let _ = set(cx, move |settings| settings.set_theme(mode, &id));
                })
                .w(gpui_kit::px(192.));
            row(None, label, description, select, window, cx)
        };
        let light = theme(Mode::Light, "Light theme", "Used when the interface is light.", window, cx);
        let dark = theme(Mode::Dark, "Dark theme", "Used when the interface is dark.", window, cx);
        let scheme = choice(
            "Color scheme",
            &[(Scheme::System, "System"), (Scheme::Light, "Light"), (Scheme::Dark, "Dark")],
            shown.scheme,
            |scheme, _, cx| drop(set(cx, |settings| settings.scheme = scheme)),
            cx,
        );
        let contrast = Range::of("Contrast", shown.contrast, model::CONTRAST, percent, |settings| &mut settings.contrast);
        let high = choice("High contrast", &[(Forced::System, "System"), (Forced::On, "On")], shown.high_contrast, |value, _, cx| drop(set(cx, |settings| settings.high_contrast = value)), cx);
        let glass = Range::of("Glass", shown.glass, model::GLASS, percent, |settings| &mut settings.glass);
        let said = if effective.high_contrast { "On: contrast is at least 150% and the focus ring is heavier." } else { "Follows your system's high-contrast setting." };
        let reset = Self::reset(
            "reset color",
            "Reset color settings",
            "Color settings reset.",
            |settings, d| {
                settings.accent = d.accent;
                (settings.scheme, settings.light_theme, settings.dark_theme, settings.contrast, settings.high_contrast, settings.glass) =
                    (d.scheme, d.light_theme, d.dark_theme, d.contrast, d.high_contrast, d.glass)
            },
            cx,
        );
        let accents = self.accents(window, cx);
        let about = "Buttons, switches, links, the text selection and the focus ring. Auto takes the theme's color or your computer's.";
        let lines = Lines::default()
            .row(row(Some(rows::SCHEME), "Color scheme", "System follows the light or dark setting of your computer.", scheme, window, cx))
            .row(row(Some(rows::ACCENT), "Accent color", about, accents, window, cx))
            .row(light)
            .row(dark)
            .row(row(Some(rows::CONTRAST), "Contrast", "Text and borders, 50–200%. 100% is the theme as designed.", contrast, window, cx))
            .row(row(None, "High contrast", said, high, window, cx))
            .row(row(Some(rows::GLASS), "Glass", "How solid menus and panels are, 40–100%. At 100% they are opaque.", glass, window, cx))
            .row(plain_row(false).child(reset));
        section("Color", None, lines, window, cx)
    }

    fn theme_section(&mut self, room: f32, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let mode = appearance(cx).effective.mode;
        let import = Button::new("import").variant(Variant::Secondary).size_of(Size::Sm).label("Import theme…").on_click(cx.listener(|_, _, window, cx| dialogs::import(cx.weak_entity(), window, cx)));
        let label = if self.editor.is_some() { "Close the editor" } else { "Theme editor" };
        let editor = Button::new("theme editor").variant(Variant::Secondary).size_of(Size::Sm).label(label).on_click(cx.listener(|page, _, window, cx| page.toggle_editor(window, cx)));
        let line = crate::look::text(div(), 400, 14., 20.).min_w_0().text_color(look(cx).text_secondary).child(format!("Pick a theme for {} mode. Hover or focus one to preview it.", mode.name()));
        let head = plain_row(true).child(div().flex().flex_wrap().items_center().gap(px(8.)).child(line).child(div().flex().flex_wrap().gap(px(8.)).ml_auto().child(import).child(editor)));
        let lines = self.themes(room, Lines::default().row(head), window, cx);
        section("Themes", Some(rows::THEMES), lines, window, cx)
    }

    fn background(&mut self, room: f32, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let plain = appearance(cx).effective.high_contrast;
        let words = if plain { "High contrast is on, so an empty session stays plain whatever is chosen here." } else { "What an empty session shows until its first message." };
        let line = plain_row(true).child(crate::look::text(div(), 400, 14., 20.).min_w_0().text_color(look(cx).text_secondary).child(words));
        let cards = self.backdrops(room, window, cx);
        section("New session background", Some(rows::BACKDROP), Lines::default().row(line).other(cards), window, cx)
    }

    fn layout(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let (shown, reduced) = (appearance(cx).shown.clone(), appearance(cx).effective.reduced_motion);
        let width = choice(
            "Chat width",
            &[(ChatWidth::Comfortable, "Comfortable"), (ChatWidth::Wide, "Wide"), (ChatWidth::Full, "Full")],
            shown.chat_width,
            |value, _, cx| drop(set(cx, |settings| settings.chat_width = value)),
            cx,
        );
        let preview = choice(
            "HTML preview width",
            &[(PreviewWidth::Chat, "Chat"), (PreviewWidth::Wide, "Wide"), (PreviewWidth::Full, "Full")],
            shown.html_preview_width,
            |value, _, cx| drop(set(cx, |settings| settings.html_preview_width = value)),
            cx,
        );
        let share = toggle("Share the panel width", shown.shared_panel_width, |on, settings| settings.shared_panel_width = on);
        let motion = choice("Reduce motion", &[(Forced::System, "System"), (Forced::On, "On")], shown.reduced_motion, |value, _, cx| drop(set(cx, |settings| settings.reduced_motion = value)), cx);
        let said = if reduced { "On: nothing animates, and panels open at once." } else { "Follows your system's reduce-motion setting." };
        let (page, other) = (cx.weak_entity(), cx.weak_entity());
        let demo = self.demo;
        let lasts = if reduced { Duration::ZERO } else { Duration::from_millis(shown.panel_animation_ms.into()) };
        let advanced = |window: &mut Window, cx: &mut App| {
            let animation = Range::of("Panel animation", shown.panel_animation_ms, model::PANEL_ANIMATION, milliseconds, |settings| &mut settings.panel_animation_ms).step(10);
            let words = if reduced { "Motion is reduced, so panels do not animate whatever this says." } else { "How long panels take to open and close. 0 turns it off." };
            let show = Button::new("preview animation").variant(Variant::Secondary).size_of(Size::Sm).label("Preview the animation").on_click(move |_, _, cx| {
                let _ = other.update(cx, |page, cx| {
                    page.demo = !page.demo;
                    cx.notify();
                });
            });
            let mark = choice(
                "Mark environments",
                &[(Identification::Artwork, "Artwork"), (Identification::Pill, "Pill"), (Identification::None, "None")],
                shown.environment_identification,
                |value, _, cx| drop(set(cx, |settings| settings.environment_identification = value)),
                cx,
            );
            let keep = toggle("Keep composer context visible in active threads", shown.persist_composer_context_strip, |on, settings| settings.persist_composer_context_strip = on);
            Lines::default()
                .row(row(Some(rows::PANEL_ANIMATION), "Panel animation", words, animation, window, cx))
                .row(plain_row(true).child(panel_demo(demo, lasts, window, cx)).child(div().flex().child(show)))
                .row(row(Some(rows::IDENTIFICATION), "Mark environments", "How a session shows which environment it runs in.", mark, window, cx))
                .row(row(Some(rows::COMPOSER_CONTEXT), "Composer context", "Keep branch and worktree controls below the composer after a thread starts.", keep, window, cx))
        };
        let toggle = move |_: &mut Window, cx: &mut App| {
            let _ = page.update(cx, |page, cx| {
                page.layout_open = !page.layout_open;
                cx.notify();
            });
        };
        let advanced = window.with_id("layout fold", |window| fold(self.layout_open, toggle, advanced, window, cx));
        let reset = Self::reset(
            "reset layout",
            "Reset layout and motion",
            "Layout and motion reset.",
            |settings, d| {
                (settings.chat_width, settings.html_preview_width, settings.shared_panel_width, settings.persist_composer_context_strip) =
                    (d.chat_width, d.html_preview_width, d.shared_panel_width, d.persist_composer_context_strip);
                (settings.environment_identification, settings.reduced_motion, settings.panel_animation_ms) = (d.environment_identification, d.reduced_motion, d.panel_animation_ms);
            },
            cx,
        );
        let lines = Lines::default()
            .row(row(Some(rows::CHAT_WIDTH), "Chat width", "How wide the conversation and the composer are.", width, window, cx))
            .row(row(Some(rows::PREVIEW_WIDTH), "HTML preview width", "How much space visual replies use in a conversation.", preview, window, cx))
            .row(row(Some(rows::SHARED_PANEL), "Share the panel width", "The right panel keeps one width in every session, instead of one per session.", share, window, cx))
            .row(row(None, "Reduce motion", said, motion, window, cx))
            .row(advanced)
            .row(plain_row(false).child(reset));
        section("Layout and motion", None, lines, window, cx)
    }

    fn typography(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let shown = appearance(cx).shown.clone();
        let separate = shown.separate_fonts || reveal_of(&self.asked).1;
        let [sans, code, composer, terminal] = self.fonts.clone();
        struct Kind {
            id: &'static str,
            title: &'static str,
            description: &'static str,
            limits: Limits,
            size: fn(&mut Settings) -> &mut u16,
            kind: Sample,
            field: Entity<FontField>,
        }
        let sized = {
            let shown = shown.clone();
            move |Kind { id, title, description, limits, size, kind, field }: Kind, window: &mut Window, cx: &mut App| {
                let range = Range::of(format!("{title} size"), *size(&mut shown.clone()), limits, pixels, size);
                let head =
                    div().flex().flex_wrap().items_center().justify_between().gap(px(16.)).py(px(20.)).child(words(title, description, cx)).child(div().flex().min_w_0().max_w_full().child(range));
                let whole = plain_row(true).child(head).child(field).child(sample(kind, cx));
                anchor(whole, id, window, cx).role(Role::Group).aria_label(title).into_any_element()
            }
        };
        let interface = sized(
            Kind {
                id: rows::INTERFACE_FONT,
                title: "Interface",
                description: "Text of the window, 12–20 px.",
                limits: model::SIZE_INTERFACE,
                size: |settings| &mut settings.font_size_interface,
                kind: Sample::Interface,
                field: sans,
            },
            window,
            cx,
        );
        let code = sized(
            Kind {
                id: rows::CODE_FONT,
                title: "Code",
                description: "Code blocks, files and diffs, 10–18 px.",
                limits: model::SIZE_CODE,
                size: |settings| &mut settings.font_size_code,
                kind: Sample::Code,
                field: code,
            },
            window,
            cx,
        );
        let smoothing = shown.font_smoothing;
        let advanced = move |window: &mut Window, cx: &mut App| {
            let words = "Give the composer and the terminal fonts of their own. Off, the composer uses the interface font and the terminal uses the code font, or the one of your Ghostty config while the code font is the default.";
            let on = toggle("Separate fonts", separate, |on, settings| settings.separate_fonts = on);
            let mut lines = Lines::default().row(row(Some(rows::SEPARATE_FONTS), "Separate fonts", words, on, window, cx));
            if separate {
                let prompt = Kind {
                    id: rows::PROMPT_FONT,
                    title: "Composer",
                    description: "The prompt you type, 12–20 px.",
                    limits: model::SIZE_PROMPT,
                    size: |settings| &mut settings.font_size_prompt,
                    kind: Sample::Prompt,
                    field: composer,
                };
                let terminal = Kind {
                    id: rows::TERMINAL_FONT,
                    title: "Terminal",
                    description: "The terminal, 8–20 px.",
                    limits: model::SIZE_TERMINAL,
                    size: |settings| &mut settings.font_size_terminal,
                    kind: Sample::Terminal,
                    field: terminal,
                };
                lines = lines.row(sized(prompt, window, cx)).row(sized(terminal, window, cx));
            }
            if cfg!(target_os = "macos") {
                let on = toggle("Font smoothing", smoothing, |on, settings| settings.font_smoothing = on);
                lines = lines.row(row(Some(rows::FONT_SMOOTHING), "Font smoothing", "Antialiased text, as macOS draws light text on dark. Applies on macOS only.", on, window, cx));
            }
            lines
        };
        let page = cx.weak_entity();
        let toggle = move |_: &mut Window, cx: &mut App| {
            let _ = page.update(cx, |page, cx| {
                page.typography_open = !page.typography_open;
                cx.notify();
            });
        };
        let advanced = window.with_id("typography fold", |window| fold(self.typography_open, toggle, advanced, window, cx));
        let reset = Self::reset(
            "reset typography",
            "Reset typography",
            "Typography reset.",
            |settings, d| {
                (settings.font_size_interface, settings.font_size_prompt, settings.font_size_code, settings.font_size_terminal) =
                    (d.font_size_interface, d.font_size_prompt, d.font_size_code, d.font_size_terminal);
                (settings.font_family_sans, settings.font_family_composer, settings.font_family_code, settings.font_family_terminal) =
                    (d.font_family_sans, d.font_family_composer, d.font_family_code, d.font_family_terminal);
                (settings.separate_fonts, settings.font_smoothing) = (d.separate_fonts, d.font_smoothing);
            },
            cx,
        );
        let d = Settings::default();
        let defaults = aside(format!("Defaults: {} / {} px.", d.font_size_interface, d.font_size_code), cx);
        let lines = Lines::default().row(interface).row(code).row(advanced).row(plain_row(false).child(reset).child(defaults));
        section("Typography", None, lines, window, cx)
    }
}

impl Render for AppearancePage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.reveal(window, cx);
        // A theme can go from under the editor, by an undo or from the themes folder: the editor goes with it.
        let stays = self.editor.as_ref().is_none_or(|editor| appearance(cx).store.find(&editor.read(cx).theme).is_some());
        if !stays {
            self.editor = None;
            self.opener.take().unwrap_or_else(|| self.heading.clone()).focus(window, cx);
        }
        // Another appearance of the system opens it anew, on the colors of that one.
        let opened = self.editor.as_ref().map(|editor| (editor.read(cx).opened, editor.read(cx).theme.clone()));
        if let Some((_, theme)) = opened.filter(|(mode, _)| *mode != appearance(cx).effective.mode) {
            cx.defer_in(window, move |page, window, cx| page.edit(Some(theme), window, cx));
        }
        layout::scrolls(&self.scroll, window, cx);
        let frame = Frame::of(window, cx);
        let room = (frame.page - if frame.narrow { RAIL } else { NAVIGATION } - 32.).min(BODY) - 2.;
        let store = &appearance(cx).store;
        let (can_undo, can_redo) = (store.can_undo(), store.can_redo());
        let (failed, damaged) = (store.save_error(), store.status() == Status::Damaged);
        let quiet = |id: &'static str, label: &'static str| Button::new(id).variant(Variant::Ghost).label(label);
        let place = self.place.clone();
        let header = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(gpui_kit::px(8.))
            .child(crate::look::text(div(), 500, 18., 28.).id("title").track_focus(&self.heading).role(Role::Heading).aria_level(1).aria_label("Appearance").child("Appearance"))
            .child(div().flex_1())
            .child(quiet("undo", "Undo").name(if can_undo { "Undo" } else { "Nothing to undo" }).disabled(!can_undo).on_click(cx.listener(|page, _, _, cx| page.undo(false, cx))))
            .child(quiet("redo", "Redo").disabled(!can_redo).on_click(cx.listener(|page, _, _, cx| page.undo(true, cx))))
            .child(quiet("done", "Done").on_click(move |_, window, cx| place.close(window, cx)));
        let secondary = look(cx).text_secondary;
        let message =
            crate::look::text(div(), 400, 14., 20.).id("message").role(Role::Status).aria_label(self.message.clone()).min_h(gpui_kit::px(20.)).text_color(secondary).child(self.message.clone());
        let damaged = damaged.then(|| {
            crate::look::text(div(), 400, 14., 20.)
                .id("damaged")
                .role(Role::Status)
                .text_color(secondary)
                .child("The saved appearance could not be read, so the defaults are shown. The next change replaces it.")
        });
        let body = div()
            .flex()
            .flex_col()
            .w_full()
            .max_w(px(BODY))
            .gap(px(28.))
            .child(self.color(window, cx))
            .child(self.theme_section(room, window, cx))
            .children(self.editor.clone())
            .child(self.background(room, window, cx))
            .child(self.app_icon(window, cx))
            .child(self.layout(window, cx))
            .child(self.typography(window, cx));
        div()
            .id("appearance")
            .track_focus(&self.focus)
            .role(Role::Region)
            .aria_label("Appearance")
            .on_key_down(cx.listener(Self::pressed))
            .flex()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .flex_col()
            .gap(gpui_kit::px(12.))
            .p(gpui_kit::px(16.))
            .text_color(look(cx).foreground)
            .child(header)
            .child(message)
            .children(failed.map(|error| problem(error, cx)))
            .children(damaged)
            .child(ScrollArea::plain("sections", ScrollbarAxis::Vertical).track_scroll(&self.scroll).flex_1().min_h_0().child(body))
    }
}
