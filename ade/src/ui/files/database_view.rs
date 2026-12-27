//! The tables of an SQLite database, fifty rows at a time (`file-database-view.tsx`). It is read from a copy in memory, so
//! nothing here can write to it.

use std::rc::Rc;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use ade_host::file_preview::PreviewStat;
use gpui_kit::base::ScrollbarAxis;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Entity, Role, ScrollHandle, SharedString, Subscription, Task, Window, div, px};

use super::binary::{count, preview_size};
use super::columns::{self, Cells};
use super::database::{Database, MAX_BYTES, PAGE, Rows};
use super::hex::HexView;
use super::view::{Preview, Source, limited, read, waiting};
use crate::i18n::tr;
use crate::look::{fade, look, text};
use crate::ui::icons::icon;
use crate::ui::kit::button::{Button, Size};
use crate::ui::kit::scroll_area::ScrollArea;
use crate::ui::kit::select::{Choice, Select};
use crate::ui::kit::selectable::selectable;
use crate::ui::kit::tabular;

const LIMIT: Duration = Duration::from_secs(15);
const INVALID: &str = "Could not read the database. Check the file or open it in another app.";
const TOO_LARGE: &str = "This database is over 50 MiB. Open it in another app.";

struct Page {
    rows: Rows,
    cells: Rc<Vec<Vec<String>>>,
}

pub struct DatabaseView {
    file: Source,
    /// Its tables with their numbers of rows.
    tables: Vec<(String, u64)>,
    database: Option<Arc<Mutex<Database>>>,
    page: Option<Page>,
    busy: bool,
    error: Option<SharedString>,
    hex: Option<Entity<HexView>>,
    room: Entity<f32>,
    scroll: ScrollHandle,
    _working: Task<()>,
    _room: Subscription,
}

fn rows(n: u64) -> String {
    format!("{} {}", count(n), if n == 1 { "row" } else { "rows" })
}

impl DatabaseView {
    pub fn new(file: Source, cx: &mut Context<DatabaseView>) -> DatabaseView {
        let room = cx.new(|_| 0f32);
        let changed = cx.observe(&room, |_, _, cx| cx.notify());
        let mut view = DatabaseView {
            file,
            tables: Vec::new(),
            database: None,
            page: None,
            busy: true,
            error: None,
            hex: None,
            room,
            scroll: ScrollHandle::new(),
            _working: Task::ready(()),
            _room: changed,
        };
        view.start(cx);
        view
    }

    fn start(&mut self, cx: &mut Context<DatabaseView>) {
        (self.busy, self.error) = (true, None);
        let (session, path, size) = (self.file.session.clone(), self.file.path().to_string(), self.file.stat.size);
        if size > MAX_BYTES {
            self.fail(TOO_LARGE, cx);
            return;
        }
        self._working = cx.spawn(async move |this, cx| {
            let bytes = read(&session, &path, size, |_, _| (), cx).await.ok().filter(|bytes| bytes.len() as u64 == size);
            let _ = this.update(cx, |view, cx| match bytes {
                Some(bytes) => view.open(bytes, cx),
                None => view.fail(INVALID, cx),
            });
        });
    }

    fn open(&mut self, bytes: Vec<u8>, cx: &mut Context<DatabaseView>) {
        let work = move || {
            let mut database = Database::open(bytes)?;
            let first = if database.tables.is_empty() { None } else { Some(database.page(0, 0)?) };
            Ok((database, first))
        };
        type Opened = Result<(Database, Option<Rows>), &'static str>;
        let place = |view: &mut DatabaseView, opened: Option<Opened>, cx: &mut Context<DatabaseView>| match opened {
            Some(Ok((database, first))) => {
                view.tables = database.tables.iter().map(|table| (table.name.clone(), table.count)).collect();
                view.database = Some(Arc::new(Mutex::new(database)));
                view.page = None;
                view.busy = false;
                if let Some(rows) = first {
                    view.place(rows);
                }
            }
            Some(Err(error)) => view.fail(error, cx),
            None => view.late(cx),
        };
        self._working = limited(LIMIT, work, place, cx);
    }

    fn place(&mut self, rows: Rows) {
        let mut cells = vec![rows.columns.clone()];
        cells.extend(rows.rows.iter().cloned());
        self.scroll = ScrollHandle::new();
        self.page = Some(Page { rows, cells: Rc::new(cells) });
    }

    fn late(&mut self, cx: &mut Context<DatabaseView>) {
        self.fail("The database took too long to open.", cx);
    }

    fn fail(&mut self, error: &str, cx: &mut Context<DatabaseView>) {
        (self.error, self.busy, self.database, self.page) = (Some(tr(error, cx)), false, None, None);
        cx.notify();
    }

    fn select(&mut self, table: usize, page: u64, cx: &mut Context<DatabaseView>) {
        let Some(database) = self.database.clone().filter(|_| !self.busy) else { return };
        self.busy = true;
        cx.notify();
        let place = |view: &mut DatabaseView, read: Option<Result<Rows, &'static str>>, cx: &mut Context<DatabaseView>| {
            view.busy = false;
            match read {
                Some(Ok(rows)) => view.place(rows),
                Some(Err(error)) => view.fail(error, cx),
                None => view.late(cx),
            }
        };
        self._working = limited(LIMIT, move || database.lock().unwrap_or_else(PoisonError::into_inner).page(table, page), place, cx);
    }

    fn show_bytes(&mut self, cx: &mut Context<DatabaseView>) {
        let file = self.file.clone();
        self.hex = Some(cx.new(|cx| HexView::new(file, cx)));
        cx.notify();
    }

    fn failed(&self, error: SharedString, cx: &mut Context<DatabaseView>) -> AnyElement {
        let again = (self.file.stat.size <= MAX_BYTES).then(|| Button::new("again").size_of(Size::Sm).label(tr("Try again", cx)).on_click(cx.listener(|this, _, _, cx| {
            this.start(cx);
            cx.notify();
        })));
        div()
            .flex()
            .flex_1()
            .min_h_0()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(12.))
            .p(px(16.))
            .child(text(div(), 400, 14., 20.).id("failure").role(Role::Alert).aria_label(error.clone()).text_color(look(cx).danger).child(error))
            .child(
                div()
                    .flex()
                    .gap(px(8.))
                    .children(again)
                    .child(Button::new("bytes").size_of(Size::Sm).label(tr("Show bytes", cx)).on_click(cx.listener(|this, _, _, cx| this.show_bytes(cx)))),
            )
            .into_any_element()
    }

    fn head(&self, page: &Page, cx: &mut Context<DatabaseView>) -> AnyElement {
        let (table, at, busy) = (page.rows.table, page.rows.page, self.busy);
        let total = self.tables[table].1;
        let first = at * PAGE;
        let over = look(cx).surface_muted;
        let step = |id: &'static str, glyph: &'static str, name: &'static str, off: bool, to: u64, cx: &mut Context<DatabaseView>| {
            gpui_kit::base::Button::new(id)
                .accessibility_label(tr(name, cx))
                .disabled(off)
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(px(24.))
                .rounded(px(4.))
                .when(off, |button| button.opacity(0.4))
                .when(!off, |button| button.hover(move |style| style.bg(over)))
                .on_click(cx.listener(move |this, _, _, cx| this.select(table, to, cx)))
                .child(icon(glyph, 14.))
        };
        let previous = step("previous", "chevron-left", "Previous rows", busy || at == 0, at.saturating_sub(1), cx);
        let next = step("next", "chevron-right", "Next rows", busy || first + PAGE >= total, at + 1, cx);
        let line = if total == 0 { "0 rows".to_string() } else { format!("{}–{} of {}", count(first + 1), count((first + PAGE).min(total)), count(total)) };
        let view = cx.weak_entity();
        let select = Select::new("table", tr("Table", cx), table.to_string())
            .options(self.tables.iter().enumerate().map(|(index, (name, count))| Choice::new(index.to_string(), format!("{name} ({})", rows(*count)))))
            .on_change(move |value, _, cx| {
                if let Ok(table) = value.parse() {
                    let _ = view.update(cx, |view, cx| view.select(table, 0, cx));
                }
            })
            .w_full()
            .h(px(24.))
            .min_h_0()
            .gap(px(4.))
            .px(px(8.))
            .text_size(px(12.));
        div()
            .flex()
            .flex_none()
            .flex_wrap()
            .min_h(px(40.))
            .items_center()
            .gap(px(8.))
            .border_b_1()
            .border_color(look(cx).border_subtle)
            .px(px(12.))
            .py(px(4.))
            .child(div().flex_1().min_w(px(128.)).child(select))
            .child(previous)
            .child(div().font_features(tabular()).flex_none().child(line))
            .child(next)
            .into_any_element()
    }

    fn table(&self, page: &Page, window: &mut Window, cx: &App) -> AnyElement {
        let look = look(cx);
        let cells = Cells {
            size: 12.,
            line: 16.,
            least: 128.,
            most: 320.,
            pad: (12., 6.),
            head_pad: 8.,
            boxed: false,
            border: look.border_subtle,
            head: Some(look.background),
            stripe: Some(fade(look.surface_muted, 0.3)),
        };
        let empty = page.rows.rows.is_empty().then(|| text(div(), 400, 14., 20.).p(px(16.)).text_color(look.text_secondary).child(tr("This table is empty.", cx)));
        let name = format!("{}: {}", self.file.path(), self.tables[page.rows.table].0);
        ScrollArea::plain("rows", ScrollbarAxis::Both)
            .name(tr("Table rows", cx))
            .focusable()
            .track_focus(&self.file.focus)
            .track_scroll(&self.scroll)
            .flex_1()
            .child(columns::measured(&self.room, cx))
            .child(selectable("cells", columns::table(page.cells.clone(), Some(name.into()), cells, *self.room.read(cx), window)))
            .children(empty)
            .into_any_element()
    }
}

impl Preview for DatabaseView {
    fn reload(&mut self, stat: Rc<PreviewStat>, window: &mut Window, cx: &mut Context<DatabaseView>) {
        self.file.stat = stat.clone();
        if let Some(hex) = &self.hex {
            return hex.update(cx, |hex, cx| hex.reload(stat, window, cx));
        }
        self.start(cx);
    }
}

impl Render for DatabaseView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<DatabaseView>) -> impl IntoElement {
        if let Some(hex) = &self.hex {
            return div().size_full().child(hex.clone()).into_any_element();
        }
        let frame = text(div(), 400, 12., 16.).id("database").key_context("Preview").flex().flex_col().size_full();
        if let Some(error) = self.error.clone() {
            return frame.track_focus(&self.file.focus).child(self.failed(error, cx)).into_any_element();
        }
        let Some(page) = &self.page else {
            return frame.track_focus(&self.file.focus).child(waiting(tr(if self.busy { "Opening database…" } else { "This database has no tables." }, cx), cx)).into_any_element();
        };
        let columns = page.rows.columns.len();
        let status = format!("{} · {columns} {} · {}", rows(self.tables[page.rows.table].1), if columns == 1 { "column" } else { "columns" }, preview_size(self.file.stat.size));
        let look = look(cx);
        let line = |line: String| div().flex_none().border_b_1().border_color(look.border_subtle).px(px(12.)).py(px(8.)).text_color(look.text_secondary).child(line);
        let status = line(status.clone()).font_features(tabular()).id("status").role(Role::Status).aria_label(status);
        let note = line(tr("Read-only. Up to 50 columns and 1,024 characters per cell. Blob contents are omitted.", cx).to_string());
        frame.child(self.head(page, cx)).child(status).child(note).child(self.table(page, window, cx)).into_any_element()
    }
}
