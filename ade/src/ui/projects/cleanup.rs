//! When a project's worktrees may be cleaned up, for it or for the whole computer (`cleanup-rules.tsx`).

use gpui_kit::component::input::InputEvent;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Div, SharedString, Subscription, Window, div, px};
use serde::{Deserialize, Serialize};

use super::raw::{Details, Text, paragraph, small, small_button, status};
use crate::host;
use crate::query::{self, Held};
use crate::ui::kit::button::Variant;
use crate::ui::kit::input::Input;
use crate::ui::kit::native_check::NativeCheck;
use crate::ui::kit::select::{Choice, Select};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Triggers {
    worktree_after_days: Option<u32>,
    worktree_settled_after_days: Option<u32>,
    worktree_on_merge: bool,
    worktree_on_delete: bool,
    worktree_unchanged: bool,
    worktree_keep_when: String,
}

impl Default for Triggers {
    fn default() -> Triggers {
        Triggers {
            worktree_after_days: None,
            worktree_settled_after_days: None,
            worktree_on_merge: false,
            worktree_on_delete: false,
            worktree_unchanged: false,
            worktree_keep_when: "uncommitted-changes".into(),
        }
    }
}

/// A saved preference; None inherits.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "lowercase")]
enum Preference {
    Off,
    Custom { rules: Triggers },
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
struct Configuration {
    environment: Option<Preference>,
    project: Option<Preference>,
    effective: Option<Preference>,
    locked: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Inherit,
    Off,
    Custom,
}

/// What is being edited in one scope.
struct Editor {
    of: Configuration,
    mode: Mode,
    rules: Triggers,
    after: Text,
    settled: Text,
    saving: bool,
    error: Option<SharedString>,
    saved: bool,
}

/// One of the two numbers of days: its field and the rule it writes.
type Days = fn(&mut Editor) -> (&Text, &mut Option<u32>);

fn after(editor: &mut Editor) -> (&Text, &mut Option<u32>) {
    (&editor.after, &mut editor.rules.worktree_after_days)
}

fn settled(editor: &mut Editor) -> (&Text, &mut Option<u32>) {
    (&editor.settled, &mut editor.rules.worktree_settled_after_days)
}

pub struct CleanupRules {
    project: String,
    held: Held<Configuration>,
    environment: bool,
    editor: Option<Editor>,
    _watching: Subscription,
}

impl CleanupRules {
    pub fn new(project: String, cx: &mut Context<CleanupRules>) -> CleanupRules {
        let of = project.clone();
        let held = query::blocking(
            format!("cleanup-rules/{project}"),
            move |app| {
                let answer = ade_host::worktrees::worktree_cleanup_rules(app.state(), of.clone(), None, None)?;
                serde_json::from_value(answer).map_err(|error| error.to_string())
            },
            cx,
        );
        let watching = query::watch(&held, cx);
        CleanupRules { project, held, environment: false, editor: None, _watching: watching }
    }

    /// Whether worktrees may be reviewed for deletion: not with cleanup off.
    pub fn allows_review(&self, cx: &App) -> bool {
        self.held.data(cx).is_some_and(|data| data.effective != Some(Preference::Off))
    }

    /// The editor of the scope that shows; it starts again when what is saved changes.
    fn editor(&mut self, window: &mut Window, cx: &mut Context<CleanupRules>) {
        let Some(data) = self.held.data(cx).cloned() else { return };
        if self.editor.as_ref().is_some_and(|editor| editor.of == *data) {
            return;
        }
        let saved = if self.environment { &data.environment } else { &data.project };
        let (mode, rules) = match (saved, &data.environment) {
            (Some(Preference::Custom { rules }), _) => (Mode::Custom, rules.clone()),
            (saved, inherited) => {
                let rules = match inherited {
                    Some(Preference::Custom { rules }) if !self.environment => rules.clone(),
                    _ => Triggers::default(),
                };
                (if saved.is_some() { Mode::Off } else { Mode::Inherit }, rules)
            }
        };
        let days = |days: Option<u32>| days.map(|days| days.to_string()).unwrap_or_default();
        let after = Text::new(days(rules.worktree_after_days), "Off", window, cx, |this: &mut CleanupRules, event, value, window, cx| {
            this.typed(event, value, after, window, cx);
        });
        let settled = Text::new(days(rules.worktree_settled_after_days), "Off", window, cx, |this: &mut CleanupRules, event, value, window, cx| {
            this.typed(event, value, settled, window, cx);
        });
        self.editor = Some(Editor { of: (*data).clone(), mode, rules, after, settled, saving: false, error: None, saved: false });
    }

    /// A number of days was typed: only digits stay, and an empty field is off.
    fn typed(&mut self, event: &InputEvent, value: SharedString, field: Days, window: &mut Window, cx: &mut Context<CleanupRules>) {
        match event {
            InputEvent::Change => self.edit(
                |editor, cx| {
                    let digits: String = value.chars().filter(char::is_ascii_digit).take(4).collect();
                    let (text, days) = field(editor);
                    *days = digits.parse().ok();
                    if digits != *value {
                        text.set(digits, window, cx);
                    }
                },
                cx,
            ),
            InputEvent::PressEnter { .. } => self.save(cx),
            _ => {}
        }
    }

    fn edit(&mut self, edit: impl FnOnce(&mut Editor, &mut App), cx: &mut Context<CleanupRules>) {
        if let Some(editor) = &mut self.editor {
            (editor.error, editor.saved) = (None, false);
            edit(editor, cx);
            cx.notify();
        }
    }

    fn save(&mut self, cx: &mut Context<CleanupRules>) {
        let Some(editor) = self.editor.as_mut().filter(|editor| !editor.saving && !editor.of.locked) else { return };
        (editor.saving, editor.error, editor.saved) = (true, None, false);
        cx.notify();
        let settings = match editor.mode {
            Mode::Inherit => None,
            Mode::Off => Some(Preference::Off),
            Mode::Custom => Some(Preference::Custom { rules: editor.rules.clone() }),
        };
        let (project, scope) = (self.project.clone(), if self.environment { "environment" } else { "project" });
        let work = host::blocking(
            move |app| -> Result<Configuration, String> {
                let settings = serde_json::to_value(settings).map_err(|error| error.to_string())?;
                let answer = ade_host::worktrees::worktree_cleanup_rules(app.state(), project, Some(scope.into()), Some(settings))?;
                serde_json::from_value(answer).map_err(|error| error.to_string())
            },
            cx,
        );
        cx.spawn(async move |this, cx| {
            let result = work.await;
            let _ = this.update(cx, |this, cx| {
                match result {
                    Ok(data) => {
                        if let Some(editor) = &mut this.editor {
                            (editor.of, editor.saving, editor.saved) = (data.clone(), false, true);
                        }
                        query::set(&format!("cleanup-rules/{}", this.project), data, cx);
                    }
                    Err(error) => {
                        if let Some(editor) = &mut this.editor {
                            (editor.saving, editor.error) = (false, Some(error.into()));
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn form(&mut self, window: &mut Window, cx: &mut Context<CleanupRules>) -> AnyElement {
        self.editor(window, cx);
        let (environment, this) = (self.environment, cx.entity());
        let Some(editor) = &self.editor else { return div().into_any_element() };
        let off = editor.of.locked || editor.saving;
        let line = |label: &'static str, control: AnyElement| div().flex().items_center().gap(px(8.)).child(label).child(control);
        let scope = Select::new("scope", "Cleanup scope", if environment { "environment" } else { "project" })
            .w_auto()
            .options([Choice::new("project", "Project"), Choice::new("environment", "Environment")])
            .on_change({
                let this = this.clone();
                move |scope, _, cx| {
                    this.update(cx, |this, cx| {
                        (this.environment, this.editor) = (&**scope == "environment", None);
                        cx.notify();
                    })
                }
            });
        let mode = match editor.mode {
            Mode::Inherit => "inherit",
            Mode::Off => "off",
            Mode::Custom => "custom",
        };
        let modes = [Choice::new("inherit", if environment { "Use defaults" } else { "Inherit" }), Choice::new("off", "Off"), Choice::new("custom", "Custom")];
        let mode = Select::new("mode", "Cleanup mode", mode).w_auto().options(modes).disabled(off).on_change({
            let this = this.clone();
            move |mode, _, cx| {
                this.update(cx, |this, cx| {
                    this.edit(
                        |editor, _| {
                            editor.mode = match &**mode {
                                "off" => Mode::Off,
                                "custom" => Mode::Custom,
                                _ => Mode::Inherit,
                            }
                        },
                        cx,
                    )
                })
            }
        });
        let mut fields = div().flex().flex_col().gap(px(8.)).child(line("Cleanup", mode.into_any_element()));
        if editor.mode == Mode::Custom {
            // The host's own limits.
            let days = |label: &'static str, field: &Text, min: f64| -> Div {
                let input = div().w(px(96.)).child(Input::new(&field.state, label).number(min..=3650., 1.).labelled().disabled(off));
                div().flex().items_center().justify_between().gap(px(8.)).child(label).child(input)
            };
            let toggle = |id: &'static str, label: &'static str, on: bool, set: fn(&mut Triggers, bool)| {
                let this = this.clone();
                NativeCheck::new(id, label, on, move |on, _, cx| this.update(cx, |this, cx| this.edit(|editor, _| set(&mut editor.rules, on), cx))).disabled(off).inline().label(label)
            };
            let keep = [Choice::new("any-local-files", "Any local files"), Choice::new("uncommitted-changes", "Uncommitted changes"), Choice::new("tracked-changes", "Tracked changes")];
            let keep = Select::new("keep", "Keep when", editor.rules.worktree_keep_when.clone()).w_auto().options(keep).disabled(off).on_change({
                let this = this.clone();
                move |keep, _, cx| this.update(cx, |this, cx| this.edit(|editor, _| editor.rules.worktree_keep_when = keep.to_string(), cx))
            });
            fields = fields
                .child(days("Inactive days", &editor.after, 1.))
                .child(days("Days after settling", &editor.settled, 0.))
                .child(toggle("on-merge", "All linked pull requests merged", editor.rules.worktree_on_merge, |rules, on| rules.worktree_on_merge = on))
                .child(toggle("on-delete", "Last linked thread deleted", editor.rules.worktree_on_delete, |rules, on| rules.worktree_on_delete = on))
                .child(toggle("unchanged", "No commits since creation", editor.rules.worktree_unchanged, |rules, on| rules.worktree_unchanged = on))
                .child(line("Keep when", keep.into_any_element()));
        }
        fields = fields.child(paragraph("Rules select candidates for review. Active or shared checkouts are always kept. Final deletion also checks for ignored files and local changes.", cx));
        fields = if editor.of.locked {
            fields.children(crate::ui::settings::policy::managed_by(window, cx))
        } else {
            let save = this.clone();
            fields.child(
                div().flex().child(small_button("save-rules", "Save cleanup rules", Variant::Secondary).w_full().disabled(off).on_click(move |_, _, cx| save.update(cx, |this, cx| this.save(cx)))),
            )
        };
        let Some(editor) = &self.editor else { return div().into_any_element() };
        fields = fields.children(editor.error.clone().map(|error| div().id("rules-failed").role(gpui_kit::Role::Alert).child(error))).children(editor.saved.then(|| status("rules-saved", "Saved")));
        small(div()).flex().flex_col().gap(px(8.)).py(px(8.)).child(line("Scope", scope.into_any_element())).child(fields).into_any_element()
    }
}

impl Render for CleanupRules {
    fn render(&mut self, _: &mut Window, cx: &mut Context<CleanupRules>) -> impl IntoElement {
        if let Some(error) = self.held.error(cx) {
            return div().child(div().id("rules-unread").role(gpui_kit::Role::Alert).child(error.clone()));
        }
        if self.held.data(cx).is_none() {
            return div();
        }
        let this = cx.entity();
        div().child(Details::new("cleanup", "Worktree cleanup rules", move |window, cx| this.update(cx, |this, cx| this.form(window, cx))))
    }
}
