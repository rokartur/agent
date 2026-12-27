//! The dialogs of linked computers (`linked-hosts-settings.tsx`, `linked-hosts-views.tsx`): one that links a computer,
//! by the owner or for an agent that asked, one that invites one, and "Link several…". A pairing code typed here lives
//! in its field while the dialog is open and goes to the host in one call; an invitation's code is shown once, in the
//! dialog that made it.

use std::rc::Rc;

use ade_host::linked_hosts::{self as host_side, Access, Answer, BatchReport, InvitationTicket, LinkedHostsView, Pr, RequestView};
use gpui_kit::component::input::InputEvent;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Entity, Focusable as _, Role, SharedString, Subscription, Window, base, div, px};

use super::data;
use super::model::{ACCESS_NOTE, Said, address_problem, ended, linked_notice, looks_like_code, outcome, request_outcome, request_title, until};
use crate::clipboard;
use crate::host;
use crate::i18n::tr;
use crate::look::{look, mono_family, radius, text};
use crate::query::{self, Held};
use crate::ui::environments::parts::{code, footer, kept_focus, note, plain, problem, radio_dot, sm, small, span, status, wide, xs};
use crate::ui::kit::badge::{Badge, Tone};
use crate::ui::kit::button::{Button, Variant};
use crate::ui::kit::checkbox::Checkbox;
use crate::ui::kit::dialog::{Dialog, Handle, Header, Initial, body};
use crate::ui::kit::input::{Input, InputState};
use crate::ui::kit::label::Label;
use crate::ui::kit::select::{Choice, Select};
use crate::ui::kit::textarea::{Textarea, TextareaState};

/// Hears what the dialog did, for the page to say.
type Done = Rc<dyn Fn(Said, &mut App)>;

/// `grid gap-4`.
fn form() -> gpui_kit::Div {
    div().flex().flex_col().gap(px(16.))
}

/// Each access with what it allows, and what every access keeps from an agent.
fn access_picker(id: &'static str, legend: impl Into<SharedString>, value: Access, busy: bool, change: impl Fn(Access, &mut App) + 'static, window: &mut Window, cx: &mut App) -> gpui_kit::Div {
    let (legend, look, change) = (legend.into(), look(cx).tokens.clone(), Rc::new(change));
    let count = Access::ALL.len();
    let options = Access::ALL.into_iter().enumerate().map(|(index, access)| {
        let (chosen, change) = (value == access, change.clone());
        let focus = kept_focus((id, index), window, cx);
        let (muted, secondary) = (look.surface_muted, look.text_secondary);
        base::Radio::new(("access", index))
            .checked(chosen)
            .disabled(busy)
            .set_position(index + 1, count)
            .accessibility_label(format!("{} {}", access.title(), access.description()))
            .track_focus(&focus)
            .on_change(move |_, _, _, cx| change(access, cx))
            .flex()
            .items_start()
            .gap(px(8.))
            .rounded(radius::MD)
            .border_1()
            .border_color(if chosen { look.accent } else { look.border })
            .when(chosen, |row| row.bg(muted))
            .hover(move |style| style.bg(muted))
            .px(px(12.))
            .py(px(6.))
            .child(radio_dot(chosen, &focus, window, cx))
            .child(div().flex().flex_col().min_w_0().child(text(div(), 500, 14., 20.).child(access.title())).child(xs().text_color(secondary).child(span(access.description()))))
    });
    let options: Vec<_> = options.collect();
    div()
        .flex()
        .flex_col()
        .child(text(div(), 500, 14., 20.).child(legend.clone()))
        .child(base::RadioGroup::new(id).aria_label(legend).flex().flex_col().gap(px(4.)).children(options))
        .child(note(ACCESS_NOTE, cx).mt(px(8.)))
}

/// Pull request sharing: Off, Read PRs, Read and act.
pub fn pr_select(name: impl Into<SharedString>, value: Pr, off: bool, change: impl Fn(Pr, &mut App) + 'static, cx: &App) -> Select {
    const ALL: [Pr; 3] = [Pr::Off, Pr::Read, Pr::Act];
    let select = Select::new("pull-requests", name, value.title())
        .options(ALL.map(|pr| Choice::new(pr.title(), pr.title())))
        .on_change(move |chosen, _, cx| {
            if let Some(pr) = ALL.into_iter().find(|pr| pr.title() == chosen.as_ref()) {
                change(pr, cx);
            }
        })
        .disabled(off);
    plain(select, cx)
}

/// A name and the select it is of, in a line that wraps.
fn choice(name: &'static str, select: Select) -> impl IntoElement {
    sm().flex().flex_wrap().items_center().gap(px(8.)).child(name).child(select)
}

fn field(hint: &'static str, given: &str, window: &mut Window, cx: &mut App) -> Entity<InputState> {
    let given = given.to_string();
    cx.new(|cx| InputState::new(window, cx).placeholder(hint).default_value(given))
}

/// What the Link dialog opens with.
#[derive(Clone, Default)]
pub struct Known {
    pub address: String,
    /// The computer's name, when it is known before it answers: an agent's request, or a link made again.
    pub name: String,
    pub access: Option<Access>,
    pub pr: Pr,
}

/// Links a computer.
pub fn link(known: Known, done: impl Fn(Said, &mut App) + 'static, window: &mut Window, cx: &mut App) {
    let here = data::view(cx).data(cx).map_or(String::new(), |view| view.name.clone());
    let title = if known.name.is_empty() { "Link a computer".to_string() } else { format!("Link {}", known.name) };
    let about = format!("Agents on {} can then launch, message and wait on sessions there, within the access you pick.", or_this(&here));
    open_link_form(title, about.into(), known, None, Rc::new(done), window, cx);
}

/// Answers an agent's request, with a link this computer has or a computer linked now.
pub fn answer(request: RequestView, done: impl Fn(Said, &mut App) + 'static, window: &mut Window, cx: &mut App) {
    let known = Known { address: request.address.clone(), name: request.name.clone(), access: Some(request.access), pr: Pr::Off };
    let about = "The agent gets the computer you link, within the access you pick and never more than its own mode. It never sees the code.";
    open_link_form(request_title(&request), about.into(), known, Some(request), Rc::new(done), window, cx);
}

fn or_this(name: &str) -> &str {
    if name.is_empty() { "this computer" } else { name }
}

fn open_link_form(title: String, about: SharedString, known: Known, request: Option<RequestView>, done: Done, window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| Link::new(known, request, done, window, cx));
    let first = {
        let link = view.read(cx);
        if link.address.read(cx).value().is_empty() { &link.address } else { &link.code }.focus_handle(cx)
    };
    let (inside, asked, named) = (view.clone(), view.clone(), SharedString::from(title.clone()));
    let content = move |dialog: &Handle, _: &mut Window, _: &mut App| div().child(Header::new(dialog).title(title.clone()).description(about.clone())).child(body().child(inside.clone()));
    let dialog = wide(Dialog::new(content), 32., window).name(named).initial_focus(Initial::This(first)).on_ask(move |_, _, cx| !asked.read(cx).busy).open(window, cx);
    view.update(cx, |view, _| view.dialog = Some(dialog));
}

struct Link {
    dialog: Option<Handle>,
    hosts: Held<LinkedHostsView>,
    /// The request it answers.
    request: Option<RequestView>,
    /// The link picked to answer with, empty to link a computer now.
    existing: String,
    name: String,
    address: Entity<InputState>,
    code: Entity<InputState>,
    access: Access,
    pr: Pr,
    back: bool,
    back_access: Access,
    busy: bool,
    error: SharedString,
    done: Done,
    _hears: [Subscription; 3],
}

impl Link {
    fn new(known: Known, request: Option<RequestView>, done: Done, window: &mut Window, cx: &mut Context<Link>) -> Link {
        let hosts = data::view(cx);
        let address = field("https://build-box.example.ts.net", &known.address, window, cx);
        let code = field("Paste the code", "", window, cx);
        let hears = |typed: &Entity<InputState>, cx: &mut Context<Link>| {
            cx.subscribe_in(typed, window, |this: &mut Link, _, event, window, cx| match event {
                InputEvent::PressEnter { .. } if this.ready(cx) => this.submit(window, cx),
                InputEvent::Change => cx.notify(),
                _ => {}
            })
        };
        let hears = [query::watch(&hosts, cx), hears(&address, cx), hears(&code, cx)];
        let access = known.access.unwrap_or_default();
        Link {
            dialog: None,
            hosts,
            request,
            existing: String::new(),
            name: known.name.trim().into(),
            address,
            code,
            access,
            pr: known.pr,
            back: false,
            back_access: Access::default(),
            busy: false,
            error: SharedString::default(),
            done,
            _hears: hears,
        }
    }

    fn ready(&self, cx: &App) -> bool {
        let address = self.address.read(cx).value();
        !address.trim().is_empty() && !self.code.read(cx).value().trim().is_empty() && address_problem(&address).is_empty()
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Link>) {
        if std::mem::replace(&mut self.busy, true) {
            return;
        }
        cx.notify();
        let typed = |state: &Entity<InputState>, cx: &App| state.read(cx).value().trim().to_string();
        let (address, code, access, pr) = (typed(&self.address, cx), typed(&self.code, cx), self.access, self.pr);
        let back = self.back.then_some(self.back_access);
        let here = self.hosts.data(cx).map_or(String::new(), |view| view.name.clone());
        let request = self.request.as_ref().map(|request| request.id.clone());
        let existing = self.existing.clone();
        let said = host::call(
            move |app| async move {
                let Some(request) = request else {
                    let linked = host_side::linked_hosts_link(app.state(), address, code, access, pr, back).await?;
                    return Ok(linked_notice(&linked, or_this(&here), back.is_some()));
                };
                let answer = if existing.is_empty() { Answer::Link { address, code, access, pr, back } } else { Answer::Existing { link: existing } };
                let answered = host_side::linked_hosts_answer_request(app.state(), request, answer).await?;
                Ok::<Said, String>((Tone::Success, request_outcome(&answered)))
            },
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            let said = said.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.busy = false;
                data::reread(cx);
                match said {
                    Ok(said) => {
                        (this.done.clone())(said, cx);
                        this.close(window, cx);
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

    fn end(&self, label: &'static str, ready: bool, cx: &mut Context<Link>) -> impl IntoElement + use<> {
        let submit = Button::new("submit").label(if self.busy { "Linking…" } else { label }).disabled(self.busy || !ready).on_click(cx.listener(|this, _, window, cx| this.submit(window, cx)));
        let cancel = Button::new("cancel").variant(Variant::Ghost).label("Cancel").disabled(self.busy).on_click(cx.listener(|this, _, window, cx| this.close(window, cx)));
        footer().child(cancel).child(submit)
    }

    /// How the owner answers a request: with a link this computer has, or by linking one now.
    fn asked(&self, request: &RequestView, view: &LinkedHostsView, cx: &mut Context<Link>) -> Vec<AnyElement> {
        let reason = request.reason.trim();
        let mut parts: Vec<AnyElement> = (!reason.is_empty()).then(|| sm().text_color(look(cx).text_secondary).child(reason.to_string()).into_any_element()).into_iter().collect();
        let usable: Vec<_> = view.links.iter().filter(|link| !ended(link)).collect();
        if !usable.is_empty() {
            let this = cx.weak_entity();
            let links = usable.into_iter().map(|link| Choice::new(link.id.clone(), format!("{} ({})", link.label, link.access.title())));
            let select = Select::new("existing", "Answer with", self.existing.clone())
                .options(std::iter::once(Choice::new("", "A new link")).chain(links))
                .on_change(move |link, _, cx| {
                    let link = link.to_string();
                    let _ = this.update(cx, |this, cx| {
                        this.existing = link;
                        cx.notify();
                    });
                })
                .disabled(self.busy);
            parts.push(choice("Answer with", plain(select, cx)).into_any_element());
        }
        parts
    }
}

impl Render for Link {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Link>) -> impl IntoElement {
        let Some(view) = self.hosts.data(cx).cloned() else { return form() };
        let form = form().children(self.request.as_ref().map(|request| self.asked(request, &view, cx)).into_iter().flatten());
        let secondary = look(cx).text_secondary;
        let wrong = (!self.error.is_empty()).then(|| problem("problem", self.error.clone(), cx));
        if !self.existing.is_empty() {
            let how = "The agent gets the link as it is, with the access you gave it, and never more than its own mode.";
            return form.child(sm().text_color(secondary).child(how)).children(wrong).child(self.end("Use this link", true, cx));
        }
        let target = if self.name.is_empty() { "that computer" } else { &self.name };
        let source = or_this(&view.name);
        let typed = self.code.read(cx).value();
        let code_hint = (!typed.trim().is_empty() && !looks_like_code(&typed)).then_some("A pairing code is 12 letters and digits.");
        let address_hint = address_problem(&self.address.read(cx).value());
        let again = view.links.iter().any(|link| !self.name.is_empty() && link.label == self.name && !ended(link));
        let set = |set: fn(&mut Link, Access)| {
            let this = cx.weak_entity();
            move |access: Access, cx: &mut App| {
                let _ = this.update(cx, |this, cx| {
                    set(this, access);
                    cx.notify();
                });
            }
        };
        let (set_access, set_back) = (set(|this, access| this.access = access), set(|this, access| this.back_access = access));
        let this = cx.weak_entity();
        let share = move |pr, cx: &mut App| {
            let _ = this.update(cx, |this, cx| {
                this.pr = pr;
                cx.notify();
            });
        };
        let this = cx.weak_entity();
        let back = Checkbox::new("back", self.back)
            .label(format!("Also link {target} back to {source}"))
            .description(format!("Agents on {target} can then work on {source} too. It needs client access on here, and more than read only for this link."))
            .disabled(self.busy || !view.sharing.on || self.access == Access::ReadOnly)
            .on_change(move |back, _, cx| {
                let _ = this.update(cx, |this, cx| {
                    this.back = back;
                    cx.notify();
                });
            });
        let back_access = self.back.then(|| access_picker("back-access", format!("What agents on {target} may do here"), self.back_access, self.busy, set_back, window, cx).into_any_element());
        form.child(
            Input::new(&self.address, "Address")
                .labelled()
                .description("Where that computer's client access answers: its Tailscale HTTPS name, or another address you route to it.")
                .error((!address_hint.is_empty()).then_some(address_hint))
                .disabled(self.busy),
        )
        .child(
            Input::new(&self.code, "Pairing code")
                .labelled()
                .description(format!("Make one on {target}: Settings → Environments → Linked environments → Invite. It works once, for five minutes."))
                .error(code_hint)
                .disabled(self.busy),
        )
        .when(again, |form| form.child(sm().text_color(secondary).child("Already linked. Linking again renews it with the access you pick.")))
        .child(access_picker("link-access", "What agents here may do there", self.access, self.busy, set_access, window, cx))
        .child(choice("Pull requests", pr_select("Pull request sharing", self.pr, self.busy, share, cx)))
        .child(div().flex().flex_col().gap(px(8.)).child(back).children(back_access))
        .children(wrong)
        .child(self.end("Link", self.ready(cx), cx))
    }
}

/// Makes a one-time code another computer links to this one with, and shows it.
pub fn invite(window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| Invite::new(window, cx));
    let (inside, asked, named, first) = (view.clone(), view.clone(), view.clone(), view.read(cx).label.focus_handle(cx));
    let content = move |dialog: &Handle, _: &mut Window, cx: &mut App| {
        let invite = inside.read(cx);
        let header = Header::new(dialog).title(invite.title());
        let header = if invite.ticket.is_some() {
            header
        } else {
            let here = invite.hosts.data(cx).map_or(String::new(), |view| view.name.clone());
            header.description(format!("A one-time code another computer links to {} with, for no more than the access you pick.", or_this(&here)))
        };
        div().child(header).child(body().child(inside.clone()))
    };
    let dialog = wide(Dialog::new(content), 32., window).names(move |cx| named.read(cx).title()).initial_focus(Initial::This(first)).on_ask(move |_, _, cx| !asked.read(cx).busy).open(window, cx);
    view.update(cx, |view, _| view.dialog = Some(dialog));
}

struct Invite {
    dialog: Option<Handle>,
    hosts: Held<LinkedHostsView>,
    label: Entity<InputState>,
    access: Access,
    pr: Pr,
    settings: bool,
    /// The invitation, once it is made.
    ticket: Option<InvitationTicket>,
    /// The list has held the invitation: once it no longer does, the code was used.
    listed: bool,
    copied: String,
    busy: bool,
    error: SharedString,
    _hears: [Subscription; 2],
}

impl Invite {
    fn new(window: &mut Window, cx: &mut Context<Invite>) -> Invite {
        let hosts = data::view(cx);
        let label = cx.new(|cx| InputState::new(window, cx).placeholder("e.g. Laptop").validate(|text, _| text.encode_utf16().count() <= 64));
        let hears = [
            cx.observe(&*hosts, |this: &mut Invite, _, cx| {
                let listed = this.waiting(cx).is_some();
                this.listed |= listed;
                cx.notify();
            }),
            cx.subscribe_in(&label, window, |this, _, event, window, cx| {
                if let InputEvent::PressEnter { .. } = event {
                    this.submit(window, cx);
                }
            }),
        ];
        Invite {
            dialog: None,
            hosts,
            label,
            access: Access::default(),
            pr: Pr::Off,
            settings: false,
            ticket: None,
            listed: false,
            copied: String::new(),
            busy: false,
            error: SharedString::default(),
            _hears: hears,
        }
    }

    fn title(&self) -> SharedString {
        match &self.ticket {
            Some(ticket) if ticket.label.is_empty() => "Pairing code".into(),
            Some(ticket) => format!("Pairing code for {}", ticket.label).into(),
            None => "Invite a computer".into(),
        }
    }

    /// The invitation as the list of computers has it.
    fn waiting(&self, cx: &App) -> Option<()> {
        let ticket = self.ticket.as_ref()?;
        self.hosts.data(cx)?.invitations.iter().any(|invitation| invitation.id == ticket.id).then_some(())
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Invite>) {
        if std::mem::replace(&mut self.busy, true) {
            return;
        }
        cx.notify();
        let (label, access, pr, settings) = (self.label.read(cx).value().trim().to_string(), self.access, self.pr, self.settings);
        let made = host::call(move |app| async move { host_side::linked_hosts_invite(app.state(), label, access, pr, Some(settings)).await }, cx);
        cx.spawn_in(window, async move |this, cx| {
            let made = made.await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                data::reread(cx);
                match made {
                    Ok(ticket) => (this.ticket, this.error) = (Some(ticket), SharedString::default()),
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

    fn copies(&self, id: &'static str, variant: Variant, label: SharedString, words: String, cx: &mut Context<Invite>) -> Button {
        let label = if self.copied == words { "Copied".into() } else { label };
        small(id, variant, label).on_click(cx.listener(move |this, _, _, cx| {
            if clipboard::copy(&words, cx) {
                (this.copied, this.error) = (words.clone(), SharedString::default());
            } else {
                this.error = "Could not copy. Select the code and copy it yourself.".into();
            }
            cx.notify();
        }))
    }

    /// The invitation's code: shown here once, for the owner to type on the other computer.
    fn code(&self, ticket: &InvitationTicket, view: &LinkedHostsView, cx: &mut Context<Invite>) -> gpui_kit::Div {
        let done = footer().child(Button::new("done").label("Done").on_click(cx.listener(|this, _, window, cx| this.close(window, cx))));
        let expired = view.now >= ticket.expires;
        if expired || (self.listed && self.waiting(cx).is_none()) {
            let line = if expired { "This code has expired. Create a new one." } else { "A computer used this code and is linked. The code no longer works." };
            return form().child(status("used", sm().child(line))).child(done);
        }
        let heading = |line: &'static str| text(div(), 500, 14., 20.).child(line);
        let secondary = look(cx).text_secondary;
        let how = format!(
            "On the other computer, open Settings → Environments → Linked environments → Link, and enter this computer's address and the code. It links one computer, once, and expires {}. Anyone who has it within that time can link: share it only with your own computer.",
            until(ticket.expires, view.now)
        );
        // `text-lg tracking-widest`: letters set apart cannot be selected here, so the button is what copies them.
        let code_line = text(div(), 400, 18., 28.).data("class", "pairing-code").font_family(mono_family(cx)).child(Label::new(ticket.code.clone()).tracking(0.1));
        let pairing = div().flex().flex_col().gap(px(4.)).child(heading("Pairing code")).child(code_line).child(div().flex().child(self.copies(
            "copy-code",
            Variant::Secondary,
            "Copy code".into(),
            ticket.code.clone(),
            cx,
        )));
        let tip = tr("Open it on the other computer: its Agent links to this one.", cx);
        let addresses: Vec<_> = ticket
            .addresses
            .iter()
            .enumerate()
            .map(|(index, address)| {
                let copy = self.copies("copy-link", Variant::Ghost, tr("Copy pairing link", cx), pairing_link(address, &ticket.code), cx).tooltip(tip.clone());
                div().id(("address", index)).role(Role::ListItem).flex().flex_wrap().items_center().gap(px(8.)).child(code("origin", address.clone(), cx)).child(copy)
            })
            .collect();
        let none = "No address: add one under Client access, such as this computer's Tailscale HTTPS name, so another computer can reach it.";
        let addresses = if addresses.is_empty() {
            sm().text_color(secondary).child(none).into_any_element()
        } else {
            div().id("addresses").role(Role::List).flex().flex_col().gap(px(4.)).children(addresses).into_any_element()
        };
        let limits = [
            format!("At most {}", ticket.access.title()),
            format!("· Pull requests: {}", ticket.pr.title()),
            format!("· {}", if ticket.settings { "May change this computer's settings" } else { "May not change this computer's settings" }),
        ];
        form()
            .child(sm().text_color(secondary).child(how))
            .child(pairing)
            .child(div().flex().flex_col().gap(px(4.)).child(heading("This computer's addresses")).child(addresses))
            .child(xs().flex().flex_wrap().gap(px(8.)).text_color(secondary).children(limits.map(|limit| div().child(limit))))
            .child(done)
    }
}

/// The link that pairs another computer's Agent with this one, by a code made here.
pub fn pairing_link(address: &str, code: &str) -> String {
    let url = format!("{address}/pair#token={}", code.replace('-', ""));
    let mut link = "agent://pair?url=".to_string();
    // As `URLSearchParams` writes it: letters, digits and `*-._` stay, a space is a plus.
    for byte in url.bytes() {
        match byte {
            b'0'..=b'9' | b'A'..=b'Z' | b'a'..=b'z' | b'*' | b'-' | b'.' | b'_' => link.push(byte.into()),
            b' ' => link.push('+'),
            _ => link.push_str(&format!("%{byte:02X}")),
        }
    }
    link
}

impl Render for Invite {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Invite>) -> impl IntoElement {
        let Some(view) = self.hosts.data(cx).cloned() else { return form() };
        if let Some(ticket) = &self.ticket {
            return self.code(ticket, &view, cx);
        }
        let this = cx.weak_entity();
        let pick = move |access, cx: &mut App| {
            let _ = this.update(cx, |this, cx| {
                this.access = access;
                cx.notify();
            });
        };
        let this = cx.weak_entity();
        let share = move |pr, cx: &mut App| {
            let _ = this.update(cx, |this, cx| {
                this.pr = pr;
                cx.notify();
            });
        };
        let this = cx.weak_entity();
        let settings = Checkbox::new("settings", self.settings)
            .label("May change this computer's settings")
            .description("From its own Settings, no further than the access above. Only full access may see or change scripts, and change environment variables and MCP servers. What looks like a secret is masked, but keep secrets out of scripts.")
            .disabled(self.busy)
            .on_change(move |settings, _, cx| {
                let _ = this.update(cx, |this, cx| {
                    this.settings = settings;
                    cx.notify();
                });
            });
        let hint = "The code links one computer, once, within five minutes. The link appears under Authorized clients in Client access, where you can revoke it too.";
        let cancel = Button::new("cancel").variant(Variant::Ghost).label("Cancel").disabled(self.busy).on_click(cx.listener(|this, _, window, cx| this.close(window, cx)));
        let create = Button::new("create").label(if self.busy { "Creating…" } else { "Create code" }).disabled(self.busy).on_click(cx.listener(|this, _, window, cx| this.submit(window, cx)));
        form()
            .child(Input::new(&self.label, "Computer (optional)").labelled().disabled(self.busy))
            .child(access_picker("invite-access", "What agents there may do here, at most", self.access, self.busy, pick, window, cx))
            .child(choice("Pull requests", pr_select("Pull request sharing", self.pr, self.busy, share, cx)))
            .child(settings)
            .child(sm().text_color(look(cx).text_secondary).child(hint))
            .children((!self.error.is_empty()).then(|| problem("problem", self.error.clone(), cx)))
            .child(footer().child(cancel).child(create))
    }
}

/// "Link several…": one computer a line, its address and a pairing code made on it, and what each line did.
pub fn link_several(draft: String, window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| Several::new(draft, window, cx));
    let (inside, asked) = (view.clone(), view.clone());
    let content = move |dialog: &Handle, _: &mut Window, _: &mut App| {
        let about = "Make a pairing code on each computer first. Each line links one; a line that fails leaves the others linked.";
        div().child(Header::new(dialog).title("Link several computers").description(about)).child(body().child(inside.clone()))
    };
    let dialog = wide(Dialog::new(content), 32., window).name("Link several computers").on_ask(move |_, _, cx| !asked.read(cx).busy).open(window, cx);
    view.update(cx, |view, _| view.dialog = Some(dialog));
}

struct Several {
    dialog: Option<Handle>,
    text: Entity<TextareaState>,
    access: Access,
    pr: Pr,
    report: Option<BatchReport>,
    busy: bool,
    error: SharedString,
    _hears: Subscription,
}

impl Several {
    fn new(draft: String, window: &mut Window, cx: &mut Context<Several>) -> Several {
        let hint = "https://build-box.example.ts.net ABCD-EFGH-JKMN\nhttps://gpu.example.ts.net PQRS-TUVW-XY23";
        let text = cx.new(|cx| TextareaState::new(window, cx).rows(5).placeholder(hint).default_value(draft));
        let hears = cx.subscribe(&text, |this, _, event, cx| {
            if let InputEvent::Change = event {
                this.report = None;
                cx.notify();
            }
        });
        Several { dialog: None, text, access: Access::default(), pr: Pr::Off, report: None, busy: false, error: SharedString::default(), _hears: hears }
    }

    fn submit(&mut self, cx: &mut Context<Several>) {
        if std::mem::replace(&mut self.busy, true) {
            return;
        }
        cx.notify();
        let (text, access, pr) = (self.text.read(cx).value().to_string(), self.access, self.pr);
        let linked = host::call(move |app| async move { host_side::linked_hosts_link_batch(app.state(), text, access, pr).await }, cx);
        cx.spawn(async move |this, cx| {
            let linked = linked.await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                data::reread(cx);
                match linked {
                    Ok(report) => (this.report, this.error) = (Some(report), SharedString::default()),
                    Err(error) => this.error = error.into(),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn report(&self, report: &BatchReport, cx: &App) -> impl IntoElement + use<> {
        let secondary = look(cx).text_secondary;
        let lines = report.reports.iter().map(|line| {
            let (tone, went) = outcome(&line.outcome);
            let origin = if line.origin.is_empty() { "—".to_string() } else { line.origin.clone() };
            sm().id(("line", line.line as usize))
                .role(Role::ListItem)
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(8.))
                .child(note(format!("Line {}", line.line), cx))
                .child(code("origin", origin, cx).flex_1())
                .child(Badge::new("went", went).tone(tone).small())
                .when(!line.message.is_empty(), |row| row.child(xs().w_full().text_color(secondary).child(line.message.clone())))
        });
        let lines = div().id("lines").role(Role::List).aria_label("What each line did").flex().flex_col().gap(px(4.)).children(lines.collect::<Vec<_>>());
        div().flex().flex_col().gap(px(8.)).child(status("summary", sm().child(report.summary.clone()))).child(lines)
    }
}

impl Render for Several {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Several>) -> impl IntoElement {
        let this = cx.weak_entity();
        let pick = move |access, cx: &mut App| {
            let _ = this.update(cx, |this, cx| {
                this.access = access;
                cx.notify();
            });
        };
        let this = cx.weak_entity();
        let share = move |pr, cx: &mut App| {
            let _ = this.update(cx, |this, cx| {
                this.pr = pr;
                cx.notify();
            });
        };
        let empty = self.text.read(cx).value().trim().is_empty();
        let cancel = Button::new("cancel").variant(Variant::Ghost).label(if self.report.is_some() { "Done" } else { "Cancel" }).disabled(self.busy).on_click(cx.listener(|this, _, window, cx| {
            if let Some(dialog) = &this.dialog {
                dialog.close(window, cx);
            }
        }));
        let submit = Button::new("submit").label(if self.busy { "Linking…" } else { "Link" }).disabled(self.busy || empty).on_click(cx.listener(|this, _, _, cx| this.submit(cx)));
        let hint = "One a line: its address, a space, then a pairing code made on it. A computer already linked stays as it is.";
        form()
            .child(Textarea::new(&self.text, "Computers").labelled().description(hint).disabled(self.busy))
            .child(access_picker("several-access", "What agents here may do there", self.access, self.busy, pick, window, cx))
            .child(choice("Pull requests", pr_select("Pull request sharing", self.pr, self.busy, share, cx)))
            .children(self.report.as_ref().map(|report| self.report(report, cx)))
            .children((!self.error.is_empty()).then(|| problem("problem", self.error.clone(), cx)))
            .child(footer().child(cancel).child(submit))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pairing_link_is_written_as_the_web_writes_it() {
        assert_eq!(pairing_link("https://desk.example.ts.net:8443", "WXYZ-2345-6789"), "agent://pair?url=https%3A%2F%2Fdesk.example.ts.net%3A8443%2Fpair%23token%3DWXYZ23456789");
    }
}
