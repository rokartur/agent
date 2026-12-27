//! Settings → Sharing & access → Use Agent in another app (MCP) (`ExternalMcpSettings`): this computer's MCP address,
//! the sign-ins that wait, the tools an app gets, and webhook delivery. Which apps are connected, and revoking one, is
//! client access's own list: an app is a paired client there like any other. And the window's line while one waits.

use std::future::Future;
use std::rc::Rc;
use std::time::Duration;

use ade_host::client_access::{self as access_side, ClientAccessView};
use ade_host::external_mcp::{self as host_side, ExternalMcpView};
use ade_host::shell::AppHandle;
use gpui_kit::component::input::InputEvent;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, ClipboardItem, Context, Div, Entity, Role, SharedString, Stateful, Subscription, Task, Window, div, px};

use super::approval::review;
use super::model::{Gate, gate, notice_line, paired_apps, reaches, subscription_line, subscription_owner, tool_groups, tool_note, webhook_note};
use super::views::{copy_row, emphasized, heading, pending_list, stack};
use super::wizard;
use crate::host;
use crate::look::{look, mono_family, radius, text};
use crate::query::{self, Held};
use crate::ui::environments::client_access;
use crate::ui::environments::confirm::{Question, confirm};
use crate::ui::environments::parts::{about, details, note, panel_text, problem, rows, sm, small, status, words, xs};
use crate::ui::kit::alert::{self, Alert};
use crate::ui::kit::badge::{Badge, Tone};
use crate::ui::kit::button::Variant;
use crate::ui::kit::input::{Input, InputState};
use crate::ui::kit::switch::Switch;
use crate::ui::nav::{Go, Page, go};

pub const WIZARD_TITLE: &str = "Use Agent in another app (MCP)";
const VIEW: &str = "external-mcp";

/// The endpoint as the settings show it, read again as the host says it or client access changed: which tools an app
/// is offered is client access's to say.
pub fn view(cx: &mut App) -> Held<ExternalMcpView> {
    query::refresh_on(host_side::CHANGED, VIEW, cx);
    query::refresh_on(access_side::CHANGED, VIEW, cx);
    query::query(VIEW, |app| async move { host_side::external_mcp_view(app.clone(), app.state()).await }, cx)
}

pub fn show(view: ExternalMcpView, cx: &mut App) {
    query::set(VIEW, view, cx);
}

pub fn reread(cx: &mut App) {
    query::invalidate(VIEW, cx);
}

/// What stands where the views of client access and the endpoint are not both read yet.
pub fn waiting(access: &Held<ClientAccessView>, mcp: &Held<ExternalMcpView>, cx: &App) -> AnyElement {
    match access.error(cx).or(mcp.error(cx)) {
        Some(error) => problem("unread", error.clone(), cx).into_any_element(),
        None => status("reading", about("Reading how apps reach this computer…", cx)).into_any_element(),
    }
}

pub struct ExternalMcpSettings {
    access: Held<ClientAccessView>,
    mcp: Held<ExternalMcpView>,
    manage: Rc<dyn Fn(&mut Window, &mut App)>,
    receiver: Entity<InputState>,
    copied: bool,
    busy: bool,
    error: SharedString,
    _follow: Task<()>,
    _hears: [Subscription; 3],
}

impl ExternalMcpSettings {
    /// `manage` shows the list of connected clients.
    pub fn new(manage: impl Fn(&mut Window, &mut App) + 'static, window: &mut Window, cx: &mut Context<ExternalMcpSettings>) -> ExternalMcpSettings {
        let (access, mcp) = (client_access::view(cx), view(cx));
        let receiver = cx.new(|cx| InputState::new(window, cx).placeholder("https://hooks.example.com"));
        let hears = [
            cx.observe(&*access, |_, _, cx| cx.notify()),
            cx.observe(&*mcp, |this: &mut ExternalMcpSettings, _, cx| this.changed(cx)),
            cx.subscribe_in(&receiver, window, |this, _, event, window, cx| match event {
                InputEvent::PressEnter { .. } => this.allow(window, cx),
                InputEvent::Change => cx.notify(),
                _ => {}
            }),
        ];
        let mut page = ExternalMcpSettings {
            access,
            mcp,
            manage: Rc::new(manage),
            receiver,
            copied: false,
            busy: false,
            error: SharedString::default(),
            _follow: Task::ready(()),
            _hears: hears,
        };
        page.changed(cx);
        page
    }

    /// Reads again in five seconds while a sign-in waits or a subscription lives, so their time left shows.
    fn changed(&mut self, cx: &mut Context<ExternalMcpSettings>) {
        let lives = self.mcp.data(cx).is_some_and(|mcp| !mcp.pending.is_empty() || !mcp.webhooks.subscriptions.is_empty());
        self._follow = if lives {
            cx.spawn(async move |_, cx| {
                cx.background_executor().timer(Duration::from_secs(5)).await;
                cx.update(reread);
            })
        } else {
            Task::ready(())
        };
        cx.notify();
    }

    /// Makes a change of the endpoint's settings, which answers with the view as it is then.
    fn edit<F: Future<Output = Result<ExternalMcpView, String>> + Send + 'static>(
        &mut self,
        work: impl FnOnce(AppHandle) -> F + Send + 'static,
        done: impl FnOnce(&mut ExternalMcpSettings, &mut Window, &mut Context<ExternalMcpSettings>) + 'static,
        window: &mut Window,
        cx: &mut Context<ExternalMcpSettings>,
    ) -> Task<()> {
        self.busy = true;
        cx.notify();
        let edited = host::call(work, cx);
        cx.spawn_in(window, async move |this, cx| {
            let edited = edited.await;
            let _ = this.update_in(cx, |this, window, cx| {
                (this.busy, this.error) = (false, SharedString::default());
                match edited {
                    Ok(view) => {
                        show(view, cx);
                        done(this, window, cx);
                    }
                    Err(error) => {
                        this.error = error.into();
                        reread(cx);
                    }
                }
                cx.notify();
            });
        })
    }

    fn allow(&mut self, window: &mut Window, cx: &mut Context<ExternalMcpSettings>) {
        let typed = self.receiver.read(cx).value().to_string();
        if self.busy || typed.trim().is_empty() || self.mcp.data(cx).is_none_or(|mcp| !mcp.problem.is_empty()) {
            return;
        }
        let allow = move |app: AppHandle| async move { host_side::external_mcp_allow_webhook_origin(app.clone(), app.state(), typed).await };
        self.edit(allow, |this, window, cx| this.receiver.update(cx, |receiver, cx| receiver.set_value("", window, cx)), window, cx).detach();
    }

    /// The address, how many apps are connected, and the button of the wizard.
    fn top(&self, access: &ClientAccessView, mcp: &ExternalMcpView, cx: &mut Context<ExternalMcpSettings>) -> Div {
        let manage = self.manage.clone();
        let connect = small("connect", Variant::Primary, "Connect an app").on_click(move |_, window, cx| wizard::open(manage.clone(), Rc::new(review), window, cx));
        let what = "An app that speaks MCP, such as an assistant or another agent, can list, read, start and steer this computer's threads through client access. Each app signs in with a one-time code you make here, or with your approval in Agent, and holds only what you gave it. Agent opens no tunnel: an app reaches this computer under its own address, or one you routed to it.";
        let wrong = (!mcp.problem.is_empty()).then(|| Alert::new("mcp-problem", alert::Tone::Danger).title("Agent cannot use its MCP settings").description(panel_text("why", mcp.problem.clone(), cx)));
        let own = reaches(access).into_iter().find(|reach| reach.local);
        let address = match gate(access, mcp) {
            Gate::Open => own.map(|own| {
                let url = own.url.clone();
                let copy = cx.listener(move |this, _, _, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(url.clone()));
                    this.copied = true;
                    cx.notify();
                });
                let under = "For an app on this computer. Under an address listed in “Reachable at”, the URL is that address followed by /mcp.";
                stack(4.).child(copy_row("mcp-url", "MCP URL", &own.url, self.copied, copy, cx)).child(about(under, cx))
            }),
            Gate::Closed { title, .. } => mcp.problem.is_empty().then(|| about(format!("{title}: no app can connect now."), cx)),
        };
        let connected = match paired_apps(access).count() {
            0 => "No app is connected.".into(),
            1 => "1 app is connected. It is listed under Authorized clients, marked agent, where you revoke it.".into(),
            apps => format!("{apps} apps are connected. They are listed under Authorized clients, marked agent, where you revoke one."),
        };
        stack(8.)
            .child(div().flex().flex_wrap().items_center().gap(px(8.)).child(heading(WIZARD_TITLE).flex_1()).child(connect))
            .child(about(what, cx))
            .children(wrong)
            .children(address)
            .child(about(connected, cx))
    }

    fn waits(&self, mcp: &ExternalMcpView, cx: &App) -> Option<Div> {
        let how = format!("A sign-in waits {} minutes. It can also be approved on the page the app opened, with a code.", mcp.pending_minutes);
        let review = |request: &str, window: &mut Window, cx: &mut App| review(request.into(), window, cx);
        (!mcp.pending.is_empty()).then(|| stack(8.).child(heading("Waiting for your approval")).child(pending_list(&mcp.pending, mcp.now, review, cx)).child(about(how, cx)))
    }

    /// The tools an app gets, by the permission that gives them, and the events it can follow.
    fn can_do(&self, access: &Rc<ClientAccessView>, mcp: &Rc<ExternalMcpView>, window: &mut Window, cx: &mut Context<ExternalMcpSettings>) -> Div {
        let (access, mcp) = (access.clone(), mcp.clone());
        let inside = move |_: &mut Window, cx: &mut App| {
            let secondary = look(cx).text_secondary;
            let groups = tool_groups(&mcp, &access.scopes).into_iter().enumerate().map(|(index, (title, tools))| {
                let tools = tools.into_iter().map(|tool| {
                    let name = sm().child(tool.title.clone()).when(!tool.offered, |name| name.text_color(secondary).line_through());
                    let kept = tool_note(tool);
                    div()
                        .id(SharedString::from(tool.name.clone()))
                        .role(Role::ListItem)
                        .flex()
                        .flex_wrap()
                        .items_baseline()
                        .gap_x(px(8.))
                        .child(name)
                        .child(xs().text_color(secondary).font_family(mono_family(cx)).child(tool.name.clone()))
                        .when(!kept.is_empty(), |row| row.child(note(kept, cx)))
                });
                let tools: Vec<_> = tools.collect();
                stack(4.).child(heading(format!("With {title}"))).child(stack(2.).id(("tools", index)).role(Role::List).aria_label(format!("Tools with {title}")).children(tools))
            });
            let groups: Vec<_> = groups.collect();
            let open = if mcp.feeds + mcp.streams > 0 { format!(" Open now: {} event feeds, {} streams.", mcp.feeds, mcp.streams) } else { String::new() };
            let events = format!("Events an app can follow: {}. An event says that a thread finished, needs input or got its answer, never what was said.{open}", mcp.events.join(", "));
            stack(12.).mt(px(8.)).children(groups).child(about(events, cx))
        };
        details("tools", heading("What an app can do"), inside, window, cx)
    }

    /// Webhook delivery: the switch, the receivers the owner allows, and the subscriptions apps hold.
    fn webhooks(&self, access: &ClientAccessView, mcp: &Rc<ExternalMcpView>, cx: &mut Context<ExternalMcpSettings>) -> Div {
        // Settings that cannot be used lock every change; a subscription can still be ended.
        let off = self.busy || !mcp.problem.is_empty();
        let webhooks = &mcp.webhooks;
        let (this, seen) = (cx.weak_entity(), mcp.clone());
        let switch = Switch::new("webhooks", webhooks.enabled).label("Send events to webhooks").disabled(off).on_change(move |enable, window, cx| {
            let question = Question {
                title: if enable { "Send events to webhooks?" } else { "Stop sending events to webhooks?" }.into(),
                note: webhook_note(&seen, enable).into(),
                action: if enable { "Turn on" } else { "Turn off" }.into(),
                doing: "Working…".into(),
                danger: !enable,
                width: 30.,
            };
            let this = this.clone();
            // A refusal is said over the page: the question closes either way.
            let set = move |window: &mut Window, cx: &mut App| {
                let set = move |app: AppHandle| async move { host_side::external_mcp_set_webhooks(app.clone(), app.state(), enable).await };
                let set = this.update(cx, |this, cx| this.edit(set, |_, _, _| {}, window, cx));
                cx.spawn(async move |_| {
                    if let Ok(set) = set {
                        set.await;
                    }
                    Ok(())
                })
            };
            confirm(question, set, window, cx);
        });
        let what = "A paired app can ask Agent to call an address when a thread finishes or needs input. Off, Agent calls no address for an app: apps still poll or stream events over their own connection. On, it calls only the receivers listed here.";
        let row = |id: String, name: String| div().id(SharedString::from(id)).aria_label(name).flex().flex_wrap().items_center().gap(px(8.)).px(px(12.)).py(px(8.));
        let origins = webhooks.origins.iter().map(|origin| {
            let url = origin.clone();
            let forget = cx.listener(move |this, _, window, cx| {
                let url = url.clone();
                this.edit(move |app| async move { host_side::external_mcp_forget_webhook_origin(app.clone(), app.state(), url).await }, |_, _, _| {}, window, cx).detach();
            });
            row(format!("receiver:{origin}"), origin.clone())
                .child(sm().flex_1().min_w_0().font_family(mono_family(cx)).child(words("origin", origin.clone(), cx)))
                .child(small("remove", Variant::Ghost, "Remove").name(format!("Remove {origin}")).disabled(off).on_click(forget))
        });
        let origins: Vec<Stateful<Div>> = origins.collect();
        let list = if origins.is_empty() { about("No receiver is allowed.", cx).into_any_element() } else { rows("receivers", "Webhook receivers", origins, cx).into_any_element() };
        let typed = !self.receiver.read(cx).value().trim().is_empty();
        let hint = "Enter an HTTPS origin or local HTTP origin. Omit the path, query and fragment.";
        let add = div()
            .flex()
            .flex_wrap()
            .items_end()
            .gap(px(8.))
            .child(Input::new(&self.receiver, "Receiver").labelled().description(hint).disabled(off).min_w(px(256.)))
            .child(small("allow", Variant::Secondary, "Allow receiver").disabled(off || !typed).on_click(cx.listener(|this, _, window, cx| this.allow(window, cx))));
        let held = webhooks.subscriptions.iter().map(|subscription| {
            let id = subscription.id.clone();
            let end = cx.listener(move |this, _, window, cx| {
                let id = id.clone();
                this.edit(move |app| async move { host_side::external_mcp_end_subscription(app.clone(), app.state(), id).await }, |_, _, _| {}, window, cx).detach();
            });
            let owner = subscription_owner(subscription, access);
            let line = gpui_kit::StyledText::new(format!("{owner} · {} → {}", subscription.event, subscription.url))
                .with_highlights([(0..owner.len(), gpui_kit::HighlightStyle { font_weight: Some(gpui_kit::FontWeight::MEDIUM), ..Default::default() })]);
            row(format!("subscription:{}", subscription.id), owner)
                .child(stack(2.).flex_1().min_w_0().child(sm().child(line)).child(about(subscription_line(subscription, mcp.now), cx)))
                .when(!subscription.last_error.is_empty(), |row| row.child(Badge::new("failing", "Failing").tone(Tone::Warning)))
                .child(small("end", Variant::Ghost, "End").name(format!("End the subscription to {}", subscription.url)).disabled(self.busy).on_click(end))
        });
        let held: Vec<Stateful<Div>> = held.collect();
        let held = (!held.is_empty()).then(|| rows("subscriptions", "Webhook subscriptions", held, cx));
        let panel = stack(8.).child(div().flex().child(switch)).child(about(what, cx)).child(list).child(add).children(held);
        stack(8.).child(heading("Event webhooks")).child(panel)
    }
}

impl Render for ExternalMcpSettings {
    fn render(&mut self, window: &mut Window, cx: &mut Context<ExternalMcpSettings>) -> impl IntoElement {
        let (Some(access), Some(mcp)) = (self.access.data(cx).cloned(), self.mcp.data(cx).cloned()) else {
            return div().id("external-mcp").child(waiting(&self.access, &self.mcp, cx));
        };
        div()
            .id("external-mcp")
            .role(Role::Region)
            .aria_label("Use Agent in another app")
            .flex()
            .flex_col()
            .gap(px(20.))
            .when(!self.error.is_empty(), |page| page.child(problem("problem", self.error.clone(), cx)))
            .child(self.top(&access, &mcp, cx))
            .children(self.waits(&mcp, cx))
            .child(self.can_do(&access, &mcp, window, cx))
            .child(self.webhooks(&access, &mcp, cx))
    }
}

/// The line under the title bar while an app's sign-in waits for the owner, None without one (`ExternalMcpNotice`).
pub fn notice(window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    let mcp = view(cx);
    // The window draws again as the sign-ins change: it holds no view of its own that would.
    let root = window.current_view();
    let watched = window.use_keyed_state("external-mcp-notice", cx, |_, cx| cx.observe(&*mcp, move |_, _, cx| cx.notify(root)));
    let _ = watched;
    let pending = &mcp.data(cx)?.pending;
    let line = notice_line(pending);
    (!line.is_empty()).then(|| {
        let review = small("review", Variant::Primary, "Review").on_click(|_, window, cx| go(Go::Page(Page::Settings(Some("Sharing & access".into()))), window, cx));
        status("external-mcp-notice", sm())
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(8.))
            .rounded(radius::LG)
            .border_1()
            .border_color(look(cx).border)
            .px(px(12.))
            .py(px(8.))
            .child(div().flex_1().min_w_0().child(line))
            .child(review)
            .into_any_element()
    })
}
