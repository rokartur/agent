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
use serde_json::Value;

use crate::keys;
use crate::store::{Layers, Settings, Store};
use crate::ui::arc::{self, TEXT, Variant};
use crate::ui::projects::name_of;

pub enum SettingsEvent {
    /// A setting was written.
    Changed,
    Close,
}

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
    _intercept: Subscription,
}

impl SettingsPage {
    pub fn new(store: Rc<RefCell<Store>>, project: Option<String>, cx: &mut Context<SettingsPage>) -> SettingsPage {
        let repo = project.as_deref().map(|project| crate::workspace::settings_layer(std::path::Path::new(project)));
        let error = repo.as_ref().and_then(|repo| repo.as_ref().err()).map(|error| error.clone().into());
        let defaults = serde_json::to_value(Settings::default()).expect("Settings serialize");
        let bindings = keys::read(&store.borrow().root);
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
            _intercept: intercept,
        }
    }

    /// The project whose override the page writes, None when it writes `settings.json`.
    fn scope(&self) -> Option<&str> {
        self.project.as_deref().filter(|_| self.project_scope)
    }

    fn layers(&self) -> Vec<Layer> {
        let Layers { project, user } = self.store.borrow().layers(self.project.as_deref().unwrap_or_default());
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
                let list = default.is_array();
                let shown = {
                    let (layers, pointer, page) = (layers.clone(), pointer.clone(), page.clone());
                    move |cx: &App| {
                        let own = set(&layers[0].1, &pointer).cloned();
                        let draft = page.upgrade().and_then(|page| page.read(cx).drafts.get(&pointer).cloned());
                        match draft {
                            Some(draft) if parse(&draft, list) == own => draft.into(),
                            _ => own.as_ref().map(text).unwrap_or_default().into(),
                        }
                    }
                };
                let typed = {
                    let (pointer, write) = (pointer.clone(), write.clone());
                    move |typed: SharedString, cx: &mut App| {
                        let _ = page.update(cx, |page, _| page.drafts.insert(pointer.clone(), typed.to_string()));
                        write(parse(&typed, list), cx);
                    }
                };
                SettingItem::new(title, SettingField::input(shown, typed).on_reset(dirty, reset))
            }
        };
        item.id(SharedString::from(format!("setting-{pointer}"))).keywords([pointer.clone()]).description(marker(&pointer, layers))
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
}

/// Every leaf key of `Settings` under its page title, read from the serialized defaults.
fn schema(defaults: &Value) -> Vec<(String, Vec<Key>)> {
    let mut general = Vec::new();
    let mut groups = Vec::new();
    for (name, value) in defaults.as_object().expect("Settings serialize to an object") {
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
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

/// Typed text as the value it sets: None when empty, so the layers under it show through.
fn parse(typed: &str, list: bool) -> Option<Value> {
    if typed.trim().is_empty() {
        return None;
    }
    if !list {
        return Some(Value::String(typed.to_string()));
    }
    Some(typed.split(',').map(str::trim).filter(|item| !item.is_empty()).map(|item| Value::String(item.to_string())).collect())
}

impl Render for SettingsPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<SettingsPage>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let layers = Rc::new(self.layers());
        let mut panel = SettingsPanel::new("settings");
        for (title, keys) in &self.groups {
            panel = panel.page(SettingPage::new(title.clone()).group(SettingGroup::new().items(keys.iter().map(|key| self.item(key, &layers, cx)))));
        }
        if self.scope().is_none() {
            panel = panel.page(self.shortcuts(cx));
        }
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
