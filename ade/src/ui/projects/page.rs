//! The Projects page: every project the sidebar lists, a folder added as one, and what the chosen project sets for
//! itself. An empty field inherits, and its placeholder says what and from where; a field is written when it loses the
//! focus (`projects-page.tsx`).

use ade_core::projects::Form;
use ade_host::projects::{self as api, Folders, ProjectEntry};
use gpui_kit::component::input::InputEvent;
use gpui_kit::component::scroll::ScrollbarAxis;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Div, Entity, FocusHandle, Focusable, FontWeight, SharedString, Subscription, Window, div, px};

use super::icon::IconPicker;
use super::inventory::Inventory;
use super::raw::{Details, Text, alert, heading, mono, note, row, small, small_button, status};
use crate::host;
use crate::look::{look, text};
use crate::query::{self, Held};
use crate::ui::data;
use crate::ui::kit::button::{Button, Variant};
use crate::ui::kit::input::Input;
use crate::ui::kit::native_check::NativeCheck;
use crate::ui::kit::scroll_area::ScrollArea;
use crate::ui::nav::{Go, go, shown};

/// Page::Projects.
pub struct ProjectsPage {
    focus: FocusHandle,
    folder: Text,
    list: Held<Vec<ProjectEntry>>,
    archive: Held<Vec<ProjectEntry>>,
    chosen: Option<Chosen>,
    archiving: bool,
    error: Option<SharedString>,
    _watching: Vec<Subscription>,
}

/// The project whose settings show.
struct Chosen {
    path: String,
    form: Held<Form>,
    icon: Option<Entity<IconPicker>>,
    /// The name, then one for each field of the form.
    fields: Vec<Text>,
    folders: Entity<ProjectFolders>,
    worktrees: Option<Entity<Inventory>>,
    _watching: Subscription,
}

impl ProjectsPage {
    pub fn new(window: &mut Window, cx: &mut Context<ProjectsPage>) -> ProjectsPage {
        let list = data::projects(cx);
        let archive = query::blocking("projects/archive", |app| Ok(api::projects(app.state(), Some(true))), cx);
        let watching = vec![query::watch(&list, cx), query::watch(&archive, cx)];
        let folder = Text::new("", "", window, cx, |_, _, _, _, cx| cx.notify());
        let mut page = ProjectsPage { focus: cx.focus_handle(), folder, list, archive, chosen: None, archiving: false, error: None, _watching: watching };
        // It starts at the project in front.
        let front = shown(window, cx).read(cx).session.clone().and_then(|id| data::session(&id, cx)).filter(|session| !crate::ui::navigation::is_scratch(&session.project));
        if let Some(session) = front {
            page.choose(session.project, window, cx);
        }
        page
    }

    fn choose(&mut self, path: String, window: &mut Window, cx: &mut Context<ProjectsPage>) {
        let of = path.clone();
        let key = format!("project-form/{path}");
        query::invalidate(&key, cx);
        let form = query::blocking(key, move |app| Ok(api::project_form(app.state(), of.clone())), cx);
        let watching = cx.observe_in(&*form, window, |page, _, window, cx| {
            page.fill(window, cx);
            cx.notify();
        });
        let folders = cx.new(|cx| ProjectFolders::new(path.clone(), window, cx));
        self.chosen = Some(Chosen { path, form, icon: None, fields: Vec::new(), folders, worktrees: None, _watching: watching });
        self.fill(window, cx);
        cx.notify();
    }

    /// Makes the fields once the form is read; a field that is written later keeps what the user typed.
    fn fill(&mut self, window: &mut Window, cx: &mut Context<ProjectsPage>) {
        let Some(chosen) = self.chosen.as_mut().filter(|chosen| chosen.fields.is_empty()) else { return };
        let Some(form) = chosen.form.data(cx).cloned() else { return };
        let name = (form.name.clone(), form.name_placeholder.clone());
        let rest = form.fields.iter().map(|field| (field.value.clone(), field.placeholder.clone()));
        chosen.fields = std::iter::once(name)
            .chain(rest)
            .enumerate()
            .map(|(at, (value, placeholder))| {
                Text::new(value, placeholder, window, cx, move |page: &mut ProjectsPage, event, value, _, cx| {
                    if matches!(event, InputEvent::Blur | InputEvent::PressEnter { .. }) {
                        page.save(at.checked_sub(1).map(|at| at as u32), value.to_string(), cx);
                    }
                })
            })
            .collect();
        let label = if form.name.is_empty() { form.name_placeholder.clone() } else { form.name.clone() };
        chosen.icon = Some(cx.new(|cx| IconPicker::new(chosen.path.clone(), label, window, cx)));
    }

    fn changed(cx: &mut App) {
        for key in [data::PROJECTS, "project-form", data::SIDEBAR] {
            query::invalidate(key, cx);
        }
    }

    fn save(&mut self, field: Option<u32>, text: String, cx: &mut Context<ProjectsPage>) {
        let Some(path) = self.chosen.as_ref().map(|chosen| chosen.path.clone()) else { return };
        let work = host::blocking(move |app| api::save_project_field(app.state(), path, field, text), cx);
        cx.spawn(async move |this, cx| {
            let saved = work.await;
            let _ = this.update(cx, |page, cx| {
                if saved == Ok(true) {
                    ProjectsPage::changed(cx);
                }
                page.error = saved.err().map(Into::into);
                cx.notify();
            });
        })
        .detach();
    }

    fn add(&mut self, window: &mut Window, cx: &mut Context<ProjectsPage>) {
        let folder = self.folder.value(cx).to_string();
        let work = host::call(move |app| async move { api::add_project(app.state(), folder).await }, cx);
        cx.spawn_in(window, async move |this, cx| {
            let added = work.await;
            let _ = this.update_in(cx, |page, window, cx| {
                match added {
                    Ok(path) => {
                        page.choose(path, window, cx);
                        page.folder.set("", window, cx);
                        page.error = None;
                    }
                    Err(error) => page.error = Some(error.into()),
                }
                ProjectsPage::changed(cx);
                cx.notify();
            });
        })
        .detach();
    }

    fn set_archived(&mut self, path: String, archived: bool, cx: &mut Context<ProjectsPage>) {
        (self.archiving, self.error) = (true, None);
        cx.notify();
        let work = host::blocking(move |app| api::set_project_archived(app.state(), path, archived), cx);
        cx.spawn(async move |this, cx| {
            let done = work.await;
            let _ = this.update(cx, |page, cx| {
                page.archiving = false;
                match done {
                    Ok(_) => ProjectsPage::changed(cx),
                    Err(error) => page.error = Some(error.into()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn projects(&self, window: &mut Window, cx: &mut Context<ProjectsPage>) -> impl IntoElement + use<> {
        let secondary = look(cx).text_secondary;
        let chosen = self.chosen.as_ref().map(|chosen| chosen.path.clone());
        let lists: Vec<_> = [self.list.clone(), self.archive.clone()]
            .into_iter()
            .enumerate()
            .map(|(index, held)| {
                let projects = held.data(cx).cloned();
                let heading = (index == 1 && projects.as_ref().is_some_and(|projects| !projects.is_empty())).then(|| note(heading(2, "Archived projects", div()), cx).px(px(8.)).pt(px(12.)));
                let error = held.error(cx).cloned().map(|error| div().id(("unread", index)).role(gpui_kit::Role::Alert).child(error));
                let rows: Vec<_> = projects
                    .iter()
                    .flat_map(|projects| projects.iter())
                    .enumerate()
                    .map(|(at, project)| {
                        let path = project.path.clone();
                        row((if index == 0 { "project" } else { "archived" }, at), project.name.clone(), chosen.as_ref() == Some(&path), false, window, cx)
                            .aria_toggled((chosen.as_ref() == Some(&path)).into())
                            .flex_col()
                            .items_stretch()
                            .child(div().truncate().child(project.name.clone()))
                            .child(text(div(), 400, 12., 16.).truncate().text_color(secondary).child(project.path.clone()))
                            .on_click(cx.listener(move |page, _, window, cx| page.choose(path.clone(), window, cx)))
                    })
                    .collect();
                div().flex().flex_col().gap(px(2.)).children(heading).children(error).children(rows)
            })
            .collect();
        let list = ScrollArea::plain("project-list", ScrollbarAxis::Vertical).size_full().child(div().flex().flex_col().gap(px(2.)).children(lists));
        div().id("project-navigation").role(gpui_kit::Role::Navigation).aria_label("Project list").w(px(224.)).flex_none().child(list)
    }

    fn form(&self, chosen: &Chosen, form: &Form, cx: &mut Context<ProjectsPage>) -> impl IntoElement + use<> {
        let path = chosen.path.clone();
        let holds = |held: &Held<Vec<ProjectEntry>>| held.data(cx).map(|projects| projects.iter().any(|project| project.path == path));
        let archived = holds(&self.archive);
        let archive = archived.filter(|archived| *archived || holds(&self.list) == Some(true)).map(|archived| {
            let about = format!("{} Files and sessions are kept.", if archived { "Hidden from project pickers." } else { "Archive to hide this project from pickers." });
            let path = path.clone();
            let toggle = Button::new("archive")
                .variant(Variant::Secondary)
                .label(if archived { "Unarchive project" } else { "Archive project" })
                .disabled(self.archiving)
                .on_click(cx.listener(move |page, _, _, cx| page.set_archived(path.clone(), !archived, cx)));
            div().flex().items_center().justify_between().gap(px(12.)).child(note(about, cx).min_w_0()).child(toggle)
        });
        let labels = std::iter::once("Name".to_string()).chain(form.fields.iter().map(|field| field.label.clone()));
        let fields: Vec<_> = labels.zip(&chosen.fields).map(|(label, field)| Input::new(&field.state, label).labelled()).collect();
        let (this, of) = (cx.entity(), path.clone());
        let worktrees = Details::new("project-worktrees", "Worktrees and script approvals", move |_, cx| {
            this.update(cx, |page, cx| -> Option<Entity<Inventory>> {
                let chosen = page.chosen.as_mut().filter(|chosen| chosen.path == of)?;
                Some(chosen.worktrees.get_or_insert_with(|| cx.new(|cx| Inventory::new(of.clone(), cx))).clone())
            })
            .map_or_else(|| div().into_any_element(), IntoElement::into_any_element)
        })
        .strong();
        let content = div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .pr(px(8.))
            .child(small(div()).font_weight(FontWeight::MEDIUM).child(path.clone()))
            .children(chosen.icon.clone())
            .children(archive)
            .children(fields)
            .child(chosen.folders.clone())
            .child(small(div()).pb(px(24.)).child(worktrees));
        ScrollArea::plain(SharedString::from(format!("form-{path}")), ScrollbarAxis::Vertical).name(path).max_w(px(576.)).min_w_0().flex_1().child(content)
    }
}

impl Focusable for ProjectsPage {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl crate::ui::tabs::TabContent for ProjectsPage {}

impl Render for ProjectsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<ProjectsPage>) -> impl IntoElement {
        let look = look(cx);
        let (danger, secondary) = (look.danger, look.text_secondary);
        let empty = self.folder.value(cx).trim().is_empty();
        let form = self.chosen.as_ref().and_then(|chosen| chosen.form.data(cx).cloned());
        let error = self.error.clone().or_else(|| form.as_ref().and_then(|form| form.error.clone().map(Into::into)));
        let add = Button::new("add-project").variant(Variant::Secondary).label("Add project").disabled(empty).on_click(cx.listener(|page, _, window, cx| page.add(window, cx)));
        let done = Button::new("done").variant(Variant::Ghost).label("Done").on_click(|_, window, cx| go(Go::Panes, window, cx));
        let header = div()
            .flex()
            .items_end()
            .gap(px(8.))
            .child(heading(1, "Projects", text(div(), 500, 18., 28.).flex_1()))
            .child(div().w(px(384.)).child(Input::new(&self.folder.state, "Folder").labelled()))
            .child(add)
            .child(done);
        let content: AnyElement = match (&self.chosen, &form) {
            (Some(chosen), Some(form)) => self.form(chosen, form, cx).into_any_element(),
            _ => small(div()).text_color(secondary).child("Pick a project to change its settings, or add a folder.").into_any_element(),
        };
        div()
            .id("projects")
            .role(gpui_kit::Role::Region)
            .aria_label("Projects")
            .track_focus(&self.focus)
            .size_full()
            .flex()
            .flex_col()
            .gap(px(12.))
            .p(px(16.))
            .child(header)
            .children(error.map(|error| small(div()).text_color(danger).child(error)))
            .child(div().flex().min_h_0().flex_1().gap(px(16.)).child(self.projects(window, cx)).child(content))
    }
}

enum Change {
    Preview(String),
    Add(Vec<String>),
    Remove(String),
}

/// The folders a project works over besides its own.
struct ProjectFolders {
    project: String,
    /// Asked for once the list was opened.
    folders: Option<Held<Folders>>,
    path: Text,
    preview: Option<Folders>,
    selected: Vec<String>,
    busy: bool,
    error: Option<SharedString>,
    _watching: Option<Subscription>,
}

impl ProjectFolders {
    fn new(project: String, window: &mut Window, cx: &mut Context<ProjectFolders>) -> ProjectFolders {
        let path = Text::new("", "", window, cx, |folders: &mut ProjectFolders, event, _, _, cx| {
            if matches!(event, InputEvent::Change) {
                (folders.preview, folders.error) = (None, None);
                cx.notify();
            }
        });
        ProjectFolders { project, folders: None, path, preview: None, selected: Vec::new(), busy: false, error: None, _watching: None }
    }

    fn change(&mut self, change: Change, window: &mut Window, cx: &mut Context<ProjectFolders>) {
        (self.busy, self.error) = (true, None);
        cx.notify();
        let project = self.project.clone();
        let previewed = matches!(change, Change::Preview(_));
        let work = host::call(
            move |app| async move {
                let (preview, add, remove) = match change {
                    Change::Preview(path) => (Some(path), None, None),
                    Change::Add(paths) => (None, Some(paths), None),
                    Change::Remove(path) => (None, None, Some(path)),
                };
                api::project_folders(app.state(), project, preview, add, remove).await
            },
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            let result = work.await;
            let _ = this.update_in(cx, |folders, window, cx| {
                folders.busy = false;
                cx.notify();
                match result {
                    Ok(result) => {
                        folders.selected.clear();
                        if previewed {
                            folders.preview = Some(result);
                            return;
                        }
                        folders.path.set("", window, cx);
                        folders.preview = None;
                        for key in ["project-folders", "worktree-options", "worktree-plan"] {
                            query::invalidate(&format!("{key}/{}", folders.project), cx);
                        }
                        query::invalidate("other-repositories", cx);
                    }
                    Err(error) => folders.error = Some(error.into()),
                }
            });
        })
        .detach();
    }

    fn content(&mut self, cx: &mut Context<ProjectFolders>) -> AnyElement {
        if self.folders.is_none() {
            let of = self.project.clone();
            let held = query::query(
                format!("project-folders/{}", self.project),
                move |app| {
                    let of = of.clone();
                    async move { api::project_folders(app.state(), of, None, None, None).await }
                },
                cx,
            );
            self._watching = Some(query::watch(&held, cx));
            self.folders = Some(held);
        }
        let held = self.folders.clone();
        let folders = held.as_ref().and_then(|held| held.data(cx).cloned());
        let (typed, busy) = (self.path.value(cx).trim().to_string(), self.busy);
        let importing = typed.ends_with(".code-workspace");
        let detected: Vec<Div> = folders.iter().flat_map(|folders| &folders.detected).map(|path| mono(note(path.clone(), cx), cx)).collect();
        let attached: Vec<_> = folders
            .iter()
            .flat_map(|folders| &folders.attached)
            .enumerate()
            .map(|(at, path)| {
                let of = path.clone();
                let detach = small_button(("detach", at), "Detach", Variant::Secondary)
                    .name(format!("Detach {path}"))
                    .disabled(busy)
                    .on_click(cx.listener(move |folders, _, window, cx| folders.change(Change::Remove(of.clone()), window, cx)));
                div().flex().items_center().justify_between().gap(px(8.)).child(mono(text(div(), 400, 12., 16.), cx).min_w_0().child(path.clone())).child(detach)
            })
            .collect();
        let attach = {
            let label = if importing { "Review workspace" } else { "Attach folder" };
            let change = cx.listener(move |folders: &mut ProjectFolders, _, window, cx| {
                let typed = typed.clone();
                folders.change(if importing { Change::Preview(typed) } else { Change::Add(vec![typed]) }, window, cx);
            });
            small_button("attach", label, Variant::Secondary).disabled(busy || self.path.value(cx).trim().is_empty()).on_click(change)
        };
        let proposed = self.preview.as_ref().map(|preview| {
            let rows: Vec<_> = preview
                .proposed
                .iter()
                .enumerate()
                .map(|(at, path)| {
                    let of = path.clone();
                    let change = cx.processor(move |folders: &mut ProjectFolders, on: bool, _, cx| {
                        folders.selected.retain(|path| *path != of);
                        if on {
                            folders.selected.push(of.clone());
                        }
                        cx.notify();
                    });
                    NativeCheck::new(("proposed", at), path.clone(), self.selected.contains(path), change).items_start().label(path.clone())
                })
                .collect();
            let skipped = (!preview.skipped.is_empty()).then(|| status("skipped", format!("Skipped {} missing or unsupported folders.", preview.skipped.len())));
            let attach = Button::new("attach-selected")
                .label("Attach selected folders")
                .disabled(self.selected.is_empty() || busy)
                .on_click(cx.listener(|folders, _, window, cx| folders.change(Change::Add(folders.selected.clone()), window, cx)));
            let none = rows.is_empty().then(|| div().child("No new folders available."));
            div().flex().flex_col().gap(px(8.)).children(none).children(rows).children(skipped).child(attach.w_full())
        });
        let error = self.error.clone().or_else(|| held.and_then(|held| held.error(cx).cloned()));
        let about = "Attach up to 128 folders or review a local .code-workspace file. Git repositories get separate checkouts. Other folders are linked, so edits change the original files. Detaching keeps existing checkouts and files.";
        div()
            .mt(px(8.))
            .flex()
            .flex_col()
            .gap(px(8.))
            .children(detected)
            .child(note(about, cx))
            .children(attached)
            .child(Input::new(&self.path.state, "Folder or .code-workspace path").labelled().disabled(busy))
            .child(attach.w_full())
            .children(proposed)
            .children(error.map(|error| alert("folders-failed", error, cx)))
            .into_any_element()
    }
}

impl Render for ProjectFolders {
    fn render(&mut self, _: &mut Window, cx: &mut Context<ProjectFolders>) -> impl IntoElement {
        let this = cx.entity();
        small(div()).child(Details::new("project-folders", "Project folders", move |_, cx| this.update(cx, |folders, cx| folders.content(cx))).strong())
    }
}
