//! A provider's own sign-in or sign-out command in a dialog (`provider-auth-terminal.tsx`): `codex login`, `claude auth
//! login`, `agent acp --login`… The command holds no secret: the CLI asks for what it needs itself, in this terminal or
//! in the browser it opens, and keeps it in the account's own folder. Nothing here reads what is typed.

use std::cell::Cell;
use std::rc::Rc;

use ade_host::providers::TerminalCommand;
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Entity, Focusable, Role, Window, div, px};

use super::{Terminal, program};
use crate::i18n::tr;
use crate::look::{fade, look, page_width, radius, text};
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::dialog::{Dialog, Handle, Header, Initial, body};
use crate::ui::kit::overlay::Reason;
use crate::ui::tabs::TabContent;

/// How the host says that a command did what it was asked.
const DONE: &str = "Exited with code 0.";

struct SignIn {
    terminal: Entity<Terminal>,
    dialog: Option<Handle>,
    succeeded: Rc<Cell<bool>>,
}

/// Runs `command` in a dialog. Closing it ends the command when it still runs; `closed` hears whether it had succeeded.
pub fn sign_in(command: TerminalCommand, closed: impl Fn(bool, &mut Window, &mut App) + 'static, window: &mut Window, cx: &mut App) {
    let TerminalCommand { command, title, hint } = command;
    let id = format!("sign-in-{}", crate::ui::random_hex());
    program::prepare_own(id.clone(), command, cx);
    let terminal = cx.new(|cx| Terminal::command(id.clone(), window, cx));
    terminal.update(cx, |terminal, cx| terminal.show(true, window, cx));
    let focus = terminal.focus_handle(cx);
    let succeeded = Rc::new(Cell::new(false));
    let view = cx.new(|cx| {
        cx.observe(&terminal.read(cx).program.clone(), |_, _, cx| cx.notify()).detach();
        SignIn { terminal, dialog: None, succeeded: succeeded.clone() }
    });
    let shown = view.clone();
    let name = title.clone();
    let handle = Dialog::new(move |dialog, _, _| div().flex().flex_col().child(Header::new(dialog).title(title.clone()).description(hint.clone())).child(body().child(shown.clone())))
        .name(name)
        // The browser of a sign-in takes the focus, and a press beside the dialog is no request to end one half done.
        .on_ask(|reason, _, _| matches!(reason, Reason::Escape | Reason::Asked))
        .on_close(move |window, cx| {
            program::close(&id, cx);
            closed(succeeded.get(), window, cx);
        })
        .initial_focus(Initial::This(focus))
        .w(px(736.))
        .max_w(window.viewport_size().width * 0.94)
        .open(window, cx);
    view.update(cx, |view, _| view.dialog = Some(handle));
}

impl Render for SignIn {
    fn render(&mut self, window: &mut Window, cx: &mut Context<SignIn>) -> impl IntoElement {
        let look = look(cx);
        let ended = self.terminal.read(cx).exited(cx);
        // What stands around the terminal takes 200 px, and in a low window its button must not go under the edge.
        let height = px(if page_width(window, cx) < 640. { 320. } else { 384. }).min(window.viewport_size().height - px(200.)).max(px(96.));
        let (label, variant) = if ended.is_some() { ("Done", Variant::Primary) } else { ("Close", Variant::Secondary) };
        let says = ended.clone().unwrap_or_else(|| tr("Running. Closing ends the command.", cx));
        let button = Button::new("close").size_of(Size::Sm).variant(variant).label(tr(label, cx)).on_click(cx.listener(move |this, _, window, cx| {
            this.succeeded.set(ended.as_deref() == Some(DONE));
            if let Some(dialog) = this.dialog.clone() {
                window.defer(cx, move |window, cx| dialog.close(window, cx));
            }
        }));
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .data("testid", "provider-auth-terminal")
                    .data("owner", "providers")
                    .h(height)
                    .w_full()
                    .overflow_hidden()
                    .rounded(radius::LG)
                    .border_1()
                    .border_color(fade(look.border, 0.6))
                    .bg(look.background)
                    .child(self.terminal.clone()),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(text(div(), 400, 12., 16.).id("status").role(Role::Status).min_w_0().flex_1().truncate().text_color(look.text_secondary).child(says))
                    .child(button),
            )
    }
}
