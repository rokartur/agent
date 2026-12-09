//! The projects page: every project, the ones added from a folder without a session among them, and each project's
//! setting overrides, the first layer of the settings lookup. An empty field inherits; its placeholder shows what.

use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;

use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::list::ListItem;
use gpui_kit::component::{ActiveTheme as _, Sizable as _, StyledExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use serde_json::{Map, Value};

use crate::store::{Layers, Project, Settings, Store, repo_file};
use crate::ui::arc::{self, TEXT, Variant};

pub enum ProjectsEvent {
    /// A project was added or its overrides changed.
    Changed,
    Close,
}

impl EventEmitter<ProjectsEvent> for ProjectsPage {}

/// A setting a project can override here: its label, its key path in the settings, and whether it holds a number.
struct Field {
    label: &'static str,
    path: &'static [&'static str],
    number: bool,
}

const FIELDS: [Field; 5] = [
    Field { label: "Branch prefix", path: &["worktree", "branchPrefix"], number: false },
    Field { label: "Start from", path: &["worktree", "startFrom"], number: false },
    Field { label: "Setup script", path: &["scripts", "setup"], number: false },
    Field { label: "Cleanup script", path: &["scripts", "cleanup"], number: false },
    Field { label: "Release an idle agent after, in minutes", path: &["hibernate_minutes"], number: true },
];

pub struct ProjectsPage {
    store: Rc<RefCell<Store>>,
    selected: Option<String>,
    name: Entity<InputState>,
    /// One input per entry of `FIELDS`.
    fields: Vec<Entity<InputState>>,
    error: Option<SharedString>,
    _subscriptions: Vec<Subscription>,
}

impl ProjectsPage {
    pub fn new(store: Rc<RefCell<Store>>, selected: Option<String>, window: &mut Window, cx: &mut Context<ProjectsPage>) -> ProjectsPage {
        let name = cx.new(|cx| InputState::new(window, cx));
        let fields: Vec<Entity<InputState>> = FIELDS.iter().map(|_| cx.new(|cx| InputState::new(window, cx))).collect();
        let mut subscriptions = vec![cx.subscribe(&name, |this: &mut ProjectsPage, input, event: &InputEvent, cx| {
            if matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                let text = input.read(cx).value().to_string();
                this.save(None, &text, cx);
            }
        })];
        for (ix, input) in fields.iter().enumerate() {
            subscriptions.push(cx.subscribe(input, move |this: &mut ProjectsPage, input, event: &InputEvent, cx| {
                if matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                    let text = input.read(cx).value().to_string();
                    this.save(Some(ix), &text, cx);
                }
            }));
        }
        let mut page = ProjectsPage { store, selected: None, name, fields, error: None, _subscriptions: subscriptions };
        if let Some(project) = selected {
            page.select(project, window, cx);
        }
        page
    }

    /// Every project: the added ones and those with sessions, the scratch folder left out, by name.
    fn paths(&self) -> Vec<String> {
        let store = self.store.borrow();
        let scratch = crate::workspace::scratch_root(&store.root).to_string_lossy().into_owned();
        let mut paths: Vec<String> = store.projects().into_iter().map(|project| project.path).collect();
        paths.extend(store.sessions().into_iter().map(|meta| meta.project().to_string()));
        paths.retain(|path| *path != scratch && !path.is_empty());
        paths.sort_by_key(|path| (name_of(path).to_lowercase(), path.clone()));
        paths.dedup();
        paths
    }

    /// Adds the folder as a project, listed in the sidebar with no session, and shows its settings.
    pub fn add_project(&mut self, path: String, window: &mut Window, cx: &mut Context<ProjectsPage>) {
        if self.store.borrow().project(&path).is_none() {
            let saved = self.store.borrow_mut().save_project(Project { path: path.clone(), ..Project::default() });
            if let Err(error) = saved {
                self.error = Some(error.into());
                return cx.notify();
            }
            cx.emit(ProjectsEvent::Changed);
        }
        self.select(path, window, cx);
    }

    fn choose_folder(&mut self, window: &mut Window, cx: &mut Context<ProjectsPage>) {
        let picked = cx.prompt_for_paths(PathPromptOptions { files: false, directories: true, multiple: false, prompt: Some("Add project".into()) });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = picked.await else { return };
            let Some(folder) = paths.first().and_then(|path| path.canonicalize().ok()) else { return };
            let _ = this.update_in(cx, |this, window, cx| this.add_project(folder.to_string_lossy().into_owned(), window, cx));
        })
        .detach();
    }

    /// Shows `project`'s name and overrides in the fields, each placeholder the value it inherits.
    fn select(&mut self, project: String, window: &mut Window, cx: &mut Context<ProjectsPage>) {
        let (record, user) = {
            let store = self.store.borrow();
            (store.project(&project).unwrap_or_default(), store.layers(&project).user)
        };
        let path = std::path::Path::new(&project);
        let file = Layers { project: Value::Null, user: user.clone() }.over(path).and_then(|_| repo_file(path));
        self.error = file.as_ref().err().map(|error| error.clone().into());
        let file = file.unwrap_or_default();
        let defaults = serde_json::to_value(Settings::default()).expect("Settings serialize");
        self.name.update(cx, |input, cx| {
            input.set_value(record.name.clone(), window, cx);
            input.set_placeholder(name_of(&project), window, cx);
        });
        for (field, input) in FIELDS.iter().zip(&self.fields) {
            let shown = text_at(&record.settings, field.path);
            let below =
                [("settings.json", &user), ("agent.json", &file), ("default", &defaults)].into_iter().map(|(source, layer)| (source, text_at(layer, field.path))).find(|(_, text)| !text.is_empty());
            let placeholder = match below {
                Some((source, text)) => format!("{text}, from {source}"),
                None => "Not set".to_string(),
            };
            input.update(cx, |input, cx| {
                input.set_value(shown, window, cx);
                input.set_placeholder(placeholder, window, cx);
            });
        }
        self.selected = Some(project);
        cx.notify();
    }

    /// Writes the name, or the override of field `field`, of the selected project; empty text removes it.
    fn save(&mut self, field: Option<usize>, text: &str, cx: &mut Context<ProjectsPage>) {
        let Some(path) = self.selected.clone() else { return };
        let mut record = self.store.borrow().project(&path).unwrap_or(Project { path, ..Project::default() });
        let text = text.trim();
        // A blur on a field left as it was: no project record, no rebuilt pickers.
        let shown = match field {
            None => record.name.clone(),
            Some(ix) => text_at(&record.settings, FIELDS[ix].path),
        };
        if text == shown {
            return;
        }
        match field {
            None => record.name = text.to_string(),
            Some(ix) => {
                let field = &FIELDS[ix];
                let value = match (text.is_empty(), field.number) {
                    (true, _) => None,
                    (false, true) => match text.parse::<u64>() {
                        Ok(number) => Some(Value::from(number)),
                        Err(_) => {
                            self.error = Some(format!("{} takes a whole number.", field.label).into());
                            return cx.notify();
                        }
                    },
                    (false, false) => Some(Value::String(text.to_string())),
                };
                set_override(&mut record.settings, field.path, value);
            }
        }
        if self.store.borrow().project(&record.path).as_ref() == Some(&record) {
            return;
        }
        let saved = self.store.borrow_mut().save_project(record);
        self.error = saved.err().map(Into::into);
        cx.emit(ProjectsEvent::Changed);
        cx.notify();
    }
}

/// The last part of a project's path.
pub fn name_of(path: &str) -> String {
    path.rsplit('/').find(|part| !part.is_empty()).unwrap_or("/").to_string()
}

pub const NO_PROJECT: &str = "No project";

/// What the title bar and the sidebar call a project: scratch sessions belong to none.
pub fn label_of(path: &str, store_root: &Path) -> String {
    if Path::new(path) == crate::workspace::scratch_root(store_root) { NO_PROJECT.to_string() } else { name_of(path) }
}

/// The value at `path` in `settings` as the field shows it; empty when it is not set.
fn text_at(settings: &Value, path: &[&str]) -> String {
    let pointer: String = path.iter().map(|key| format!("/{key}")).collect();
    match settings.pointer(&pointer) {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Null) | None => String::new(),
        Some(value) => value.to_string(),
    }
}

/// Sets the key at `path` in the overrides to `value`, or removes it.
fn set_override(settings: &mut Value, path: &[&str], value: Option<Value>) {
    if !settings.is_object() {
        *settings = Value::Object(Map::new());
    }
    let (last, parents) = path.split_last().expect("a key path");
    let mut object = settings.as_object_mut().expect("made an object above");
    for key in parents {
        let child = object.entry(key.to_string()).or_insert_with(|| Value::Object(Map::new()));
        if !child.is_object() {
            *child = Value::Object(Map::new());
        }
        object = child.as_object_mut().expect("made an object above");
    }
    match value {
        Some(value) => object.insert(last.to_string(), value),
        None => object.remove(*last),
    };
}

impl Render for ProjectsPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<ProjectsPage>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let named: Vec<(String, String)> = {
            let store = self.store.borrow();
            self.paths().into_iter().map(|path| (store.project(&path).map(|project| project.name).filter(|name| !name.is_empty()).unwrap_or_else(|| name_of(&path)), path)).collect()
        };
        let rows = named.into_iter().map(|(name, path)| {
            let selected = self.selected.as_deref() == Some(path.as_str());
            let pick = path.clone();
            ListItem::new(SharedString::from(format!("project-{path}")))
                .selected(selected)
                .py_1()
                .child(v_flex().min_w_0().child(div().truncate().text_size(TEXT).child(name)).child(div().truncate().text_xs().text_color(theme.muted_foreground).child(path)))
                .on_click(cx.listener(move |this, _, window, cx| this.select(pick.clone(), window, cx)))
        });
        let header = h_flex()
            .gap_2()
            .child(div().flex_1().text_lg().font_semibold().child("Projects"))
            .child(arc::button("add-project", Variant::Secondary, "Add project").on_click(cx.listener(|this, _, window, cx| this.choose_folder(window, cx))))
            .child(arc::button("close-projects", Variant::Ghost, "Done").on_click(cx.listener(|_, _, _, cx| cx.emit(ProjectsEvent::Close))));
        let labeled = |label: &'static str, input: &Entity<InputState>| v_flex().gap_1().child(div().text_xs().text_color(theme.muted_foreground).child(label)).child(Input::new(input).small());
        let form = match &self.selected {
            Some(path) => v_flex()
                .flex_1()
                .min_w_0()
                .gap_3()
                .child(div().text_size(TEXT).font_medium().child(path.clone()))
                .child(labeled("Name", &self.name))
                .children(FIELDS.iter().zip(&self.fields).map(|(field, input)| labeled(field.label, input))),
            None => v_flex().flex_1().child(div().text_size(TEXT).text_color(theme.muted_foreground).child("Pick a project to change its settings, or add a folder.")),
        };
        v_flex()
            .id("projects-page")
            .size_full()
            .p_4()
            .gap_4()
            .child(header)
            .when_some(self.error.clone(), |this, error| this.child(div().text_xs().text_color(theme.danger).child(error)))
            .child(h_flex().flex_1().min_h_0().items_start().gap_4().child(v_flex().id("project-list").w_56().flex_none().max_h_full().overflow_y_scroll().gap_0p5().children(rows)).child(form))
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use gpui_kit::{AppContext as _, TestAppContext, px, size};

    use super::ProjectsPage;
    use crate::store::Store;
    use crate::ui::sidebar::Sidebar;

    #[gpui_kit::test]
    fn an_added_project_is_listed_without_a_session_and_its_override_wins_over_agent_json(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let root = std::env::temp_dir().join(format!("ade-projects-page-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let project = root.join("repo");
        std::fs::create_dir_all(&project).unwrap();
        std::fs::write(project.join("agent.json"), r#"{"worktree": {"branchPrefix": "repo/"}}"#).unwrap();
        let path = project.to_string_lossy().into_owned();
        let store = Rc::new(RefCell::new(Store::open(&root.join("app")).unwrap()));
        let mut page = None;
        let window = cx.open_window(size(px(900.), px(600.)), |window, cx| {
            let view = cx.new(|cx| ProjectsPage::new(store.clone(), None, window, cx));
            page = Some(view.clone());
            gpui_kit::base::Root::new(view, window, cx)
        });
        let page = page.unwrap();
        cx.update_window(window.into(), |_, window, cx| page.update(cx, |page, cx| page.add_project(path.clone(), window, cx))).unwrap();
        let sidebar = cx.new(|_| Sidebar::new(store.clone(), String::new()));
        assert_eq!(cx.update(|cx| sidebar.read(cx).project_titles()), std::slice::from_ref(&path));
        let prefix = |cx: &mut TestAppContext| cx.update(|_| store.borrow().settings(Some(&path)).worktree.branch_prefix);
        assert_eq!(prefix(cx), "repo/");
        page.update(cx, |page, cx| page.save(Some(0), "mine/", cx));
        assert_eq!(prefix(cx), "mine/");
        page.update(cx, |page, cx| page.save(Some(0), "", cx));
        assert_eq!(prefix(cx), "repo/", "an emptied field inherits again");
        assert_eq!(Store::open(&root.join("app")).unwrap().projects().len(), 1);
    }

    #[gpui_kit::test]
    fn leaving_a_field_unchanged_writes_no_project_record(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let root = std::env::temp_dir().join(format!("ade-m3-projects-blur-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let path = root.join("repo").to_string_lossy().into_owned();
        let store = Rc::new(RefCell::new(Store::open(&root.join("app")).unwrap()));
        let mut page = None;
        cx.open_window(size(px(900.), px(600.)), |window, cx| {
            let view = cx.new(|cx| ProjectsPage::new(store.clone(), Some(path.clone()), window, cx));
            page = Some(view.clone());
            gpui_kit::base::Root::new(view, window, cx)
        });
        let page = page.unwrap();
        page.update(cx, |page, cx| {
            page.save(None, "", cx);
            page.save(Some(0), " ", cx);
        });
        assert!(store.borrow().project(&path).is_none(), "a blur created a project record");
    }

    #[gpui_kit::test]
    fn an_unset_field_shows_the_value_it_inherits_and_where_from(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let root = std::env::temp_dir().join(format!("ade-m3-projects-inherited-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let project = root.join("repo");
        std::fs::create_dir_all(&project).unwrap();
        let path = project.to_string_lossy().into_owned();
        let store = Rc::new(RefCell::new(Store::open(&root.join("app")).unwrap()));
        let placeholder = |cx: &mut TestAppContext| {
            let mut page = None;
            cx.open_window(size(px(900.), px(600.)), |window, cx| {
                let view = cx.new(|cx| ProjectsPage::new(store.clone(), Some(path.clone()), window, cx));
                page = Some(view.clone());
                gpui_kit::base::Root::new(view, window, cx)
            });
            cx.update(|cx| page.unwrap().read(cx).fields[0].read(cx).presentation().placeholder().to_string())
        };
        assert_eq!(placeholder(cx), "ade/, from default");
        std::fs::write(project.join("agent.json"), r#"{"worktree": {"branchPrefix": "repo/"}}"#).unwrap();
        assert_eq!(placeholder(cx), "repo/, from agent.json");
        store.borrow_mut().change_settings(None, |settings| settings.worktree.branch_prefix = "me/".into()).unwrap();
        assert_eq!(placeholder(cx), "me/, from settings.json");
    }
}
