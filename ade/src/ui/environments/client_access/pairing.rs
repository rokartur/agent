//! The dialog that pairs a device (`PairingForm` and `Ticket` of `client-access-views.tsx`): a name, what the device may
//! do and the address its link opens, then the one-time code as a QR code, a link and the code itself. The code lives
//! in the dialog while it is open and nowhere else.

use std::rc::Rc;

use ade_host::client_access::{self as host_side, ClientAccessView, PairingTicket, QrCode, Scope};
use gpui_kit::component::input::InputEvent;
use gpui_kit::prelude::*;
use gpui_kit::{App, Bounds, Context, Div, Entity, Role, SharedString, Subscription, Window, base, canvas, div, fill, point, px, size};
use serde::Deserialize;

use super::model::{Preset, TicketState, dark_runs, link_addresses, preset_scopes, scope_title, ticket_state, toggle_scope, until};
use super::settings::{reread, view};
use crate::clipboard;
use crate::host;
use crate::look::{look, mono_family, radius, text};
use crate::query::Held;
use crate::ui::environments::parts::{footer, kept_focus, paragraph, problem, sm, small, status, wide, words, xs};
use crate::ui::kit::badge::Badge;
use crate::ui::kit::button::{Button, Variant};
use crate::ui::kit::checkbox::Checkbox;
use crate::ui::kit::dialog::{Dialog, Handle, Header, body};
use crate::ui::kit::input::{Input, InputState};
use crate::ui::kit::label::Label;
use crate::ui::kit::{focus_ring, focus_visible};

/// A pairing a command of this computer asked for, `review-client-pairing`: the owner reviews it and only then is a
/// code made.
#[derive(Clone, Deserialize)]
pub struct PairReview {
    pub label: String,
    pub scopes: Vec<Scope>,
    pub address: String,
}

/// What a dialog makes a link for.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Purpose {
    Device,
    /// A device that may run commands in a shell.
    Terminal,
    Review,
}

/// Creates a link for a device; `terminal` for one that may use terminals.
pub fn pair(terminal: bool, window: &mut Window, cx: &mut App) {
    let scopes = if terminal { vec![Scope::Read, Scope::Terminal] } else { view(cx).data(cx).map(|view| preset_scopes(&view.scopes, Preset::Standard)).unwrap_or_default() };
    let purpose = if terminal { Purpose::Terminal } else { Purpose::Device };
    open(purpose, PairReview { label: String::new(), scopes, address: String::new() }, None, |_, _| {}, window, cx);
}

/// Reviews what a command of this computer asked for.
pub fn review(review: PairReview, closed: impl Fn(&mut Window, &mut App) + 'static, window: &mut Window, cx: &mut App) {
    open(Purpose::Review, review, None, closed, window, cx);
}

/// Shows the code of a pairing that still waits.
pub fn show(ticket: PairingTicket, window: &mut Window, cx: &mut App) {
    open(Purpose::Device, PairReview { label: String::new(), scopes: Vec::new(), address: String::new() }, Some(ticket), |_, _| {}, window, cx);
}

fn open(purpose: Purpose, asked: PairReview, ticket: Option<PairingTicket>, closed: impl Fn(&mut Window, &mut App) + 'static, window: &mut Window, cx: &mut App) {
    let pairing = cx.new(|cx| Pairing::new(purpose, asked, ticket, window, cx));
    let (inside, busy, named) = (pairing.clone(), pairing.clone(), pairing.clone());
    let content = move |dialog: &Handle, _: &mut Window, cx: &mut App| {
        let made = inside.read(cx).ticket.is_some();
        let header = Header::new(dialog).title(purpose.title(made));
        let header = if made { header } else { header.description("Generate a one-time link that another device can use to pair with this computer as an authorized client.") };
        div().child(header).child(body().child(inside.clone()))
    };
    let dialog = wide(Dialog::new(content), 32., window).names(move |cx| purpose.title(named.read(cx).ticket.is_some()).into()).on_ask(move |_, _, cx| !busy.read(cx).busy).on_close(closed);
    let (first, form) = (pairing.read(cx).label.clone(), pairing.read(cx).ticket.is_none());
    let dialog = dialog.open(window, cx);
    pairing.update(cx, |pairing, _| pairing.dialog = Some(dialog));
    if form {
        first.update(cx, |label, cx| label.focus(window, cx));
    }
}

impl Purpose {
    /// The dialog's title, before the code is `made` and after.
    fn title(self, made: bool) -> &'static str {
        match self {
            _ if made => "Pair a device",
            Purpose::Device => "Create pairing link",
            Purpose::Terminal => "Create terminal link",
            Purpose::Review => "Review pairing request",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Copied {
    Link,
    Code,
}

struct Pairing {
    dialog: Option<Handle>,
    purpose: Purpose,
    access: Held<ClientAccessView>,
    label: Entity<InputState>,
    scopes: Vec<Scope>,
    address: String,
    confirmed: bool,
    ticket: Option<PairingTicket>,
    /// The list has held the ticket's pairing: once it no longer does, a device used it.
    listed: bool,
    copied: Option<Copied>,
    busy: bool,
    error: SharedString,
    _hears: [Subscription; 2],
}

impl Pairing {
    fn new(purpose: Purpose, asked: PairReview, ticket: Option<PairingTicket>, window: &mut Window, cx: &mut Context<Pairing>) -> Pairing {
        let access = view(cx);
        let label = cx.new(|cx| InputState::new(window, cx).placeholder("e.g. Living room iPad").default_value(asked.label).validate(|text, _| text.encode_utf16().count() <= 80));
        let hears = [
            cx.observe(&*access, |this: &mut Pairing, _, cx| {
                this.listed |= this.waits(cx);
                cx.notify();
            }),
            cx.subscribe_in(&label, window, |this, _, event, _, cx| {
                if let InputEvent::PressEnter { .. } = event {
                    this.create(cx);
                }
            }),
        ];
        let listed = ticket.is_some();
        Pairing {
            dialog: None,
            purpose,
            access,
            label,
            scopes: asked.scopes,
            address: asked.address,
            confirmed: false,
            ticket,
            listed,
            copied: None,
            busy: false,
            error: SharedString::default(),
            _hears: hears,
        }
    }

    fn waits(&self, cx: &App) -> bool {
        self.ticket.as_ref().zip(self.access.data(cx)).is_some_and(|(ticket, view)| view.pairings.iter().any(|pairing| pairing.id == ticket.id))
    }

    /// The addresses the link may open: a terminal's only over HTTPS or on this computer.
    fn addresses(&self, view: &ClientAccessView) -> Vec<(String, String)> {
        let terminal = self.purpose == Purpose::Terminal;
        link_addresses(view).into_iter().filter(|(origin, _)| !terminal || origin.is_empty() || origin.starts_with("https://")).collect()
    }

    fn can_create(&self, view: &ClientAccessView) -> bool {
        let offered = || self.addresses(view).iter().any(|(origin, _)| *origin == self.address);
        let sure = match self.purpose {
            Purpose::Device => true,
            Purpose::Terminal => view.terminals && self.confirmed && offered(),
            Purpose::Review => view.running && self.confirmed && offered(),
        };
        !self.busy && !self.scopes.is_empty() && sure
    }

    fn create(&mut self, cx: &mut Context<Pairing>) {
        if !self.access.data(cx).is_some_and(|view| self.can_create(view)) {
            return;
        }
        self.busy = true;
        cx.notify();
        let label = self.label.read(cx).value().trim().to_string();
        let address = Some(self.address.clone()).filter(|address| !address.is_empty());
        let scopes: Vec<String> = self.scopes.iter().map(|scope| scope.name().to_string()).collect();
        let (terminal, confirmed) = (self.purpose == Purpose::Terminal, self.confirmed);
        let made = host::call(
            move |app| async move {
                if terminal {
                    host_side::client_access_pair_terminal(app.clone(), app.state(), label, address, confirmed).await
                } else {
                    host_side::client_access_pair(app.clone(), app.state(), label, scopes, address).await
                }
            },
            cx,
        );
        cx.spawn(async move |this, cx| {
            let made = made.await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                match made {
                    Ok(ticket) => {
                        this.ticket = Some(ticket);
                        reread(cx);
                    }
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

    /// Changes what is asked for, which takes back what the owner confirmed.
    fn asks(&mut self, change: impl FnOnce(&mut Pairing), cx: &mut Context<Pairing>) {
        change(self);
        self.confirmed = false;
        cx.notify();
    }

    fn sure(&self, id: &'static str, label: &'static str, about: &'static str, off: bool, cx: &Context<Pairing>) -> Checkbox {
        let this = cx.weak_entity();
        Checkbox::new(id, self.confirmed).label(label).description(about).disabled(off).on_change(move |confirmed, _, cx| {
            let _ = this.update(cx, |this, cx| {
                this.confirmed = confirmed;
                cx.notify();
            });
        })
    }

    fn permissions(&self, view: &ClientAccessView, cx: &mut Context<Pairing>) -> Div {
        let secondary = look(cx).text_secondary;
        let preset = |id: &'static str, label: &'static str, preset: Preset, cx: &mut Context<Pairing>| {
            small(id, Variant::Secondary, label).disabled(self.busy).on_click(cx.listener(move |this, _, _, cx| {
                let scopes = this.access.data(cx).map(|view| preset_scopes(&view.scopes, preset)).unwrap_or_default();
                this.asks(|this| this.scopes = scopes, cx);
            }))
        };
        let top = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(div().flex_1().min_w_0().child(heading("Permissions")).child(sm().text_color(secondary).child("Limit what the paired client can do.")))
            .child(preset("read", "Read only", Preset::Read, cx))
            .child(preset("standard", "Standard", Preset::Standard, cx));
        let scopes = view.scopes.iter().map(|option| {
            let (this, scope) = (cx.weak_entity(), option.scope);
            let about = if option.required { format!("{} Every client has it.", option.description) } else { option.description.clone() };
            Checkbox::new(scope.name(), option.required || self.scopes.contains(&scope)).label(option.title.clone()).description(about).disabled(option.required || self.busy).on_change(
                move |checked, _, cx| {
                    let _ = this.update(cx, |this, cx| {
                        let options = this.access.data(cx).map(|view| view.scopes.clone()).unwrap_or_default();
                        let scopes = toggle_scope(&this.scopes, scope, checked, &options);
                        this.asks(|this| this.scopes = scopes, cx);
                    });
                },
            )
        });
        let fixed = "Permissions are fixed when the device pairs. To change them later, revoke the device and pair it again.";
        div().flex().flex_col().gap(px(8.)).child(top).children(scopes.collect::<Vec<_>>()).child(sm().text_color(secondary).child(paragraph(fixed)))
    }

    fn reach(&self, view: &ClientAccessView, window: &mut Window, cx: &mut Context<Pairing>) -> Div {
        let look = look(cx).tokens.clone();
        let addresses = self.addresses(view);
        let count = addresses.len();
        let rows = addresses.into_iter().enumerate().map(|(index, (origin, label))| {
            let chosen = self.address == origin;
            let focus = kept_focus(("address-focus", index), window, cx);
            let ring = focus_visible(&focus, window).then(|| focus_ring(radius::MD, 1., 0., cx));
            let (this, muted) = (cx.weak_entity(), look.surface_muted);
            base::Radio::new(("address", index))
                .checked(chosen)
                .disabled(self.busy)
                .set_position(index + 1, count)
                .accessibility_label(label.clone())
                .track_focus(&focus)
                .on_change(move |_, _, _, cx| {
                    let _ = this.update(cx, |this, cx| this.asks(|this| this.address = origin.clone(), cx));
                })
                .relative()
                .rounded(radius::MD)
                .border_1()
                .border_color(if chosen { look.accent } else { look.border })
                .when(chosen, |row| row.bg(muted))
                .hover(move |style| style.bg(muted))
                .px(px(12.))
                .py(px(6.))
                .child(sm().child(label))
                .children(ring)
        });
        let rows: Vec<_> = rows.collect();
        let alone = "With no address added, the link opens only on this computer or through an SSH forward to it.";
        div()
            .flex()
            .flex_col()
            .child(heading("Reach this machine via"))
            .child(base::RadioGroup::new("addresses").aria_label("Reach this machine via").flex().flex_col().gap(px(4.)).children(rows))
            .when(count == 1, |part| part.child(sm().mt(px(8.)).text_color(look.text_secondary).child(paragraph(alone))))
    }

    fn copies(&self, what: Copied, label: &'static str, words: String, cx: &mut Context<Pairing>) -> Div {
        let (id, label) = (if what == Copied::Link { "copy-link" } else { "copy-code" }, if self.copied == Some(what) { "Copied" } else { label });
        div().flex().child(small(id, Variant::Secondary, label).on_click(cx.listener(move |this, _, _, cx| {
            if clipboard::copy(&words, cx) {
                (this.copied, this.error) = (Some(what), SharedString::default());
            } else {
                this.error = "Could not copy. Select the text and copy it yourself.".into();
            }
            cx.notify();
        })))
    }

    /// A pairing's secret for the owner to hand to one device.
    fn code(&self, ticket: &PairingTicket, view: &ClientAccessView, cx: &mut Context<Pairing>) -> Div {
        let done = footer().child(Button::new("done").label("Done").on_click(cx.listener(|this, _, window, cx| this.close(window, cx))));
        let over = match ticket_state(ticket, view) {
            TicketState::Used if self.listed => Some("A device used this link and is paired. The code no longer works."),
            TicketState::Expired => Some("This link has expired and its code no longer works. Create a new one."),
            _ => None,
        };
        if let Some(line) = over {
            return form().child(status("over", sm().child(line))).child(done);
        }
        let look = look(cx).tokens.clone();
        let how = format!(
            "Open the link on the device, scan the code with it, or type the code on the pairing page of {}. It pairs one device, once, and expires {}. Anyone who has it within that time can pair: share it only with your own device.",
            ticket.address,
            until(ticket.expires, view.now)
        );
        let square = match &ticket.qr {
            Some(qr) => div().flex().justify_center().child(qr_code(qr)).into_any_element(),
            None => sm().text_color(look.text_secondary).child("This link is too long for a QR code. Copy it or type the code.").into_any_element(),
        };
        let link = xs().font_family(mono_family(cx)).rounded(radius::MD).border_1().border_color(look.border).px(px(8.)).py(px(4.)).child(words("link", ticket.link.clone(), cx));
        // Letters set apart cannot be selected here, so the button is what copies them.
        let code = text(div(), 400, 18., 28.).font_family(mono_family(cx)).child(Label::new(ticket.code.clone()).tracking(0.1));
        let part = || div().flex().flex_col().gap(px(4.));
        let scopes: Vec<_> = ticket.scopes.iter().map(|scope| scope.name().to_string()).collect();
        form()
            .child(sm().text_color(look.text_secondary).child(paragraph(how)))
            .child(square)
            .child(part().child(heading("Pairing link")).child(link).child(self.copies(Copied::Link, "Copy link", ticket.link.clone(), cx)))
            .child(part().child(heading("Pairing code")).child(code).child(self.copies(Copied::Code, "Copy code only", ticket.code.clone(), cx)))
            .child(scope_badges(&scopes, view))
            .child(done)
    }
}

/// `grid gap-4`.
fn form() -> Div {
    div().flex().flex_col().gap(px(16.))
}

fn heading(words: &'static str) -> Div {
    text(div(), 500, 14., 20.).child(words)
}

/// What a device may do, a badge for each.
pub fn scope_badges(scopes: &[String], view: &ClientAccessView) -> Div {
    let badges = scopes.iter().enumerate().map(|(index, scope)| Badge::new(("scope", index), scope_title(scope, &view.scopes)).small());
    div().flex().flex_wrap().gap(px(4.)).children(badges)
}

/// The code on white, `size-56 rounded-md`, whatever the theme: a camera reads dark on light.
fn qr_code(qr: &QrCode) -> impl IntoElement {
    let (runs, modules) = (dark_runs(qr), qr.size as f32);
    let paint = move |bounds: Bounds<gpui_kit::Pixels>, (): (), window: &mut Window, _: &mut App| {
        let step = f32::from(bounds.size.width) / modules;
        // Each edge on a whole pixel of the screen, `crispEdges`: no gray seam between the rows.
        let scale = window.scale_factor();
        let edge = |at: f32| (at * step * scale).round() / scale;
        for (x, y, width) in &runs {
            let (left, top) = (edge(*x), edge(*y));
            let run = size(px(edge(x + width) - left), px(edge(y + 1.) - top));
            window.paint_quad(fill(Bounds::new(bounds.origin + point(px(left), px(top)), run), gpui_kit::black()));
        }
    };
    div()
        .id("qr")
        .role(Role::Image)
        .aria_label("Pairing link. Scan to open on another device")
        .size(px(224.))
        .flex_none()
        .rounded(radius::MD)
        .bg(gpui_kit::white())
        .child(canvas(|_, _, _| (), paint).size_full())
}

impl Render for Pairing {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Pairing>) -> impl IntoElement {
        let Some(view) = self.access.data(cx).map(Rc::clone) else {
            let said = self.access.error(cx).cloned().unwrap_or("Reading client access…".into());
            return div().child(said).child(Button::new("cancel").label("Cancel").on_click(cx.listener(|this, _, window, cx| this.close(window, cx))));
        };
        if let Some(ticket) = self.ticket.clone() {
            return self.code(&ticket, &view, cx);
        }
        let permissions = if self.purpose == Purpose::Terminal {
            let label = "Allow this device to read sessions and run shell commands as your user";
            let about = "A shell can change files and run programs on this computer. Only pair a device you control.";
            self.sure("terminal", label, about, self.busy || !view.terminals, cx).into_any_element()
        } else {
            self.permissions(&view, cx).into_any_element()
        };
        let reviewed = (self.purpose == Purpose::Review)
            .then(|| self.sure("reviewed", "I requested this pairing and reviewed its permissions", "A local command requested this link. Cancel if you did not run it.", self.busy, cx));
        let cancel = Button::new("cancel").variant(Variant::Ghost).label("Cancel").disabled(self.busy).on_click(cx.listener(|this, _, window, cx| this.close(window, cx)));
        let create = Button::new("create").label(if self.busy { "Creating…" } else { "Create link" }).disabled(!self.can_create(&view)).on_click(cx.listener(|this, _, _, cx| this.create(cx)));
        let reach = self.reach(&view, window, cx);
        form()
            .child(Input::new(&self.label, "Client label (optional)").labelled().disabled(self.busy))
            .child(permissions)
            .child(reach)
            .children(reviewed)
            .when(self.scopes.is_empty(), |form| form.child(problem("none", "Select at least one permission.", cx)))
            .children((!self.error.is_empty()).then(|| problem("problem", self.error.clone(), cx)))
            .child(footer().child(cancel).child(create))
    }
}
