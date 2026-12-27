//! The wizard that copies another browser's cookies into a profile of Agent's (`browser-import.ts`,
//! `browser-import-wizard.tsx`): it says what is in the way, asks which profile the cookies come from and where they
//! go, and nothing is read before the user says Import. The host reads and stores the cookies; none of them come here.
//! The steps and most of the words are T3 Code's; license in web/public/licenses/t3-code-MIT.txt.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use ade_host::browser::import::{
    BrowserImportFailure as Blocked, BrowserImportOutcome as Outcome, BrowserImportSource as Source, BrowserImportSourceId, BrowserImportSources, browser_import_cookies, browser_import_sources,
};
use ade_host::media::{PrivacyPane, media_open_privacy};
use gpui_kit::prelude::*;
use gpui_kit::{Animation, AnimationExt as _, AnyElement, App, Context, Div, Role, SharedString, Task, Transformation, Window, div, percentage, px};

use super::api::{self, Reply};
use super::prefs::{self, DEFAULT_PROFILE, INCOGNITO, PROFILES_MAX, Preferences};
use crate::host;
use crate::i18n::{count, tr, tr_with};
use crate::look::{look, radius, text};
use crate::ui::icons::icon;
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::dialog::{Dialog, Handle, Header, body};
use crate::ui::kit::radio_cards::{Card, RadioCards};

/// The new profile among the wizard's targets; no profile's id is empty.
const NEW_PROFILE: &str = "";
/// How often the wizard looks whether the user has given Full Disk Access.
const ACCESS_CHECK: Duration = Duration::from_millis(1500);
/// How many skipped sites are named; the rest are counted.
const NAMED_SITES: usize = 3;

/// The browsers this computer has, or the one asked for.
pub fn sources(window: String, only: Option<BrowserImportSourceId>, cx: &App) -> Reply<BrowserImportSources> {
    host::call(move |app| async move { browser_import_sources(app.caller(&window), app.state(), only).await }, cx)
}

/// Why an import stopped: the host's reasons but the two with a step of their own, and the profile list's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Failure {
    Host(Blocked),
    UnknownSource,
    TargetGone,
    ProfileLimitReached,
}

impl Failure {
    fn text(self) -> &'static str {
        match self {
            Failure::Host(Blocked::NeedsKeychainApproval) => "Needs Keychain access to read its cookies.",
            Failure::Host(Blocked::KeychainItemMissing) => "No encryption key in your Keychain. Sign in to that browser once, then retry.",
            Failure::Host(Blocked::KeychainUnavailable) => "The system keyring could not be accessed. Make sure your desktop keyring is running and unlocked, then retry.",
            Failure::Host(Blocked::UnsupportedPlatform) => "Importing from this browser isn't possible on this platform.",
            Failure::Host(Blocked::UnknownSourceProfile) => "That browser profile no longer exists.",
            Failure::Host(Blocked::SessionUnavailable) => "The target profile could not be opened.",
            Failure::Host(Blocked::ReadFailed | Blocked::BrowserRunning | Blocked::NeedsFullDiskAccess) => "The browser's cookie database could not be read.",
            Failure::UnknownSource => "That browser is no longer available to import from.",
            Failure::TargetGone => "That profile is no longer available. Choose where to import these cookies.",
            Failure::ProfileLimitReached => "You've reached the profile limit. Delete a profile or import into an existing one.",
        }
    }

    /// Whether trying again can end otherwise without leaving the wizard.
    fn retryable(self) -> bool {
        use Blocked::*;
        matches!(self, Failure::Host(NeedsKeychainApproval | KeychainItemMissing | KeychainUnavailable | ReadFailed | SessionUnavailable))
    }

    /// Whether another choice of where the cookies go is what helps.
    fn of_target(self) -> bool {
        matches!(self, Failure::TargetGone | Failure::ProfileLimitReached)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Done {
    imported: u32,
    skipped: u32,
    skipped_domains: Vec<String>,
    profile: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Step {
    Quit,
    /// `checked` when the user has said the access is there and it is not.
    FullDiskAccess {
        checked: bool,
    },
    Configure,
    Checking,
    Importing,
    Done(Done),
    Blocked(Failure),
    /// In the host's own words: a policy's refusal.
    Refused(String),
}

/// The step for what stands in the way, if the user can do something about it here.
fn step_against(reason: Blocked, checked: bool) -> Step {
    match reason {
        Blocked::BrowserRunning => Step::Quit,
        Blocked::NeedsFullDiskAccess => Step::FullDiskAccess { checked },
        reason => Step::Blocked(Failure::Host(reason)),
    }
}

/// The step for a browser as it is now; `checked` when the user has just said nothing is in the way.
fn step_for(source: Option<&Source>, checked: bool) -> Step {
    match source {
        None => Step::Blocked(Failure::UnknownSource),
        Some(Source { unavailable: Some(reason), .. }) => step_against(*reason, checked),
        Some(source) if source.profiles.is_empty() => Step::Blocked(Failure::Host(Blocked::UnknownSourceProfile)),
        Some(_) => Step::Configure,
    }
}

/// The profile of `source` to import, `chosen` while it is still there.
fn profile_of(source: &Source, chosen: &str) -> String {
    let there = source.profiles.iter().find(|profile| profile.directory == chosen).or(source.profiles.first());
    there.map(|profile| profile.directory.clone()).unwrap_or_default()
}

/// The profile the cookies of `source` go to for `target`, `new` for a new one; or why there is none.
fn aim(preferences: &Preferences, source: &Source, target: &str, new: &str) -> Result<String, Failure> {
    if target != NEW_PROFILE {
        return preferences.profile(target).map(|_| target.to_string()).ok_or(Failure::TargetGone);
    }
    preferences.clone().add_profile(&source.name, new.into()).map(|_| new.to_string()).ok_or(Failure::ProfileLimitReached)
}

/// What an import ended with, and whether what it left of the new profile goes: cookies in a profile no list names
/// could never be deleted. A new one is listed, called after the browser, only once it holds a cookie.
fn settle(preferences: &mut Preferences, source: &Source, target: &str, new: &str, outcome: Outcome) -> (Step, bool) {
    let is_new = target == NEW_PROFILE;
    let (imported, skipped, skipped_domains) = match outcome {
        Outcome::Blocked { reason } => return (step_against(reason, true), is_new && reason == Blocked::SessionUnavailable),
        Outcome::Imported { imported, skipped, skipped_domains } => (imported, skipped, skipped_domains),
    };
    let done = |profile| Step::Done(Done { imported, skipped, skipped_domains, profile });
    if !is_new {
        return (preferences.profile(target).map_or(Step::Blocked(Failure::TargetGone), |profile| done(profile.name)), false);
    }
    if imported == 0 {
        return (done(source.name.clone()), skipped > 0);
    }
    match preferences.add_profile(&source.name, new.into()) {
        Some(added) => (done(added.name), false),
        None => (Step::Blocked(Failure::ProfileLimitReached), true),
    }
}

struct Wizard {
    source: Source,
    step: Step,
    /// The profile of the browser the cookies come from.
    directory: String,
    target: String,
    /// Full Disk Access was given while the wizard looked.
    granted: bool,
    /// System Settings did not open.
    not_opened: bool,
    /// An import cannot be called back once it runs, so the wizard stays to say how it ended.
    held: Rc<Cell<bool>>,
    looking: Option<Task<()>>,
}

/// Imports cookies from the browser `source`, as the menu found it.
pub fn open(source: Source, window: &mut Window, cx: &mut App) -> Handle {
    let held: Rc<Cell<bool>> = Rc::default();
    let name = tr_with("Import from {browser}", &[("browser", &source.name)], cx);
    let wizard = {
        let held = held.clone();
        cx.new(|cx| {
            let full = prefs::get(cx).profiles.len() >= PROFILES_MAX;
            let directory = profile_of(&source, "");
            let target = if full { DEFAULT_PROFILE } else { NEW_PROFILE }.to_string();
            let first = step_for(Some(&source), false);
            let mut wizard = Wizard { source, step: Step::Configure, directory, target, granted: false, not_opened: false, held, looking: None };
            wizard.show(first, window, cx);
            wizard
        })
    };
    let width = (f32::from(window.viewport_size().width) * 0.96).min(576.);
    Dialog::new(move |handle, window, cx| wizard.update(cx, |wizard, cx| wizard.content(handle, window, cx))).name(name).on_ask(move |_, _, _| !held.get()).w(px(width)).open(window, cx)
}

impl Wizard {
    fn show(&mut self, step: Step, window: &mut Window, cx: &mut Context<Wizard>) {
        self.held.set(step == Step::Importing);
        (self.granted, self.not_opened) = (false, false);
        // The user turns it on in another app, so the wizard looks for itself until it is.
        self.looking = matches!(step, Step::FullDiskAccess { .. }).then(|| {
            let (id, label) = (self.source.id, host::label(window, cx));
            cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(ACCESS_CHECK).await;
                    let answer = cx.update(|cx| sources(label.clone(), Some(id), cx)).await;
                    if answer.is_ok_and(|found| found.sources.first().is_some_and(|source| source.unavailable.is_none())) {
                        break;
                    }
                }
                let _ = this.update(cx, |this, cx| {
                    this.granted = true;
                    cx.notify();
                });
            })
        });
        self.step = step;
        cx.notify();
        window.refresh();
    }

    fn recheck(&mut self, window: &mut Window, cx: &mut Context<Wizard>) {
        self.show(Step::Checking, window, cx);
        let answer = sources(host::label(window, cx), Some(self.source.id), cx);
        cx.spawn_in(window, async move |this, cx| {
            let answer = answer.await;
            let _ = this.update_in(cx, |this, window, cx| {
                let step = match answer {
                    Ok(found) => {
                        let found = found.sources.into_iter().next();
                        let step = step_for(found.as_ref(), true);
                        if let Some(found) = found {
                            this.directory = profile_of(&found, &this.directory);
                            this.source = found;
                        }
                        step
                    }
                    Err(_) => Step::Blocked(Failure::Host(Blocked::ReadFailed)),
                };
                this.show(step, window, cx);
            });
        })
        .detach();
    }

    fn import(&mut self, window: &mut Window, cx: &mut Context<Wizard>) {
        // One of its own for each try: a name the host removed is not opened again.
        let new = prefs::new_profile_id();
        let profile = match aim(&prefs::get(cx), &self.source, &self.target, &new) {
            Ok(profile) => profile,
            Err(failure) => return self.show(Step::Blocked(failure), window, cx),
        };
        self.show(Step::Importing, window, cx);
        let label = host::label(window, cx);
        let (source, directory, target) = (self.source.clone(), self.directory.clone(), self.target.clone());
        let answer = {
            let (label, id) = (label.clone(), source.id);
            host::call(move |app| async move { browser_import_cookies(app.caller(&label), app.state(), app.state(), id, directory, profile).await }, cx)
        };
        cx.spawn_in(window, async move |this, cx| {
            let step = match answer.await {
                Err(message) => Step::Refused(message),
                Ok(outcome) => {
                    // The list as it is now: a profile may have been added or removed meanwhile, in another window too.
                    let Ok((step, forget)) = cx.update(|_, cx| prefs::change(cx, |preferences| settle(preferences, &source, &target, &new, outcome))) else { return };
                    if forget && let Ok(gone) = cx.update(|_, cx| api::clear_profile(label, new, true, cx)) {
                        let _ = gone.await;
                    }
                    step
                }
            };
            let _ = this.update_in(cx, |this, window, cx| this.show(step, window, cx));
        })
        .detach();
    }

    fn content(&mut self, handle: &Handle, window: &mut Window, cx: &mut Context<Wizard>) -> Div {
        let browser = self.source.name.clone();
        let named = |source: &str, cx: &App| tr_with(source, &[("browser", &browser)], cx);
        let close = |label: &str, variant: Variant, cx: &App| {
            let handle = handle.clone();
            Button::new("close").variant(variant).label(tr(label, cx)).on_click(move |_, window, cx| handle.close(window, cx))
        };
        let step = |title: SharedString, words: SharedString, more: Option<AnyElement>, buttons: Vec<Button>| {
            let buttons = (!buttons.is_empty()).then(|| div().flex().justify_end().gap(px(8.)).pt(px(4.)).children(buttons));
            div().child(Header::new(handle).title(title).description(words)).child(body().child(div().flex().flex_col().gap(px(16.)).children(more).children(buttons)))
        };
        match self.step.clone() {
            Step::Quit => {
                let quit = Button::new("quit").label(tr("I’ve quit it", cx)).on_click(cx.listener(|this, _, window, cx| this.recheck(window, cx)));
                let words = named("{browser} is open, so its cookies can’t be read yet. Quit it, then continue.", cx);
                step(named("Quit {browser} to import", cx), words, None, vec![close("Cancel", Variant::Ghost, cx), quit])
            }
            Step::FullDiskAccess { checked } => {
                let next = Button::new("continue").label(tr("Continue", cx)).disabled(!self.granted).on_click(cx.listener(|this, _, window, cx| this.recheck(window, cx)));
                let words = named(
                    "To import cookies from {browser}, Agent needs Full Disk Access. Turn it on in System Settings, then come back to finish the import. You can revoke it again once the import is done.",
                    cx,
                );
                let access = self.access(checked, cx);
                step(named("Let Agent read {browser}’s cookies", cx), words, Some(access), vec![close("Cancel", Variant::Ghost, cx), next])
            }
            Step::Configure => {
                let (choices, chosen) = self.choices(window, cx);
                let import = Button::new("import").label(tr("Import", cx)).disabled(!chosen).on_click(cx.listener(|this, _, window, cx| this.import(window, cx)));
                step(named("Import from {browser}", cx), tr("Choose which cookies to import.", cx), Some(choices), vec![close("Cancel", Variant::Ghost, cx), import])
            }
            Step::Checking | Step::Importing => {
                let title = if self.step == Step::Importing { tr("Importing cookies", cx) } else { named("Checking {browser}", cx) };
                let waiting = waiting(cx);
                step(title, tr("This may take a moment.", cx), Some(waiting), Vec::new())
            }
            Step::Done(done) => {
                let (title, words) = done_words(&done, cx);
                step(title, words, skipped(&done, cx), vec![close("Done", Variant::Primary, cx)])
            }
            Step::Refused(message) => step(named("Couldn’t import from {browser}", cx), message.into(), None, vec![close("Close", Variant::Ghost, cx)]),
            Step::Blocked(failure) => {
                let mut buttons = vec![close("Close", Variant::Ghost, cx)];
                if failure.retryable() {
                    buttons.push(Button::new("again").label(tr("Try again", cx)).on_click(cx.listener(|this, _, window, cx| this.import(window, cx))));
                }
                if failure.of_target() {
                    buttons.push(Button::new("back").label(tr("Go back", cx)).on_click(cx.listener(|this, _, window, cx| this.show(Step::Configure, window, cx))));
                }
                step(named("Couldn’t import from {browser}", cx), tr(failure.text(), cx), None, buttons)
            }
        }
    }

    fn access(&self, checked: bool, cx: &mut Context<Wizard>) -> AnyElement {
        let (secondary, border) = (look(cx).text_secondary, look(cx).border_subtle);
        let words = div().min_w_0().flex_1().child(text(div(), 500, 14., 20.).child(tr("Full Disk Access", cx))).child(text(div(), 400, 12., 16.).text_color(secondary).child(tr_with(
            "Read {browser}'s cookies for this import.",
            &[("browser", &self.source.name)],
            cx,
        )));
        let state = if self.granted {
            let allowed = tr("Allowed", cx);
            text(div(), 400, 14., 20.)
                .id("allowed")
                .role(Role::Status)
                .aria_label(allowed.clone())
                .flex()
                .items_center()
                .gap(px(6.))
                .text_color(secondary)
                .child(icon("check", 16.))
                .child(allowed)
                .into_any_element()
        } else {
            let allow = cx.listener(|this, _, window, cx| {
                this.not_opened = false;
                cx.notify();
                let answer = host::blocking(|_| media_open_privacy(PrivacyPane::FullDiskAccess), cx);
                cx.spawn_in(window, async move |this, cx| {
                    let failed = answer.await.is_err();
                    let _ = this.update(cx, |this, cx| {
                        this.not_opened = failed;
                        cx.notify();
                    });
                })
                .detach();
            });
            Button::new("allow").variant(Variant::Secondary).size_of(Size::Sm).label(tr("Allow", cx)).on_click(allow).into_any_element()
        };
        let hint = (!self.granted).then(|| {
            let hint = tr(
                match (self.not_opened, checked) {
                    (true, _) => "Could not open System Settings. Try Allow again.",
                    (_, true) => "Access is still required. Quit and reopen Agent if you just allowed it, then retry the import.",
                    _ => "If access doesn't update after you allow it, quit and reopen Agent, then retry the import.",
                },
                cx,
            );
            text(div(), 400, 12., 16.).id("hint").role(Role::Status).aria_label(hint.clone()).text_color(secondary).child(hint)
        });
        let card = div().flex().items_center().justify_between().gap(px(12.)).rounded(radius::LG).border_1().border_color(border).px(px(12.)).py(px(10.)).child(words).child(state);
        div().flex().flex_col().gap(px(16.)).child(card).children(hint).into_any_element()
    }

    /// Both lists, and whether the chosen target can be taken.
    fn choices(&self, window: &Window, cx: &mut Context<Wizard>) -> (AnyElement, bool) {
        let preferences = prefs::get(cx);
        let full = preferences.profiles.len() >= PROFILES_MAX;
        let from = self.source.profiles.iter().map(|profile| {
            let card = Card::new(profile.name.clone());
            match profile.cookies {
                Some(cookies) => card.description(tr_with("Cookies: {count}", &[("count", &count(cookies.into(), cx))], cx)),
                None => card,
            }
        });
        let from: Vec<Card> = from.collect();
        let directories: Vec<String> = self.source.profiles.iter().map(|profile| profile.directory.clone()).collect();
        let kept = preferences.kept_profiles();
        let new = Card::new(tr("New profile", cx)).description(tr("Created for these cookies", cx));
        let mut into = vec![if full { new.disabled(Some(tr("You’ve reached the profile limit", cx))) } else { new }];
        into.extend(kept.iter().map(|profile| {
            let name = if built_in(&profile.id) { tr(&profile.name, cx) } else { profile.name.clone().into() };
            Card::new(name).description(tr("Existing profile", cx))
        }));
        let targets: Vec<String> = std::iter::once(NEW_PROFILE.to_string()).chain(kept.into_iter().map(|profile| profile.id)).collect();
        let at = targets.iter().position(|target| *target == self.target).filter(|at| *at > 0 || !full);
        let start = directories.iter().position(|directory| *directory == self.directory);
        let secondary = look(cx).text_secondary;
        let list = |id: &'static str, title: SharedString, cards: RadioCards| {
            let scroller = div().id(id).max_h(px(288.)).overflow_y_scroll().child(cards);
            div().flex().flex_col().min_w_0().flex_1().gap(px(8.)).child(text(div(), 500, 12., 16.).text_color(secondary).child(title)).child(scroller)
        };
        let (from_title, into_title) = (tr("From", cx), tr("Into", cx));
        let choose = |keep: fn(&mut Wizard, String), values: Vec<String>, cx: &Context<Wizard>| {
            let wizard = cx.entity();
            move |at: usize, _: &mut Window, cx: &mut App| {
                wizard.update(cx, |wizard, cx| {
                    keep(wizard, values[at].clone());
                    cx.notify();
                })
            }
        };
        let from = RadioCards::new("from cards", from_title.clone(), from, start).on_choose(choose(|wizard, directory| wizard.directory = directory, directories, cx));
        let into = RadioCards::new("into cards", into_title.clone(), into, at).on_choose(choose(|wizard, target| wizard.target = target, targets, cx));
        let wide = window.viewport_size().width >= px(640.);
        let grid = div().flex().gap(px(16.)).when(!wide, |grid| grid.flex_col()).child(list("from", from_title, from)).child(list("into", into_title, into));
        (grid.into_any_element(), at.is_some())
    }
}

/// A turning icon, still for whoever asked for less motion.
fn waiting(cx: &App) -> AnyElement {
    let look = look(cx);
    let still = icon("loader-circle", 20.).text_color(look.text_secondary);
    if look.reduced_motion {
        return still.into_any_element();
    }
    still.with_animation("waiting", Animation::new(Duration::from_secs(1)).repeat(), |icon, turn| icon.transform(Transformation::rotate(percentage(turn)))).into_any_element()
}

/// Whether the profile's name is a word of the app's.
pub(super) fn built_in(id: &str) -> bool {
    id == DEFAULT_PROFILE || id == INCOGNITO
}

fn done_words(done: &Done, cx: &App) -> (SharedString, SharedString) {
    let Done { imported, skipped, profile, .. } = done;
    let left = count((*skipped).into(), cx);
    if *imported == 0 {
        let words = if *skipped > 0 { tr_with("No cookies were imported. Skipped: {count}.", &[("count", &left)], cx) } else { tr("There were no cookies to import.", cx) };
        return (tr("No cookies imported", cx), words);
    }
    let words =
        if *skipped > 0 { tr_with("Added to {profile}. Skipped: {count}.", &[("profile", profile), ("count", &left)], cx) } else { tr_with("Added to {profile}.", &[("profile", profile)], cx) };
    (tr_with("Cookies imported: {count}", &[("count", &count((*imported).into(), cx))], cx), words)
}

fn skipped(done: &Done, cx: &App) -> Option<AnyElement> {
    let sites = &done.skipped_domains;
    if sites.is_empty() {
        return None;
    }
    let named = sites[..sites.len().min(NAMED_SITES)].join(", ");
    let sites = match sites.len().saturating_sub(NAMED_SITES) {
        0 => named.into(),
        more => tr_with("{sites} and {count} more", &[("sites", &named), ("count", &count(more as u64, cx))], cx),
    };
    let look = look(cx);
    let small = |weight| text(div(), weight, 12., 16.).text_color(look.text_secondary);
    let card = div()
        .rounded(radius::LG)
        .border_1()
        .border_color(look.border_subtle)
        .px(px(12.))
        .py(px(10.))
        .child(small(500).child(tr("Skipped", cx)))
        .child(text(div(), 400, 14., 20.).mt(px(4.)).child(sites))
        .child(small(400).mt(px(4.)).child(tr("Cookies that work only inside another site or a container, or that can't be read, stay in the browser.", cx)));
    Some(card.into_any_element())
}

#[cfg(test)]
mod tests {
    use ade_host::browser::import::BrowserImportSourceProfile;

    use super::*;

    fn chrome() -> Source {
        let profile = |directory: &str, name: &str, cookies| BrowserImportSourceProfile { directory: directory.into(), name: name.into(), cookies };
        Source { id: BrowserImportSourceId::Chrome, name: "Chrome".into(), profiles: vec![profile("/c/Default", "Work", Some(3)), profile("/c/Profile 1", "Home", None)], unavailable: None }
    }

    fn imported(imported: u32, skipped: &[&str]) -> Outcome {
        Outcome::Imported { imported, skipped: skipped.len() as u32, skipped_domains: skipped.iter().map(|site| site.to_string()).collect() }
    }

    fn done(imported: u32, skipped: &[&str], profile: &str) -> Step {
        Step::Done(Done { imported, skipped: skipped.len() as u32, skipped_domains: skipped.iter().map(|site| site.to_string()).collect(), profile: profile.into() })
    }

    #[test]
    fn it_starts_with_what_is_in_the_way_and_asks_for_the_profiles_once_nothing_is() {
        assert_eq!(step_for(Some(&chrome()), false), Step::Configure);
        assert_eq!(step_for(Some(&Source { unavailable: Some(Blocked::BrowserRunning), ..chrome() }), false), Step::Quit);
        let denied = Source { profiles: Vec::new(), unavailable: Some(Blocked::NeedsFullDiskAccess), ..chrome() };
        assert_eq!(step_for(Some(&denied), false), Step::FullDiskAccess { checked: false });
        // The user said it was given.
        assert_eq!(step_for(Some(&denied), true), Step::FullDiskAccess { checked: true });
        assert_eq!(step_for(Some(&Source { profiles: Vec::new(), ..chrome() }), false), Step::Blocked(Failure::Host(Blocked::UnknownSourceProfile)));
        assert_eq!(step_for(None, false), Step::Blocked(Failure::UnknownSource));
    }

    #[test]
    fn the_profile_chosen_is_kept_while_the_browser_still_has_it() {
        assert_eq!(profile_of(&chrome(), "/c/Profile 1"), "/c/Profile 1");
        assert_eq!(profile_of(&chrome(), "/c/Profile 7"), "/c/Default");
        assert_eq!(profile_of(&Source { profiles: Vec::new(), ..chrome() }, "/c/Default"), "");
    }

    #[test]
    fn another_try_is_offered_only_where_one_can_help() {
        use Blocked::*;
        let again = [NeedsKeychainApproval, KeychainItemMissing, KeychainUnavailable, ReadFailed].map(Failure::Host);
        let never = [Failure::Host(UnsupportedPlatform), Failure::UnknownSource, Failure::Host(UnknownSourceProfile)];
        let target = [Failure::TargetGone, Failure::ProfileLimitReached];
        assert!(again.iter().all(|failure| failure.retryable()));
        assert!(never.iter().chain(&target).all(|failure| !failure.retryable()));
        assert!(again.iter().chain(&never).all(|failure| !failure.of_target() && failure.text().ends_with('.')));
        assert!(target.iter().all(|failure| failure.of_target()));
    }

    #[test]
    fn a_new_profile_is_listed_called_after_the_browser_once_it_holds_cookies() {
        let mut preferences = Preferences::default();
        assert_eq!(aim(&preferences, &chrome(), NEW_PROFILE, "profile-a"), Ok("profile-a".into()));
        assert_eq!(settle(&mut preferences, &chrome(), NEW_PROFILE, "profile-a", imported(2, &["embed.test"])), (done(2, &["embed.test"], "Chrome"), false));
        // The same browser again makes one of its own.
        assert_eq!(settle(&mut preferences, &chrome(), NEW_PROFILE, "profile-b", imported(2, &[])), (done(2, &[], "Chrome 2"), false));
        assert_eq!(preferences.profiles.iter().map(|profile| (profile.id.as_str(), profile.name.as_str())).collect::<Vec<_>>(), [("profile-a", "Chrome"), ("profile-b", "Chrome 2")]);
        // Into a profile there is adds none.
        assert_eq!(aim(&preferences, &chrome(), "default", "profile-c"), Ok("default".into()));
        assert_eq!(settle(&mut preferences, &chrome(), "default", "profile-c", imported(2, &[])), (done(2, &[], "Default"), false));
        assert_eq!(preferences.profiles.len(), 2);
    }

    #[test]
    fn an_import_that_brings_nothing_leaves_no_profile_behind() {
        let mut preferences = Preferences::default();
        assert_eq!(settle(&mut preferences, &chrome(), NEW_PROFILE, "profile-a", imported(0, &[])), (done(0, &[], "Chrome"), false));
        // One that was opened and took none of the cookies goes with its data, and so does one that could not be filled.
        assert_eq!(settle(&mut preferences, &chrome(), NEW_PROFILE, "profile-a", imported(0, &["a.test"])), (done(0, &["a.test"], "Chrome"), true));
        assert!(settle(&mut preferences, &chrome(), NEW_PROFILE, "profile-a", Outcome::Blocked { reason: Blocked::SessionUnavailable }).1);
        assert_eq!(preferences, Preferences::default());
    }

    #[test]
    fn nothing_starts_past_the_limit_or_into_a_profile_that_is_gone() {
        let mut preferences = Preferences::default();
        for index in 0..PROFILES_MAX {
            preferences.add_profile("Work", format!("profile-{index}")).unwrap();
        }
        assert_eq!(aim(&preferences, &chrome(), NEW_PROFILE, "profile-new"), Err(Failure::ProfileLimitReached));
        assert_eq!(aim(&preferences, &chrome(), "profile-gone", "profile-new"), Err(Failure::TargetGone));
        // The last place taken while the cookies were on their way.
        assert_eq!(settle(&mut preferences, &chrome(), NEW_PROFILE, "profile-new", imported(2, &[])), (Step::Blocked(Failure::ProfileLimitReached), true));
        assert_eq!(settle(&mut preferences, &chrome(), "profile-gone", "profile-new", imported(2, &[])), (Step::Blocked(Failure::TargetGone), false));
    }

    #[test]
    fn what_stands_in_the_way_of_an_import_goes_back_to_its_step() {
        let mut after = |reason| settle(&mut Preferences::default(), &chrome(), NEW_PROFILE, "profile-a", Outcome::Blocked { reason });
        assert_eq!(after(Blocked::BrowserRunning), (Step::Quit, false));
        assert_eq!(after(Blocked::NeedsFullDiskAccess), (Step::FullDiskAccess { checked: true }, false));
        assert_eq!(after(Blocked::NeedsKeychainApproval), (Step::Blocked(Failure::Host(Blocked::NeedsKeychainApproval)), false));
    }
}
