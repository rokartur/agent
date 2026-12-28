//! Settings → Source control & issues (`forge-settings.tsx`, `settings-github-app.tsx`): which hosts Agent uses and
//! with which sign-in, how commits and pull requests are written, merging, and the Linear and Jira accounts. A token is
//! never typed here: a field takes a `keychain:<service>` or `op://vault/item/field` reference, and the host refuses
//! anything else.

use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;
use std::time::Duration;

use ade_host::forge::{self, ForgeHostSetting, ForgeHostStatus, ForgeHostsView, ForgeJira, ForgeLinear, ForgeSettings, Provider, WritingStyle};
use ade_host::shell::AppHandle;
use ade_host::sidebar::views;
use gpui_kit::component::input::{InputEvent, TextareaState};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, ClickEvent, Context, Div, Entity, Focusable as _, FontWeight, Role, SharedString, Stateful, Subscription, Task, Window, div, px};
use serde_json::{Value, json};

use super::data;
use super::model::is_web;
use super::parts::{alert, beside, boxed, pick, plain, sm, xs};
use crate::host;
use crate::i18n::tr;
use crate::look::{look, mono_family, text};
use crate::query::{self, Held};
use crate::ui::data as shared;
use crate::ui::environments::parts::paragraph;
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::input::{Input, InputState};
use crate::ui::kit::native_check::NativeCheck;
use crate::ui::kit::select::{Choice, Select};
use crate::ui::kit::textarea::Textarea;
use crate::ui::kit::toast_stack::{self, Toast};
use crate::ui::settings::policy::ending;

const REFERENCE: &str = "keychain:<service> or op://vault/item/field";
const APP: &str = "forge-github-app";

/// The hosts there are, with the name and the server each has here.
const KNOWN: [(Provider, &str, &str); 8] = [
    (Provider::Github, "GitHub", "github.com"),
    (Provider::Gitlab, "GitLab", "gitlab.com"),
    (Provider::Forgejo, "Forgejo", "codeberg.org"),
    (Provider::Bitbucket, "Bitbucket", "bitbucket.org"),
    (Provider::AzureDevops, "Azure DevOps", "dev.azure.com"),
    (Provider::Gitcafe, "GitCafe", "git.cafe"),
    (Provider::CursorOrigin, "Cursor Origin", "origin.cursor.com"),
    (Provider::TanstackSource, "TanStack Source", "tanstack.dev"),
];

/// What a host's row says about its sign-in.
fn host_summary(host: &ForgeHostStatus) -> String {
    let tool = match (host.cli.is_empty(), host.installed) {
        (true, _) => String::new(),
        (false, false) => format!("{} is not installed", host.cli),
        (false, true) if host.version.is_empty() => host.cli.clone(),
        (false, true) => host.version.clone(),
    };
    let auth = match host.auth.as_str() {
        "saved" => "saved token".into(),
        "env" => "token from the environment".into(),
        "cli" => {
            let logins = host.accounts.iter().filter(|account| account.error.is_empty());
            logins.map(|account| format!("{}{}", account.login, if account.active { " (active)" } else { "" })).collect::<Vec<_>>().join(", ")
        }
        _ => "not signed in".into(),
    };
    [tool, auth].into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" · ")
}

/// The setting of `host`, made with its provider when there is none yet.
fn host_setting(settings: &ForgeSettings, host: &str, provider: Provider) -> ForgeHostSetting {
    let kept = settings.hosts.iter().find(|each| each.host.to_lowercase() == host.to_lowercase()).cloned();
    kept.unwrap_or_else(|| ForgeHostSetting { host: host.into(), provider, ..ForgeHostSetting::default() })
}

/// Puts `next` in the place of the host's setting; one that says nothing any more is dropped.
fn put_host(settings: &mut ForgeSettings, next: ForgeHostSetting, known: bool) {
    settings.hosts.retain(|each| each.host.to_lowercase() != next.host.to_lowercase());
    let empty = !next.disabled && [&next.account, &next.token, &next.email, &next.api_token].iter().all(|field| field.is_empty());
    if !(known && empty) {
        settings.hosts.push(next);
    }
}

/// A map edited as `key = value` lines.
fn map_lines(map: &BTreeMap<String, String>) -> String {
    map.iter().map(|(key, value)| format!("{key} = {value}")).collect::<Vec<_>>().join("\n")
}

fn lines_map(text: &str) -> BTreeMap<String, String> {
    let pairs = text.split('\n').filter_map(|line| line.split_once('=')).map(|(key, value)| (key.trim().to_lowercase(), value.trim().to_string()));
    pairs.filter(|(key, value)| !key.is_empty() && !value.is_empty()).collect()
}

/// Names between commas or spaces.
fn list(text: &str) -> Vec<String> {
    text.split(|each: char| each == ',' || each.is_whitespace()).filter(|each| !each.is_empty()).map(str::to_string).collect()
}

/// The coding agent and the model of `codex:gpt-5`.
fn reviewer(model: &str) -> (&str, &str) {
    let model = if model.is_empty() { "codex" } else { model };
    model.split_once(':').unwrap_or((model, ""))
}

/// Whether the thread details show the Git actions: the choice on the card, else the older setting here.
fn git_actions_shown(prefs: &Value, settings: &ForgeSettings) -> bool {
    prefs["threadDetailsItems"]["gitActions"].as_bool().unwrap_or(settings.git_actions_shown)
}

type Apply = Rc<dyn Fn(&mut ForgeSettings, &str)>;
type Show = Rc<dyn Fn(&ForgeSettings) -> String>;

enum Text {
    Line(Entity<InputState>),
    Lines(Entity<TextareaState>),
}

impl Text {
    fn value(&self, cx: &App) -> String {
        match self {
            Text::Line(state) => state.read(cx).value().to_string(),
            Text::Lines(state) => state.read(cx).value().to_string(),
        }
    }

    fn set(&self, value: String, window: &mut Window, cx: &mut App) {
        match self {
            Text::Line(state) => state.update(cx, |state, cx| state.set_value(value, window, cx)),
            Text::Lines(state) => state.update(cx, |state, cx| state.set_value(value, window, cx)),
        }
    }
}

/// A text of the page and the setting it stands for.
struct Field {
    text: Text,
    /// The text of the setting, when the field last showed it or wrote it.
    seen: String,
    show: Show,
    apply: Apply,
    _heard: [Subscription; 2],
}

/// What the page draws of others: the choice of the model that writes for source control, and the switch of a field
/// between the keychain and 1Password.
#[derive(Clone, Default)]
pub struct Extras {
    pub generator: Option<Rc<dyn Fn(&mut Window, &mut App) -> Option<AnyElement>>>,
    #[allow(clippy::type_complexity)]
    pub secret: Option<Rc<dyn Fn(&Entity<InputState>, &mut Window, &mut App) -> Option<AnyElement>>>,
}

pub struct SourceControl {
    /// The project whose own settings the page edits too.
    project: String,
    extras: Extras,
    saved: Held<ForgeSettings>,
    hosts: Held<ForgeHostsView>,
    views: Held<views::ViewsState>,
    draft: Option<ForgeSettings>,
    fields: BTreeMap<String, Field>,
    /// The fields the last drawing had; the others go.
    drawn: BTreeSet<String>,
    new_host: Entity<InputState>,
    new_provider: Provider,
    error: SharedString,
    saved_note: bool,
    scanning: Option<Task<()>>,
    scan_error: SharedString,
    saving: Option<Task<()>>,
    app: Entity<AppLogin>,
    _seen: Vec<Subscription>,
}

impl SourceControl {
    pub fn new(project: Option<String>, extras: Extras, window: &mut Window, cx: &mut Context<SourceControl>) -> SourceControl {
        let (saved, views) = (data::settings(cx), shared::views(cx));
        let hosts = query::query(data::HOSTS, |app: AppHandle| forge::forge_hosts(app.state(), false), cx);
        let new_host = cx.new(|cx| InputState::new(window, cx).placeholder("github.example.com"));
        let typed = cx.subscribe(&new_host, |_, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        });
        let seen = vec![query::watch(&saved, cx), query::watch(&hosts, cx), query::watch(&views, cx), typed];
        SourceControl {
            project: project.unwrap_or_default(),
            extras,
            saved,
            hosts,
            views,
            draft: None,
            fields: BTreeMap::new(),
            drawn: BTreeSet::new(),
            new_host,
            new_provider: Provider::Github,
            error: SharedString::default(),
            saved_note: false,
            scanning: None,
            scan_error: SharedString::default(),
            saving: None,
            app: cx.new(AppLogin::new),
            _seen: seen,
        }
    }

    /// Writes the draft. The host keeps what was saved before when it refuses; the draft stays, to be put right.
    fn save(&mut self, cx: &mut Context<SourceControl>) {
        let Some(draft) = self.draft.clone() else { return };
        // One write after another, so that the last one asked for is the one that stays.
        let before = self.saving.take();
        self.saving = Some(cx.spawn(async move |this, cx| {
            if let Some(before) = before {
                before.await;
            }
            let Ok(saving) = this.update(cx, |_, cx| data::save_settings(draft, cx)) else { return };
            let kept = saving.await;
            let _ = this.update(cx, |this, cx| {
                this.saved_note = kept.is_ok();
                this.error = kept.err().unwrap_or_default().into();
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// Changes the draft and writes it.
    fn change(&mut self, change: impl FnOnce(&mut ForgeSettings), cx: &mut Context<SourceControl>) {
        if let Some(draft) = &mut self.draft {
            change(draft);
            self.save(cx);
        }
    }

    fn rescan(&mut self, cx: &mut Context<SourceControl>) {
        let scan = host::call(|app| async move { forge::forge_hosts(app.state(), true).await }, cx);
        self.scan_error = SharedString::default();
        self.scanning = Some(cx.spawn(async move |this, cx| {
            let found = scan.await;
            let _ = this.update(cx, |this, cx| {
                this.scanning = None;
                match found {
                    Ok(found) => query::set(data::HOSTS, found, cx),
                    Err(error) => this.scan_error = error.into(),
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn toggle_git_actions(&mut self, on: bool, window: &mut Window, cx: &mut Context<SourceControl>) {
        let mut items = self.views.data(cx).and_then(|views| views.prefs["threadDetailsItems"].as_object().cloned()).unwrap_or_default();
        items.insert("gitActions".into(), json!(on));
        let saving = host::blocking(move |app| views::sidebar_views_set_pref(app.state(), "threadDetailsItems".into(), Value::Object(items)), cx);
        cx.spawn_in(window, async move |_, cx| {
            let saved = saving.await;
            let _ = cx.update(|window, cx| {
                query::invalidate(shared::VIEWS, cx);
                if let Err(error) = saved {
                    toast_stack::show(Toast::warning(tr("Could not save thread details", cx)).description(error), window, cx);
                }
            });
        })
        .detach();
    }

    /// The text of a setting, kept while its field is on the page. It follows the setting while it is not being typed
    /// in, and writes it on the way out; one that is `live` also changes the draft as it is typed.
    #[allow(clippy::too_many_arguments)]
    fn text(&mut self, key: String, placeholder: &'static str, rows: usize, live: bool, show: Show, apply: Apply, window: &mut Window, cx: &mut Context<SourceControl>) -> &Text {
        let wanted = self.draft.as_ref().map(|draft| show(draft)).unwrap_or_default();
        self.drawn.insert(key.clone());
        if !self.fields.contains_key(&key) {
            let heard = {
                let key = key.clone();
                move |this: &mut SourceControl, event: &InputEvent, cx: &mut Context<SourceControl>| match event {
                    InputEvent::Change if live => {
                        this.take(&key, cx);
                        cx.notify();
                    }
                    InputEvent::Blur => {
                        this.take(&key, cx);
                        this.save(cx);
                    }
                    _ => {}
                }
            };
            // The switch to 1Password writes the field itself: an emptied one is saved at once, as nothing leaves it.
            let changed = {
                let key = key.clone();
                move |this: &mut SourceControl, focused: bool, cx: &mut Context<SourceControl>| {
                    let Some(field) = this.fields.get(&key).filter(|_| live && !focused) else { return };
                    let (text, seen) = (field.text.value(cx), field.seen.clone());
                    if text.trim() != seen {
                        this.take(&key, cx);
                        if text.is_empty() { this.save(cx) } else { cx.notify() }
                    }
                }
            };
            let (text, subscriptions) = if rows == 0 {
                let state = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder).default_value(wanted.clone()));
                let subscriptions = [
                    cx.subscribe(&state, move |this, _, event, cx| heard(this, event, cx)),
                    cx.observe_in(&state, window, move |this, state, window, cx| changed(this, state.focus_handle(cx).is_focused(window), cx)),
                ];
                (Text::Line(state), subscriptions)
            } else {
                let state = cx.new(|cx| TextareaState::new(window, cx).rows(rows).placeholder(placeholder).default_value(wanted.clone()));
                let subscriptions = [cx.subscribe(&state, move |this, _, event, cx| heard(this, event, cx)), Subscription::new(|| {})];
                (Text::Lines(state), subscriptions)
            };
            self.fields.insert(key.clone(), Field { text, seen: wanted.clone(), show, apply, _heard: subscriptions });
        } else if let Some(field) = self.fields.get_mut(&key) {
            (field.show, field.apply) = (show, apply);
            if field.seen != wanted {
                field.seen = wanted.clone();
                if field.text.value(cx).trim() != wanted {
                    field.text.set(wanted, window, cx);
                }
            }
        }
        &self.fields[&key].text
    }

    /// Writes a field's text to the draft.
    fn take(&mut self, key: &str, cx: &mut Context<SourceControl>) {
        let (Some(field), Some(draft)) = (self.fields.get_mut(key), &mut self.draft) else { return };
        (field.apply)(draft, &field.text.value(cx));
        field.seen = (field.show)(draft);
    }

    /// A field of one line with its label over it.
    #[allow(clippy::too_many_arguments)]
    fn line(
        &mut self,
        key: impl Into<String>,
        label: impl Into<SharedString>,
        placeholder: &'static str,
        live: bool,
        show: impl Fn(&ForgeSettings) -> String + 'static,
        apply: impl Fn(&mut ForgeSettings, &str) + 'static,
        window: &mut Window,
        cx: &mut Context<SourceControl>,
    ) -> (Entity<InputState>, Input) {
        let Text::Line(state) = self.text(key.into(), placeholder, 0, live, Rc::new(show), Rc::new(apply), window, cx) else { unreachable!("a field keeps its kind") };
        let state = state.clone();
        (state.clone(), Input::new(&state, label.into()).labelled())
    }

    #[allow(clippy::too_many_arguments)]
    fn lines(
        &mut self,
        key: &str,
        label: &'static str,
        placeholder: &'static str,
        rows: usize,
        live: bool,
        show: impl Fn(&ForgeSettings) -> String + 'static,
        apply: impl Fn(&mut ForgeSettings, &str) + 'static,
        window: &mut Window,
        cx: &mut Context<SourceControl>,
    ) -> Textarea {
        let Text::Lines(state) = self.text(key.into(), placeholder, rows, live, Rc::new(show), Rc::new(apply), window, cx) else { unreachable!("a field keeps its kind") };
        Textarea::new(state, label).labelled()
    }

    fn secret(&self, state: &Entity<InputState>, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
        self.extras.secret.clone().and_then(|secret| secret(state, window, cx))
    }

    /// A box with its text, whose change is written at once.
    fn check(
        &self,
        id: impl Into<SharedString>,
        label: &'static str,
        on: bool,
        change: impl Fn(&mut SourceControl, bool, &mut Window, &mut Context<SourceControl>) + 'static,
        cx: &mut Context<SourceControl>,
    ) -> AnyElement {
        let page = cx.weak_entity();
        let change = Rc::new(change);
        let pressed = move |on: bool, window: &mut Window, cx: &mut App| {
            let _ = page.update(cx, |page, cx| change(page, on, window, cx));
        };
        sm(NativeCheck::new(id.into(), label, on, pressed)).label(label).into_any_element()
    }

    /// A choice whose change is written at once.
    fn choose(
        &self,
        id: impl Into<SharedString>,
        label: impl Into<SharedString>,
        value: String,
        choices: Vec<Choice>,
        change: impl Fn(&mut ForgeSettings, String) + 'static,
        cx: &mut Context<SourceControl>,
    ) -> Select {
        let page = cx.weak_entity();
        let changed = move |value: &SharedString, _: &mut Window, cx: &mut App| {
            let _ = page.update(cx, |page, cx| page.change(|draft| change(draft, value.to_string()), cx));
        };
        pick(id.into(), label, value, choices, changed)
    }

    fn link(&self, id: impl Into<SharedString>, label: &'static str, url: &str, window: &mut Window, cx: &mut Context<SourceControl>) -> AnyElement {
        let url = url.to_string();
        // A web link needs no session: the host hands it to the system's browser.
        plain(id.into(), label, move |_, window, cx| data::open_link("", &url, window, cx), window, cx).underline().child(label).into_any_element()
    }

    fn host_row(&mut self, host: &str, provider: Provider, window: &mut Window, cx: &mut Context<SourceControl>) -> Stateful<Div> {
        let Some(draft) = self.draft.clone() else { return div().id("none") };
        let status = self.hosts.data(cx).and_then(|view| view.hosts.iter().find(|each| each.provider == provider).cloned());
        let setting = host_setting(&draft, host, provider);
        let known = KNOWN.iter().any(|(_, _, server)| *server == host);
        let id = |part: &str| format!("host-{host}-{part}");
        let name = KNOWN.iter().find(|(id, ..)| *id == provider).map(|(_, name, _)| *name).unwrap_or_default();
        let look = look(cx).tokens.clone();
        let edit = {
            let host = host.to_string();
            move |settings: &mut ForgeSettings, change: &dyn Fn(&mut ForgeHostSetting)| {
                let mut setting = host_setting(settings, &host, provider);
                change(&mut setting);
                put_host(settings, setting, known);
            }
        };
        let summary = status.as_ref().map(host_summary).unwrap_or_default();
        let used = edit.clone();
        let mut head = sm(div())
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(8.))
            .child(div().font_weight(FontWeight::MEDIUM).child(name))
            .child(div().text_color(look.text_secondary).child(host.to_string()))
            .child(xs(div()).min_w_0().flex_1().truncate().text_color(look.text_secondary).child(summary))
            .child(self.check(id("use"), "Use", !setting.disabled, move |page, on, _, cx| page.change(|draft| used(draft, &|setting| setting.disabled = !on), cx), cx));
        if known {
            let label = if matches!(provider, Provider::Github | Provider::Gitlab) { "Offer in Clone and Publish" } else { "Offer in Clone" };
            let offer = move |page: &mut SourceControl, on: bool, _: &mut Window, cx: &mut Context<SourceControl>| {
                page.change(
                    |draft| {
                        draft.offered.retain(|each| *each != provider);
                        if on {
                            draft.offered.push(provider);
                        }
                    },
                    cx,
                )
            };
            head = head.child(self.check(id("offer"), label, draft.offered.contains(&provider), offer, cx));
        } else {
            let gone = host.to_string();
            let remove = cx.listener(move |page, _: &ClickEvent, _, cx| page.change(|draft| draft.hosts.retain(|each| each.host != gone), cx));
            head = head.child(Button::new(SharedString::from(id("remove"))).variant(Variant::Ghost).size_of(Size::Sm).label("Remove").on_click(remove));
        }

        let reference = |of: fn(&mut ForgeHostSetting) -> &mut String| {
            let (host, edit) = (host.to_string(), edit.clone());
            let show = move |settings: &ForgeSettings| of(&mut host_setting(settings, &host, provider)).clone();
            let apply = move |settings: &mut ForgeSettings, text: &str| edit(settings, &|setting| *of(setting) = text.trim().to_string());
            (show, apply)
        };
        let mut fields = div().flex().flex_wrap().gap(px(8.));
        let mut logins: Vec<_> = status.iter().flat_map(|status| status.accounts.iter()).filter(|account| account.host.to_lowercase() == host.to_lowercase()).cloned().collect();
        if provider == Provider::Github {
            let mut names: Vec<String> = Vec::new();
            for login in logins.iter().map(|account| account.login.clone()).chain([setting.account.clone()]) {
                if !login.is_empty() && !names.contains(&login) {
                    names.push(login);
                }
            }
            let choices = [Choice::new("", "The CLI's active account")].into_iter().chain(names.into_iter().map(|name| Choice::new(name.clone(), name))).collect();
            let edit = edit.clone();
            fields = fields.child(div().flex().items_center().child(self.choose(
                id("account"),
                format!("Account on {host}"),
                setting.account.clone(),
                choices,
                move |draft, account| edit(draft, &|setting| setting.account = account.clone()),
                cx,
            )));
        }
        let label = if provider == Provider::Bitbucket { "Bitbucket access token reference".to_string() } else { format!("Token reference for {host}") };
        let (show, apply) = reference(|setting| &mut setting.token);
        let (state, input) = self.line(id("token"), label, REFERENCE, true, show, apply, window, cx);
        fields = fields.child(div().flex_none().w(px(256.)).child(input)).children(self.secret(&state, window, cx));
        if provider == Provider::Bitbucket {
            let (show, apply) = reference(|setting| &mut setting.email);
            let (_, email) = self.line(id("email"), "Atlassian email", "", true, show, apply, window, cx);
            let (show, apply) = reference(|setting| &mut setting.api_token);
            let (state, token) = self.line(id("api-token"), "Atlassian API token reference", REFERENCE, true, show, apply, window, cx);
            fields = fields.child(beside(email)).child(beside(token)).children(self.secret(&state, window, cx));
            if let Some(status) = status.as_ref().filter(|status| is_web(&status.link)) {
                fields = fields.child(text(div(), 400, 16., 24.).child(self.link(id("create-token"), "Create an API token with the required scopes", &status.link, window, cx)));
            }
        }

        let mut row = boxed(cx).id(SharedString::from(id("row"))).role(Role::ListItem).aria_label(host.to_string()).flex().flex_col().gap(px(4.)).child(head);
        if host == "github.com" && provider == Provider::Github && !setting.disabled {
            row = row.child(self.app.clone());
        }
        if let Some(status) = &status {
            if !status.hint.is_empty() {
                let hint = if provider != Provider::Bitbucket && is_web(&status.link) {
                    ending(id("hint"), &status.hint, "Open the page", status.link.clone(), look.warning)
                } else {
                    paragraph(status.hint.clone()).into_any_element()
                };
                row = row.child(xs(div()).text_color(look.warning).child(hint));
            }
            if status.can.is_empty() {
                row = row.child(xs(div()).text_color(look.text_secondary).child(paragraph("Agent recognises this host's remotes; listing and acting on its pull requests is not available yet.")));
            }
        }
        logins.retain(|account| !account.error.is_empty());
        row.children(logins.into_iter().map(|account| xs(div()).text_color(look.warning).child(paragraph(format!("{}: {}", account.login, account.error))))).child(fields)
    }

    fn hosts(&mut self, window: &mut Window, cx: &mut Context<SourceControl>) -> Vec<AnyElement> {
        let secondary = look(cx).text_secondary;
        let scanning = self.scanning.is_some() || self.hosts.read(cx).loading;
        let git = self.hosts.data(cx).map(|view| if view.git.is_empty() { "Git is not installed".to_string() } else { view.git.clone() }).unwrap_or_default();
        let head = div().flex().items_center().gap(px(8.)).child(heading("Hosts").flex_1()).child(xs(div()).text_color(secondary).child(git)).child(
            Button::new("rescan")
                .variant(Variant::Ghost)
                .size_of(Size::Sm)
                .label(if scanning { "Scanning..." } else { "Rescan" })
                .disabled(scanning)
                .on_click(cx.listener(|page, _, _, cx| page.rescan(cx))),
        );
        let error = if self.scan_error.is_empty() { self.hosts.error(cx).cloned() } else { Some(self.scan_error.clone()) };
        let extra: Vec<(String, Provider)> = self
            .draft
            .iter()
            .flat_map(|draft| &draft.hosts)
            .filter(|host| !KNOWN.iter().any(|(_, _, server)| *server == host.host.to_lowercase()))
            .map(|host| (host.host.clone(), host.provider))
            .collect();
        let mut rows = Vec::new();
        for (host, provider) in KNOWN.iter().map(|(provider, _, server)| (server.to_string(), *provider)).chain(extra) {
            rows.push(self.host_row(&host, provider, window, cx));
        }
        let rows = div().id("hosts").role(Role::List).aria_label("Hosts").flex().flex_col().gap(px(8.)).children(rows);

        let page = cx.weak_entity();
        let kinds = KNOWN.iter().take(3).map(|(provider, name, _)| Choice::new(id_of(provider), *name));
        let kind = pick("host-kind", "Host kind", id_of(&self.new_provider), kinds, move |value, _, cx| {
            let _ = page.update(cx, |page, cx| {
                page.new_provider = of_id(value).unwrap_or_default();
                cx.notify();
            });
        });
        let empty = self.new_host.read(cx).value().trim().is_empty();
        let add = cx.listener(|page, _: &ClickEvent, window, cx| {
            let (host, provider) = (page.new_host.read(cx).value().trim().to_string(), page.new_provider);
            page.change(
                |draft| {
                    let next = host_setting(draft, &host, provider);
                    put_host(draft, next, false);
                },
                cx,
            );
            page.new_host.update(cx, |input, cx| input.set_value("", window, cx));
        });
        let own = div()
            .id("own-host")
            .role(Role::Group)
            .aria_label("Add a self-hosted host")
            .flex()
            .flex_wrap()
            .items_end()
            .gap(px(8.))
            .child(beside(Input::new(&self.new_host, "Self-hosted host")))
            .child(kind)
            .child(Button::new("add-host").variant(Variant::Secondary).label("Add host").disabled(empty).on_click(add));
        let error = error.map(|error| alert("hosts-error", error, cx));
        [head.into_any_element()].into_iter().chain(error).chain([rows.into_any_element(), own.into_any_element()]).collect()
    }

    fn writing(&mut self, window: &mut Window, cx: &mut Context<SourceControl>) -> Vec<AnyElement> {
        let Some(draft) = self.draft.clone() else { return Vec::new() };
        let mut shown = vec![heading("Commits and pull requests").into_any_element()];
        shown.extend(self.extras.generator.clone().and_then(|generator| generator(window, cx)));
        let styles = [("repo_conventions", "Follow the repository's conventions"), ("conventional_commits", "Conventional Commits"), ("custom", "Custom instructions")];
        let now = match draft.writing_style {
            WritingStyle::RepoConventions => "repo_conventions",
            WritingStyle::ConventionalCommits => "conventional_commits",
            WritingStyle::Custom => "custom",
        };
        let style = |draft: &mut ForgeSettings, style: String| {
            draft.writing_style = match style.as_str() {
                "conventional_commits" => WritingStyle::ConventionalCommits,
                "custom" => WritingStyle::Custom,
                _ => WritingStyle::RepoConventions,
            }
        };
        shown.push(self.choose("style", "Writing style", now.into(), choices(&styles), style, cx).w_full().into_any_element());
        let (_, model) =
            self.line("writer-model", "Writing model", "Use the agent’s default model", true, |draft| draft.writer_model.clone(), |draft, text| draft.writer_model = text.into(), window, cx);
        shown.push(model.into_any_element());
        if draft.writing_style == WritingStyle::Custom {
            let told = self.lines("writing", "Writing instructions", "", 3, true, |draft| draft.writing_instructions.clone(), |draft, text| draft.writing_instructions = text.into(), window, cx);
            shown.push(told.into_any_element());
        }
        type Flag = fn(&mut ForgeSettings) -> &mut bool;
        let flag = |of: Flag| move |page: &mut SourceControl, on: bool, _: &mut Window, cx: &mut Context<SourceControl>| page.change(|draft| *of(draft) = on, cx);
        let templates: Flag = |draft| &mut draft.follow_templates;
        shown.push(self.check("templates", "Follow the repository's pull request template", draft.follow_templates, flag(templates), cx));
        let credits: Flag = |draft| &mut draft.remove_agent_credits;
        shown.push(self.check("credits", "Remove agent co-author credits from squash merges", draft.remove_agent_credits, flag(credits), cx));
        let git = self.views.data(cx).map_or(draft.git_actions_shown, |views| git_actions_shown(&views.prefs, &draft));
        shown.push(self.check("git-actions", "Show Git actions in the session", git, |page, on, window, cx| page.toggle_git_actions(on, window, cx), cx));
        let links: Flag = |draft| &mut draft.pr_links_open_in_app;
        shown.push(self.check("links", "Open pull request links in the app", draft.pr_links_open_in_app, flag(links), cx));
        let pull: Flag = |draft| &mut draft.auto_pull;
        shown.push(self.check("pull", "Pull automatically (fast-forward only, clean checkouts)", draft.auto_pull, flag(pull), cx));
        if !self.project.is_empty() {
            let (project, on) = (self.project.clone(), draft.auto_pull_projects.get(&self.project).copied().unwrap_or(draft.auto_pull));
            let own = move |page: &mut SourceControl, on: bool, _: &mut Window, cx: &mut Context<SourceControl>| {
                page.change(
                    |draft| {
                        draft.auto_pull_projects.insert(project.clone(), on);
                    },
                    cx,
                )
            };
            shown.push(self.check("pull-project", "Pull automatically in this project", on, own, cx));
        }
        let methods = [("", "The one last used in the repository"), ("squash", "Squash and merge"), ("merge", "Create a merge commit"), ("rebase", "Rebase and merge")];
        shown.push(self.choose("merge-method", "Default merge method", draft.merge_method, choices(&methods), |draft, method| draft.merge_method = method, cx).w_full().into_any_element());
        shown
    }

    fn guides(&mut self, window: &mut Window, cx: &mut Context<SourceControl>) -> Vec<AnyElement> {
        let Some(draft) = self.draft.clone() else { return Vec::new() };
        let mut shown = vec![
            heading("Review guides (beta)").into_any_element(),
            self.check("guides", "Offer a guide tab on pull requests", draft.review_guides, |page, on, _, cx| page.change(|draft| draft.review_guides = on, cx), cx),
        ];
        if !draft.review_guides {
            return shown;
        }
        let agent = reviewer(&draft.review_guide_model).0.to_string();
        shown.push(
            self.choose("reviewer", "Review agent", agent, choices(&[("codex", "Codex"), ("claude", "Claude")]), |draft, agent| draft.review_guide_model = agent, cx).w_full().into_any_element(),
        );
        let model = |draft: &mut ForgeSettings, text: &str| draft.review_guide_model = format!("{}:{text}", reviewer(&draft.review_guide_model).0);
        let (_, input) = self.line("review-model", "Review model", "Use the review agent’s default", true, |draft| reviewer(&draft.review_guide_model).1.into(), model, window, cx);
        shown.push(input.into_any_element());
        shown.push(hint("The review agent reads a temporary copy of the pull request. Local edits and linked files stay out of the copy.", cx));
        let told =
            self.lines("guide", "Review guide instructions", "", 2, true, |draft| draft.review_guide_instructions.clone(), |draft, text| draft.review_guide_instructions = text.into(), window, cx);
        shown.push(told.into_any_element());
        shown
    }

    fn linear(&mut self, window: &mut Window, cx: &mut Context<SourceControl>) -> Vec<AnyElement> {
        let count = self.draft.as_ref().map_or(0, |draft| draft.linear.len());
        let mut rows = Vec::new();
        for at in 0..count {
            let of = move |part: fn(&mut ForgeLinear) -> &mut String, trim: bool| {
                let show = move |draft: &ForgeSettings| draft.linear.get(at).cloned().map(|mut linear| part(&mut linear).clone()).unwrap_or_default();
                let apply = move |draft: &mut ForgeSettings, text: &str| {
                    if let Some(linear) = draft.linear.get_mut(at) {
                        *part(linear) = if trim { text.trim() } else { text }.to_string();
                    }
                };
                (show, apply)
            };
            let (show, apply) = of(|linear| &mut linear.name, false);
            let (_, name) = self.line(format!("linear-{at}-name"), "Workspace name", "", true, show, apply, window, cx);
            let (show, apply) = of(|linear| &mut linear.key, true);
            let (state, key) = self.line(format!("linear-{at}-key"), "Linear API key reference", REFERENCE, true, show, apply, window, cx);
            let mut row = account(format!("linear-{at}")).child(beside(name)).child(div().flex_none().w(px(256.)).child(key)).children(self.secret(&state, window, cx));
            if !self.project.is_empty() {
                let (shown, project) = (self.project.clone(), self.project.clone());
                let show = move |draft: &ForgeSettings| draft.linear.get(at).and_then(|linear| linear.teams.get(&shown)).map(|teams| teams.join(", ")).unwrap_or_default();
                let apply = move |draft: &mut ForgeSettings, text: &str| {
                    if let Some(linear) = draft.linear.get_mut(at) {
                        linear.teams.insert(project.clone(), list(text));
                    }
                };
                let (_, teams) = self.line(format!("linear-{at}-teams"), "Linear teams for this project", "ENG, OPS", false, show, apply, window, cx);
                row = row.child(beside(teams));
            }
            rows.push(row.child(self.removes(format!("linear-{at}-remove"), move |draft| drop(draft.linear.remove(at)), cx)));
        }
        let add = |draft: &mut ForgeSettings| draft.linear.push(ForgeLinear::default());
        vec![heading("Linear").into_any_element(), accounts("Linear workspaces", rows), self.adds("add-linear", "Add Linear workspace", add, cx)]
    }

    fn jira(&mut self, window: &mut Window, cx: &mut Context<SourceControl>) -> Vec<AnyElement> {
        let count = self.draft.as_ref().map_or(0, |draft| draft.jira.len());
        let mut rows = Vec::new();
        for at in 0..count {
            let of = move |part: fn(&mut ForgeJira) -> &mut String| {
                let show = move |draft: &ForgeSettings| draft.jira.get(at).cloned().map(|mut jira| part(&mut jira).clone()).unwrap_or_default();
                let apply = move |draft: &mut ForgeSettings, text: &str| {
                    if let Some(jira) = draft.jira.get_mut(at) {
                        *part(jira) = text.trim().to_string();
                    }
                };
                (show, apply)
            };
            let (show, apply) = of(|jira| &mut jira.site);
            let (_, site) = self.line(format!("jira-{at}-site"), "Jira site", "yourteam.atlassian.net", true, show, apply, window, cx);
            let (show, apply) = of(|jira| &mut jira.email);
            let (_, email) = self.line(format!("jira-{at}-email"), "Jira email", "", true, show, apply, window, cx);
            let (show, apply) = of(|jira| &mut jira.token);
            let (state, token) = self.line(format!("jira-{at}-token"), "Jira API token reference", REFERENCE, true, show, apply, window, cx);
            let mut row = account(format!("jira-{at}")).child(beside(site)).child(beside(email)).child(div().flex_none().w(px(256.)).child(token)).children(self.secret(&state, window, cx));
            if !self.project.is_empty() {
                let (shown, project) = (self.project.clone(), self.project.clone());
                let show = move |draft: &ForgeSettings| draft.jira.get(at).and_then(|jira| jira.projects.get(&shown)).map(|projects| projects.join(", ")).unwrap_or_default();
                let apply = move |draft: &mut ForgeSettings, text: &str| {
                    if let Some(jira) = draft.jira.get_mut(at) {
                        jira.projects.insert(project.clone(), list(text));
                    }
                };
                let (_, projects) = self.line(format!("jira-{at}-projects"), "Jira projects for this project", "ENG, SUP", false, show, apply, window, cx);
                row = row.child(beside(projects));
            }
            rows.push(row.child(self.removes(format!("jira-{at}-remove"), move |draft| drop(draft.jira.remove(at)), cx)));
        }
        let add = |draft: &mut ForgeSettings| draft.jira.push(ForgeJira::default());
        vec![heading("Jira").into_any_element(), accounts("Jira sites", rows), self.adds("add-jira", "Add Jira site", add, cx)]
    }

    fn removes(&self, id: String, remove: impl Fn(&mut ForgeSettings) + 'static, cx: &mut Context<SourceControl>) -> AnyElement {
        Button::new(SharedString::from(id)).variant(Variant::Ghost).size_of(Size::Sm).label("Remove").on_click(cx.listener(move |page, _, _, cx| page.change(&remove, cx))).into_any_element()
    }

    /// An empty account, which is written once something is typed in it.
    fn adds(&self, id: &'static str, label: &'static str, add: impl Fn(&mut ForgeSettings) + 'static, cx: &mut Context<SourceControl>) -> AnyElement {
        let press = cx.listener(move |page, _: &ClickEvent, _, cx| {
            if let Some(draft) = &mut page.draft {
                add(draft);
                cx.notify();
            }
        });
        div().flex().child(Button::new(id).variant(Variant::Ghost).size_of(Size::Sm).label(label).on_click(press)).into_any_element()
    }
}

fn id_of(provider: &Provider) -> String {
    serde_json::to_value(provider).ok().and_then(|id| id.as_str().map(str::to_string)).unwrap_or_default()
}

fn of_id(id: &str) -> Option<Provider> {
    serde_json::from_value(json!(id)).ok()
}

fn choices(of: &[(&'static str, &'static str)]) -> Vec<Choice> {
    of.iter().map(|(value, label)| Choice::new(*value, *label)).collect()
}

fn heading(name: &'static str) -> Stateful<Div> {
    text(div(), 500, 14., 20.).id(name).role(Role::Heading).aria_level(3).child(name)
}

fn hint(line: &'static str, cx: &App) -> AnyElement {
    xs(div()).text_color(look(cx).text_secondary).child(line).into_any_element()
}

fn account(id: String) -> Stateful<Div> {
    div().id(SharedString::from(id)).role(Role::ListItem).flex().flex_wrap().items_end().gap(px(8.))
}

fn accounts(name: &'static str, rows: Vec<Stateful<Div>>) -> AnyElement {
    div().id(name).role(Role::List).aria_label(name).flex().flex_col().gap(px(8.)).children(rows).into_any_element()
}

impl Render for SourceControl {
    fn render(&mut self, window: &mut Window, cx: &mut Context<SourceControl>) -> impl IntoElement {
        if self.draft.is_none() {
            self.draft = self.saved.data(cx).map(|saved| (**saved).clone());
        }
        let section = div().id("source-control").role(Role::Region).aria_label("Source control & issues").flex().flex_col().gap(px(16.));
        if self.draft.is_none() {
            return section.children(self.saved.error(cx).cloned().map(|error| alert("settings-error", error, cx)));
        }
        self.drawn.clear();
        let mut shown = self.hosts(window, cx);
        shown.push(heading("Accounts").into_any_element());
        shown.push(hint("A repository's own account wins over its owner's, then the host's, then the CLI's active one. A saved token or a token in the environment wins over all of them.", cx));
        let owners = self.lines(
            "owners",
            "Accounts by owner",
            "github.com/acme = work-login",
            2,
            false,
            |draft| map_lines(&draft.owner_accounts),
            |draft, text| draft.owner_accounts = lines_map(text),
            window,
            cx,
        );
        let repos = self.lines(
            "repos",
            "Accounts by repository",
            "github.com/acme/api = work-login",
            2,
            false,
            |draft| map_lines(&draft.repo_accounts),
            |draft, text| draft.repo_accounts = lines_map(text),
            window,
            cx,
        );
        shown.extend([owners.into_any_element(), repos.into_any_element()]);
        shown.extend(self.writing(window, cx));
        shown.extend(self.guides(window, cx));
        shown.extend(self.linear(window, cx));
        shown.extend(self.jira(window, cx));
        let drawn = &self.drawn;
        self.fields.retain(|key, _| drawn.contains(key));
        let note = (self.saved_note && self.error.is_empty()).then(|| xs(div()).id("saved").role(Role::Status).aria_label("Saved.").text_color(look(cx).text_secondary).child("Saved."));
        section.children(shown).when(!self.error.is_empty(), |section| section.child(alert("save-error", self.error.clone(), cx))).children(note)
    }
}

/// The sign-in with the GitHub App, by a code entered on GitHub; nothing where the App is not set up.
struct AppLogin {
    status: Held<Value>,
    busy: bool,
    error: SharedString,
    asked: Option<Task<()>>,
    waits: Option<Task<()>>,
    _seen: Subscription,
}

impl AppLogin {
    fn new(cx: &mut Context<AppLogin>) -> AppLogin {
        let status = query::query(APP, |_| forge::forge_github_app("status".into()), cx);
        let seen = query::watch(&status, cx);
        AppLogin { status, busy: false, error: SharedString::default(), asked: None, waits: None, _seen: seen }
    }

    fn act(&mut self, action: &'static str, cx: &mut Context<AppLogin>) {
        (self.busy, self.error, self.waits) = (true, SharedString::default(), None);
        let asking = host::call(move |_| forge::forge_github_app(action.into()), cx);
        self.asked = Some(cx.spawn(async move |this, cx| {
            let answer = asking.await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                match answer {
                    Ok(state) => {
                        query::set(APP, state, cx);
                        query::invalidate(data::HOSTS, cx);
                    }
                    Err(error) => this.error = error.into(),
                }
                cx.notify();
            });
        }));
        cx.notify();
    }
}

impl Render for AppLogin {
    fn render(&mut self, _: &mut Window, cx: &mut Context<AppLogin>) -> impl IntoElement {
        let error = if self.error.is_empty() { self.status.error(cx).cloned().unwrap_or_default() } else { self.error.clone() };
        let Some(status) = self.status.data(cx).cloned().filter(|status| status["state"] != "disabled") else { return gpui_kit::Empty.into_any_element() };
        let state = status["state"].as_str().unwrap_or_default().to_string();
        // The code is taken on GitHub's page, which only asking again tells.
        if state == "waiting" && self.status.error(cx).is_none() {
            if self.waits.is_none() {
                self.waits = Some(cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(Duration::from_secs(5)).await;
                    let _ = this.update(cx, |this, cx| {
                        this.waits = None;
                        this.status.update(cx, |status, cx| status.refetch(cx));
                        cx.notify();
                    });
                }));
            }
        } else {
            self.waits = None;
        }
        let secondary = look(cx).text_secondary;
        let mut column = xs(div()).flex().flex_col().items_start().gap(px(4.));
        if state == "waiting" && error.is_empty() {
            let code = SharedString::from(status["code"].as_str().unwrap_or_default().to_string());
            let copied = code.clone();
            column = column
                .child(div().id("told").role(Role::Status).child(tr("Enter this code on GitHub", cx)))
                .child(
                    // A press takes the whole code, as selecting it did.
                    div()
                        .id("code")
                        .aria_label(code.clone())
                        .font_family(mono_family(cx))
                        .cursor_text()
                        .on_click(move |_, _, cx| cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(copied.to_string())))
                        .child(code),
                )
                .child(Button::new("open").size_of(Size::Sm).label(tr("Open GitHub device sign-in", cx)).on_click(|_, window, cx| data::open_link("", "https://github.com/login/device", window, cx)));
        }
        if state == "active" {
            column = column.child(div().id("active").role(Role::Status).child(tr("Signed in to the GitHub App until you quit Agent.", cx)));
        }
        let (label, action) = match state.as_str() {
            "off" => ("Sign in with GitHub App", "begin"),
            "active" => ("Sign out of GitHub App", "cancel"),
            _ => ("Cancel sign-in", "cancel"),
        };
        column
            .child(Button::new("sign-in").variant(Variant::Ghost).size_of(Size::Sm).label(tr(label, cx)).disabled(self.busy).on_click(cx.listener(move |this, _, _, cx| this.act(action, cx))))
            .child(div().text_color(secondary).child(tr("Saved credentials and selected gh accounts take priority.", cx)))
            .when(!error.is_empty(), |column| column.child(xs(div()).id("error").role(Role::Alert).aria_label(error.clone()).text_color(look(cx).danger).child(error.clone())))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ade_host::forge::ForgeAccount;

    fn github() -> ForgeHostStatus {
        let account = |login: &str, active, error: &str| ForgeAccount { host: "github.com".into(), login: login.into(), active, error: error.into() };
        ForgeHostStatus {
            provider: Provider::Github,
            label: "GitHub".into(),
            cli: "gh".into(),
            installed: true,
            version: "gh version 2.81.0".into(),
            accounts: vec![account("me", true, ""), account("work", false, ""), account("old", false, "token expired")],
            auth: "cli".into(),
            hint: String::new(),
            link: String::new(),
            can: Vec::new(),
        }
    }

    #[test]
    fn summarises_the_tool_and_the_sign_in_without_the_broken_logins() {
        assert_eq!(host_summary(&github()), "gh version 2.81.0 · me (active), work");
        assert_eq!(host_summary(&ForgeHostStatus { auth: "saved".into(), ..github() }), "gh version 2.81.0 · saved token");
        let bare = ForgeHostStatus { installed: false, version: String::new(), accounts: Vec::new(), auth: "none".into(), ..github() };
        assert_eq!(host_summary(&bare), "gh is not installed · not signed in");
        assert_eq!(host_summary(&ForgeHostStatus { cli: String::new(), ..bare }), "not signed in");
    }

    #[test]
    fn keeps_a_known_hosts_setting_only_while_it_says_something() {
        let mut settings = ForgeSettings::default();
        let blank = host_setting(&settings, "github.com", Provider::Github);
        let chosen = ForgeHostSetting { account: "work".into(), ..blank.clone() };
        put_host(&mut settings, chosen.clone(), true);
        assert_eq!(settings.hosts, [chosen]);
        assert_eq!(host_setting(&settings, "GitHub.com", Provider::Github).account, "work");
        put_host(&mut settings, blank, true);
        assert_eq!(settings.hosts, []);
    }

    #[test]
    fn keeps_a_self_hosted_host_even_with_nothing_set() {
        let mut settings = ForgeSettings::default();
        let own = host_setting(&settings, "git.acme.dev", Provider::Gitlab);
        put_host(&mut settings, own.clone(), false);
        assert_eq!(settings.hosts, [own]);
    }

    #[test]
    fn reads_account_maps_from_lines_and_skips_what_is_not_one() {
        let map = lines_map("GitHub.com/Acme = work\n\nnot a pair\n = x\ngithub.com/me/api=me");
        let of = |pairs: &[(&str, &str)]| pairs.iter().map(|(key, value)| (key.to_string(), value.to_string())).collect::<BTreeMap<_, _>>();
        assert_eq!(map, of(&[("github.com/acme", "work"), ("github.com/me/api", "me")]));
        assert_eq!(lines_map(&map_lines(&map)), map);
    }

    #[test]
    fn tells_the_review_agent_from_its_model() {
        assert_eq!([reviewer(""), reviewer("claude"), reviewer("codex:gpt:5")], [("codex", ""), ("claude", ""), ("codex", "gpt:5")]);
    }

    #[test]
    fn the_cards_own_choice_wins_over_the_older_setting() {
        let settings = ForgeSettings { git_actions_shown: true, ..ForgeSettings::default() };
        assert!(git_actions_shown(&json!({}), &settings));
        assert!(!git_actions_shown(&json!({ "threadDetailsItems": { "gitActions": false } }), &settings));
    }
}
