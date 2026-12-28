//! The app among other apps: links that open it, what it copies and pastes, window pictures, updates
//! (`desktop-*.ts*`, `window-snapshot*.tsx`, `snapshot-*.ts`, `update-*.ts*`, system notifications).

mod alt_tap;
mod application_menu;
mod arrivals;
pub mod capture;
mod copy;
mod frontend;
pub mod hotkey;
pub mod linked;
pub mod links;
pub mod notifications;
pub mod prompt_link;
pub mod snapshots;
#[cfg(test)]
pub mod stage;
pub mod star;
#[cfg(test)]
mod tests;
pub mod updates;

use std::collections::{HashSet, VecDeque};

use ade_core::activity::Entry;
use ade_host::desktop::menu::Action;
use ade_host::desktop::{desktop_menu_action, desktop_state};
use ade_host::forge::{self, ForgeScope};
use ade_host::window::SessionInfo;
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Entity, Role, SharedString, Subscription, Window, div, px};
use serde_json::Value;

use self::copy::{NO_DRAFT, NO_REPOSITORY, NO_SESSION, NOT_TAKEN, PROMPT_COPY_FAILED, Reference};
use self::notifications::Waiting;
use self::prompt_link::LinkContext;
use self::updates::everything_dialog;
use super::kit::toast_stack::{Stays, Toast, show};
use super::nav::{self, Go, Page};
use super::settings::memory;
use super::{data, drafts, keys::Command};
use crate::clipboard;
use crate::host;
use crate::query::Held;

pub use application_menu::{hears_paste, listens};
#[cfg(feature = "driver")]
pub use arrivals::{Question, open_question};

/// The commands that are items of the application menu too: the app does them on the same way as a click there.
const MENU: [(&str, Action); 7] = [
    ("desktop::Reload", Action::Reload),
    ("desktop::ForceReload", Action::ForceReload),
    ("desktop::ZoomReset", Action::ZoomReset),
    ("desktop::ZoomIn", Action::ZoomIn),
    ("desktop::ZoomOut", Action::ZoomOut),
    ("desktop::ToggleFullScreen", Action::ToggleFullScreen),
    ("desktop::PasteAsText", Action::PasteAsText),
];

/// Hears links, notifications and the menu for the main window, and draws what they ask. The workspace holds one and
/// draws it over everything else.
pub struct Desktop {
    /// The links that wait behind the one that is being opened.
    links: VecDeque<String>,
    opening: bool,
    /// The pairing links this run already acted on: a second click on one does nothing.
    paired: HashSet<String>,
    /// This window, so the host gives up what an earlier one took and never answered.
    page: String,
    sessions: Held<Vec<SessionInfo>>,
    /// The sessions are known, so what arrived can be opened.
    ready: bool,
    activity: Held<Vec<Entry>>,
    waiting: Option<Waiting>,
    /// What a screen reader hears of the sessions in the background.
    said: SharedString,
    /// The custom frontend over the window, while one is in use.
    frontend: Entity<frontend::Layer>,
    _changes: Vec<Subscription>,
}

impl Desktop {
    pub fn new(window: &mut Window, cx: &mut Context<Desktop>) -> Desktop {
        let (sessions, activity) = (data::sessions(cx), data::activity(cx));
        let mut changes = vec![
            cx.observe_in(&sessions, window, |desktop, _, window, cx| desktop.begin(window, cx)),
            cx.observe_in(&activity, window, |desktop, _, window, cx| desktop.attend(window, cx)),
            hears_paste(window, cx),
            host::on_in("desktop-menu", window, cx, |desktop, request: Value, window, cx| desktop.asked(&request["action"], window, cx)),
            host::on_in("desktop-notice", window, cx, |_, notice: Value, window, cx| {
                let message = notice["message"].as_str().unwrap_or_default().to_string();
                show(Toast::error("The menu's action did not finish").description(message).stays(Stays::UntilClosed), window, cx);
            }),
            host::on_in("desktop-links", window, cx, |desktop, _: Value, window, cx| desktop.if_ready(Desktop::take_links, window, cx)),
            host::on_in("opened", window, cx, |desktop, _: Value, window, cx| desktop.if_ready(Desktop::take_opened, window, cx)),
            host::on_in("desktop-control", window, cx, |desktop, _: Value, window, cx| desktop.if_ready(Desktop::take_control, window, cx)),
            host::on_in(ade_host::onboarding::EVENT, window, cx, |_, state: Value, window, cx| {
                if state["star_dismissed"] == true {
                    star::dismissed_elsewhere(window, cx);
                }
            }),
        ];
        changes.extend(hotkey::listen(window, cx));
        // Reading the state puts the saved zoom on the window.
        if host::app(cx).try_state::<ade_host::desktop::Desktop>().is_some() {
            let caller = host::caller(window, cx);
            host::call(move |app| desktop_state(app, caller), cx).detach();
        }
        everything_dialog::install(window, cx);
        let page = format!("{:?}", window.window_handle().window_id());
        let frontend = cx.new(|cx| frontend::Layer::new(window, cx));
        changes.push(cx.observe(&frontend, |_, _, cx| cx.notify()));
        let mut desktop = Desktop {
            links: VecDeque::new(),
            opening: false,
            paired: HashSet::new(),
            page,
            sessions,
            ready: false,
            activity,
            waiting: None,
            said: SharedString::default(),
            frontend,
            _changes: changes,
        };
        desktop.begin(window, cx);
        desktop.attend(window, cx);
        desktop
    }

    /// What arrived before the window could act waits in the host: it is taken once the sessions are known, then on each
    /// event.
    fn begin(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.ready || self.sessions.data(cx).is_none() || host::app(cx).try_state::<ade_host::desktop::Desktop>().is_none() {
            return;
        }
        self.ready = true;
        self.take_links(window, cx);
        self.take_opened(window, cx);
        self.take_control(window, cx);
    }

    fn if_ready(&mut self, take: fn(&mut Self, &mut Window, &mut Context<Self>), window: &mut Window, cx: &mut Context<Self>) {
        #[cfg(feature = "driver")]
        if crate::e2e::LOADING.load(std::sync::atomic::Ordering::Relaxed) {
            return;
        }
        if self.ready {
            take(self, window, cx);
        }
    }

    /// Tells of what the sessions began to wait for since the last look.
    fn attend(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(entries) = self.activity.data(cx).cloned() else { return };
        let (waiting, fresh) = notifications::attention_changes(self.waiting.as_ref(), &entries);
        let front = nav::shown(window, cx).read(cx).session.clone();
        if let Some(line) = notifications::background_line(&fresh, front.as_deref()) {
            self.said = notifications::said_again(&self.said, line).into();
            cx.notify();
        }
        self.waiting = Some(waiting.clone());
        for entry in fresh {
            let (id, needs_you) = (entry.id.clone(), entry.kind == ade_core::activity::Kind::NeedsYou);
            let key = waiting.get(&entry.id).cloned();
            let told = host::blocking(move |app| ade_host::os::notify(app, id, needs_you), cx);
            cx.spawn_in(window, async move |this, cx| match told.await {
                Ok(true) => {
                    let _ = this.update_in(cx, |this, window, cx| {
                        // Answered meanwhile, it needs no toast.
                        if this.waiting.as_ref().and_then(|waiting| waiting.get(&entry.id)) == key.as_ref() {
                            show(notifications::toast(&entry, cx), window, cx);
                        }
                    });
                }
                Ok(false) => {}
                Err(error) => eprintln!("ade: could not deliver a session notification: {error}"),
            })
            .detach();
        }
    }

    /// An item of the menu that the window takes part in.
    fn asked(&mut self, action: &Value, window: &mut Window, cx: &mut Context<Self>) {
        match action.as_str().unwrap_or_default() {
            "settings" => nav::go(Go::Page(Page::Settings(None)), window, cx),
            "check-for-updates" => {
                nav::go(Go::Page(Page::Settings(Some("About".into()))), window, cx);
                let checked = updates::check(cx);
                cx.spawn_in(window, async move |_, cx| {
                    if let Err(error) = checked.await {
                        let _ = cx.update(|window, cx| show(Toast::error("Unable to check for updates").description(error), window, cx));
                    }
                })
                .detach();
            }
            "toggle-dev-tools" => toggle_inspector(window, cx),
            "custom-frontend" => frontend::pick(self.frontend.read(cx).saved().cloned(), window, cx),
            "reload" => self.reload(Action::ReloadNow, window, cx),
            "force-reload" => self.reload(Action::ForceReloadNow, window, cx),
            _ => {}
        }
    }

    /// The window has the reload from here: the host's own timer stops, so a slow or failed save loses nothing.
    fn reload(&mut self, now: Action, window: &mut Window, cx: &mut Context<Self>) {
        const FAILED: &str = "Agent did not reload";
        let (app, caller) = (host::app(cx), host::caller(window, cx));
        let held = desktop_menu_action(app.clone(), caller.clone(), Action::ReloadHeld);
        let window = window.window_handle();
        cx.spawn(async move |_, cx| {
            // Not before this window is free: the document it edits asks about its edits in it.
            let saved = if cx.update(memory::can_leave) { cx.update(drafts::flush).await } else { Err(memory::RESTART_CANCELLED.into()) };
            let toast = match (held, saved) {
                (Err(error), _) => Toast::error(FAILED).description(error),
                (_, Err(error)) => {
                    let words = format!("Saving failed: {error} Nothing was lost: the window is as it was. Reload again once that is fixed.");
                    Toast::error(FAILED).description(words).stays(Stays::UntilClosed)
                }
                _ => match desktop_menu_action(app, caller, now) {
                    Ok(()) => return,
                    Err(error) => Toast::error(FAILED).description(error),
                },
            };
            let _ = window.update(cx, |_, window, cx| show(toast, window, cx));
        })
        .detach();
    }

    /// Runs a `desktop::…` command; false for any other.
    pub fn run(&mut self, command: &Command, window: &mut Window, cx: &mut Context<Desktop>) -> bool {
        let id: &str = command.as_ref();
        if let Some((_, action)) = MENU.iter().find(|(name, _)| *name == id) {
            if let Err(error) = desktop_menu_action(host::app(cx), host::caller(window, cx), *action) {
                show(Toast::error("The command did not finish").description(error), window, cx);
            }
            return true;
        }
        match id {
            "desktop::CopyPromptLink" => self.copy_prompt_link(false, window, cx),
            "desktop::CopyPromptLinkWithContext" => self.copy_prompt_link(true, window, cx),
            "desktop::CopyReference" => self.copy_reference(window, cx),
            "desktop::CustomFrontend" => frontend::pick(self.frontend.read(cx).saved().cloned(), window, cx),
            "desktop::RestoreFrontend" => frontend::restore(window, cx),
            "desktop::ToggleDevTools" => toggle_inspector(window, cx),
            _ => return false,
        }
        true
    }

    /// The custom frontend, while one lies over the window.
    pub fn over(&self, cx: &App) -> Option<Entity<frontend::Layer>> {
        self.frontend.read(cx).is_shown().then(|| self.frontend.clone())
    }

    fn copy_prompt_link(&mut self, with_context: bool, window: &mut Window, cx: &mut Context<Self>) {
        let session = nav::shown(window, cx).read(cx).session.clone();
        let draft = session.as_deref().and_then(|id| linked::composer_draft(id, cx));
        let failed = |error: String| Toast::error(PROMPT_COPY_FAILED).description(error);
        let (Some(session), Some(draft)) = (session, draft) else {
            show(failed(NO_DRAFT.into()), window, cx);
            return;
        };
        if !with_context {
            match copy::prompt_link(&draft.text, &LinkContext::default()) {
                Ok(link) if clipboard::copy(&link, cx) => {}
                Ok(_) => drop(show(failed(NOT_TAKEN.into()), window, cx)),
                Err(error) => drop(show(failed(error), window, cx)),
            }
            return;
        }
        let repository = host::call(move |app| async move { forge::forge_repo(app.state(), ForgeScope::Session(session)).await }, cx);
        cx.spawn_in(window, async move |_, cx| {
            let remote = repository.await.ok().and_then(|repository| repository.remote);
            let context = copy::context(&draft, remote.as_ref());
            let _ = cx.update(|window, cx| match copy::prompt_link(&draft.text, &context) {
                Ok(link) => {
                    if !clipboard::copy(link, cx) {
                        show(failed(NOT_TAKEN.into()), window, cx);
                        return;
                    }
                    if context.repository.is_none() {
                        show(Toast::info("Prompt link copied").description(NO_REPOSITORY), window, cx);
                    }
                }
                Err(error) => drop(show(failed(error), window, cx)),
            });
        })
        .detach();
    }

    fn copy_reference(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(session) = nav::shown(window, cx).read(cx).session.clone() else {
            show(Toast::error("Failed to copy session").description(NO_SESSION), window, cx);
            return;
        };
        let id = session.clone();
        let links = host::call(move |app| async move { forge::forge_links(app.state(), id).await }, cx);
        cx.spawn_in(window, async move |_, cx| {
            let links = links.await.unwrap_or_default();
            let (title, wrong, value) = match copy::reference(&session, links.iter().map(|link| (link.kind.as_str(), link.url.as_str()))) {
                Reference::PullRequest(url) => ("PR link copied", "Failed to copy PR link", url),
                Reference::Session(link) => ("Session copied", "Failed to copy session", link),
            };
            let _ = cx.update(|window, cx| {
                let toast = if clipboard::copy(&value, cx) { Toast::success(title).description(value).stays(Stays::For(copy::SHOWN)) } else { Toast::error(wrong).description(NOT_TAKEN) };
                show(toast, window, cx)
            });
        })
        .detach();
    }
}

/// The window's developer tools are gpui's inspector, which only debug builds have.
fn toggle_inspector(_window: &mut Window, _cx: &mut App) {
    #[cfg(debug_assertions)]
    _window.toggle_inspector(_cx);
}

impl Render for Desktop {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Desktop>) -> impl IntoElement {
        // The engine has no live regions yet: the line stands in the tree as the status it is.
        let said = div().id("background-announcement").absolute().size(px(1.)).when(!self.said.is_empty(), |line| line.role(Role::Status).aria_label(self.said.clone()));
        let said = said.data("background-announcement", "").child(super::thread::session::undrawn(self.said.to_string()));
        div().absolute().top_0().left_0().child(said).children(hotkey::flight(window, cx))
    }
}

/// Updates the app, the agents' programs and the other computers in one go (`UpdateEverything`).
pub fn update_everything(_: &mut Window, cx: &mut App) {
    everything_dialog::open_update_everything(cx);
}
