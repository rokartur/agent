//! The settings page, generated from `Settings`: a page per group of keys, each key a field written to one scope, this
//! device's `settings.json` or the shown project's override, and marked with where its value comes from. The keys of
//! `keybindings.json` get a page of shortcut recorders.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use gpui_kit::component::setting::{NumberFieldOptions, SettingField, SettingGroup, SettingItem, SettingPage, Settings as SettingsPanel};
use gpui_kit::component::{ActiveTheme as _, IconName, StyledExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use serde_json::{Value, json};

use crate::keys;
use crate::store::{Layers, Settings, Store};
use crate::ui::arc::{self, TEXT, Variant};
use crate::ui::projects::name_of;

pub enum SettingsEvent {
    /// A setting was written.
    Changed,
    Close,
    /// Run `command` with `env` in a terminal named `name`: an install or a sign-in, which the user watches.
    Run {
        name: String,
        command: Vec<String>,
        env: Vec<(String, String)>,
    },
    /// Start a session that reads ADE's log and says what went wrong.
    Triage,
}

/// Keys with a page of their own instead of a generated one.
const OWN_PAGES: [&str; 5] = ["agents", "mcp_servers", "env", "appearance", "theme"];

impl EventEmitter<SettingsEvent> for SettingsPage {}

/// A leaf key of `Settings`: its path, its default, which gives the field's kind, and the values an enum key takes.
struct Key {
    path: Vec<String>,
    default: Value,
    choices: Vec<String>,
}

impl Key {
    fn pointer(&self) -> String {
        self.path.iter().map(|key| format!("/{key}")).collect()
    }
}

/// A layer of the lookup as the page reads it: its name and its keys. The first is the scope the page writes to.
type Layer = (&'static str, Value);

pub struct SettingsPage {
    store: Rc<RefCell<Store>>,
    /// The shown session's project; None for a session without one.
    project: Option<String>,
    /// Changes go to the project's override when true, else to `settings.json`.
    project_scope: bool,
    /// The project's `agent.json`, read when the page opens so a render never reads it.
    repo: Value,
    defaults: Value,
    /// The pages: the top-level keys that hold a value under "General", then one page per top-level object.
    groups: Vec<(String, Vec<Key>)>,
    /// The text last typed into a list field, shown while it parses to the stored list: "a, " is still ["a"].
    drafts: HashMap<String, String>,
    bindings: keys::Overrides,
    /// The command whose shortcut the next key press sets.
    recording: Option<&'static str>,
    error: Option<SharedString>,
    /// The end of ADE's log, read when the page opens.
    log_tail: String,
    _intercept: Subscription,
}

impl SettingsPage {
    pub fn new(store: Rc<RefCell<Store>>, project: Option<String>, cx: &mut Context<SettingsPage>) -> SettingsPage {
        let repo = project.as_deref().map(|project| crate::workspace::settings_layer(std::path::Path::new(project)));
        let error = repo.as_ref().and_then(|repo| repo.as_ref().err()).map(|error| error.clone().into());
        let defaults = serde_json::to_value(Settings::default()).expect("Settings serialize");
        let bindings = keys::read(&store.borrow().root);
        let log_tail = crate::diagnostics::tail(&crate::diagnostics::log_path(&store.borrow().root), 40);
        let page = cx.weak_entity();
        let intercept = cx.intercept_keystrokes(move |event, _, cx| {
            let _ = page.update(cx, |page, cx| page.recorded(&event.keystroke, cx));
        });
        SettingsPage {
            store,
            project_scope: project.is_some(),
            project,
            repo: repo.and_then(Result::ok).unwrap_or_default(),
            groups: schema(&defaults),
            defaults,
            drafts: HashMap::new(),
            bindings,
            recording: None,
            error,
            log_tail,
            _intercept: intercept,
        }
    }

    /// The project whose override the page writes, None when it writes `settings.json`.
    fn scope(&self) -> Option<&str> {
        self.project.as_deref().filter(|_| self.project_scope)
    }

    fn layers(&self) -> Vec<Layer> {
        let Layers { project, user, .. } = self.store.borrow().layers(self.project.as_deref().unwrap_or_default());
        let mut layers = match self.scope() {
            Some(_) => vec![("this project", project), ("settings.json", user), ("agent.json", self.repo.clone())],
            None => vec![("settings.json", user)],
        };
        layers.push(("default", self.defaults.clone()));
        layers
    }

    fn write(&mut self, path: &[String], value: Option<Value>, cx: &mut Context<SettingsPage>) {
        let path: Vec<&str> = path.iter().map(String::as_str).collect();
        let written = self.store.borrow_mut().set_key(self.scope(), &path, value);
        self.error = written.err().map(Into::into);
        cx.emit(SettingsEvent::Changed);
        cx.notify();
    }

    fn set_scope(&mut self, project_scope: bool, cx: &mut Context<SettingsPage>) {
        self.project_scope = project_scope;
        self.drafts.clear();
        cx.notify();
    }

    fn record(&mut self, id: &'static str, cx: &mut Context<SettingsPage>) {
        self.recording = Some(id);
        cx.notify();
    }

    /// The key press that ends a recording: escape cancels, a modifier alone waits for the key it modifies.
    fn recorded(&mut self, keystroke: &Keystroke, cx: &mut Context<SettingsPage>) {
        let Some(id) = self.recording else { return };
        if keystroke.is_modifier_key() {
            return;
        }
        cx.stop_propagation();
        self.recording = None;
        let key = keystroke.unparse(cx.platform_info().os);
        if key != "escape" {
            self.bind(id, Some(&key), cx);
        }
        cx.notify();
    }

    fn bind(&mut self, id: &str, key: Option<&str>, cx: &mut Context<SettingsPage>) {
        let root = self.store.borrow().root.clone();
        self.error = keys::write_binding(&root, id, key, cx).err().map(Into::into);
        self.bindings = keys::read(&root);
        cx.notify();
    }

    fn item(&self, key: &Key, layers: &Rc<Vec<Layer>>, cx: &Context<SettingsPage>) -> SettingItem {
        let pointer = key.pointer();
        let page = cx.entity().downgrade();
        let write = {
            let (page, path) = (page.clone(), key.path.clone());
            Rc::new(move |value: Option<Value>, cx: &mut App| {
                let _ = page.update(cx, |page, cx| page.write(&path, value, cx));
            })
        };
        let effective = {
            let (layers, pointer) = (layers.clone(), pointer.clone());
            move || layers.iter().find_map(|(_, layer)| set(layer, &pointer)).cloned().unwrap_or_default()
        };
        let dirty = {
            let (layers, pointer) = (layers.clone(), pointer.clone());
            move |_: &App| set(&layers[0].1, &pointer).is_some()
        };
        let reset = {
            let write = write.clone();
            move |_: &mut Window, cx: &mut App| write(None, cx)
        };
        let title = label(key.path.last().expect("a key path"));
        let item = match &key.default {
            Value::Bool(_) => {
                let write = write.clone();
                let field = SettingField::switch(move |_| effective() == Value::Bool(true), move |on, cx| write(Some(Value::Bool(on)), cx));
                SettingItem::new(title, field.on_reset(dirty, reset))
            }
            Value::Number(default) => {
                let (write, whole) = (write.clone(), default.is_u64());
                let options = NumberFieldOptions { min: 0., ..NumberFieldOptions::default() };
                let field = SettingField::number_input(
                    options,
                    move |_| effective().as_f64().unwrap_or_default(),
                    move |number, cx| write(Some(if whole { Value::from(number.round() as u64) } else { Value::from(number) }), cx),
                );
                SettingItem::new(title, field.on_reset(dirty, reset))
            }
            Value::String(_) if !key.choices.is_empty() => {
                let options = key.choices.iter().map(|choice| (SharedString::from(choice.clone()), SharedString::from(label(choice)))).collect();
                let write = write.clone();
                let field = SettingField::dropdown(options, move |_| text(&effective()).into(), move |choice, cx| write(Some(Value::String(choice.to_string())), cx));
                SettingItem::new(title, field.on_reset(dirty, reset))
            }
            default => {
                let list = default.clone();
                let shown = {
                    let (layers, pointer, page, list) = (layers.clone(), pointer.clone(), page.clone(), list.clone());
                    move |cx: &App| {
                        let own = set(&layers[0].1, &pointer).cloned();
                        let draft = page.upgrade().and_then(|page| page.read(cx).drafts.get(&pointer).cloned());
                        match draft {
                            Some(draft) if parse(&draft, &list) == own => draft.into(),
                            _ => own.as_ref().map(text).unwrap_or_default().into(),
                        }
                    }
                };
                let typed = {
                    let (pointer, write, list) = (pointer.clone(), write.clone(), list.clone());
                    move |typed: SharedString, cx: &mut App| {
                        let _ = page.update(cx, |page, _| page.drafts.insert(pointer.clone(), typed.to_string()));
                        write(parse(&typed, &list), cx);
                    }
                };
                SettingItem::new(title, SettingField::input(shown, typed).on_reset(dirty, reset))
            }
        };
        let path: Vec<&str> = key.path.iter().map(String::as_str).collect();
        let marked = if self.store.borrow().locked(&path) { format!("Locked by {}", crate::policy::PATH) } else { marker(&pointer, layers) };
        item.id(SharedString::from(format!("setting-{pointer}"))).keywords([pointer.clone()]).description(marked)
    }

    /// One recorder per command; `keybindings.json` belongs to the device, so the page shows only at device scope.
    fn shortcuts(&self, cx: &Context<SettingsPage>) -> SettingPage {
        let os = cx.platform_info().os;
        let shown = move |key: Option<&str>| match key {
            Some(key) => Keystroke::parse_with_os(key, os).map_or_else(|_| key.to_string(), |keystroke| keystroke.display(os).to_string()),
            None => "None".to_string(),
        };
        let items = keys::COMMANDS.iter().map(|command| {
            let id = command.id();
            let key = keys::key(command, &self.bindings).map(str::to_string);
            let recording = self.recording == Some(id);
            let (label, changed) = (if recording { "Press a key".to_string() } else { shown(key.as_deref()) }, key.as_deref() != command.key);
            let page = cx.entity().downgrade();
            let field = SettingField::render({
                let page = page.clone();
                move |_, _, _| {
                    let record = page.clone();
                    let unassign = page.clone();
                    h_flex()
                        .gap_1()
                        .child(arc::button(SharedString::from(format!("record-{id}")), if recording { Variant::Primary } else { Variant::Secondary }, label.clone()).on_click(move |_, _, cx| {
                            let _ = record.update(cx, |page, cx| page.record(id, cx));
                        }))
                        .when(key.is_some() && !recording, |row| {
                            row.child(arc::icon_button(SharedString::from(format!("unassign-{id}")), Variant::Ghost, IconName::Close, "Remove shortcut").on_click(move |_, _, cx| {
                                let _ = unassign.update(cx, |page, cx| page.bind(id, None, cx));
                            }))
                        })
                }
            })
            .on_reset(
                move |_| changed,
                move |_, cx| {
                    let _ = page.update(cx, |page, cx| page.bind(id, command.key, cx));
                },
            );
            let item = SettingItem::new(command.title, field).id(SharedString::from(format!("shortcut-{id}"))).keywords([id]);
            if changed { item.description(format!("Default {}", shown(command.key))) } else { item }
        });
        SettingPage::new("Shortcuts").group(SettingGroup::new().items(items))
    }

    /// A group per known agent: installed or the command that installs it, its sign-in, its command line, variables,
    /// default mode, accent and accounts. Accounts are this device's, so the page shows only at device scope.
    fn agents(&self, layers: &Rc<Vec<Layer>>, cx: &Context<SettingsPage>) -> SettingPage {
        let settings = self.store.borrow().settings(None);
        let accounts_root = self.store.borrow().accounts();
        let groups = crate::agents::detect(&crate::agents::path()).into_iter().map(|(known, installed)| {
            let page = cx.entity().downgrade();
            let status = SettingItem::render({
                let page = page.clone();
                move |_, _, cx| {
                    let theme = cx.theme();
                    let run = |id: &str, label: &str, command: Vec<String>| {
                        let page = page.clone();
                        let name = format!("{} {}", label.to_lowercase(), known.name);
                        arc::button(SharedString::from(format!("{id}-{}", known.name)), Variant::Secondary, label.to_string()).on_click(move |_, _, cx| {
                            let event = SettingsEvent::Run { name: name.clone(), command: command.clone(), env: Vec::new() };
                            let _ = page.update(cx, |_, cx| cx.emit(event));
                        })
                    };
                    let row = h_flex().w_full().gap_2().text_size(TEXT);
                    if installed {
                        let login = known.login.iter().map(|arg| arg.to_string()).collect::<Vec<_>>();
                        return row.child(div().flex_1().child("Installed")).when(!login.is_empty(), |row| row.child(run("sign-in", "Sign in", login)));
                    }
                    let install = vec!["/bin/sh".to_string(), "-c".to_string(), known.install.to_string()];
                    row.child(div().flex_1().min_w_0().truncate().font_family(theme.mono_font_family.clone()).child(known.install)).child(run("install", "Install", install))
                }
            });
            let field = |name: &str, default: Value| Key { path: vec!["agents".to_string(), known.name.to_string(), name.to_string()], default, choices: Vec::new() };
            let mut items = vec![status];
            for (name, default) in [("command", json!([])), ("args", json!([])), ("env", json!({})), ("mode", json!("")), ("accent", json!(""))] {
                items.push(self.item(&field(name, default), layers, cx));
            }
            if !known.home.is_empty() {
                let own = settings.agents.get(known.name).cloned().unwrap_or_default();
                items.push(self.accounts(known, own, accounts_root.clone(), cx));
            }
            let description = if installed { format!("{} on PATH", known.program()) } else { format!("{} is not on PATH", known.program()) };
            SettingGroup::new().title(known.name).description(description).items(items)
        });
        SettingPage::new("Agents").groups(groups.collect::<Vec<_>>())
    }

    /// The agent's accounts, each a config directory in \`home\`: pick the one new sessions use, sign in to it, add one.
    fn accounts(&self, known: &'static crate::agents::Known, own: crate::store::AgentSettings, root: std::path::PathBuf, cx: &Context<SettingsPage>) -> SettingItem {
        let page = cx.entity().downgrade();
        SettingItem::render(move |_, window, cx| {
            let mut list = v_flex().w_full().gap_1().text_size(TEXT);
            for (at, account) in std::iter::once(String::new()).chain(own.accounts.iter().cloned()).enumerate() {
                let current = own.account == account;
                let shown = if account.is_empty() { "Default".to_string() } else { account.clone() };
                let pick = {
                    let (page, account) = (page.clone(), account.clone());
                    move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                        let _ = page.update(cx, |page, cx| page.write_device(&["agents", known.name, "account"], Some(Value::String(account.clone())), cx));
                    }
                };
                let dir = if account.is_empty() { None } else { Some(crate::agents::account_dir(&root, known.name, &account)) };
                let sign_in = {
                    let (page, dir) = (page.clone(), dir.clone());
                    move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                        let env = dir.iter().map(|dir| (known.home.to_string(), dir.to_string_lossy().into_owned())).collect();
                        let command = known.login.iter().map(|arg| arg.to_string()).collect();
                        let event = SettingsEvent::Run { name: format!("sign in {}", known.name), command, env };
                        let _ = page.update(cx, |_, cx| cx.emit(event));
                    }
                };
                let remove = {
                    let (page, account) = (page.clone(), account.clone());
                    move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                        let _ = page.update(cx, |page, cx| page.remove_account(known.name, &account, cx));
                    }
                };
                list = list.child(
                    h_flex()
                        .gap_1()
                        .child(arc::button(("account", at), if current { Variant::Secondary } else { Variant::Ghost }, shown).on_click(pick))
                        .child(div().flex_1())
                        .when(!known.login.is_empty(), |row| row.child(arc::button(("account-sign-in", at), Variant::Ghost, "Sign in").on_click(sign_in)))
                        .when(!account.is_empty(), |row| row.child(arc::icon_button(("account-remove", at), Variant::Ghost, IconName::Close, "Remove account").on_click(remove))),
                );
            }
            let input =
                window.use_keyed_state(SharedString::from(format!("new-account-{}", known.name)), cx, |window, cx| gpui_kit::component::input::InputState::new(window, cx).placeholder("Account name"));
            let add = {
                let (page, input) = (page.clone(), input.clone());
                move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                    let name = input.read(cx).value().trim().to_string();
                    let _ = page.update(cx, |page, cx| page.add_account(known.name, &name, cx));
                }
            };
            list.child(
                h_flex()
                    .gap_1()
                    .child(div().flex_1().child(gpui_kit::component::input::Input::new(&input)))
                    .child(arc::button(SharedString::from(format!("add-account-{}", known.name)), Variant::Secondary, "Add account").on_click(add)),
            )
        })
        .id(SharedString::from(format!("accounts-{}", known.name)))
        .keywords(["account", known.home])
    }

    fn write_device(&mut self, path: &[&str], value: Option<Value>, cx: &mut Context<SettingsPage>) {
        let written = self.store.borrow_mut().set_key(None, path, value);
        self.error = written.err().map(Into::into);
        cx.emit(SettingsEvent::Changed);
        cx.notify();
    }

    /// Adds account \`name\` to \`agent\` with its config directory, and makes it the one new sessions use.
    fn add_account(&mut self, agent: &str, name: &str, cx: &mut Context<SettingsPage>) {
        if name.is_empty() || name.contains(['/', '\\']) || name.starts_with('.') {
            self.error = Some("An account name is a plain name, without slashes or a leading dot.".into());
            return cx.notify();
        }
        let mut own = self.store.borrow().settings(None).agents.remove(agent).unwrap_or_default();
        if own.accounts.iter().any(|account| account == name) {
            return;
        }
        let dir = crate::agents::account_dir(&self.store.borrow().accounts(), agent, name);
        if let Err(error) = std::fs::create_dir_all(&dir) {
            self.error = Some(format!("Cannot make {}: {error}", dir.display()).into());
            return cx.notify();
        }
        own.accounts.push(name.to_string());
        self.write_device(&["agents", agent, "accounts"], Some(json!(own.accounts)), cx);
        self.write_device(&["agents", agent, "account"], Some(json!(name)), cx);
    }

    /// Forgets account \`name\`; its config directory stays, so adding it again signs nobody out.
    fn remove_account(&mut self, agent: &str, name: &str, cx: &mut Context<SettingsPage>) {
        let mut own = self.store.borrow().settings(None).agents.remove(agent).unwrap_or_default();
        own.accounts.retain(|account| account != name);
        self.write_device(&["agents", agent, "accounts"], Some(json!(own.accounts)), cx);
        if own.account == name {
            self.write_device(&["agents", agent, "account"], None, cx);
        }
    }

    /// The version, the log file with its last lines, the policy in effect, and the button that starts a triage session.
    fn diagnostics(&self, cx: &Context<SettingsPage>) -> SettingPage {
        let log = crate::diagnostics::log_path(&self.store.borrow().root);
        let max_mode = self.store.borrow().policy.max_mode.clone();
        let policy = if max_mode.is_empty() { "No mode limit".to_string() } else { format!("Sessions run in {max_mode} at most") };
        let about =
            SettingItem::new("Version", SettingField::render(|_, _, _| div().text_size(TEXT).child(format!("{} on {} {}", crate::update::CURRENT, std::env::consts::OS, std::env::consts::ARCH))));
        let policy = SettingItem::new("Policy", SettingField::render(move |_, _, _| div().text_size(TEXT).child(policy.clone()))).description(crate::policy::PATH);
        let page = cx.entity().downgrade();
        let actions = SettingItem::new(
            "Log file",
            SettingField::render(move |_, _, _| {
                let (page, log) = (page.clone(), log.clone());
                h_flex().gap_1().child(arc::button("open-log", Variant::Secondary, "Open").on_click(move |_, _, cx| cx.open_with_system(&log))).child(
                    arc::button("triage", Variant::Primary, "Triage").on_click(move |_, _, cx| {
                        let _ = page.update(cx, |_, cx| cx.emit(SettingsEvent::Triage));
                    }),
                )
            }),
        )
        .description(format!("{}. Triage starts a session that reads it and explains what went wrong.", crate::diagnostics::log_path(&self.store.borrow().root).display()));
        let tail = if self.log_tail.is_empty() { "The log is empty.".to_string() } else { self.log_tail.clone() };
        let lines =
            SettingItem::render(move |_, _, cx| div().w_full().text_xs().font_family(cx.theme().mono_font_family.clone()).text_color(cx.theme().muted_foreground).child(tail.clone())).id("log-tail");
        SettingPage::new("Diagnostics").group(SettingGroup::new().items([about, policy, actions])).group(SettingGroup::new().title("Last lines of the log").item(lines))
    }

    /// Light, dark or the system's, and the theme: ADE's own or one imported from VS Code or Ghostty. The window reads
    /// them from `settings.json`, so the page shows only at device scope.
    fn appearance(&self, layers: &Rc<Vec<Layer>>, cx: &Context<SettingsPage>) -> SettingPage {
        let path = vec!["appearance".to_string()];
        let appearance = Key { choices: choices(&path, &self.defaults), path, default: json!("system") };
        let appearance = self.item(&appearance, layers, cx);
        let current = layers.iter().find_map(|(_, layer)| set(layer, "/theme")).map(text).unwrap_or_default();
        let names = crate::ui::themes::names(&self.store.borrow().root);
        let page = cx.entity().downgrade();
        let themes = SettingItem::render(move |_, _, _| {
            let mut list = v_flex().w_full().gap_1().text_size(TEXT);
            for (at, name) in std::iter::once(String::new()).chain(names.iter().cloned()).enumerate() {
                let shown = if name.is_empty() { "ADE".to_string() } else { name.clone() };
                let variant = if current == name { Variant::Secondary } else { Variant::Ghost };
                let page = page.clone();
                list = list.child(h_flex().child(arc::button(("theme", at), variant, shown).on_click(move |_, _, cx| {
                    let value = (!name.is_empty()).then(|| Value::String(name.clone()));
                    let _ = page.update(cx, |page, cx| page.write(&["theme".to_string()], value, cx));
                })));
            }
            let page = page.clone();
            list.child(h_flex().child(arc::button("import-theme", Variant::Secondary, "Import a theme").on_click(move |_, _, cx| {
                let picked = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: false, prompt: Some("Import".into()) });
                let page = page.clone();
                cx.spawn(async move |cx| {
                    let Ok(Ok(Some(paths))) = picked.await else { return };
                    let Some(file) = paths.into_iter().next() else { return };
                    let _ = page.update(cx, |page, cx| page.import_theme(&file, cx));
                })
                .detach();
            })))
        })
        .id("themes")
        .keywords(["theme", "vscode", "ghostty", "color"]);
        SettingPage::new("Appearance")
            .group(SettingGroup::new().item(appearance))
            .group(SettingGroup::new().title("Theme").description("A VS Code theme (.json) or a Ghostty theme file. An imported theme brings its own light or dark.").item(themes))
    }

    /// Imports the theme at `file` and picks it.
    fn import_theme(&mut self, file: &std::path::Path, cx: &mut Context<SettingsPage>) {
        let root = self.store.borrow().root.clone();
        match crate::ui::themes::import(file, &root) {
            Ok(name) => self.write(&["theme".to_string()], Some(Value::String(name)), cx),
            Err(error) => {
                self.error = Some(error.into());
                cx.notify();
            }
        }
    }

    /// The variables every agent gets, at the page's scope: a project's win over the device's.
    fn variables(&self, layers: &Rc<Vec<Layer>>, cx: &Context<SettingsPage>) -> SettingPage {
        let key = Key { path: vec!["env".to_string()], default: json!({}), choices: Vec::new() };
        let item = self.item(&key, layers, cx);
        let note = "KEY=value pairs, comma separated. A value keychain:<service> is read from the login Keychain and op://vault/item/field from 1Password when the agent starts; neither is written to the session log.";
        SettingPage::new("Environment").group(SettingGroup::new().description(note).item(item))
    }

    /// The MCP servers every agent session gets in \`session/new\`: a command line, or an http URL.
    fn mcp_servers(&self, layers: &Rc<Vec<Layer>>, cx: &Context<SettingsPage>) -> SettingPage {
        let servers = layers.iter().find_map(|(_, layer)| set(layer, "/mcp_servers")).and_then(Value::as_array).cloned().unwrap_or_default();
        let page = cx.entity().downgrade();
        let list = SettingItem::render(move |_, window, cx| {
            let mut list = v_flex().w_full().gap_1().text_size(TEXT);
            for (at, server) in servers.iter().enumerate() {
                let remove = {
                    let page = page.clone();
                    move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                        let _ = page.update(cx, |page, cx| page.remove_mcp_server(at, cx));
                    }
                };
                let target = server["url"].as_str().map(str::to_string).unwrap_or_else(|| {
                    let args = server["args"].as_array().into_iter().flatten().map(text);
                    std::iter::once(text(&server["command"])).chain(args).collect::<Vec<_>>().join(" ")
                });
                list = list.child(
                    h_flex()
                        .gap_2()
                        .child(div().font_semibold().child(text(&server["name"])))
                        .child(div().flex_1().min_w_0().truncate().font_family(cx.theme().mono_font_family.clone()).child(target))
                        .child(arc::icon_button(("mcp-remove", at), Variant::Ghost, IconName::Close, "Remove server").on_click(remove)),
                );
            }
            let name = window.use_keyed_state("new-mcp-name", cx, |window, cx| gpui_kit::component::input::InputState::new(window, cx).placeholder("Name"));
            let target = window.use_keyed_state("new-mcp-target", cx, |window, cx| gpui_kit::component::input::InputState::new(window, cx).placeholder("Command and arguments, or an http URL"));
            let add = {
                let (page, name, target) = (page.clone(), name.clone(), target.clone());
                move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                    let server = mcp_server(name.read(cx).value().trim(), target.read(cx).value().trim());
                    let _ = page.update(cx, |page, cx| page.add_mcp_server(server, cx));
                }
            };
            list.child(
                h_flex()
                    .gap_1()
                    .child(div().w_32().child(gpui_kit::component::input::Input::new(&name)))
                    .child(div().flex_1().child(gpui_kit::component::input::Input::new(&target)))
                    .child(arc::button("add-mcp-server", Variant::Secondary, "Add server").on_click(add)),
            )
        })
        .id("mcp-servers")
        .keywords(["mcp", "server"]);
        SettingPage::new("MCP servers").group(SettingGroup::new().description("Given to every agent session that speaks ACP when it starts.").item(list))
    }

    fn mcp_servers_set(&self) -> Vec<Value> {
        let layers = self.layers();
        layers.iter().find_map(|(_, layer)| set(layer, "/mcp_servers")).and_then(Value::as_array).cloned().unwrap_or_default()
    }

    fn add_mcp_server(&mut self, server: Result<Value, String>, cx: &mut Context<SettingsPage>) {
        let server = match server {
            Ok(server) => server,
            Err(error) => {
                self.error = Some(error.into());
                return cx.notify();
            }
        };
        let mut servers = self.mcp_servers_set();
        servers.retain(|known| known["name"] != server["name"]);
        servers.push(server);
        self.write(&["mcp_servers".to_string()], Some(Value::Array(servers)), cx);
    }

    fn remove_mcp_server(&mut self, at: usize, cx: &mut Context<SettingsPage>) {
        let mut servers = self.mcp_servers_set();
        if at < servers.len() {
            servers.remove(at);
        }
        self.write(&["mcp_servers".to_string()], if servers.is_empty() { None } else { Some(Value::Array(servers)) }, cx);
    }
}

/// ACP's \`McpServer\` for \`name\` and what was typed for it: an http server for a URL, else a command line split on
/// whitespace.
fn mcp_server(name: &str, target: &str) -> Result<Value, String> {
    if name.is_empty() || target.is_empty() {
        return Err("An MCP server needs a name and a command or URL.".into());
    }
    if target.starts_with("http://") || target.starts_with("https://") {
        return Ok(json!({"type": "http", "name": name, "url": target, "headers": []}));
    }
    let mut words = target.split_whitespace();
    let command = words.next().expect("target is not empty");
    Ok(json!({"name": name, "command": command, "args": words.collect::<Vec<_>>(), "env": []}))
}

/// Every leaf key of `Settings` under its page title, read from the serialized defaults.
fn schema(defaults: &Value) -> Vec<(String, Vec<Key>)> {
    let mut general = Vec::new();
    let mut groups = Vec::new();
    for (name, value) in defaults.as_object().expect("Settings serialize to an object") {
        if OWN_PAGES.contains(&name.as_str()) {
            continue;
        }
        let mut keys = Vec::new();
        leaves(vec![name.clone()], value, defaults, &mut keys);
        if value.is_object() {
            groups.push((label(name), keys));
        } else {
            general.extend(keys);
        }
    }
    groups.insert(0, ("General".to_string(), general));
    groups
}

fn leaves(path: Vec<String>, value: &Value, defaults: &Value, keys: &mut Vec<Key>) {
    if let Value::Object(object) = value {
        for (name, value) in object {
            leaves([path.clone(), vec![name.clone()]].concat(), value, defaults, keys);
        }
        return;
    }
    let choices = if value.is_string() { choices(&path, defaults) } else { Vec::new() };
    keys.push(Key { path, default: value.clone(), choices });
}

/// The values of an enum key, read from serde's error for a value no variant has: "expected one of `all`, `failed`".
fn choices(path: &[String], defaults: &Value) -> Vec<String> {
    let mut probe = defaults.clone();
    let pointer: String = path.iter().map(|key| format!("/{key}")).collect();
    *probe.pointer_mut(&pointer).expect("the key is in the defaults") = Value::String("\u{1}".into());
    let Err(error) = serde_json::from_value::<Settings>(probe) else { return Vec::new() };
    let error = error.to_string();
    let Some((_, expected)) = error.split_once("unknown variant").and_then(|(_, rest)| rest.split_once("expected")) else { return Vec::new() };
    expected.split('`').skip(1).step_by(2).map(str::to_string).collect()
}

/// The value at `pointer` when `layer` sets it.
fn set<'a>(layer: &'a Value, pointer: &str) -> Option<&'a Value> {
    layer.pointer(pointer).filter(|value| !value.is_null())
}

/// Where the value at `pointer` comes from: the scope's own layer overrides the first layer under it that sets the key,
/// or the key is inherited from that layer.
fn marker(pointer: &str, layers: &[Layer]) -> String {
    let ((own_name, own), below) = layers.split_first().expect("the scope's own layer");
    let inherited = below.iter().find_map(|(name, layer)| set(layer, pointer).map(|value| (name, value)));
    match (set(own, pointer), inherited) {
        (Some(_), Some((name, _))) => format!("Overrides {name}"),
        (Some(_), None) => format!("Set in {own_name}"),
        (None, Some((name, value))) => match text(value) {
            empty if empty.is_empty() => format!("Empty, from {name}"),
            shown => format!("{shown}, from {name}"),
        },
        (None, None) => "Not set".to_string(),
    }
}

/// A key's name as a label: `branchPrefix` and `branch_prefix` are "Branch prefix".
fn label(key: &str) -> String {
    let mut words = String::new();
    for character in key.chars() {
        match character {
            '_' => words.push(' '),
            upper if upper.is_uppercase() => {
                words.push(' ');
                words.extend(upper.to_lowercase());
            }
            other => words.push(other),
        }
    }
    let mut characters = words.chars();
    characters.next().map(|first| first.to_uppercase().chain(characters).collect()).unwrap_or_default()
}

fn text(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Array(items) => items.iter().map(text).collect::<Vec<_>>().join(", "),
        Value::Object(variables) => variables.iter().map(|(key, value)| format!("{key}={}", text(value))).collect::<Vec<_>>().join(", "),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

/// Typed text as the value it sets, in the shape of the key's `default`: a comma list, `KEY=value` pairs, or text.
/// None when empty, so the layers under it show through.
fn parse(typed: &str, default: &Value) -> Option<Value> {
    if typed.trim().is_empty() {
        return None;
    }
    let items = typed.split(',').map(str::trim).filter(|item| !item.is_empty());
    match default {
        Value::Array(_) => Some(items.map(|item| Value::String(item.to_string())).collect()),
        Value::Object(_) => Some(Value::Object(items.filter_map(|item| item.split_once('=')).map(|(key, value)| (key.trim().to_string(), Value::String(value.trim().to_string()))).collect())),
        _ => Some(Value::String(typed.to_string())),
    }
}

impl Render for SettingsPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<SettingsPage>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let layers = Rc::new(self.layers());
        let mut panel = SettingsPanel::new("settings");
        for (title, keys) in &self.groups {
            panel = panel.page(SettingPage::new(title.clone()).group(SettingGroup::new().items(keys.iter().map(|key| self.item(key, &layers, cx)))));
        }
        panel = panel.page(self.variables(&layers, cx)).page(self.mcp_servers(&layers, cx));
        if self.scope().is_none() {
            panel = panel.page(self.appearance(&layers, cx)).page(self.agents(&layers, cx)).page(self.shortcuts(cx));
        }
        panel = panel.page(self.diagnostics(cx));
        let notice = match self.scope() {
            Some(project) => format!("Saved for {} only. These win over settings.json and the repo's agent.json.", name_of(project)),
            None => "Saved in settings.json on this device. A project's own settings win over these.".to_string(),
        };
        let scope = |id: &'static str, label: String, project_scope: bool| {
            let variant = if self.project_scope == project_scope { Variant::Secondary } else { Variant::Ghost };
            arc::button(id, variant, label).on_click(cx.listener(move |this, _, _, cx| this.set_scope(project_scope, cx)))
        };
        let header = h_flex()
            .gap_2()
            .child(div().flex_1().text_lg().font_semibold().child("Settings"))
            .child(scope("scope-device", "This device".to_string(), false))
            .when_some(self.project.as_deref(), |row, project| row.child(scope("scope-project", name_of(project), true)))
            .child(arc::button("close-settings", Variant::Ghost, "Done").on_click(cx.listener(|_, _, _, cx| cx.emit(SettingsEvent::Close))));
        v_flex()
            .id("settings-page")
            .size_full()
            .p_4()
            .gap_2()
            .child(header)
            .child(div().text_size(TEXT).text_color(theme.muted_foreground).child(notice))
            .when_some(self.error.clone(), |this, error| this.child(div().text_xs().text_color(theme.danger).child(error)))
            .child(div().flex_1().min_h_0().child(panel))
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{AppContext as _, TestAppContext, px, size};
    use serde_json::json;

    use super::{SettingsPage, marker};
    use crate::store::Store;

    fn open(name: &str, cx: &mut TestAppContext) -> (Rc<RefCell<Store>>, String, gpui_kit::Entity<SettingsPage>, gpui_kit::AnyWindowHandle) {
        cx.update(gpui_kit::init);
        let root = std::env::temp_dir().join(format!("ade-m7-settings-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let project = root.join("repo");
        std::fs::create_dir_all(&project).unwrap();
        let path = project.to_string_lossy().into_owned();
        let store = Rc::new(RefCell::new(Store::open(&root.join("app")).unwrap()));
        let mut page = None;
        let window = cx.open_window(size(px(1000.), px(700.)), |window, cx| {
            let view = cx.new(|cx| SettingsPage::new(store.clone(), Some(path.clone()), cx));
            page = Some(view.clone());
            gpui_kit::base::Root::new(view, window, cx)
        });
        (store, path, page.unwrap(), window.into())
    }

    #[gpui_kit::test]
    fn a_key_set_at_project_scope_is_marked_as_overriding_settings_json(cx: &mut TestAppContext) {
        let (store, path, page, window) = open("override", cx);
        store.borrow_mut().change_settings(None, |settings| settings.hibernate_minutes = 120).unwrap();
        let marked = |cx: &mut TestAppContext| page.read_with(cx, |page, _| marker("/hibernate_minutes", &page.layers()));
        assert_eq!(marked(cx), "120, from settings.json");
        page.update(cx, |page, cx| page.write(&["hibernate_minutes".to_string()], Some(json!(5)), cx));
        assert_eq!(marked(cx), "Overrides settings.json");
        assert_eq!(store.borrow().settings(Some(&path)).hibernate_minutes, 5);
        assert_eq!(store.borrow().settings(None).hibernate_minutes, 120, "a project-scope write reached settings.json");
        cx.update_window(window, |_, window, cx| window.render_frame(cx)).unwrap();
    }

    #[gpui_kit::test]
    fn the_pages_come_from_the_settings_schema_with_enum_choices(cx: &mut TestAppContext) {
        let (_, _, page, _) = open("schema", cx);
        page.read_with(cx, |page, _| {
            let titles: Vec<&str> = page.groups.iter().map(|(title, _)| title.as_str()).collect();
            assert!(titles.starts_with(&["General"]) && titles.contains(&"Worktree") && titles.contains(&"Scripts") && titles.contains(&"Notifications"), "{titles:?}");
            let key = |pointer: &str| page.groups.iter().flat_map(|(_, keys)| keys).find(|key| key.pointer() == pointer).unwrap_or_else(|| panic!("no key {pointer}"));
            assert_eq!(key("/tool_calls").choices, ["all", "failed", "none", "zen"]);
            assert!(key("/worktree/startFrom").choices.is_empty());
        });
    }

    #[gpui_kit::test]
    fn the_recorder_binds_the_next_key_press_and_escape_cancels(cx: &mut TestAppContext) {
        let (store, _, page, window) = open("recorder", cx);
        page.update(cx, |page, cx| page.set_scope(false, cx));
        cx.update_window(window, |_, window, cx| window.render_frame(cx)).unwrap();
        let id = crate::keys::COMMANDS.iter().find(|command| command.title == "Toggle sidebar").unwrap().id();
        page.update(cx, |page, cx| page.record(id, cx));
        cx.simulate_keystrokes(window, "escape");
        assert_eq!(page.read_with(cx, |page, _| page.recording), None);
        page.update(cx, |page, cx| page.record(id, cx));
        cx.simulate_keystrokes(window, "cmd-shift-y");
        let root = store.borrow().root.clone();
        assert_eq!(crate::keys::read(&root).get(id), Some(&Some("cmd-shift-y".to_string())));
    }
}
