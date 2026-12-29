//! What the rows, menus and keys of the sidebar do. Each one runs in the host, says why when it fails and asks for the
//! list again; Settle, Snooze, Unpin, Archive and Discard offer their undo.

use std::collections::HashSet;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use ade_core::store::Section;
use ade_host::shell::AppHandle;
use ade_host::sidebar as host_sidebar;
use ade_host::sidebar::views::{self, Previous};
use ade_host::{forge, ipc, projects as host_projects, thread as host_thread};
use gpui_kit::{App, AsyncWindowContext, ClipboardItem, Context, SharedString, Task, WeakEntity, Window};
use jiff::Timestamp;
use serde_json::{Map, Value, json};

use super::dialogs::{self, Question};
use super::groups;
use super::model::{self, Dragged, Drop, Item, Thread, runs};
use super::prefs::{self, ProjectSort, ThreadGroup, key};
use super::undo::{LASTS, Revert, Undo};
use super::{Sidebar, menus::Act, snooze};
use crate::i18n::tr;
use crate::ui::kit::toast_stack::{self, Toast};
use crate::ui::nav::{self, BotPlace, Go, Page};
use crate::ui::{bots, composer, data, environments, projects};
use crate::{host, query};

/// Why an action failed. A selection made before another window deleted one of its threads keeps only those that are
/// still there.
pub struct Failure {
    says: String,
    left: Option<Vec<String>>,
}

impl From<String> for Failure {
    fn from(says: String) -> Failure {
        Failure { says, left: None }
    }
}

type Done = Result<(), Failure>;

const GONE: &str = "Some sessions are no longer available. Review the selection and try again.";

fn iso() -> String {
    snooze::iso(Timestamp::now())
}

fn patch(value: Value) -> Map<String, Value> {
    match value {
        Value::Object(patch) => patch,
        _ => Map::new(),
    }
}

/// Files `ids` and merges `change` into their state; all of them or none.
fn file(app: &AppHandle, ids: &[String], change: Value, section: Option<Section>, unread: Option<bool>) -> Result<Vec<Previous>, Failure> {
    let saved = views::sidebar_views_update(app.clone(), app.state(), ids.to_vec(), patch(change), section, None, unread)?;
    let left: Vec<String> = ids.iter().filter(|id| saved.iter().any(|row| row.id == **id)).cloned().collect();
    if left.len() == ids.len() {
        return Ok(saved);
    }
    views::sidebar_views_restore(app.clone(), app.state(), saved)?;
    Err(Failure { says: GONE.into(), left: Some(left) })
}

/// An undo that puts sessions back as they were, all in one call.
fn takes_back(saved: Vec<Previous>) -> Revert {
    Rc::new(move |_, cx| {
        let saved = saved.clone();
        host::blocking(move |app| views::sidebar_views_restore(app.clone(), app.state(), saved), cx)
    })
}

impl Sidebar {
    /// Runs `work`, shows what it failed with, and asks for the list again.
    fn act(&mut self, window: &mut Window, cx: &mut Context<Self>, work: impl AsyncFnOnce(&WeakEntity<Self>, &mut AsyncWindowContext) -> Done + 'static) {
        self.message = SharedString::default();
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let done = work(&this, cx).await;
            let _ = this.update(cx, |sidebar, cx| {
                if let Err(failure) = done {
                    sidebar.message = failure.says.into();
                    if let Some(left) = failure.left {
                        sidebar.picked = left;
                    }
                }
                sidebar.refresh(cx);
            });
        })
        .detach();
    }

    /// The same for one call of the host.
    fn call<T: Send + 'static>(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        call: impl FnOnce(AppHandle) -> Result<T, Failure> + Send + 'static,
        then: impl FnOnce(&mut Self, T, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let called = host::blocking(call, cx);
        self.act(window, cx, async move |this, cx| {
            let answer = called.await?;
            let _ = this.update_in(cx, |sidebar, window, cx| then(sidebar, answer, window, cx));
            Ok(())
        });
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        query::invalidate(data::SIDEBAR, cx);
        query::invalidate(data::VIEWS, cx);
        cx.notify();
    }

    fn unpick(&mut self) {
        self.picked.clear();
    }

    /// Files with an undo of `named`, None where the list says it well enough.
    fn file(&mut self, ids: Vec<String>, change: Value, section: Section, named: Option<&'static str>, window: &mut Window, cx: &mut Context<Self>) {
        let count = ids.len();
        self.call(
            window,
            cx,
            move |app| file(&app, &ids, change, Some(section), None),
            move |sidebar, saved, window, cx| {
                if let Some(named) = named {
                    sidebar.unpick();
                    sidebar.offer(Undo::of(named, count, takes_back(saved)), window, cx);
                }
            },
        );
    }

    /// The picked threads when `id` is one of several, else it alone.
    pub fn selection(&self, id: &str) -> Vec<String> {
        if self.picked.len() > 1 && self.picked.iter().any(|picked| picked == id) { self.picked.clone() } else { vec![id.into()] }
    }

    fn titles(&self, ids: &[String]) -> Vec<String> {
        ids.iter().map(|id| self.facts.thread(id).map_or(id, |thread| &thread.row.title).clone()).collect()
    }

    pub fn open(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        // An archived thread is read in the settings, never in the workspace.
        if self.facts.thread(id).is_some_and(|thread| thread.row.archived) {
            return nav::go(Go::Page(Page::Settings(Some("Archive".into()))), window, cx);
        }
        // A key can open a thread a search leaves out of the list.
        if self.facts.infos.get(id).is_some_and(|info| info.kept.woke) {
            self.dismiss_woke(vec![id.into()], window, cx);
        }
        nav::go(Go::Session(id.into()), window, cx);
    }

    pub fn settle(&mut self, ids: Vec<String>, window: &mut Window, cx: &mut Context<Self>) {
        let running = |id: &String| self.facts.thread(id).is_some_and(|thread| runs(thread.row.status));
        let (busy, idle): (Vec<String>, Vec<String>) = ids.iter().cloned().partition(running);
        let fresh: Vec<String> = ids.iter().filter(|id| self.facts.thread(id).is_none_or(|thread| thread.row.section != Section::Settled)).cloned().collect();
        let settle = move |app: AppHandle| {
            let change = json!({ "settledAt": iso(), "snoozedUntil": null, "snoozedAt": null, "wokeAt": null });
            let mut saved = if idle.is_empty() { Vec::new() } else { file(&app, &idle, change.clone(), Some(Section::Settled), None)? };
            if !busy.is_empty() {
                // A running thread settled by hand stays settled when its turn ends.
                let mut change = change;
                change["settledRunning"] = true.into();
                match file(&app, &busy, change, Some(Section::Settled), None) {
                    Ok(more) => saved.extend(more),
                    Err(error) => {
                        if !saved.is_empty() {
                            views::sidebar_views_restore(app.clone(), app.state(), saved)?;
                        }
                        return Err(error);
                    }
                }
            }
            Ok(saved)
        };
        let count = ids.len();
        self.call(window, cx, settle, move |sidebar, saved, window, cx| {
            sidebar.unpick();
            nav::go(Go::Settled(fresh), window, cx);
            sidebar.offer(Undo::of("Settled", count, takes_back(saved)), window, cx);
        });
    }

    pub fn unsettle(&mut self, ids: Vec<String>, window: &mut Window, cx: &mut Context<Self>) {
        self.file(ids, json!({ "settledAt": null, "settledRunning": null }), Section::Active, None, window, cx);
    }

    pub fn snooze(&mut self, ids: Vec<String>, until: String, window: &mut Window, cx: &mut Context<Self>) {
        let change = json!({ "snoozedUntil": until, "snoozedAt": iso(), "wokeAt": null, "settledAt": null, "settledRunning": null });
        self.file(ids, change, Section::Snoozed, Some("Snoozed"), window, cx);
    }

    /// Snoozes by a preset, whose time is counted from now and not from when the menu opened.
    pub fn snooze_by(&mut self, ids: Vec<String>, preset: &str, window: &mut Window, cx: &mut Context<Self>) {
        let presets = snooze::menu(&self.facts.prefs.snooze_presets, &jiff::Zoned::now(), &snooze::written(cx));
        if let Some(preset) = presets.into_iter().find(|each| each.id == preset) {
            self.snooze(ids, preset.until, window, cx);
        }
    }

    pub fn wake(&mut self, ids: Vec<String>, window: &mut Window, cx: &mut Context<Self>) {
        self.file(ids, json!({ "snoozedUntil": null, "snoozedAt": null, "wokeAt": null }), Section::Active, None, window, cx);
    }

    fn change(&mut self, ids: Vec<String>, change: Value, window: &mut Window, cx: &mut Context<Self>) {
        self.call(window, cx, move |app| Ok(views::sidebar_views_update(app.clone(), app.state(), ids, patch(change), None, None, None)?), |_, _, _, _| {});
    }

    pub fn dismiss_woke(&mut self, ids: Vec<String>, window: &mut Window, cx: &mut Context<Self>) {
        self.change(ids, json!({ "wokeAt": null }), window, cx);
    }

    pub fn pin(&mut self, ids: Vec<String>, window: &mut Window, cx: &mut Context<Self>) {
        let change = json!({ "settledAt": null, "settledRunning": null, "snoozedUntil": null, "snoozedAt": null, "wokeAt": null });
        let count = ids.len();
        self.call(
            window,
            cx,
            move |app| file(&app, &ids, change, Some(Section::Pinned), None),
            move |sidebar, saved, window, cx| {
                sidebar.unpick();
                if count > 1 {
                    sidebar.offer(Undo::of("Pinned", count, takes_back(saved)), window, cx);
                }
            },
        );
    }

    pub fn unpin(&mut self, ids: Vec<String>, window: &mut Window, cx: &mut Context<Self>) {
        let question = self.facts.prefs.confirm_unpin.then(|| Question::unpin(&self.titles(&ids)));
        self.asked(question, window, cx, move |sidebar, window, cx| sidebar.unpin_now(ids, window, cx));
    }

    fn unpin_now(&mut self, ids: Vec<String>, window: &mut Window, cx: &mut Context<Self>) {
        self.file(ids, json!({}), Section::Active, Some("Unpinned"), window, cx);
    }

    /// Does it now, or after the user said yes to the question.
    fn asked(&mut self, question: Option<Question>, window: &mut Window, cx: &mut Context<Self>, act: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static) {
        let Some(question) = question else { return act(self, window, cx) };
        let this = cx.weak_entity();
        let act = std::cell::Cell::new(Some(act));
        dialogs::ask(
            question,
            move |window, cx| {
                if let Some(act) = act.take() {
                    let _ = this.update(cx, |sidebar, cx| act(sidebar, window, cx));
                }
            },
            window,
            cx,
        );
    }

    pub fn archive(&mut self, ids: Vec<String>, window: &mut Window, cx: &mut Context<Self>) {
        let question = self.facts.prefs.confirm_archive.then(|| Question::archive(&self.titles(&ids)));
        self.asked(question, window, cx, move |sidebar, window, cx| sidebar.set_archived(ids, true, window, cx));
    }

    pub fn set_archived(&mut self, ids: Vec<String>, archived: bool, window: &mut Window, cx: &mut Context<Self>) {
        let filed = move |app: AppHandle| {
            let filed = host_sidebar::file_sessions(app.clone(), app.state(), app.state(), ids.clone(), None, archived, None)?;
            let left: Vec<String> = ids.iter().filter(|id| filed.iter().any(|row| row.id == **id)).cloned().collect();
            if archived && left.len() < ids.len() {
                host_sidebar::restore_sessions(app.clone(), app.state(), app.state(), filed)?;
                return Err(Failure { says: GONE.into(), left: Some(left) });
            }
            Ok(filed)
        };
        self.call(window, cx, filed, move |sidebar, filed, window, cx| {
            for key in [data::SESSIONS, "branch-options"] {
                query::invalidate(key, cx);
            }
            sidebar.unpick();
            let count = filed.len();
            let revert: Revert = Rc::new(move |_, cx| {
                let filed = filed.clone();
                host::blocking(move |app| host_sidebar::restore_sessions(app.clone(), app.state(), app.state(), filed).map(drop), cx)
            });
            sidebar.offer(Undo::of(if archived { "Archived" } else { "Unarchived" }, count, revert), window, cx);
        });
    }

    pub fn delete(&mut self, ids: Vec<String>, window: &mut Window, cx: &mut Context<Self>) {
        let of = ids.clone();
        let preview = host::call(move |app| views::sidebar_views_delete_preview(app, of), cx);
        let titles = self.titles(&ids);
        self.act(window, cx, async move |this, cx| {
            let trees = preview.await?;
            let _ = this.update_in(cx, |sidebar, window, cx| {
                let question = (sidebar.facts.prefs.confirm_delete || !trees.is_empty()).then(|| Question::delete(&titles, &trees));
                sidebar.asked(question, window, cx, move |sidebar, window, cx| {
                    let of = ids.clone();
                    let deleted = host::call(move |app| views::sidebar_views_delete(app, of, Some(trees)), cx);
                    sidebar.act(window, cx, async move |this, cx| {
                        deleted.await?;
                        let _ = this.update_in(cx, |sidebar, window, cx| {
                            if sidebar.current(cx).is_some_and(|current| ids.contains(&current))
                                && let Some(next) = sidebar.facts.order.iter().find(|id| !ids.contains(id)).cloned()
                            {
                                sidebar.open(&next, window, cx);
                            }
                            sidebar.picked.retain(|id| !ids.contains(id));
                            query::invalidate(data::SESSIONS, cx);
                        });
                        Ok(())
                    });
                });
            });
            Ok(())
        });
    }

    /// The bell's Mark all read, which leaves what needs the user.
    pub fn mark_all_read(&mut self, ids: Vec<String>, window: &mut Window, cx: &mut Context<Self>) {
        let set = move |app: AppHandle| Ok(host_sidebar::set_unread(app.state(), app.state(), ids, false)?);
        self.call(window, cx, set, |_, (), _, cx| query::invalidate(data::ACTIVITY, cx));
    }

    pub fn mark(&mut self, ids: Vec<String>, unread: bool, window: &mut Window, cx: &mut Context<Self>) {
        if unread || ids.len() < 2 {
            let set = move |app: AppHandle| Ok(host_sidebar::set_unread(app.state(), app.state(), ids, unread)?);
            return self.call(window, cx, set, |_, (), _, cx| query::invalidate(data::ACTIVITY, cx));
        }
        self.call(
            window,
            cx,
            move |app| file(&app, &ids, json!({}), None, Some(false)),
            |sidebar, before, window, cx| {
                query::invalidate(data::ACTIVITY, cx);
                sidebar.unpick();
                let changed: Vec<String> = before.into_iter().filter(|row| row.unread).map(|row| row.id).collect();
                if changed.is_empty() {
                    return;
                }
                let count = changed.len();
                // Only the mark comes back: a newer turn may have changed the rest of the thread.
                let revert: Revert = Rc::new(move |_, cx| {
                    let changed = changed.clone();
                    let marked = host::blocking(move |app| host_sidebar::set_unread(app.state(), app.state(), changed, true), cx);
                    cx.spawn(async move |cx| {
                        marked.await?;
                        cx.update(|cx| query::invalidate(data::ACTIVITY, cx));
                        Ok(())
                    })
                });
                sidebar.offer(Undo::of("Marked read", count, revert), window, cx);
            },
        );
    }

    pub fn toggle_read(&mut self, ids: Vec<String>, window: &mut Window, cx: &mut Context<Self>) {
        let toggle = move |app: AppHandle| {
            for id in ids {
                host_sidebar::toggle_thread_read(app.state(), app.state(), id)?;
            }
            Ok(())
        };
        self.call(window, cx, toggle, |_, (), _, _| {});
    }

    /// A new title from the row's field; None leaves the old one.
    pub fn rename(&mut self, id: &str, title: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        self.renaming = None;
        cx.notify();
        let (Some(title), Some(session)) = (title, self.session(id, cx).cloned()) else { return };
        let named = data::title_session(&session, Some(title), false, cx);
        self.act(window, cx, async move |_, _| Ok(named.await?));
    }

    /// Whether the agent, or this computer's text generator, can write the title; None for no.
    fn title_writer(&self, thread: &Thread, cx: &App) -> Option<bool> {
        let session = self.session(thread.id(), cx).filter(|_| !thread.draft && !thread.row.archived)?;
        if session.command.get(1).is_some_and(|arg| arg == "serve") {
            return Some(false);
        }
        let generates = self.generators.held.data(cx).is_some_and(|config| config["default"].as_str().is_some_and(|name| !name.is_empty()));
        let here = session.private != Some(true) && session.remote_host.is_none() && session.command.first().is_none_or(|program| program != "terminal");
        (generates && here).then_some(true)
    }

    pub fn can_write_title(&self, thread: &Thread, cx: &App) -> bool {
        self.title_writer(thread, cx).is_some()
    }

    pub fn regenerate_title(&mut self, thread: &Thread, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let id = thread.id();
        let Some(local) = self.title_writer(thread, cx).filter(|_| !runs(thread.row.status) && !data::regenerating_title(id, cx)) else { return false };
        let Some(session) = self.session(id, cx).cloned() else { return false };
        let written = data::title_session(&session, None, local, cx);
        cx.spawn_in(window, async move |this, cx| {
            let written = written.await;
            let _ = this.update_in(cx, |sidebar, window, cx| {
                if let Err(error) = written {
                    let says = format!("{error} {}", tr("Check the current title, then choose Regenerate title to try again.", cx));
                    toast_stack::show(Toast::error(tr("Failed to regenerate title", cx)).description(says), window, cx);
                }
                sidebar.refresh(cx);
            });
        })
        .detach();
        true
    }

    /// Ends the agent's process, after asking. `shown` is the turn a warning named: another one that started since is
    /// left alone.
    pub fn force_stop(&mut self, id: String, title: &str, shown: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        let (of, title) = (id.clone(), title.to_string());
        let turn = move |app: AppHandle| {
            let turn = ipc::force_stop_turn(app.clone(), app.state(), of, None)?;
            if shown.is_some_and(|shown| shown != turn) {
                return Err("The agent started another turn. Refresh the notice and try again.".to_string().into());
            }
            Ok(turn)
        };
        self.call(window, cx, turn, move |sidebar, turn, window, cx| {
            sidebar.asked(Some(Question::force_stop(&title)), window, cx, move |sidebar, window, cx| {
                composer::pause_queue(&id, cx);
                sidebar.call(window, cx, move |app| Ok(ipc::force_stop_turn(app.clone(), app.state(), id, Some(turn))?), |_, _, _, _| {});
            });
        });
    }

    /// A discarded draft's session waits out its undo before it is deleted, attachments and all.
    pub fn discard(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(thread) = self.facts.thread(id).cloned() else { return };
        let id = id.to_string();
        if thread.draft {
            self.kept.remove(&id);
            let of = id.clone();
            let discard = move |app: AppHandle| Ok(views::sidebar_views_update(app.clone(), app.state(), vec![of], patch(json!({ "discardedAt": iso() })), None, None, None)?);
            return self.call(window, cx, discard, move |sidebar, before, window, cx| {
                let (this, restore) = (cx.weak_entity(), takes_back(before));
                let revert: Revert = Rc::new(move |window, cx| {
                    // The sidebar itself is what runs it.
                    let (this, id) = (this.clone(), id.clone());
                    cx.defer(move |cx| {
                        let _ = this.update(cx, |sidebar, _| sidebar.kept.insert(id));
                    });
                    restore(window, cx)
                });
                sidebar.offer(Undo::of("Discarded", 1, revert), window, cx);
            });
        }
        // The open thread's composer holds its draft: it clears its own.
        if self.current(cx).as_deref() == Some(&id) {
            return composer::discard_draft(&id, window, cx);
        }
        let before = thread.info.as_ref().map(|info| (info.view.draft_text.clone(), info.view.draft_paths.clone()));
        let of = id.clone();
        let clear = move |app: AppHandle| Ok(host_thread::save_draft(app, of, String::new(), Some(Vec::new()), None, None, None)?);
        self.call(window, cx, clear, move |sidebar, (), window, cx| {
            let Some((text, paths)) = before else { return };
            let revert: Revert = Rc::new(move |_, cx| {
                let (id, text, paths) = (id.clone(), text.clone(), paths.clone());
                host::blocking(move |app| host_thread::save_draft(app, id, text, Some(paths), Some(String::new()), Some(Vec::new()), None), cx)
            });
            sidebar.offer(Undo::of("Discarded", 1, revert), window, cx);
        });
    }

    /// Asks which project takes the thread; `to` is the one it was dropped on.
    pub fn ask_to_move(&mut self, id: String, to: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        let from = self.facts.any(&id).map(|thread| thread.row.project.clone()).unwrap_or_default();
        let choices = self
            .projects
            .held
            .data(cx)
            .map(|projects| projects.iter().filter(|project| project.path != from).map(|project| (project.name.clone(), project.path.clone())).collect())
            .unwrap_or_default();
        let this = cx.weak_entity();
        dialogs::choose_project(
            choices,
            to,
            move |project, window, cx| {
                let id = id.clone();
                let _ = this.update(cx, |sidebar, cx| {
                    let moved = move |app: AppHandle| Ok(views::sidebar_views_move(app.state(), app.state(), id, project)?);
                    sidebar.call(window, cx, moved, |_, (), _, cx| query::invalidate(data::SESSIONS, cx));
                });
            },
            window,
            cx,
        );
    }

    fn turn_into_project(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        let turned = host::call(move |app| async move { views::sidebar_views_turn_into_project(app.state(), id).await }, cx);
        self.act(window, cx, async move |this, cx| {
            turned.await?;
            let _ = this.update(cx, |_, cx| {
                query::invalidate(data::PROJECTS, cx);
                query::invalidate(data::SESSIONS, cx);
            });
            Ok(())
        });
    }

    fn started(&mut self, started: Result<Option<String>, String>, window: &mut Window, cx: &mut Context<Self>) {
        match started {
            Ok(Some(id)) => {
                self.refresh(cx);
                query::invalidate(data::SESSIONS, cx);
                nav::go(Go::Session(id), window, cx);
            }
            Ok(None) => {}
            Err(error) => self.start_error = error.into(),
        }
        cx.notify();
    }

    /// Starts a session in `project`, in the thread group `group` when it is given.
    pub fn start_in(&mut self, project: String, group: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        self.start_error = SharedString::default();
        let started = data::start(data::Start::In { project, command: None }, cx);
        cx.spawn_in(window, async move |this, cx| {
            let started = started.await;
            if let (Ok(Some(id)), Some(group)) = (&started, group) {
                let id = id.clone();
                let join = this.update(cx, |_, cx| host::blocking(move |app| views::sidebar_views_update(app.clone(), app.state(), vec![id], patch(json!({ "group": group })), None, None, None), cx));
                // Out of its group it is still a new thread: the row's menu can put it there.
                if let Ok(join) = join {
                    let _ = join.await;
                }
            }
            let _ = this.update_in(cx, |sidebar, window, cx| sidebar.started(started, window, cx));
        })
        .detach();
    }

    fn start_in_worktree(&mut self, project: String, window: &mut Window, cx: &mut Context<Self>) {
        self.start_error = SharedString::default();
        let of = project.clone();
        let asks = host::blocking(move |app| ipc::setup_to_ask(app.state(), of), cx);
        cx.spawn_in(window, async move |this, cx| {
            let asks = asks.await;
            let _ = this.update_in(cx, |sidebar, window, cx| match asks {
                Ok(None) => sidebar.make_worktree(project, None, window, cx),
                Ok(Some(setup)) => {
                    let this = cx.weak_entity();
                    let script = setup.script.clone();
                    dialogs::ask_setup(
                        setup.file,
                        setup.script,
                        move |runs, window, cx| {
                            let (project, consent) = (project.clone(), runs.then(|| script.clone()));
                            let _ = this.update(cx, |sidebar, cx| sidebar.make_worktree(project, consent, window, cx));
                        },
                        window,
                        cx,
                    );
                }
                Err(error) => sidebar.started(Err(error), window, cx),
            });
        })
        .detach();
    }

    fn make_worktree(&mut self, project: String, consent: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        let made = host::call(move |app| ipc::start_in_worktree(app, project, consent, None, None), cx);
        cx.spawn_in(window, async move |this, cx| {
            let made = made.await;
            let _ = this.update_in(cx, |sidebar, window, cx| sidebar.started(made.map(Some), window, cx));
        })
        .detach();
    }

    // Thread groups.

    pub fn save_groups(&mut self, groups: Vec<ThreadGroup>, cx: &mut Context<Self>) {
        prefs::set(key::GROUPS, groups, cx);
    }

    /// Puts `ids` in the group; a thread that joins a group asleep to the last member sleeps until its latest wake.
    fn join(&self, ids: &[String], group: &str) -> impl FnOnce(AppHandle) -> Result<(), Failure> + Send + use<> {
        let (members, now) = (self.facts.members(group), Timestamp::now().as_millisecond());
        let (mut awake, mut asleep, mut until) = (Vec::new(), Vec::new(), None);
        for id in ids {
            match self.facts.thread(id).and_then(|thread| model::joined_wake(thread, &members, group, now)) {
                Some(wake) => {
                    until.get_or_insert(wake);
                    asleep.push(id.clone());
                }
                None => awake.push(id.clone()),
            }
        }
        let group = group.to_string();
        move |app| {
            if !awake.is_empty() {
                views::sidebar_views_update(app.clone(), app.state(), awake, patch(json!({ "group": group, "groupRemoved": null })), None, None, None)?;
            }
            if let Some(until) = until {
                let change = json!({ "group": group, "groupRemoved": null, "snoozedUntil": until, "snoozedAt": iso(), "wokeAt": null });
                file(&app, &asleep, change, Some(Section::Snoozed), None)?;
            }
            Ok(())
        }
    }

    /// Puts `ids` in a group that is picked by its name, or in a new one of that name.
    pub fn choose_group(&mut self, ids: Vec<String>, window: &mut Window, cx: &mut Context<Self>) {
        let grouped = ids.iter().any(|id| self.facts.thread(id).is_some_and(|thread| thread.group().is_some()));
        let known = self.facts.prefs.groups.iter().map(|group| {
            let (members, order) = (self.facts.members(&group.id), &self.facts.order);
            let first = members.iter().min_by_key(|thread| order.iter().position(|id| id == thread.id()).unwrap_or(usize::MAX));
            groups::Known { group: group.clone(), threads: members.len(), first: first.map(|thread| thread.row.title.clone()) }
        });
        let this = cx.weak_entity();
        groups::choose(
            if grouped { "Move to group" } else { "Add to group" },
            known.collect(),
            move |group, window, cx| {
                let _ = this.update(cx, |sidebar, cx| sidebar.save_group(group, &ids, window, cx));
            },
            window,
            cx,
        );
    }

    pub fn edit_group(&mut self, group: ThreadGroup, window: &mut Window, cx: &mut Context<Self>) {
        let (this, threads) = (cx.weak_entity(), self.facts.members(&group.id).len());
        groups::edit(
            group,
            threads,
            move |group, window, cx| {
                let _ = this.update(cx, |sidebar, cx| sidebar.save_group(group, &[], window, cx));
            },
            window,
            cx,
        );
    }

    fn save_group(&mut self, group: ThreadGroup, ids: &[String], window: &mut Window, cx: &mut Context<Self>) {
        let mut groups = self.facts.prefs.groups.clone();
        let id = group.id.clone();
        match groups.iter_mut().find(|each| each.id == group.id) {
            Some(known) => *known = group,
            None => groups.push(group),
        }
        let saved = prefs::set_all([(key::GROUPS, json!(groups))], cx);
        let join = (!ids.is_empty()).then(|| self.join(ids, &id));
        self.act(window, cx, async move |this, cx| {
            saved.await?;
            if let Some(join) = join
                && let Ok(joined) = this.update(cx, |_, cx| host::blocking(join, cx))
            {
                joined.await?;
            }
            let _ = this.update(cx, |sidebar, _| sidebar.unpick());
            Ok(())
        });
    }

    fn join_group(&mut self, ids: &[String], group: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.facts.prefs.groups.iter().any(|each| each.id == group) {
            let join = self.join(ids, group);
            self.call(window, cx, join, |sidebar, (), _, _| sidebar.unpick());
        }
    }

    fn dissolve(&mut self, group: &str, window: &mut Window, cx: &mut Context<Self>) {
        let members: Vec<String> = self.facts.members(group).iter().map(|thread| thread.id().to_string()).collect();
        let groups: Vec<ThreadGroup> = self.facts.prefs.groups.iter().filter(|each| each.id != group).cloned().collect();
        let leave = move |app: AppHandle| {
            if !members.is_empty() {
                views::sidebar_views_update(app.clone(), app.state(), members, patch(json!({ "group": null })), None, None, None)?;
            }
            Ok(())
        };
        self.call(window, cx, leave, move |sidebar, (), _, cx| sidebar.save_groups(groups, cx));
    }

    /// Folds or opens a thread group.
    pub fn toggle_group(&mut self, id: &str, cx: &mut Context<Self>) {
        let mut groups = self.facts.prefs.groups.clone();
        if let Some(group) = groups.iter_mut().find(|group| group.id == id) {
            group.collapsed = !group.collapsed;
            self.glide(id, group.collapsed);
            self.save_groups(groups, cx);
        }
    }

    // Projects.

    fn project_changed(&mut self, project: String, hidden: Option<bool>, pinned: Option<bool>, window: &mut Window, cx: &mut Context<Self>) {
        let set = host::call(move |app| async move { host_sidebar::set_project(app.state(), project, hidden, pinned).await }, cx);
        self.act(window, cx, async move |this, cx| {
            set.await?;
            let _ = this.update(cx, |_, cx| query::invalidate(data::PROJECTS, cx));
            Ok(())
        });
    }

    pub fn pin_project(&mut self, project: String, pinned: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.project_changed(project, None, Some(pinned), window, cx);
    }

    fn sleep_project(&mut self, project: String, window: &mut Window, cx: &mut Context<Self>) {
        let slept = host::call(move |app| ipc::hibernate::sleep_project(app, project), cx);
        self.act(window, cx, async move |this, cx| {
            let count = slept.await?;
            let _ = this.update(cx, |sidebar, cx| {
                sidebar.message = match count {
                    0 => "No idle sessions in this project can be resumed.".into(),
                    1 => "Put 1 session to sleep.".into(),
                    _ => format!("Put {count} sessions to sleep.").into(),
                };
                query::invalidate(data::SESSIONS, cx);
            });
            Ok(())
        });
    }

    pub fn toggle_folder(&mut self, project: &str, cx: &mut Context<Self>) {
        prefs::set(key::COLLAPSED_FOLDERS, toggled(&self.facts.prefs.collapsed_folders, project), cx);
    }

    /// Folders dropped from the system on the sidebar, off a row, become projects.
    pub fn add_folders(&mut self, paths: Vec<PathBuf>, window: &mut Window, cx: &mut Context<Self>) {
        let mut seen = HashSet::new();
        let paths: Vec<String> = paths.into_iter().map(|path| path.to_string_lossy().into_owned()).filter(|path| seen.insert(path.clone())).collect();
        let added = host::call(
            move |app| async move {
                let mut failed = Vec::new();
                for path in paths {
                    if let Err(error) = host_projects::add_project(app.state(), path.clone()).await {
                        failed.push(format!("Could not add \"{}\": {error}", model::folder_name(&path)));
                    }
                }
                failed
            },
            cx,
        );
        self.act(window, cx, async move |this, cx| {
            let failed = added.await;
            let _ = this.update(cx, |_, cx| query::invalidate(data::PROJECTS, cx));
            if failed.is_empty() { Ok(()) } else { Err(failed.join(" ").into()) }
        });
    }

    /// Files dropped on a row wait in its draft, and the thread opens.
    pub fn drop_files(&mut self, id: String, paths: Vec<PathBuf>, window: &mut Window, cx: &mut Context<Self>) {
        if self.current(cx).as_deref() == Some(&id) {
            // The open composer takes them itself.
            return composer::attach(&id, paths, window, cx);
        }
        let of = id.clone();
        let resize = crate::prefs::get(cx).resize_image_attachments;
        let attach = move |app: AppHandle| {
            let (folders, files) = composer::files::sort_dropped(paths);
            if let Some(folder) = folders.first() {
                return Err(format!("{}: is a folder", folder.display()).into());
            }
            let saved = composer::files::store(&app, &of, files, resize)?;
            Ok(views::sidebar_views_attach(app.state(), of, saved)?)
        };
        self.call(window, cx, attach, move |sidebar, (), window, cx| sidebar.open(&id, window, cx));
    }

    pub fn copy(&mut self, text: String, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(text));
    }

    pub fn branch_of(&self, id: &str, cx: &App) -> Option<String> {
        self.session(id, cx).and_then(|session| session.branch.clone()).or_else(|| self.facts.any(id)?.info.as_ref()?.view.branch.clone())
    }

    pub fn ask_snooze(&mut self, ids: Vec<String>, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.weak_entity();
        dialogs::ask_snooze(
            move |until, window, cx| {
                let ids = ids.clone();
                let _ = this.update(cx, |sidebar, cx| sidebar.snooze(ids, until, window, cx));
            },
            window,
            cx,
        );
    }

    /// Does what an entry of a thread's menu says.
    pub fn act_on(&mut self, act: &Act, ids: Vec<String>, thread: &Thread, window: &mut Window, cx: &mut Context<Self>) {
        let id = thread.id().to_string();
        match act {
            Act::Pin => self.pin(ids, window, cx),
            Act::Unpin => self.unpin(ids, window, cx),
            Act::Settle => self.settle(ids, window, cx),
            Act::Unsettle => self.unsettle(ids, window, cx),
            Act::Snooze(preset) => self.snooze_by(ids, preset, window, cx),
            Act::CustomSnooze => self.ask_snooze(ids, window, cx),
            Act::Wake => self.wake(ids, window, cx),
            Act::DismissWoke => self.dismiss_woke(ids, window, cx),
            Act::MarkRead => self.mark(ids, false, window, cx),
            Act::MarkUnread => self.mark(ids, true, window, cx),
            Act::Rename => self.start_rename(&id, window, cx),
            Act::RegenerateTitle => {
                self.regenerate_title(thread, window, cx);
            }
            Act::ForceStop => self.force_stop(id, &thread.row.title, None, window, cx),
            Act::ChooseGroup => self.choose_group(ids, window, cx),
            Act::Join(group) => self.join_group(&ids, group, window, cx),
            Act::Ungroup => self.change(ids, json!({ "group": null, "groupRemoved": true }), window, cx),
            Act::AutoSettle(on) => self.change(ids, json!({ "autoSettle": if *on { Value::Null } else { "never".into() } }), window, cx),
            Act::MoveWorkspace => self.ask_to_move(id, None, window, cx),
            Act::TurnIntoProject => self.turn_into_project(id, window, cx),
            Act::HandOff => environments::hand_off(id, window, cx),
            Act::GiveToBot => bots::give(id, thread.row.title.clone(), thread.row.project.clone(), window, cx),
            Act::PopOut => nav::go(Go::ThreadWindow(id), window, cx),
            Act::OpenInLane => nav::go(Go::Lane { session: id, replace: None }, window, cx),
            Act::Find => nav::go(Go::Command("ade::FindInThread".into()), window, cx),
            Act::NewOnBranch => self.start_beside(id, window, cx),
            Act::CopyLink => self.copy(format!("agent://threads/{}", encoded(&id)), cx),
            Act::CopyId => self.copy(id, cx),
            Act::CopyBranch => {
                if let Some(branch) = self.branch_of(&id, cx) {
                    self.copy(branch, cx);
                }
            }
            Act::CopyPath => self.copy(thread.row.cwd.clone(), cx),
            Act::Archive => self.archive(ids, window, cx),
            Act::Unarchive => self.set_archived(ids, false, window, cx),
            Act::Delete => self.delete(ids, window, cx),
            Act::Discard => self.discard(&id, window, cx),
            Act::ProjectSettings => projects::settings(thread.row.project.clone(), Some(id), window, cx),
            // The headings of submenus, and what only projects and groups have.
            _ => {}
        }
    }

    fn start_beside(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        self.start_error = SharedString::default();
        let branch = self.branch_of(&id, cx).unwrap_or_default();
        let started = data::start(data::Start::Beside { session: id, branch }, cx);
        cx.spawn_in(window, async move |this, cx| {
            let started = started.await;
            let _ = this.update_in(cx, |sidebar, window, cx| sidebar.started(started, window, cx));
        })
        .detach();
    }

    pub fn act_on_project(&mut self, act: &Act, project: String, window: &mut Window, cx: &mut Context<Self>) {
        match act {
            Act::NewSession => self.start_in(project, None, window, cx),
            Act::NewWorktreeSession => self.start_in_worktree(project, window, cx),
            Act::NewBot => nav::go(Go::Page(Page::Bots(BotPlace::Edit(None, Some(project)))), window, cx),
            Act::CopyPath => self.copy(project, cx),
            Act::PinProject(pinned) => self.pin_project(project, *pinned, window, cx),
            Act::SleepProject => self.sleep_project(project, window, cx),
            Act::HideProject(hidden) => self.project_changed(project, Some(*hidden), None, window, cx),
            Act::ProjectSettings => projects::settings(project, None, window, cx),
            _ => {}
        }
    }

    pub fn act_on_group(&mut self, act: &Act, group: &model::GroupItem, window: &mut Window, cx: &mut Context<Self>) {
        let members: Vec<String> = group.rows.iter().map(|row| row.id().to_string()).collect();
        let id = &group.group.id;
        match act {
            Act::NewInGroup(project) => {
                if let Some(project) = project.clone().or_else(|| group.rows.first().map(|row| row.row.project.clone())) {
                    self.start_in(project, Some(id.clone()), window, cx);
                }
            }
            Act::Pin => self.pin(members, window, cx),
            Act::Unpin => {
                let question = self.facts.prefs.confirm_unpin.then(|| Question::unpin_group(&group.group.name));
                self.asked(question, window, cx, move |sidebar, window, cx| sidebar.unpin_now(members, window, cx));
            }
            Act::Settle => self.settle(members, window, cx),
            Act::Unsettle => self.unsettle(members, window, cx),
            Act::Wake => self.wake(members, window, cx),
            Act::Snooze(preset) => self.snooze_by(members, preset, window, cx),
            Act::CustomSnooze => self.ask_snooze(members, window, cx),
            Act::EditGroup => self.edit_group(group.group.clone(), window, cx),
            Act::DissolveGroup => self.dissolve(id, window, cx),
            _ => {}
        }
    }

    /// Does what a drop on the item `at` means, for all the threads `ids` that the drag of one moves.
    pub fn land(&mut self, items: &[Item], dragged: &Dragged, ids: Vec<String>, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(drop) = model::drop_on(items, dragged, at) else { return };
        match drop {
            Drop::Reorder { target, section, .. } => self.put(items, ids, at, Some((target, section)), window, cx),
            Drop::Join { target, .. } => self.put(items, ids, at, target.map(|target| (target, Section::Active)), window, cx),
            Drop::Ungroup => self.put(items, ids, at, None, window, cx),
            Drop::File(Section::Settled) => self.settle(ids, window, cx),
            Drop::File(Section::Pinned) => self.pin(ids, window, cx),
            Drop::File(_) => self.file(ids, json!({ "settledAt": null, "snoozedUntil": null, "snoozedAt": null }), Section::Active, None, window, cx),
            Drop::Move { project } => {
                if let Dragged::Thread(id) = dragged {
                    self.ask_to_move(id.clone(), Some(project), window, cx);
                }
            }
            Drop::MoveFolder { order } if self.facts.prefs.project_sort == ProjectSort::Manual => prefs::set(key::PROJECT_ORDER, merged_order(&self.facts.prefs.project_order, &order), cx),
            Drop::MoveFolder { .. } => {}
            Drop::MoveGroup { target, members, .. } => {
                // Each member keeps its own section, pinned or not, as the group moves within it.
                let moves = self.moves(&members, &target);
                let moved = move |app: AppHandle| {
                    for (id, below, from) in moves {
                        host_sidebar::drop_session(app.clone(), app.state(), app.state(), id, below, None, false, None, from)?;
                    }
                    Ok(())
                };
                self.call(window, cx, moved, |_, (), _, _| {});
            }
        }
    }

    /// The drops that put `ids` above `target`, each with its section: a session another device moved out of it meanwhile
    /// stays there.
    fn moves(&self, ids: &[String], target: &str) -> Vec<(String, String, Option<Section>)> {
        let filed = |id: &str| self.facts.thread(id).map(|thread| thread.row.section);
        model::group_moves(ids, target).into_iter().map(|(id, below)| (id.clone(), below, filed(&id))).collect()
    }

    /// Puts `ids` above a row, in the group of the item `at` or out of theirs. Picked threads can differ in what the drop
    /// does to their group: one joins it while another only moves.
    fn put(&mut self, items: &[Item], ids: Vec<String>, at: usize, above: Option<(String, Section)>, window: &mut Window, cx: &mut Context<Self>) {
        let (mut joining, mut into, mut leaving) = (Vec::new(), None, Vec::new());
        for id in &ids {
            match model::drop_on(items, &Dragged::Thread(id.clone()), at) {
                Some(Drop::Join { group, .. }) => {
                    joining.push(id.clone());
                    into = Some(group);
                }
                Some(Drop::Ungroup | Drop::Reorder { ungroup: true, .. }) => leaving.push(id.clone()),
                _ => {}
            }
        }
        let join = into.map(|group| self.join(&joining, &group));
        let by_project = self.view.by_project;
        let moves = above.map(|(target, section)| (self.moves(&ids, &target), (!by_project).then_some(section)));
        let put = move |app: AppHandle| {
            if let Some((moves, section)) = moves {
                for (id, below, from) in moves {
                    host_sidebar::drop_session(app.clone(), app.state(), app.state(), id, below, section, by_project, None, from)?;
                }
            }
            if let Some(join) = join {
                join(app.clone())?;
            }
            if !leaving.is_empty() {
                // Out among the loose rows, by hand: a fork's group does not take it back.
                views::sidebar_views_update(app.clone(), app.state(), leaving, patch(json!({ "group": null, "groupRemoved": true })), None, None, None)?;
            }
            Ok(())
        };
        self.call(window, cx, put, |_, (), _, _| {});
    }

    // What the sidebar does by itself.

    /// Stores the snoozes that ended, settles what is old or merged, and deletes the drafts whose undo is over.
    pub fn attend(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.unread_yet(cx) {
            return;
        }
        self.store_woken(window, cx);
        self.wait_for_wake(window, cx);
        self.probe_pull_requests(window, cx);
        self.settle_old(window, cx);
        self.finish_discarded(window, cx);
    }

    fn store_woken(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let fresh: Vec<String> = self.facts.parts.woke.iter().filter(|id| !self.storing.contains(*id)).cloned().collect();
        if fresh.is_empty() {
            return;
        }
        self.storing.extend(fresh.iter().cloned());
        let of = |section: Section| -> Vec<String> { fresh.iter().filter(|id| self.facts.thread(id).is_some_and(|thread| thread.row.section == section)).cloned().collect() };
        let (snoozed, settled) = (of(Section::Snoozed), of(Section::Settled));
        let store = move |app: AppHandle| {
            if !snoozed.is_empty() {
                file(&app, &snoozed, json!({ "snoozedUntil": null, "snoozedAt": null, "wokeAt": iso() }), Some(Section::Active), None)?;
            }
            if !settled.is_empty() {
                file(&app, &settled, json!({ "settledAt": null, "settledRunning": null }), Some(Section::Active), None)?;
            }
            Ok(())
        };
        let stored = host::blocking(store, cx);
        cx.spawn_in(window, async move |this, cx| {
            let stored: Done = stored.await;
            let _ = this.update(cx, |sidebar, cx| {
                match stored {
                    Ok(()) => sidebar.storing.retain(|id| !fresh.contains(id)),
                    // They stay in `storing`, so that a write that fails is not tried at every change.
                    Err(failure) => sidebar.message = failure.says.into(),
                }
                sidebar.refresh(cx);
            });
        })
        .detach();
    }

    fn read_again_in(&self, wait: i64, window: &Window, cx: &mut Context<Self>) -> Task<()> {
        let wait = Duration::from_millis(wait.max(0) as u64);
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(wait).await;
            let _ = this.update_in(cx, |sidebar, window, cx| sidebar.changed(window, cx));
        })
    }

    fn wait_for_wake(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = Timestamp::now().as_millisecond();
        self.timers.wake = self.facts.parts.next_wake.map(|at| self.read_again_in(at - now + 250, window, cx));
    }

    /// Asks every two minutes, and as the links change, which threads have only closed pull requests.
    fn probe_pull_requests(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let current = self.current(cx);
        let mut linked: Vec<(String, Vec<u64>)> = Vec::new();
        if self.facts.prefs.auto_settle_on_merge {
            let threads = self.facts.by_id.values().filter(|thread| model::may_settle(thread) && Some(thread.id()) != current.as_deref());
            linked = threads.map(|thread| (thread.id().to_string(), model::pull_requests(thread))).filter(|(_, numbers)| !numbers.is_empty()).collect();
            linked.sort_unstable();
        }
        if linked == self.probed {
            return;
        }
        // An answer for other links decides nothing about these.
        self.closed.clear();
        self.probed = linked.clone();
        self.timers.probe = (!linked.is_empty()).then(|| {
            cx.spawn_in(window, async move |this, cx| {
                loop {
                    let mut closed = HashSet::new();
                    // One after another: each may start a process of its forge.
                    for (id, numbers) in &linked {
                        let of = id.clone();
                        let Ok(read) = this.update(cx, |_, cx| host::call(move |app| async move { forge::forge_links(app.state(), of).await }, cx)) else { return };
                        let links: Vec<(u64, String)> =
                            read.await.unwrap_or_default().into_iter().filter(|link| link.kind == "pr" && link.error.is_empty()).map(|link| (link.number, link.state)).collect();
                        if model::all_closed(numbers, &links) {
                            closed.insert(id.clone());
                        }
                    }
                    let told = this.update_in(cx, |sidebar, window, cx| {
                        if sidebar.closed != closed {
                            sidebar.closed = closed;
                            sidebar.changed(window, cx);
                        }
                    });
                    if told.is_err() {
                        return;
                    }
                    loop {
                        cx.background_executor().timer(Duration::from_secs(120)).await;
                        // A pause of the background activity holds the timer, not the read after it.
                        match this.update(cx, |_, cx| crate::ui::sidebar::footer::background_paused(cx)) {
                            Ok(true) => {}
                            Ok(false) => break,
                            Err(_) => return,
                        }
                    }
                }
            })
        });
    }

    fn settle_old(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let since = self.views.held.data(cx).and_then(|views| views.prefs["sidebarAutoSettleSince"].as_i64());
        let now = self.now.timestamp().as_millisecond();
        if since.is_none() && self.facts.prefs.auto_settle_days.is_some() {
            // The device's first run: threads idle from before it count from now, not from their last turn.
            if !std::mem::replace(&mut self.marking, true) {
                let marked = prefs::set_all([("sidebarAutoSettleSince", now.into())], cx);
                self.act(window, cx, async move |_, _| Ok(marked.await?));
            }
            return;
        }
        let current = self.current(cx);
        let mut ids = model::auto_settle(self.facts.by_id.values(), &self.facts.prefs, now, since.unwrap_or(now), &self.closed);
        ids.retain(|id| !self.settling.contains(id) && Some(id) != current.as_ref());
        if ids.is_empty() {
            return;
        }
        self.settling.extend(ids.iter().cloned());
        let of = ids.clone();
        let settle = move |app: AppHandle| views::sidebar_views_update(app.clone(), app.state(), of, patch(json!({ "settledAt": iso(), "autoSettled": true })), Some(Section::Settled), None, None);
        let settled = host::blocking(settle, cx);
        cx.spawn_in(window, async move |this, cx| {
            let settled = settled.await;
            let _ = this.update_in(cx, |sidebar, window, cx| match settled {
                Ok(_) => {
                    nav::go(Go::Settled(ids), window, cx);
                    sidebar.refresh(cx);
                }
                Err(error) => {
                    sidebar.message = error.into();
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn finish_discarded(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (now, lasts) = (Timestamp::now().as_millisecond(), LASTS.as_millis() as i64);
        let discarded = &self.facts.parts.discarded;
        let due: Vec<String> = discarded.iter().filter(|(id, at)| at + lasts <= now && !self.finishing.contains(id) && !self.kept.contains(id)).map(|(id, _)| id.clone()).collect();
        let next = discarded.iter().map(|(_, at)| at + lasts).filter(|at| *at > now).min();
        self.timers.finish = next.map(|at| self.read_again_in(at - now + 50, window, cx));
        if due.is_empty() {
            return;
        }
        self.finishing.extend(due.iter().cloned());
        let of = due.clone();
        let deleted = host::call(move |app| views::sidebar_views_delete(app, of, None), cx);
        cx.spawn_in(window, async move |this, cx| {
            let Err(error) = deleted.await else {
                let _ = this.update(cx, |sidebar, cx| sidebar.refresh(cx));
                return;
            };
            // A worktree may have got changes during the undo. A draft that is not deleted goes back to the list instead
            // of hiding again at every start.
            let restored = this.update(cx, |sidebar, cx| {
                for id in &due {
                    sidebar.kept.insert(id.clone());
                    sidebar.finishing.remove(id);
                }
                host::blocking(move |app| views::sidebar_views_update(app.clone(), app.state(), due, patch(json!({ "discardedAt": null })), None, None, None), cx)
            });
            let Ok(restored) = restored else { return };
            let restored = restored.await;
            let _ = this.update(cx, |sidebar, cx| {
                sidebar.message = match restored {
                    Ok(_) => error.into(),
                    Err(more) => format!("{error} {more}").into(),
                };
                sidebar.refresh(cx);
            });
        })
        .detach();
    }
}

/// `list` with `value` in it, or without it when it was there.
pub fn toggled(list: &[String], value: &str) -> Vec<String> {
    let mut next = list.to_vec();
    if next.iter().any(|each| each == value) {
        next.retain(|each| each != value)
    } else {
        next.push(value.into())
    }
    next
}

/// The order of all projects after the visible ones moved: a hidden or filtered project keeps its place.
fn merged_order(all: &[String], visible: &[String]) -> Vec<String> {
    let mut moved = visible.iter();
    let known = all.iter().chain(visible.iter().filter(|project| !all.contains(project)));
    known.map(|project| if visible.contains(project) { moved.next().unwrap_or(project) } else { project }.clone()).collect()
}

/// `encodeURIComponent` for an id.
fn encoded(id: &str) -> String {
    let plain = |byte: &u8| byte.is_ascii_alphanumeric() || b"-_.!~*'()".contains(byte);
    id.bytes().map(|byte| if plain(&byte) { char::from(byte).to_string() } else { format!("%{byte:02X}") }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(names: &str) -> Vec<String> {
        names.split_whitespace().map(Into::into).collect()
    }

    #[test]
    fn a_moved_folder_leaves_the_places_of_the_projects_that_do_not_show() {
        assert_eq!(merged_order(&list("a hidden b"), &list("b a new")), list("b hidden a new"));
        assert_eq!(merged_order(&[], &list("b a")), list("b a"));
    }

    #[test]
    fn a_link_holds_any_id() {
        assert_eq!(encoded("0190-ab_c"), "0190-ab_c");
        assert_eq!(encoded("a/b c"), "a%2Fb%20c");
    }
}
