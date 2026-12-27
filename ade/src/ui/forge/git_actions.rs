//! Git actions for a session's checkout: initialise, commit the chosen files, push, pull, a new branch, publish a local
//! repository and open a pull request. The host decides what needs a question first (a commit or push on the default
//! branch, a publish) and the bar here asks it; a running push can be cancelled (`forge-git-actions.tsx`).

use std::time::Duration;

use ade_host::forge::{self, ForgeGitAction, ForgeGitStatus, ForgeOutcome, ForgeScope, ForgeSettings, ForgeWriteKind, Provider};
use gpui_kit::base::ScrollbarAxis;
use gpui_kit::component::input::TextareaState;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Entity, Role, SharedString, Subscription, Task, Window, div, px};

use super::data;
use super::model::{Offer, git_offers, git_summary, is_web};
use super::parts::{Confirmed, area, beside, boxed, confirm_bar, input, labelled_check, pick, plain, sm, xs};
use crate::host;
use crate::i18n::tr;
use crate::look::look;
use crate::query::{self, Held};
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::input::{Input, InputState};
use crate::ui::kit::scroll_area::ScrollArea;
use crate::ui::kit::select::Choice;
use crate::ui::kit::textarea::Textarea;
use crate::ui::repeat::{self, Probe, Repeat};

/// Hosts that take a new repository from here, by whose choice is on and whose server is not turned off.
fn publish_hosts(settings: Option<&ForgeSettings>) -> Vec<Provider> {
    let known = [(Provider::Github, "github.com"), (Provider::Gitlab, "gitlab.com")];
    let offered = |provider: &Provider| settings.map_or(*provider == Provider::Github, |settings| settings.offered.contains(provider));
    let off = |server: &str| settings.is_some_and(|settings| settings.hosts.iter().any(|host| host.disabled && host.host.eq_ignore_ascii_case(server)));
    known.into_iter().filter(|(provider, server)| offered(provider) && !off(server)).map(|(provider, _)| provider).collect()
}

/// What follows a text the agent wrote.
#[derive(Clone, Copy, PartialEq)]
enum Next {
    Read,
    Send,
}

pub struct GitActions {
    session: String,
    /// Hiding the controls keeps auto-pull on its schedule.
    visible: bool,
    status: Held<ForgeGitStatus>,
    settings: Held<ForgeSettings>,
    state: Entity<Confirmed>,
    form: Option<Offer>,
    /// Every changed file is chosen until the user unticks one; a file that is gone leaves the choice.
    picked: Option<Vec<String>>,
    message: Entity<TextareaState>,
    branch: Entity<InputState>,
    title: Entity<InputState>,
    body: Entity<TextareaState>,
    name: Entity<InputState>,
    draft: bool,
    private: bool,
    provider: Option<Provider>,
    /// A text the agent writes; dropping it leaves the answer out.
    writing: Option<Task<()>>,
    url: String,
    pulls: Option<Repeat>,
    _looks: Task<()>,
    _seen: [Subscription; 8],
}

/// The offers that open a form.
const FORMS: [Offer; 6] = [Offer::Commit, Offer::CommitPush, Offer::CommitBranch, Offer::CreateBranch, Offer::Publish, Offer::CreatePr];

impl GitActions {
    pub fn new(session: String, window: &mut Window, cx: &mut Context<GitActions>) -> GitActions {
        let (status, settings, state) = (data::git_status(&session, cx), data::settings(cx), cx.new(|_| Confirmed::default()));
        let (message, a) = area(3, window, cx, Some(tr("Leave blank to generate a commit message", cx)));
        let (branch, b) = input(window, cx, None, |_, _, _| {});
        let (title, c) = input(window, cx, Some(tr("Leave blank to generate a title", cx)), |_, _, _| {});
        let (body, d) = area(6, window, cx, None);
        let (name, e) = input(window, cx, Some(tr("name or owner/name", cx)), |_, _, _| {});
        let seen = [
            a,
            b,
            c,
            d,
            e,
            query::watch(&status, cx),
            cx.observe(&settings, |this, _, cx| {
                this.follow_auto_pull(cx);
                cx.notify();
            }),
            cx.observe(&state, |_, _, cx| cx.notify()),
        ];
        // A push runs in the host: look often while it does, so Cancel goes away when it ends.
        let looks = cx.spawn(async move |this, cx| {
            let mut waited = 0;
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                waited += 1;
                let looked = this.update(cx, |this, cx| {
                    let hurry = this.state.read(cx).busy || this.status.data(cx).is_some_and(|status| status.pushing);
                    if hurry || waited >= 15 {
                        waited = 0;
                        this.status.update(cx, |status, cx| status.refetch(cx));
                    }
                });
                if looked.is_err() {
                    return;
                }
            }
        });
        let mut this = GitActions {
            session,
            visible: true,
            status,
            settings,
            state,
            form: None,
            picked: None,
            message,
            branch,
            title,
            body,
            name,
            draft: false,
            private: true,
            provider: None,
            writing: None,
            url: String::new(),
            pulls: None,
            _looks: looks,
            _seen: seen,
        };
        this.follow_auto_pull(cx);
        this
    }

    pub fn set_visible(&mut self, visible: bool, cx: &mut Context<GitActions>) {
        if self.visible != visible {
            (self.visible, self.writing) = (visible, None);
            cx.notify();
        }
    }

    /// Auto pull, when the settings turn it on: once as the row appears, fast-forward only, and only a clean checkout;
    /// then on the background activity profile's interval while nothing else works on the checkout. The host decides for
    /// this checkout: the device's choice, or its project's own.
    fn follow_auto_pull(&mut self, cx: &mut Context<GitActions>) {
        let on = self.settings.data(cx).is_some_and(|settings| settings.auto_pull || settings.auto_pull_projects.values().any(|on| *on));
        if !on {
            self.pulls = None;
        } else if self.pulls.is_none() {
            self.auto_pull(cx).detach();
            let free = |this: &GitActions, cx: &App| {
                let state = this.state.read(cx);
                !state.busy && state.ask.is_none() && this.form.is_none() && this.writing.is_none() && !this.status.data(cx).is_some_and(|status| status.pushing)
            };
            self.pulls = Some(repeat::on_profile(Probe::GitFetch, Duration::ZERO, cx, free, |this, cx| this.auto_pull(cx)));
        }
    }

    fn auto_pull(&mut self, cx: &mut Context<GitActions>) -> Task<bool> {
        let (scope, key) = (ForgeScope::Session(self.session.clone()), data::git_key(&self.session));
        let pulled = host::call(move |app| async move { forge::forge_git(app.clone(), app.state(), scope, ForgeGitAction::AutoPull, None).await }, cx);
        cx.spawn(async move |_, cx| {
            let worked = pulled.await.is_ok();
            if worked {
                cx.update(|cx| query::invalidate(&key, cx));
            }
            worked
        })
    }

    fn chosen(&self, cx: &App) -> Vec<String> {
        let paths: Vec<String> = self.status.data(cx).map(|status| status.files.iter().map(|file| file.path.clone()).collect()).unwrap_or_default();
        match &self.picked {
            None => paths,
            Some(picked) => picked.iter().filter(|path| paths.contains(path)).cloned().collect(),
        }
    }

    fn run(&mut self, action: ForgeGitAction, after: fn(&mut GitActions, &mut Window, &mut Context<GitActions>), window: &mut Window, cx: &mut Context<GitActions>) {
        let scope = ForgeScope::Session(self.session.clone());
        let call = move |token: Option<String>, cx: &mut App| {
            let (scope, action) = (scope.clone(), action.clone());
            host::call(move |app| async move { forge::forge_git(app.clone(), app.state(), scope, action, token).await }, cx)
        };
        let this = cx.weak_entity();
        let done = move |outcome: &ForgeOutcome, window: &mut Window, cx: &mut App| {
            let _ = this.update(cx, |this, cx| {
                this.url = if is_web(&outcome.url) { outcome.url.clone() } else { String::new() };
                after(this, window, cx);
                for key in [data::git_key(&this.session), data::lists_key(&this.session), format!("review-checkouts/{}", this.session), format!("review-snapshot/{}", this.session)] {
                    query::invalidate(&key, cx);
                }
                cx.notify();
            });
        };
        self.state.update(cx, |state, cx| state.run(call, done, window, cx));
    }

    /// The forms go, and what was typed for the commit with them.
    fn done(&mut self, window: &mut Window, cx: &mut Context<GitActions>) {
        (self.form, self.picked) = (None, None);
        self.message.update(cx, |field, cx| field.set_value("", window, cx));
        self.branch.update(cx, |field, cx| field.set_value("", window, cx));
    }

    fn choose(&mut self, offer: Offer, window: &mut Window, cx: &mut Context<GitActions>) {
        (self.writing, self.url) = (None, String::new());
        match offer {
            Offer::Cancel => {
                let (scope, key) = (ForgeScope::Session(self.session.clone()), data::git_key(&self.session));
                let stopped = host::blocking(move |app| forge::forge_git_cancel(app.state(), scope), cx);
                cx.spawn(async move |_, cx| {
                    let _ = stopped.await;
                    cx.update(|cx| query::invalidate(&key, cx));
                })
                .detach();
            }
            Offer::Init => self.run(ForgeGitAction::Init, |_, _, _| {}, window, cx),
            Offer::Push => self.run(ForgeGitAction::Push, |_, _, _| {}, window, cx),
            Offer::Pull => self.run(ForgeGitAction::Pull, |_, _, _| {}, window, cx),
            form => self.form = if self.form == Some(form) { None } else { Some(form) },
        }
        cx.notify();
    }

    fn write(&mut self, kind: ForgeWriteKind, next: Next, window: &mut Window, cx: &mut Context<GitActions>) {
        let commits = matches!(kind, ForgeWriteKind::Commit);
        let (session, paths) = (self.session.clone(), if commits { self.chosen(cx) } else { Vec::new() });
        let written = host::call(move |app| async move { forge::forge_write(app.state(), session, kind, paths).await }, cx);
        self.writing = Some(cx.spawn_in(window, async move |this, cx| {
            let written = written.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.writing = None;
                match written {
                    Err(error) => this.state.update(cx, |state, cx| state.fail(error, cx)),
                    Ok(draft) if commits => {
                        let text = [draft.title, draft.body].into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join("\n\n");
                        this.message.update(cx, |field, cx| field.set_value(text, window, cx));
                        if next == Next::Send {
                            this.commit(false, window, cx);
                        }
                    }
                    Ok(draft) => {
                        // A description that was typed before a title was asked for is kept.
                        let keeps = !this.body.read(cx).value().trim().is_empty() && this.title.read(cx).value().trim().is_empty();
                        this.title.update(cx, |field, cx| field.set_value(draft.title, window, cx));
                        if !keeps {
                            this.body.update(cx, |field, cx| field.set_value(draft.body, window, cx));
                        }
                        if next == Next::Send {
                            this.create_pull(false, window, cx);
                        }
                    }
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn commit(&mut self, writes: bool, window: &mut Window, cx: &mut Context<GitActions>) {
        let message = self.message.read(cx).value().trim().to_string();
        if message.is_empty() {
            if writes {
                self.write(ForgeWriteKind::Commit, Next::Send, window, cx);
            }
            return;
        }
        let branch = if self.form == Some(Offer::CommitBranch) { self.branch.read(cx).value().to_string() } else { String::new() };
        let action = ForgeGitAction::Commit { message, paths: self.chosen(cx), push: self.form == Some(Offer::CommitPush), branch };
        self.run(action, Self::done, window, cx);
    }

    fn create_pull(&mut self, writes: bool, window: &mut Window, cx: &mut Context<GitActions>) {
        let title = self.title.read(cx).value().trim().to_string();
        if title.is_empty() {
            if writes {
                self.write(ForgeWriteKind::PullRequest, Next::Send, window, cx);
            }
            return;
        }
        let action = ForgeGitAction::CreatePr { title, body: self.body.read(cx).value().to_string(), draft: self.draft, base: String::new() };
        let clear = |this: &mut GitActions, window: &mut Window, cx: &mut Context<GitActions>| {
            this.form = None;
            this.title.update(cx, |field, cx| field.set_value("", window, cx));
            this.body.update(cx, |field, cx| field.set_value("", window, cx));
        };
        self.run(action, clear, window, cx);
    }

    fn close(&self, cx: &mut Context<GitActions>) -> Button {
        let state = self.state.read(cx);
        let off = state.busy || state.ask.is_some();
        Button::new("close").variant(Variant::Ghost).label(tr("Close", cx)).disabled(off).on_click(cx.listener(|this, _, _, cx| {
            (this.form, this.writing) = (None, None);
            cx.notify();
        }))
    }

    /// A tick box that changes this view.
    fn tick(
        &self,
        id: impl Into<gpui_kit::ElementId>,
        name: &str,
        on: bool,
        off: bool,
        label: impl IntoElement,
        change: impl Fn(&mut GitActions, bool, &mut Context<GitActions>) + Clone + 'static,
        window: &mut Window,
        cx: &mut Context<GitActions>,
    ) -> gpui_kit::Stateful<gpui_kit::Div> {
        let this = cx.weak_entity();
        let change = move |on: bool, _: &mut Window, cx: &mut App| {
            let _ = this.update(cx, |this, cx| {
                change(this, on, cx);
                cx.notify();
            });
        };
        labelled_check(id, name.to_string(), on, off, label, change, window, cx)
    }

    fn commit_form(&self, form: Offer, now: &ForgeGitStatus, locked: bool, window: &mut Window, cx: &mut Context<GitActions>) -> AnyElement {
        let chosen = self.chosen(cx);
        let secondary = look(cx).text_secondary;
        let mut files = Vec::new();
        for file in &now.files {
            let path = file.path.clone();
            let change = move |this: &mut GitActions, on: bool, cx: &mut Context<GitActions>| {
                let mut chosen = this.chosen(cx);
                chosen.retain(|each| *each != path);
                if on {
                    chosen.push(path.clone());
                }
                this.picked = Some(chosen);
            };
            let label = div()
                .flex()
                .min_w_0()
                .items_center()
                .gap(px(8.))
                .child(xs(div()).w(px(24.)).flex_none().text_color(secondary).child(file.status.clone()))
                .child(div().min_w_0().truncate().child(file.path.clone()));
            files.push(self.tick(SharedString::from(file.path.clone()), &file.path, chosen.contains(&file.path), locked, label, change, window, cx).gap(px(8.)));
        }
        let branched = form == Offer::CommitBranch;
        let nameless = branched && self.branch.read(cx).value().trim().is_empty();
        let word = if self.writing.is_some() { "Writing..." } else { "Write message" };
        boxed(cx)
            .id("commit")
            .role(Role::Group)
            .aria_label(tr("Commit", cx))
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(ScrollArea::plain("files", ScrollbarAxis::Vertical).name(tr("Files to commit", cx)).max_h(px(160.)).child(div().flex().flex_col().children(files)))
            .when(branched, |form| form.child(Input::new(&self.branch, tr("New branch", cx)).labelled().disabled(locked)))
            .child(Textarea::new(&self.message, tr("Commit message", cx)).labelled().disabled(locked))
            .child(
                div()
                    .flex()
                    .gap(px(8.))
                    .child(
                        Button::new("send")
                            .variant(Variant::Secondary)
                            .label(tr(form.label(), cx))
                            .disabled(locked || chosen.is_empty() || nameless)
                            .on_click(cx.listener(|this, _, window, cx| this.commit(true, window, cx))),
                    )
                    .child(
                        Button::new("write")
                            .variant(Variant::Ghost)
                            .label(tr(word, cx))
                            .disabled(locked || chosen.is_empty())
                            .on_click(cx.listener(|this, _, window, cx| this.write(ForgeWriteKind::Commit, Next::Read, window, cx))),
                    )
                    .child(self.close(cx)),
            )
            .into_any_element()
    }

    fn branch_form(&self, locked: bool, cx: &mut Context<GitActions>) -> AnyElement {
        let name = self.branch.read(cx).value().to_string();
        let off = self.state.read(cx).busy || name.trim().is_empty();
        let create = cx.listener(move |this, _, window, cx| this.run(ForgeGitAction::CreateBranch { name: name.clone() }, Self::done, window, cx));
        div()
            .id("create-branch")
            .role(Role::Group)
            .aria_label(tr("Create branch", cx))
            .flex()
            .gap(px(8.))
            .child(beside(Input::new(&self.branch, tr("New branch", cx)).disabled(locked)))
            .child(Button::new("create").variant(Variant::Secondary).label(tr("Create branch", cx)).disabled(off).on_click(create))
            .into_any_element()
    }

    fn publish_form(&self, window: &mut Window, cx: &mut Context<GitActions>) -> AnyElement {
        let hosts = publish_hosts(self.settings.data(cx).map(|settings| &**settings));
        let provider = self.provider.filter(|provider| hosts.contains(provider)).or(hosts.first().copied());
        let name = self.name.read(cx).value().to_string();
        let off = self.state.read(cx).busy || provider.is_none() || name.trim().is_empty();
        let this = cx.weak_entity();
        let choices = hosts.iter().map(|provider| Choice::new(provider.label(), provider.label()));
        let known = hosts.clone();
        let host = pick("host", tr("Host", cx), provider.map_or("", |provider| provider.label()), choices, move |label, _, cx| {
            let _ = this.update(cx, |this, cx| {
                this.provider = known.iter().find(|provider| provider.label() == &**label).copied();
                cx.notify();
            });
        });
        let publish = cx.listener(move |this, _, window, cx| {
            if let Some(provider) = provider {
                this.run(ForgeGitAction::Publish { provider, name: name.clone(), private: this.private }, Self::done, window, cx);
            }
        });
        let private = self.tick("private", "Private", self.private, false, tr("Private", cx), |this, on, _| this.private = on, window, cx).gap(px(4.));
        div()
            .id("publish")
            .role(Role::Group)
            .aria_label(tr("Publish repository", cx))
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(8.))
            .child(host.text_size(px(14.)))
            .child(beside(Input::new(&self.name, tr("Repository name", cx))))
            .child(private)
            .child(Button::new("publish-now").variant(Variant::Secondary).label(tr("Publish", cx)).disabled(off).on_click(publish))
            .when(provider.is_none(), |form| {
                let line = tr("Enable GitHub or GitLab for publishing in Source control & issues.", cx);
                form.child(div().id("no-host").role(Role::Status).aria_label(line.clone()).child(line))
            })
            .into_any_element()
    }

    fn pull_form(&self, now: &ForgeGitStatus, locked: bool, window: &mut Window, cx: &mut Context<GitActions>) -> AnyElement {
        let word = match (&self.writing, now.template) {
            (Some(_), _) => "Writing...",
            (None, true) => "Write from template",
            (None, false) => "Write description",
        };
        let draft = self.tick("draft", "Draft", self.draft, locked, tr("Draft", cx), |this, on, _| this.draft = on, window, cx).gap(px(4.));
        boxed(cx)
            .id("create-pull")
            .role(Role::Group)
            .aria_label(tr("Create pull request", cx))
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(Input::new(&self.title, tr("Pull request title", cx)).labelled().disabled(locked))
            .child(Textarea::new(&self.body, tr("Pull request description", cx)).labelled().disabled(locked))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(8.))
                    .child(draft)
                    .child(
                        Button::new("create").variant(Variant::Secondary).label(tr("Create PR", cx)).disabled(locked).on_click(cx.listener(|this, _, window, cx| this.create_pull(true, window, cx))),
                    )
                    .child(
                        Button::new("write")
                            .variant(Variant::Ghost)
                            .label(tr(word, cx))
                            .disabled(locked)
                            .on_click(cx.listener(|this, _, window, cx| this.write(ForgeWriteKind::PullRequest, Next::Read, window, cx))),
                    )
                    .child(self.close(cx)),
            )
            .into_any_element()
    }
}

impl Render for GitActions {
    fn render(&mut self, window: &mut Window, cx: &mut Context<GitActions>) -> impl IntoElement {
        let Some(now) = self.status.data(cx).cloned().filter(|_| self.visible) else { return gpui_kit::Empty.into_any_element() };
        let offers = git_offers(&now, self.chosen(cx).len());
        let state = self.state.read(cx);
        let locked = state.busy || state.ask.is_some() || self.writing.is_some();
        let look = look(cx).tokens.clone();
        let mut row = div().flex().flex_wrap().items_center().gap(px(8.));
        for offer in &offers.actions {
            let offer = *offer;
            let variant = if offer == offers.primary { Variant::Secondary } else { Variant::Ghost };
            let choose = cx.listener(move |this, _, window, cx| this.choose(offer, window, cx));
            let button = Button::new(offer.label()).variant(variant).size_of(Size::Sm).label(tr(offer.label(), cx)).disabled(locked && offer != Offer::Cancel).on_click(choose);
            row = row.child(if FORMS.contains(&offer) { button.expanded(self.form == Some(offer)) } else { button });
        }
        let summary = SharedString::from(git_summary(&now));
        let row = row.child(xs(div()).id("checkout").role(Role::Status).aria_label(format!("Checkout: {summary}")).min_w_0().flex_1().truncate().text_color(look.text_secondary).child(summary));
        let warning = if offers.blocked.is_empty() { now.warning.clone() } else { offers.blocked.to_string() };
        let form = self.form.map(|form| match form {
            Offer::CreateBranch => self.branch_form(locked, cx),
            Offer::Publish => self.publish_form(window, cx),
            Offer::CreatePr => self.pull_form(&now, locked, window, cx),
            form => self.commit_form(form, &now, locked, window, cx),
        });
        let link = (!self.url.is_empty()).then(|| {
            let (session, url) = (self.session.clone(), self.url.clone());
            div().flex().child(xs(plain("url", url.clone(), move |_, window, cx| data::open_link(&session, &url, window, cx), window, cx)).underline().child(self.url.clone()))
        });
        let bar = confirm_bar("git", &self.state, cx);
        sm(div())
            .id("git-actions")
            .role(Role::Region)
            .aria_label(tr("Git actions", cx))
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(row)
            .when(!warning.is_empty(), |actions| actions.child(xs(div()).text_color(look.warning).child(warning)))
            .children(form)
            .children(bar)
            .children(link)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use ade_host::forge::ForgeHostSetting;

    use super::*;

    #[test]
    fn publishing_goes_only_to_a_host_that_is_offered_and_not_turned_off() {
        assert_eq!(publish_hosts(None), [Provider::Github]);
        let mut settings = ForgeSettings { offered: vec![Provider::Forgejo, Provider::Gitlab, Provider::Github], ..ForgeSettings::default() };
        assert_eq!(publish_hosts(Some(&settings)), [Provider::Github, Provider::Gitlab]);
        settings.hosts.push(ForgeHostSetting { host: "GitHub.com".into(), disabled: true, ..ForgeHostSetting::default() });
        assert_eq!(publish_hosts(Some(&settings)), [Provider::Gitlab]);
        settings.offered = vec![Provider::Forgejo];
        assert!(publish_hosts(Some(&settings)).is_empty());
    }
}
