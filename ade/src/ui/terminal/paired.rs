//! The shells of paired devices: the owner can end one here without also taking its access to sessions
//! (`paired-terminals.tsx`). The page of client access shows it.

use ade_host::mobile_terminal::{MobileTerminalRow, MobileTerminalsView, mobile_terminal_end, mobile_terminal_end_all, mobile_terminal_view};
use gpui_kit::prelude::*;
use gpui_kit::{Context, Div, Role, SharedString, Subscription, Task, Window, div, px};

use crate::host;
use crate::i18n::{tr, tr_with};
use crate::look::{look, text};
use crate::query::{self, Held};
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::dialog::{Dialog, Handle, Header, body};

const KEY: &str = "mobile-terminals";

/// What a question is about.
#[derive(Clone)]
enum Target {
    One(MobileTerminalRow),
    All,
}

pub struct PairedTerminals {
    view: Held<MobileTerminalsView>,
    asked: Option<Target>,
    dialog: Option<Handle>,
    ending: Option<Task<()>>,
    error: Option<SharedString>,
    _watched: Subscription,
}

impl PairedTerminals {
    pub fn new(_: &mut Window, cx: &mut Context<PairedTerminals>) -> PairedTerminals {
        query::refresh_on("mobile-terminals", KEY, cx);
        let view = query::query(KEY, mobile_terminal_view, cx);
        let watched = query::watch(&view, cx);
        PairedTerminals { view, asked: None, dialog: None, ending: None, error: None, _watched: watched }
    }

    fn ask(&mut self, target: Target, window: &mut Window, cx: &mut Context<PairedTerminals>) {
        (self.asked, self.error) = (Some(target), None);
        let (this, asked) = (cx.weak_entity(), cx.weak_entity());
        let dialog = Dialog::new(move |handle, window, cx| {
            let content = this.update(cx, |this, cx| this.question(handle, window, cx).into_any_element());
            div().children(content.ok())
        })
        // What is being ended is waited for.
        .on_ask(move |_, _, cx| asked.read_with(cx, |this, _| this.ending.is_none()).unwrap_or(true))
        .open(window, cx);
        self.dialog = Some(dialog);
        cx.notify();
    }

    fn end(&mut self, window: &mut Window, cx: &mut Context<PairedTerminals>) {
        let Some(target) = self.asked.clone().filter(|_| self.ending.is_none()) else { return };
        self.error = None;
        let ending = match target {
            Target::All => host::call(mobile_terminal_end_all, cx),
            Target::One(row) => host::call(move |app| mobile_terminal_end(app, row.terminal), cx),
        };
        self.ending = Some(cx.spawn_in(window, async move |this, cx| {
            let ended = ending.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.ending = None;
                query::invalidate(KEY, cx);
                match ended {
                    Ok(_) => {
                        if let Some(dialog) = this.dialog.take() {
                            dialog.close(window, cx);
                        }
                    }
                    Err(error) => this.error = Some(error.into()),
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn question(&mut self, handle: &Handle, _: &mut Window, cx: &mut Context<PairedTerminals>) -> impl IntoElement + use<> {
        let (busy, danger) = (self.ending.is_some(), look(cx).danger);
        let stops = "This stops the shell and may lose unsaved work. The devices stay paired.";
        let (title, note, action) = match &self.asked {
            Some(Target::One(row)) => {
                let title = SharedString::from(format!("{} · {}", row.label, row.device));
                if row.running { (title, stops, "End terminal") } else { (title, "This removes the saved terminal output. The device stays paired.", "Dismiss") }
            }
            _ => (tr("End all device terminals?", cx), stops, "End all terminals"),
        };
        let stay = handle.clone();
        let buttons = div()
            .flex()
            .justify_end()
            .gap_2()
            .child(Button::new("cancel").variant(Variant::Ghost).disabled(busy).child(tr("Cancel", cx)).on_click(move |_, window, cx| stay.close(window, cx)))
            .child(Button::new("end").variant(Variant::Danger).disabled(busy).child(tr(action, cx)).on_click(cx.listener(|this, _, window, cx| this.end(window, cx))));
        let error = self.error.clone().map(|error| text(div(), 400, 14., 20.).id("error").role(Role::Alert).text_color(danger).child(error));
        div()
            .child(Header::new(handle).title(title))
            .child(body().flex().flex_col().gap_4().child(text(div(), 400, 14., 20.).child(tr(note, cx))).children(error).child(buttons))
    }
}

fn line(says: SharedString) -> Div {
    text(div(), 400, 14., 20.).child(says)
}

impl Render for PairedTerminals {
    fn render(&mut self, _: &mut Window, cx: &mut Context<PairedTerminals>) -> impl IntoElement {
        let secondary = look(cx).text_secondary;
        let Some(view) = self.view.data(cx).cloned() else {
            if self.view.error(cx).is_none() {
                return text(div(), 400, 16., 24.).id("reading").role(Role::Status).child(tr("Reading device terminals…", cx)).into_any_element();
            }
            let retry = Button::new("retry").child(tr("Retry", cx)).on_click(cx.listener(|this, _, _, cx| this.view.update(cx, |query, cx| query.refetch(cx))));
            let says = tr("Could not list device terminals.", cx);
            return text(div(), 400, 16., 24.).id("failed").role(Role::Alert).flex().items_center().gap(px(4.)).child(says).child(retry).into_any_element();
        };
        let count = view.terminals.len();
        let all = (count > 1).then(|| {
            Button::new("end-all").size_of(Size::Sm).variant(Variant::Secondary).child(tr("End all terminals", cx)).on_click(cx.listener(|this, _, window, cx| this.ask(Target::All, window, cx)))
        });
        let head = text(div(), 500, 14., 20.).id("title").role(Role::Heading).child(tr_with("Device terminals ({count})", &[("count", &count)], cx));
        let rows = view.terminals.iter().enumerate().map(|(at, row)| {
            let about = if row.title.is_empty() { &row.folder } else { &row.title };
            let how = if row.running { tr("Running", cx) } else { row.how.clone().into() };
            let target = row.clone();
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .child(line(format!("{} · {}", row.device, row.label).into()))
                        .child(line(format!("{about} · {how}").into()).text_color(secondary)),
                )
                .child(
                    Button::new(("end", at))
                        .size_of(Size::Sm)
                        .variant(Variant::Secondary)
                        .child(tr(if row.running { "End terminal" } else { "Dismiss" }, cx))
                        .on_click(cx.listener(move |this, _, window, cx| this.ask(Target::One(target.clone()), window, cx))),
                )
        });
        let rows: Vec<Div> = rows.collect();
        div()
            .id("device-terminals")
            .role(Role::Region)
            .aria_label(tr("Device terminals", cx))
            .flex()
            .flex_col()
            .gap_2()
            .child(div().flex().items_center().justify_between().gap_2().child(head).children(all))
            .child(line(tr_with("Idle shells close after {minutes} minutes.", &[("minutes", &view.idle_minutes)], cx)).text_color(secondary))
            .children(rows)
            .into_any_element()
    }
}
