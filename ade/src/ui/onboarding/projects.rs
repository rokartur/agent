//! The projects found in the agents' session history (`onboarding-page.tsx`): the question before that is read, the
//! master checkbox with the list to review, and the import, which keeps what a run finished so that a second Start goes
//! on instead of importing again.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::Duration;

use ade_host::onboarding::{self as host_side, ImportSelection, ProjectCandidate, ProjectScan};
use ade_host::usage::{self, UsageAccessChoice, UsageAccessInput, UsageAccessState, UsageAgent};
use gpui_kit::component::scroll::ScrollbarAxis;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, ClickEvent, Context, Div, ElementId, EventEmitter, Role, SharedString, Stateful, Subscription, Transformation, Window, div, percentage, px};

use super::agents::{brand_of, row_icon, section};
use super::model::{age_label, default_keys, folder_count, group_projects, import_label, import_warning, is_new, landing, recent, selected, source_ids, source_name, sources_label, split_path};
use crate::host;
use crate::look::{look, mono_family, radius, text};
use crate::query::{self, Held};
use crate::ui::data;
use crate::ui::environments::parts::{kept_focus, sm, small, status, xs};
use crate::ui::icons::{brand, icon};
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::checkbox::Checkbox;
use crate::ui::kit::scroll_area::ScrollArea;
use crate::ui::kit::toast_stack::{self, Toast};
use crate::ui::kit::tooltip::Tooltip;
use crate::ui::kit::{focus_ring, focus_visible, part, tabular};

const SCANS: &str = "onboarding-scan";
const SCAN_LIMIT: &str = "Scan limit reached. Some projects or conversations may be missing.";

fn now() -> u64 {
    ade_core::store::now_ms()
}

/// An import has run to its end: the page goes on to finish.
pub struct Imported;

pub struct Projects {
    /// The agents whose history is read, `None` until they are known.
    sources: Vec<&'static str>,
    /// Agent history is read only after the user asks: Find my projects, a kept selection, or Settings' import.
    pub asked: bool,
    scan: Option<(Held<ProjectScan>, Subscription)>,
    live: Held<Vec<ade_host::projects::ProjectEntry>>,
    /// The page keeps its own copy, so a failed write cannot undo a choice.
    selection: Option<ImportSelection>,
    include_usage: bool,
    reviewing: bool,
    /// The repositories folded in the list, and whether the folders outside Git are open.
    folded: HashSet<String>,
    other_open: bool,
    /// The page works: nothing here changes.
    pub busy: bool,
    /// Per project, so a retry that skips finished projects still counts their threads.
    imported: HashMap<String, usize>,
    finished: HashMap<String, String>,
    with_history: HashMap<String, String>,
    last: Vec<String>,
    warning: String,
    _hears: Subscription,
}

impl EventEmitter<Imported> for Projects {}

type Cx<'a> = Context<'a, Projects>;

/// The list as it is to show: what is new, and what is picked.
struct Picks {
    candidates: Vec<ProjectCandidate>,
    new: HashSet<String>,
    recent: HashSet<String>,
    selected: HashSet<String>,
}

impl Projects {
    pub fn new(selection: Option<ImportSelection>, review: bool, cx: &mut Cx) -> Projects {
        // The last visit's scan is too old.
        query::invalidate(SCANS, cx);
        let live = data::projects(cx);
        let hears = query::watch(&live, cx);
        Projects {
            sources: Vec::new(),
            asked: selection.is_some() || review,
            scan: None,
            live,
            selection,
            include_usage: true,
            reviewing: review,
            folded: HashSet::new(),
            other_open: false,
            busy: false,
            imported: HashMap::new(),
            finished: HashMap::new(),
            with_history: HashMap::new(),
            last: Vec::new(),
            warning: String::new(),
            _hears: hears,
        }
    }

    /// The agents that are on: their history is what the scan reads.
    pub fn read(&mut self, sources: Vec<&'static str>, cx: &mut Cx) {
        if self.sources != sources {
            self.sources = sources;
            self.scan = None;
        }
        if self.asked && self.scan.is_none() && !self.sources.is_empty() {
            let sources: Vec<String> = self.sources.iter().map(|source| source.to_string()).collect();
            let scan = query::query(format!("{SCANS}/{}", sources.join("/")), move |app| host_side::onboarding_scan(app, sources.clone()), cx).fresh_for(Duration::from_secs(30), cx);
            let hears = query::watch(&scan, cx);
            self.scan = Some((scan, hears));
        }
    }

    fn found<'a>(&self, cx: &'a App) -> Option<&'a Rc<ProjectScan>> {
        self.scan.as_ref().and_then(|(scan, _)| scan.data(cx))
    }

    /// Asked for, and not answered yet.
    pub fn scanning(&self, cx: &App) -> bool {
        self.asked && self.found(cx).is_none()
    }

    fn picks(&self, cx: &App) -> Picks {
        let candidates = self.found(cx).map(|scan| scan.candidates.clone()).unwrap_or_default();
        // Folders already projects stay listed, but their history comes in again only when picked. The scan can be old,
        // so the live list decides.
        let live = self.live.data(cx).map(|projects| projects.iter().map(|project| project.path.as_str()).collect::<Vec<_>>());
        let new: HashSet<String> = candidates.iter().filter(|candidate| is_new(candidate, live.clone())).map(|candidate| candidate.path.clone()).collect();
        let now = now();
        let recent: HashSet<String> = candidates.iter().filter(|candidate| recent(candidate, now) && new.contains(&candidate.path)).map(|candidate| candidate.path.clone()).collect();
        let selected = selected(&candidates, &recent, self.selection.as_ref()).into_iter().map(|candidate| candidate.path.clone()).collect();
        Picks { candidates, new, recent, selected }
    }

    /// How many projects are picked, and how many of those are new.
    pub fn picked(&self, cx: &App) -> (usize, usize) {
        let picks = self.picks(cx);
        (picks.selected.len(), picks.selected.intersection(&picks.new).count())
    }

    pub(super) fn select(&mut self, keys: HashSet<String>, opted_out: bool, cx: &mut Cx) {
        let known_keys = self.found(cx).map(|scan| scan.candidates.iter().map(|candidate| candidate.path.clone()).collect()).unwrap_or_default();
        let selection = ImportSelection { known_keys, keys: keys.into_iter().collect(), opted_out };
        self.selection = Some(selection.clone());
        host::blocking(move |app| host_side::onboarding_selection_save(app, selection), cx).detach();
        cx.notify();
    }

    fn toggle(&mut self, keys: &[String], on: bool, cx: &mut Cx) {
        let mut picked = self.picks(cx).selected;
        for key in keys {
            if on {
                picked.insert(key.clone())
            } else {
                picked.remove(key)
            };
        }
        self.select(picked, false, cx);
    }

    /// Where the page lands, what was left behind and how many threads came in.
    pub fn outcome(&self) -> (Option<String>, String, usize) {
        (landing(&self.last, &self.with_history, &self.finished), self.warning.clone(), self.total())
    }

    fn total(&self) -> usize {
        self.last.iter().filter_map(|key| self.imported.get(key)).sum()
    }

    /// Adds the picked projects and imports each one's history; `Imported` says that it ended.
    pub fn import(&mut self, cx: &mut Cx) {
        let picks = self.picks(cx);
        // Kept now, so after a restart in the middle of it these stay checked even once they exist.
        self.select(picks.selected.clone(), false, cx);
        self.warning = String::new();
        self.last = picks.candidates.into_iter().map(|candidate| candidate.path).filter(|key| picks.selected.contains(key)).collect();
        let sources: Vec<String> = self.sources.iter().map(|source| source.to_string()).collect();
        let left: Vec<String> = self.last.iter().filter(|key| !self.finished.contains_key(*key)).cloned().collect();
        cx.spawn(async move |this, cx| {
            let (mut skipped, mut failed) = (0, false);
            for key in left {
                let (path, sources) = (key.clone(), sources.clone());
                let Ok(running) = this.update(cx, |_, cx| host::call(move |app| host_side::onboarding_import(app, path, sources), cx)) else { return };
                let outcome = running.await;
                let _ = this.update(cx, |this, _| match outcome {
                    Ok(outcome) => {
                        *this.imported.entry(key.clone()).or_default() += outcome.imported as usize;
                        skipped += outcome.skipped as usize;
                        if outcome.imported > 0 {
                            this.with_history.insert(key.clone(), outcome.project.clone());
                        }
                        if outcome.skipped == 0 {
                            this.finished.insert(key, outcome.project);
                        }
                    }
                    // The project stays unfinished: the report says so, and a second Start tries it again.
                    Err(_) => failed = true,
                });
            }
            let _ = this.update(cx, |this, cx| {
                if failed {
                    this.scan_again(cx);
                }
                for key in [data::PROJECTS, data::SESSIONS, data::SIDEBAR] {
                    query::invalidate(key, cx);
                }
                let complete = this.last.iter().all(|key| this.finished.contains_key(key));
                this.warning = import_warning(this.total(), skipped, complete);
                cx.emit(Imported);
            });
        })
        .detach();
    }

    fn scan_again(&self, cx: &mut Cx) {
        if let Some((scan, _)) = &self.scan {
            scan.update(cx, |scan, cx| scan.refetch(cx));
        }
    }

    /// Reads the agents' history, and allows their usage stats when the user left that on.
    fn find(&mut self, window: &mut Window, cx: &mut Cx) {
        self.asked = true;
        self.read(self.sources.clone(), cx);
        cx.notify();
        if !self.include_usage {
            return;
        }
        let wanted: Vec<UsageAgent> = self
            .sources
            .iter()
            .filter_map(|source| match *source {
                "claudeAgent" => Some(UsageAgent::Claude),
                "codex" => Some(UsageAgent::Codex),
                _ => None,
            })
            .collect();
        let allow = |app: ade_host::shell::AppHandle| async move {
            let access = usage::usage_access(app.state()).await?;
            // Only agents nobody was asked about: an answer already given stays.
            let new = access.agents.iter().filter(|agent| agent.state == UsageAccessState::Unanswered && wanted.contains(&agent.agent));
            let choices: Vec<_> = new.map(|agent| UsageAccessChoice { agent: agent.agent, allowed: true }).collect();
            if !access.locked && !choices.is_empty() {
                usage::usage_access_set(app.state(), UsageAccessInput { choices }).await?;
            }
            Ok::<(), String>(())
        };
        let allowed = host::call(allow, cx);
        cx.spawn_in(window, async move |_, cx| {
            // The search goes ahead either way; Usage asks again for any agent that did not save.
            if let Err(error) = allowed.await {
                let _ = cx.update(|window, cx| toast_stack::show(Toast::error("Could not save usage access").description(error), window, cx));
            }
        })
        .detach();
    }

    /// Asks before reading agent history: one click finds projects and can also allow usage stats.
    fn question(&self, cx: &mut Cx) -> Vec<AnyElement> {
        let history = sources_label(&self.sources);
        let about = format!("Agent can read your {history} session history to find the folders you worked in, and their git remotes.");
        let find = small("find", Variant::Secondary, "Find my projects").disabled(self.busy).on_click(cx.listener(|this, _, window, cx| this.find(window, cx)));
        let words = div().flex_1().min_w_0().child(text(div(), 500, 14., 20.).child("Bring in your projects")).child(
            // The engine measures the first line a fraction wider than the page did, and would break it a word earlier.
            xs().mr(px(-2.)).text_color(look(cx).text_secondary).child(about),
        );
        let row = div().flex().flex_wrap().min_h(px(40.)).items_center().gap_x(px(12.)).gap_y(px(8.)).py(px(4.)).child(row_icon(cx).child(icon("folder-open", 16.))).child(words).child(find);
        let usage = Checkbox::new("usage", self.include_usage).label("Also show my usage stats from these agents, which can read their sign-in to check limits").disabled(self.busy).on_change(
            cx.processor(|this, on, _, cx| {
                this.include_usage = on;
                cx.notify();
            }),
        );
        vec![row.into_any_element(), xs().py(px(4.)).pl(px(32.)).text_color(look(cx).text_secondary).child(usage).into_any_element()]
    }

    fn retry(&self, cx: &mut Cx) -> Button {
        small("retry", Variant::Ghost, "Retry").on_click(cx.listener(|this, _, _, cx| this.scan_again(cx)))
    }

    fn list(&self, window: &mut Window, cx: &mut Cx) -> Vec<AnyElement> {
        let label = sources_label(&self.sources);
        let look = look(cx).tokens.clone();
        let (loading, error) = self.scan.as_ref().map_or((false, None), |(scan, _)| (scan.read(cx).loading, scan.error(cx).cloned()));
        let picks = self.picks(cx);
        let truncated = self.found(cx).is_some_and(|scan| scan.truncated);
        if picks.candidates.is_empty() {
            let line = if loading {
                let line = text(div(), 400, 14., 40.).text_color(look.text_secondary).child(format!("Looking for projects in your {label} history…"));
                status("looking", line).into_any_element()
            } else if let Some(error) = error {
                let said = SharedString::from(format!("Could not check projects. {error}"));
                let row = sm().id("scan-failed").role(Role::Alert).aria_label(said.clone()).flex().min_h(px(40.)).items_center().justify_between().gap(px(12.));
                row.text_color(look.text_secondary).child(div().min_w_0().child(said)).child(self.retry(cx)).into_any_element()
            } else if truncated {
                status("scan-limit", text(div(), 400, 12., 40.).text_color(look.text_secondary).child(SCAN_LIMIT)).into_any_element()
            } else {
                return Vec::new();
            };
            return vec![line];
        }

        let (count, all) = (picks.selected.len(), picks.candidates.len());
        let usual = default_keys(&picks.candidates, &picks.recent, &picks.new);
        let partial = count > 0 && count < all && picks.selected != usual;
        let master = Checkbox::new("import", count > 0).indeterminate(partial).name(import_label(count)).disabled(self.busy).on_change(cx.processor(move |this: &mut Projects, on: bool, _, cx| {
            let keys = if on { usual.clone() } else { HashSet::new() };
            this.select(keys, !on, cx);
        }));
        let words = div().flex_1().min_w_0().child(text(div(), 500, 14., 20.).child(import_label(count))).child(xs().text_color(look.text_secondary).child(format!("From your {label} history")));
        let reviewing = self.reviewing;
        let review = Button::new("review")
            .variant(Variant::Ghost)
            .size_of(Size::Sm)
            .finish(move |button| button.aria_expanded(reviewing))
            .label(if reviewing { "Hide".into() } else { format!("Review all {all}") })
            .child(turned("chevron-down", 14., reviewing, 0.5));
        let review = review.on_click(cx.listener(|this, _, _, cx| {
            this.reviewing = !this.reviewing;
            cx.notify();
        }));
        let mut rows = vec![div().flex().min_h(px(40.)).items_center().gap(px(12.)).py(px(4.)).child(row_icon(cx).child(master)).child(words).child(review).into_any_element()];
        if reviewing {
            rows.push(self.review(&picks, window, cx));
        }
        if truncated {
            rows.push(status("scan-limit", xs().pl(px(32.)).text_color(look.text_secondary).child(SCAN_LIMIT)).into_any_element());
        }
        if let Some(error) = error {
            let said = SharedString::from(format!("Could not check projects again. {error}"));
            let row = sm().id("scan-failed").role(Role::Alert).aria_label(said.clone()).flex().items_center().justify_between().gap(px(12.)).pl(px(32.)).text_color(look.text_secondary);
            rows.push(row.child(div().min_w_0().child(said)).child(self.retry(cx)).into_any_element());
        }
        rows
    }

    /// Every project found, with a checkbox for each.
    fn review(&self, picks: &Picks, window: &mut Window, cx: &mut Cx) -> AnyElement {
        let look = look(cx).tokens.clone();
        let (count, all) = (picks.selected.len(), picks.candidates.len());
        let keys: HashSet<String> = picks.candidates.iter().map(|candidate| candidate.path.clone()).collect();
        let every = small("select-all", Variant::Ghost, "Select all").disabled(self.busy || count == all).on_click(cx.listener(move |this, _, _, cx| this.select(keys.clone(), false, cx)));
        let none = small("select-none", Variant::Ghost, "Select none").disabled(self.busy || count == 0).on_click(cx.listener(|this, _, _, cx| this.select(HashSet::new(), true, cx)));
        let head = xs()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(12.))
            .px(px(8.))
            .text_color(look.text_secondary)
            .child(status("selected", div().child(format!("{count} of {all} selected"))))
            .child(div().flex().items_center().gap(px(4.)).child(every).child(none));
        let rows = self.candidates(picks, now(), window, cx);
        let list = ScrollArea::new("candidates", ScrollbarAxis::Vertical, look.background).mt(px(4.)).max_h(px(320.)).child(div().flex().flex_col().gap(px(2.)).pr(px(12.)).children(rows));
        // The negative margin lines the list's checkboxes up with the one above it.
        div().id("to-import").role(Role::Group).aria_label("Projects to import").mx(px(-6.)).mt(px(4.)).min_w_0().child(head).child(list).into_any_element()
    }

    /// Repositories, each with its checkouts, then folders outside Git, folded under Other folders.
    fn candidates(&self, picks: &Picks, now: u64, window: &mut Window, cx: &mut Cx) -> Vec<AnyElement> {
        let (groups, other) = group_projects(&picks.candidates);
        let mut rows: Vec<AnyElement> = Vec::new();
        for group in &groups {
            if let [only] = group.candidates.as_slice() {
                rows.push(self.candidate(only, Some(&group.label), false, picks, now, cx).into_any_element());
                continue;
            }
            let open = !self.folded.contains(&group.key);
            let key = group.key.clone();
            let fold = cx.listener(move |this, _: &ClickEvent, _, cx| {
                if !this.folded.remove(&key) {
                    this.folded.insert(key.clone());
                }
                cx.notify();
            });
            let mut sources: Vec<String> = group.candidates.iter().flat_map(|candidate| candidate.sources.clone()).collect();
            sources.sort();
            sources.dedup();
            let title = text(div(), 500, 14., 20.).min_w_0().truncate().child(group.label.clone());
            let meta = meta(Some(&sources), group.threads, group.last_active_at, now, cx);
            let head = self.group_head(&group.key, &group.label, &group.candidates, picks, title, meta, open, fold, window, cx);
            let inside = open.then(|| group.candidates.iter().map(|candidate| self.candidate(candidate, None, true, picks, now, cx)).collect::<Vec<_>>());
            rows.push(div().child(head).children(inside.into_iter().flatten()).into_any_element());
        }
        if !other.is_empty() {
            let open = self.other_open;
            let fold = cx.listener(|this, _: &ClickEvent, _, cx| {
                this.other_open = !this.other_open;
                cx.notify();
            });
            let quiet = look(cx).text_secondary;
            let title = sm().min_w_0().truncate().text_color(quiet).child("Other folders");
            let count = xs().ml_auto().flex_none().font_features(tabular()).text_color(quiet).child(folder_count(other.len()));
            let head = self.group_head("other", "Other folders", &other, picks, title, count, open, fold, window, cx);
            let inside = open.then(|| other.iter().map(|candidate| self.candidate(candidate, None, true, picks, now, cx)).collect::<Vec<_>>());
            rows.push(div().child(head).children(inside.into_iter().flatten()).into_any_element());
        }
        rows
    }

    /// The row over several folders: a checkbox for all of them, and the button that folds them.
    #[allow(clippy::too_many_arguments)]
    fn group_head(
        &self,
        key: &str,
        name: &str,
        candidates: &[ProjectCandidate],
        picks: &Picks,
        title: Div,
        end: impl IntoElement,
        open: bool,
        fold: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
        window: &mut Window,
        cx: &mut Cx,
    ) -> Div {
        let id = ElementId::from(SharedString::from(key.to_string()));
        let keys: Vec<String> = candidates.iter().map(|candidate| candidate.path.clone()).collect();
        let count = keys.iter().filter(|key| picks.selected.contains(*key)).count();
        let all = Checkbox::new(part(&id, "all"), count == keys.len())
            .indeterminate(count > 0 && count < keys.len())
            .name(name.to_string())
            .disabled(self.busy)
            .on_change(cx.processor(move |this: &mut Projects, on: bool, _, cx| this.toggle(&keys, on, cx)));
        let fold_id = part(&id, "fold");
        let focus = kept_focus(fold_id.clone(), window, cx);
        let ring = focus_visible(&focus, window).then(|| focus_ring(px(0.), 0., 1., cx));
        let look = look(cx).tokens.clone();
        let button = div()
            .id(fold_id)
            .role(Role::Button)
            .aria_label(name.to_string())
            .aria_expanded(open)
            .track_focus(&focus)
            .tab_index(0)
            .relative()
            .flex()
            .flex_1()
            .min_w_0()
            .items_center()
            .gap(px(6.))
            .cursor_pointer()
            .children(ring)
            .child(turned("chevron-right", 14., open, 0.25).text_color(look.text_secondary))
            .child(title)
            .child(end)
            .on_click(fold);
        div().flex().items_center().gap(px(10.)).rounded(radius::MD).px(px(8.)).py(px(6.)).hover(move |style| style.bg(look.surface_muted)).child(all).child(button)
    }

    fn candidate(&self, candidate: &ProjectCandidate, label: Option<&str>, nested: bool, picks: &Picks, now: u64, cx: &mut Cx) -> Stateful<Div> {
        let look = look(cx).tokens.clone();
        let key = candidate.path.clone();
        let checked = picks.selected.contains(&key);
        let name = label.unwrap_or(&candidate.path).to_string();
        let box_ = Checkbox::new("pick", checked).name(name).disabled(self.busy).on_change(cx.processor({
            let key = key.clone();
            move |this: &mut Projects, on: bool, _, cx| this.toggle(std::slice::from_ref(&key), on, cx)
        }));
        let (parent, leaf) = split_path(&candidate.path);
        let path = if label.is_some() { text(div(), 400, 11., 16.5).text_color(look.text_secondary) } else { xs() };
        let path = path.flex().min_w_0().items_baseline().font_family(mono_family(cx)).when(!parent.is_empty(), |path| path.child(div().min_w_0().truncate().child(parent.to_string())));
        let path = path.child(div().max_w_full().flex_none().truncate().child(leaf.to_string()));
        let words = div().id("path").flex().flex_1().min_w_0().items_baseline().gap(px(8.)).overflow_hidden();
        let words = words.children(label.map(|label| text(div(), 500, 14., 20.).min_w_0().truncate().child(label.to_string()))).child(path);
        let words = Tooltip::text(candidate.path.clone()).break_all().on(words);
        div()
            .id(SharedString::from(key.clone()))
            .flex()
            .items_center()
            .gap(px(10.))
            .rounded(radius::MD)
            .px(px(8.))
            .py(px(6.))
            .when(nested, |row| row.pl(px(32.)))
            .hover(move |style| style.bg(look.surface_muted))
            // The row is the checkbox's label; a press on the box itself is the box's.
            .child(div().id("box").child(box_).on_click(|_, _, cx| cx.stop_propagation()))
            .child(words)
            .child(meta((!nested).then_some(&candidate.sources), candidate.thread_count, candidate.last_active_at, now, cx))
            .when(!self.busy, |row| row.cursor_pointer().on_click(cx.listener(move |this, _, _, cx| this.toggle(std::slice::from_ref(&key), !checked, cx))))
    }
}

/// A chevron, turned by `by` of a whole turn while `on`.
fn turned(name: &str, size: f32, on: bool, by: f32) -> gpui_kit::component::Icon {
    icon(name, size).when(on, |icon| icon.transform(Transformation::rotate(percentage(by))))
}

/// The agents whose history names the folder, its thread count and how long ago it was active, in fixed columns.
fn meta(sources: Option<&Vec<String>>, threads: u32, last_active_at: u64, now: u64, cx: &App) -> Div {
    let source = |id: &'static str| {
        let cell = div().id(id).flex().flex_none().items_center().justify_center().size(px(16.));
        if !sources.is_some_and(|sources| sources.iter().any(|source| source == id)) {
            return cell;
        }
        let cell = cell.role(Role::Image).aria_label(source_name(id).to_string());
        match brand_of(id) {
            Some(name) => cell.child(brand(name, 12.)),
            None => cell.child(text(div(), 500, 10., 15.).child(source_name(id)[..1].to_string())),
        }
    };
    let number = |width: f32, words: String| div().flex().flex_none().justify_end().w(px(width)).whitespace_nowrap().child(words);
    xs().ml_auto()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(4.))
        .font_features(tabular())
        .text_color(look(cx).text_secondary)
        .children(source_ids().map(source))
        .child(number(40., threads.to_string()))
        .child(number(36., age_label(last_active_at, now)))
}

impl Render for Projects {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Projects>) -> impl IntoElement {
        let rows = match self.asked {
            _ if self.sources.is_empty() => Vec::new(),
            true => self.list(window, cx),
            false => self.question(cx),
        };
        div().when(!rows.is_empty(), |page| page.child(section("Projects", window, cx).children(rows)))
    }
}
