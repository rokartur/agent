//! The projects page: every project, the ones added from a folder without a session among them, and each project's
//! setting overrides, the first layer of the settings lookup. An empty field inherits; its placeholder shows what.

use std::cell::RefCell;
use std::rc::Rc;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::list::ListItem;
use gpui_kit::component::{ActiveTheme as _, StyledExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use ade_core::projects::{FIELDS, form, save};
pub use ade_core::projects::{NO_PROJECT, label_of, name_of, named};

use crate::store::Store;
use crate::ui::{self, TEXT, Variant};

pub enum ProjectsEvent {
    /// A project was added or its overrides changed.
    Changed,
    Close,
}

impl EventEmitter<ProjectsEvent> for ProjectsPage {}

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

    /// Adds the folder as a project, listed in the sidebar with no session, and shows its settings.
    pub fn add_project(&mut self, path: String, window: &mut Window, cx: &mut Context<ProjectsPage>) {
        let added = ade_core::projects::add(&mut self.store.borrow_mut(), &path);
        match added {
            Ok(true) => cx.emit(ProjectsEvent::Changed),
            Ok(false) => {}
            Err(error) => {
                self.error = Some(error.into());
                return cx.notify();
            }
        }
        self.select(path, window, cx);
    }

    fn choose_folder(&mut self, window: &mut Window, cx: &mut Context<ProjectsPage>) {
        let picked = cx.prompt_for_paths(PathPromptOptions { files: false, directories: true, multiple: false, prompt: Some("Add project".into()) });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = picked.await else { return };
            let Some(folder) = paths.first().and_then(|path| ade_core::workspace::canonicalize(path).ok()) else { return };
            let _ = this.update_in(cx, |this, window, cx| this.add_project(folder.to_string_lossy().into_owned(), window, cx));
        })
        .detach();
    }

    /// Shows `project`'s name and overrides in the fields, each placeholder the value it inherits.
    fn select(&mut self, project: String, window: &mut Window, cx: &mut Context<ProjectsPage>) {
        let form = form(&self.store.borrow(), &project);
        self.error = form.error.map(Into::into);
        self.name.update(cx, |input, cx| {
            input.set_value(form.name, window, cx);
            input.set_placeholder(form.name_placeholder, window, cx);
        });
        for (field, input) in form.fields.into_iter().zip(&self.fields) {
            input.update(cx, |input, cx| {
                input.set_value(field.value, window, cx);
                input.set_placeholder(field.placeholder, window, cx);
            });
        }
        self.selected = Some(project);
        cx.notify();
    }

    /// Writes the name, or the override of field `field`, of the selected project; empty text removes it.
    fn save(&mut self, field: Option<usize>, text: &str, cx: &mut Context<ProjectsPage>) {
        let Some(path) = self.selected.clone() else { return };
        let saved = save(&mut self.store.borrow_mut(), &path, field, text);
        match saved {
            Ok(false) => return,
            Ok(true) => {
                self.error = None;
                cx.emit(ProjectsEvent::Changed);
            }
            Err(error) => self.error = Some(error.into()),
        }
        cx.notify();
    }
}

impl Render for ProjectsPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<ProjectsPage>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let named = named(&self.store.borrow());
        let rows = named.into_iter().map(|(name, path)| {
            let selected = self.selected.as_deref() == Some(path.as_str());
            let pick = path.clone();
            ListItem::new(SharedString::from(format!("project-{path}")))
                .selected(selected)
                .py_1()
                .child(v_flex().min_w_0().child(div().truncate().text_size(TEXT).child(name)).child(div().truncate().text_xs().text_color(theme.muted_foreground).child(path)))
                .on_click(cx.listener(move |this, _, window, cx| this.select(pick.clone(), window, cx)))
        });
        let header = ui::page_header("Projects")
            .child(ui::button("add-project", Variant::Secondary, "Add project").on_click(cx.listener(|this, _, window, cx| this.choose_folder(window, cx))))
            .child(ui::button("close-projects", Variant::Ghost, "Done").on_click(cx.listener(|_, _, _, cx| cx.emit(ProjectsEvent::Close))));
        let labeled = |label: &'static str, input: &Entity<InputState>| v_flex().gap_1().child(div().text_xs().text_color(theme.muted_foreground).child(label)).child(ui::input(input));
        let form = match &self.selected {
            Some(path) => v_flex()
                .flex_1()
                .min_w_0()
                .max_w(ui::FORM_WIDTH)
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
            .gap_3()
            .child(header)
            .when_some(self.error.clone(), |this, error| this.child(ui::Alert::new("projects-error", ui::Tone::Danger, error)))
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
        let sidebar = cx.new(|cx| {
            let mut sidebar = Sidebar::new(store.clone(), String::new(), cx);
            sidebar.by_project = true;
            sidebar
        });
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
