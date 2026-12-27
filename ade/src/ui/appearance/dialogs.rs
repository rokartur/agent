//! The dialogs of the appearance page: bringing a theme in, from Open VSX, a file or pasted text; taking one out; and
//! its name (`ImportDialog`, `ExportDialog`, `open-vsx-panel.tsx`).

use ade_host::open_vsx::{self, Extension};
use gpui_kit::component::input::InputEvent;
use gpui_kit::component::scroll::ScrollbarAxis;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, ClipboardItem, Context, Div, Entity, PathPromptOptions, Role, SharedString, Subscription, Task, WeakEntity, Window, div, px};

use super::controls::aside;
use super::page::AppearancePage;
use super::themes::{self, Mode, Theme};
use super::{appearance, change, set};
use crate::look::{look, text};
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::dialog::{Dialog, Handle, Header, body};
use crate::ui::kit::input::{Input, InputState};
use crate::ui::kit::scroll_area::ScrollArea;
use crate::ui::kit::switch::Switch;
use crate::ui::kit::textarea::{Textarea, TextareaState};
use crate::ui::settings::layout::problem;

type Page = WeakEntity<AppearancePage>;

fn say(page: &Page, words: String, cx: &mut App) {
    let _ = page.update(cx, |page, cx| page.say(words, cx));
}

fn alert(words: &SharedString, cx: &App) -> Option<AnyElement> {
    (!words.is_empty()).then(|| problem(words.clone(), cx).into_any_element())
}

/// The font of a field with a file in it.
fn code<E: Styled>(field: E, cx: &App) -> E {
    text(field, 400, 12., 16.).font(look(cx).mono.clone())
}

fn buttons() -> Div {
    div().flex().justify_end().gap(px(8.))
}

/// 96 % of the window, or `most`.
fn width(most: f32, window: &Window) -> gpui_kit::Pixels {
    (window.viewport_size().width * 0.96).min(px(most))
}

// ---- import ----

struct Importing {
    page: Page,
    text: Entity<TextareaState>,
    error: SharedString,
    notes: Vec<String>,
    use_it: bool,
    /// The file the text was read from: its name is that of a theme that brings none, while the text is still its.
    from: Option<(String, String)>,
    query: Entity<InputState>,
    searching: Option<Task<()>>,
    found: Option<Vec<Extension>>,
    /// The extension that is being brought in; dropping the task stops waiting for it.
    busy: Option<(usize, Task<()>)>,
    search_error: SharedString,
    dialog: Option<Handle>,
    _typed: [Subscription; 2],
}

impl Importing {
    fn new(page: Page, window: &mut Window, cx: &mut Context<Self>) -> Importing {
        let text = cx.new(|cx| TextareaState::new(window, cx).rows(10));
        let query = cx.new(|cx| InputState::new(window, cx));
        let typed = [
            cx.subscribe(&text, |this, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    this.error = SharedString::default();
                    this.notes.clear();
                    cx.notify();
                }
            }),
            cx.subscribe(&query, |this, _, event: &InputEvent, cx| match event {
                InputEvent::PressEnter { .. } => this.search(cx),
                _ => cx.notify(),
            }),
        ];
        Importing {
            page,
            text,
            error: SharedString::default(),
            notes: Vec::new(),
            use_it: true,
            from: None,
            query,
            searching: None,
            found: None,
            busy: None,
            search_error: SharedString::default(),
            dialog: None,
            _typed: typed,
        }
    }

    fn existing(cx: &App) -> Vec<Theme> {
        let store = &appearance(cx).store;
        store.published().chain(store.themes()).cloned().collect()
    }

    fn search(&mut self, cx: &mut Context<Self>) {
        let term = self.query.read(cx).value().trim().chars().take(100).collect::<String>();
        if term.is_empty() || self.busy.is_some() || self.searching.is_some() {
            return;
        }
        self.search_error = SharedString::default();
        let answer = cx.background_spawn(async move { open_vsx::search(&term) });
        self.searching = Some(cx.spawn(async move |this, cx| {
            let answer = answer.await;
            let _ = this.update(cx, |this, cx| {
                this.searching = None;
                match answer {
                    Ok(found) => this.found = Some(found),
                    Err(error) => (this.found, this.search_error) = (None, error.into()),
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn take(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(extension) = self.found.as_ref().and_then(|found| found.get(at)).cloned().filter(|_| self.busy.is_none()) else { return };
        self.search_error = SharedString::default();
        let existing = Self::existing(cx);
        let brought = cx.background_spawn(async move { super::open_vsx::themes(&open_vsx::archive(&extension)?, &extension, &existing) });
        let task = cx.spawn_in(window, async move |this, cx| {
            let brought = brought.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.busy = None;
                match brought {
                    Ok(themes) => this.install(themes, Vec::new(), window, cx),
                    Err(error) => this.search_error = error.into(),
                }
                cx.notify();
            });
        });
        self.busy = Some((at, task));
        cx.notify();
    }

    fn choose_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let picked = crate::host::choose(PathPromptOptions { files: true, directories: false, multiple: false, prompt: None }, cx);
        cx.spawn_in(window, async move |this, cx| {
            let Ok(paths) = picked.await else { return };
            let Some(path) = paths.into_iter().next() else { return };
            let name = path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
            let read = cx.background_spawn(async move {
                if std::fs::metadata(&path).is_ok_and(|file| file.len() > 512 * 1024) {
                    return Err("The file is larger than 512 KiB.");
                }
                // As the browser reads a file: what is no UTF-8 is replaced, and the import says what is wrong with it.
                std::fs::read(&path).map(|bytes| String::from_utf8_lossy(&bytes).into_owned()).map_err(|_| "The file could not be read.")
            });
            let read = read.await;
            let _ = this.update_in(cx, |this, window, cx| {
                match read {
                    Ok(text) => {
                        this.text.update(cx, |field, cx| field.set_value(text.clone(), window, cx));
                        // As the field has it: it may keep its lines in its own way.
                        this.from = Some((name, this.text.read(cx).value().to_string()));
                        this.notes.clear();
                        this.error = SharedString::default();
                    }
                    Err(error) => this.error = error.into(),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn run(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.text.read(cx).value().to_string();
        let file = self.from.as_ref().filter(|(_, own)| *own == text).map(|(name, _)| name.as_str());
        match themes::parse_import(&text, &Self::existing(cx), file) {
            Ok(import) => self.install(vec![import.theme], import.notes, window, cx),
            Err(error) => {
                self.error = error.into();
                self.notes.clear();
            }
        }
        cx.notify();
    }

    fn install(&mut self, brought: Vec<Theme>, notes: Vec<String>, window: &mut Window, cx: &mut Context<Self>) {
        let mode = appearance(cx).effective.mode;
        // The theme goes where it fits: the slot of its own mode, or of the mode in use when it has both.
        let Some(theme) = brought.iter().find(|theme| theme.supports(mode)).or(brought.first()).cloned() else { return };
        if let Err(error) = change(cx, |store| store.add_all(brought)) {
            self.error = error.into();
            return;
        }
        let target = if theme.supports(mode) {
            mode
        } else if theme.dark.is_some() {
            Mode::Dark
        } else {
            Mode::Light
        };
        if self.use_it {
            let _ = set(cx, |settings| settings.set_theme(target, &theme.id));
        }
        let counted = match notes.len() {
            0 => String::new(),
            1 => " (1 note)".into(),
            count => format!(" ({count} notes)"),
        };
        let (page, said) = (self.page.clone(), format!("Imported {}{counted}.", theme.name));
        self.notes = notes;
        let dialog = self.dialog.clone().filter(|_| self.notes.is_empty());
        // The dialog is asked from within itself, and the page draws it.
        window.defer(cx, move |window, cx| {
            say(&page, said, cx);
            if let Some(dialog) = dialog {
                dialog.close(window, cx);
            }
        });
    }

    fn registry(&self, cx: &mut Context<Self>) -> AnyElement {
        let (searching, busy) = (self.searching.is_some(), self.busy.as_ref().map(|(at, _)| *at));
        let empty = self.query.read(cx).value().trim().is_empty();
        let search = Button::new("search").variant(Variant::Secondary).size_of(Size::Sm).label(if searching { "Searching…" } else { "Search" }).disabled(empty || busy.is_some() || searching);
        let search = search.on_click(cx.listener(|this, _, _, cx| this.search(cx)));
        let line = div().flex().items_end().gap(px(8.)).child(div().w(px(185.)).min_w_0().child(Input::new(&self.query, "Search Open VSX").labelled())).child(search);
        let secondary = look(cx).text_secondary;
        let rows = self.found.iter().flatten().enumerate().map(|(at, row)| {
            let words = div()
                .min_w_0()
                .child(div().truncate().child(row.title.clone()))
                .child(text(div(), 400, 12., 16.).text_color(secondary).child(format!("{} · {} · {}", row.publisher, row.version, row.license)));
            let button = if busy == Some(at) {
                Button::new(("cancel", at)).variant(Variant::Ghost).size_of(Size::Sm).label("Cancel").on_click(cx.listener(|this, _, _, cx| {
                    this.busy = None;
                    cx.notify();
                }))
            } else {
                Button::new(("install", at))
                    .variant(Variant::Secondary)
                    .size_of(Size::Sm)
                    .label("Install")
                    .name(format!("Install {}", row.title))
                    .disabled(busy.is_some())
                    .on_click(cx.listener(move |this, _, window, cx| this.take(at, window, cx)))
            };
            div().flex().items_center().justify_between().gap(px(8.)).py(px(4.)).child(words).child(button)
        });
        let rows: Vec<Div> = rows.collect();
        let none = self.found.as_ref().is_some_and(Vec::is_empty).then(|| div().id("none").role(Role::Status).child("No themes with a supported license found."));
        let list = (!rows.is_empty()).then(|| ScrollArea::plain("found", ScrollbarAxis::Vertical).max_h(px(176.)).child(div().flex().flex_col().children(rows)));
        div()
            .id("open vsx")
            .role(Role::Region)
            .aria_label("Open VSX")
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(line)
            .children(alert(&self.search_error, cx))
            .children(none)
            .children(list)
            .into_any_element()
    }

    fn draw(&mut self, dialog: &Handle, cx: &mut Context<Self>) -> AnyElement {
        self.dialog = Some(dialog.clone());
        let (foreground, secondary) = (look(cx).foreground, look(cx).text_secondary);
        let this = cx.weak_entity();
        let toggle = Switch::new("use", self.use_it).name("Use it right away").on_change(move |on, _, cx| {
            let _ = this.update(cx, |this, cx| {
                this.use_it = on;
                cx.notify();
            });
        });
        let file = Button::new("file").variant(Variant::Secondary).size_of(Size::Sm).label("Choose a file…").on_click(cx.listener(|this, _, window, cx| this.choose_file(window, cx)));
        let use_it = div().ml_auto().flex().items_center().gap(px(8.)).child(toggle).child("Use it right away");
        let notes = (!self.notes.is_empty()).then(|| {
            let list = self.notes.iter().map(|note| div().flex().gap(px(8.)).pl(px(8.)).child("•").child(div().min_w_0().flex_1().child(note.clone())));
            div().id("notes").role(Role::Status).text_color(secondary).child(text(div(), 500, 14., 20.).text_color(foreground).child("Imported, with notes:")).children(list)
        });
        let close = dialog.clone();
        let cancel = Button::new("cancel").variant(Variant::Ghost).label(if self.notes.is_empty() { "Cancel" } else { "Done" }).on_click(move |_, window, cx| close.close(window, cx));
        let blank = self.text.read(cx).value().trim().is_empty();
        let import = self.notes.is_empty().then(|| Button::new("import").label("Import").disabled(blank).on_click(cx.listener(|this, _, window, cx| this.run(window, cx))));
        div()
            .child(
                Header::new(dialog)
                    .title("Import a theme")
                    .description("Paste or choose a theme from Agent, T3 Code or VS Code (JSON, comments allowed), or a Ghostty theme. Colors must be literal; nothing in the file is run."),
            )
            .child(
                body()
                    .flex()
                    .flex_col()
                    .gap(px(12.))
                    .child(self.registry(cx))
                    .child(code(Textarea::new(&self.text, "Theme text").labelled(), cx))
                    .child(div().flex().flex_wrap().items_center().gap(px(8.)).child(file).child(use_it))
                    .children(alert(&self.error, cx))
                    .children(notes)
                    .child(buttons().child(cancel).children(import)),
            )
            .into_any_element()
    }
}

pub(super) fn import(page: Page, window: &mut Window, cx: &mut App) {
    let state = cx.new(|cx| Importing::new(page, window, cx));
    let wide = width(608., window);
    Dialog::new(move |dialog, _, cx| state.update(cx, |state, cx| state.draw(dialog, cx))).name("Import a theme").w(wide).open(window, cx);
}

// ---- export ----

pub(super) fn export(theme: Theme, page: Page, window: &mut Window, cx: &mut App) {
    let file: SharedString = themes::export(&theme).into();
    let text = cx.new(|cx| TextareaState::new(window, cx).rows(12).default_value(file.clone()));
    let failed = cx.new(|_| SharedString::default());
    let title: SharedString = format!("Export {}", theme.name).into();
    let wide = width(608., window);
    let name = title.clone();
    Dialog::new(move |dialog, _, cx| {
        let close = dialog.clone();
        let (copied, copies, of) = (file.clone(), page.clone(), theme.name.clone());
        let copy = Button::new("copy").label("Copy JSON").on_click(move |_, _, cx| {
            cx.write_to_clipboard(ClipboardItem::new_string(copied.to_string()));
            say(&copies, format!("Copied {of} as JSON."), cx);
        });
        let (written, writes, failure, id) = (file.clone(), page.clone(), failed.clone(), theme.id.clone());
        let download = Button::new("download").variant(Variant::Secondary).label("Download").on_click(move |_, _, cx| save(&id, written.clone(), writes.clone(), failure.clone(), cx));
        let problem = alert(&failed.read(cx).clone(), cx);
        div().child(Header::new(dialog).title(title.clone()).description("A theme file that Agent imports back as the same theme.")).child(
            body()
                .flex()
                .flex_col()
                .gap(px(12.))
                .child(code(Textarea::new(&text, "Theme JSON").labelled().read_only(true), cx))
                .children(problem)
                .child(buttons().child(Button::new("close").variant(Variant::Ghost).label("Close").on_click(move |_, window, cx| close.close(window, cx))).child(download).child(copy)),
        )
    })
    .name(name)
    .w(wide)
    .open(window, cx);
}

/// Writes the theme where the user says, in their downloads to begin with.
fn save(id: &str, text: SharedString, page: Page, failed: Entity<SharedString>, cx: &mut App) {
    let folder = dirs::download_dir().or_else(dirs::home_dir).unwrap_or_default();
    let picked = cx.prompt_for_new_path(&folder, Some(&format!("{id}.json")));
    cx.spawn(async move |cx| {
        let path = match picked.await {
            Ok(Ok(Some(path))) => path,
            Ok(Ok(None)) | Err(_) => return,
            Ok(Err(_)) => return cx.update(|cx| not_saved(&failed, cx)),
        };
        let name = path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
        let written = cx.background_spawn(async move { std::fs::write(path, text.as_bytes()) }).await;
        cx.update(|cx| match written {
            Ok(()) => {
                failed.update(cx, |failed, cx| {
                    *failed = SharedString::default();
                    cx.notify();
                });
                say(&page, format!("Saved {name}."), cx);
            }
            Err(_) => not_saved(&failed, cx),
        });
    })
    .detach();
}

fn not_saved(failed: &Entity<SharedString>, cx: &mut App) {
    failed.update(cx, |failed, cx| {
        *failed = "The file could not be saved. Copy the text instead.".into();
        cx.notify();
    });
}

// ---- rename ----

struct Renaming {
    page: Page,
    id: String,
    input: Entity<InputState>,
    error: SharedString,
    dialog: Option<Handle>,
    _typed: Subscription,
}

impl Renaming {
    fn done(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (id, name) = (self.id.clone(), self.input.read(cx).value().to_string());
        match change(cx, |store| store.rename(&id, &name)) {
            Ok(()) => {
                let (page, dialog) = (self.page.clone(), self.dialog.clone());
                window.defer(cx, move |window, cx| {
                    say(&page, format!("Renamed to {}.", name.trim()), cx);
                    if let Some(dialog) = dialog {
                        dialog.close(window, cx);
                    }
                });
            }
            Err(error) => self.error = error.into(),
        }
        cx.notify();
    }
}

pub(super) fn rename(theme: &Theme, page: Page, window: &mut Window, cx: &mut App) {
    let state = cx.new(|cx| {
        let input = cx.new(|cx| InputState::new(window, cx).default_value(theme.name.clone()));
        let typed = cx.subscribe_in(&input, window, |this: &mut Renaming, _, event: &InputEvent, window, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                this.done(window, cx);
            }
        });
        Renaming { page, id: theme.id.clone(), input, error: SharedString::default(), dialog: None, _typed: typed }
    });
    let wide = width(416., window);
    Dialog::new(move |dialog, _, cx| {
        state.update(cx, |state, cx| {
            state.dialog = Some(dialog.clone());
            let close = dialog.clone();
            let cancel = Button::new("cancel").variant(Variant::Ghost).label("Cancel").on_click(move |_, window, cx| close.close(window, cx));
            let rename = Button::new("rename").label("Rename").on_click(cx.listener(|state, _, window, cx| state.done(window, cx)));
            div()
                .child(Header::new(dialog).title("Rename theme").description("Up to 48 characters. The theme keeps its id."))
                .child(body().flex().flex_col().gap(px(12.)).child(Input::new(&state.input, "Name").labelled()).children(alert(&state.error, cx)).child(buttons().child(cancel).child(rename)))
        })
    })
    .name("Rename theme")
    .w(wide)
    .open(window, cx);
}
