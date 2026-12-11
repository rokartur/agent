//! The pull requests and issues of the shown session's repository, from `gh`: a list beside the one picked. A pull
//! request opens on its summary (title, stack, checks, the merge menu with why it is blocked, the change breakdown,
//! reviewers and labels), its timeline (comments with reactions, review threads, the review form) or its code, where
//! the guide steps through the stops a side turn wrote. An issue shows its comments and links to the session.

use std::path::PathBuf;

use gpui_kit::base::{Disableable as _, TestSupportExt as _};
use gpui_kit::component::diff::{Diff, DiffAnnotation, DiffFile, DiffLinePosition, DiffSide, DiffState};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::list::ListItem;
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::popover::Popover;
use gpui_kit::component::text::{TextView, TextViewState};
use gpui_kit::component::{ActiveTheme as _, IconName, Selectable as _, Sizable as _, StyledExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use serde_json::Value;

use crate::forge::{self, Outcome};
use crate::session::{self, Session};
use crate::ui::arc::{self, Badge, TEXT, Tone, Variant};

pub enum ForgeEvent {
    Close,
}

impl EventEmitter<ForgeEvent> for ForgePage {}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    PullRequests,
    Issues,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Summary,
    Timeline,
    Code,
}

/// The groups the list sorts pull requests into, in this order.
const GROUPS: [&str; 4] = ["Changes requested", "Waiting for review", "Approved", "Draft"];

/// One stop of the guide: a line of a file in the new version, and what to look at there.
#[derive(Clone, Debug, PartialEq)]
pub struct Stop {
    pub path: String,
    pub line: usize,
    pub note: String,
}

pub struct ForgePage {
    /// The session whose repository this is: the guide's side turn runs its agent, a link goes into its record.
    session: Entity<Session>,
    dir: PathBuf,
    gh: String,
    pub kind: Kind,
    pub prs: Vec<Value>,
    pub issues: Vec<Value>,
    loaded: bool,
    /// Only this group's pull requests are listed when set.
    group: Option<&'static str>,
    filter: Entity<InputState>,
    /// The pull request or issue shown, as `gh` gave it.
    pub shown: Option<Value>,
    body: Option<Entity<TextViewState>>,
    pub tab: Tab,
    diff: Entity<DiffState>,
    pub guide: Vec<Stop>,
    /// The guide's stop shown, when the guide runs.
    pub stop: Option<usize>,
    guiding: bool,
    comment: Entity<InputState>,
    title: Entity<InputState>,
    reviewer: Entity<InputState>,
    label: Entity<InputState>,
    busy: bool,
    pub error: Option<SharedString>,
    _load: Task<()>,
}

impl ForgePage {
    pub fn new(session: Entity<Session>, gh: String, kind: Kind, window: &mut Window, cx: &mut Context<ForgePage>) -> ForgePage {
        let dir = PathBuf::from(&session.read(cx).meta.cwd);
        let mut input = |placeholder: &'static str, cx: &mut Context<ForgePage>| cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
        let filter = input("Filter by title, author or number", cx);
        let comment = input("Write a comment", cx);
        let title = input("Title", cx);
        let reviewer = input("Add a reviewer by login", cx);
        let label = input("Add a label", cx);
        let filter_changed = cx.subscribe(&filter, |_, _, _: &gpui_kit::component::input::InputEvent, cx| cx.notify());
        cx.on_release(move |_, _| drop(filter_changed)).detach();
        let diff = cx.new(|cx| DiffState::new(Vec::new(), cx));
        crate::highlight::highlight_diff(&diff, cx);
        let mut page = ForgePage {
            session,
            dir,
            gh,
            kind,
            prs: Vec::new(),
            issues: Vec::new(),
            loaded: false,
            group: None,
            filter,
            shown: None,
            body: None,
            tab: Tab::Summary,
            diff,
            guide: Vec::new(),
            stop: None,
            guiding: false,
            comment,
            title,
            reviewer,
            label,
            busy: false,
            error: None,
            _load: Task::ready(()),
        };
        page.refresh(cx);
        page
    }

    /// Reads the list of the shown kind again, off the UI thread.
    pub fn refresh(&mut self, cx: &mut Context<ForgePage>) {
        let (gh, dir, kind) = (self.gh.clone(), self.dir.clone(), self.kind);
        let read = cx.background_spawn(async move {
            match kind {
                Kind::PullRequests => forge::pull_requests(&gh, &dir),
                Kind::Issues => forge::issues(&gh, &dir),
            }
        });
        self._load = cx.spawn(async move |this, cx| {
            let listed = read.await;
            let _ = this.update(cx, |this, cx| {
                this.loaded = true;
                match (listed, kind) {
                    (Ok(listed), Kind::PullRequests) => this.prs = listed,
                    (Ok(listed), Kind::Issues) => this.issues = listed,
                    (Err(error), _) => this.error = Some(error.into()),
                }
                cx.notify();
            });
        });
    }

    fn show_kind(&mut self, kind: Kind, cx: &mut Context<ForgePage>) {
        (self.kind, self.shown, self.body, self.loaded, self.error) = (kind, None, None, false, None);
        self.refresh(cx);
        cx.notify();
    }

    /// Opens pull request or issue `number` of the shown kind: its detail, and a pull request's diff.
    pub fn open(&mut self, number: u64, window: &mut Window, cx: &mut Context<ForgePage>) {
        let (gh, dir, kind) = (self.gh.clone(), self.dir.clone(), self.kind);
        let read = cx.background_spawn(async move {
            match kind {
                Kind::PullRequests => forge::pull_request(&gh, &dir, number).map(|pr| (pr, forge::diff(&gh, &dir, number).unwrap_or_default())),
                Kind::Issues => forge::issue(&gh, &dir, number).map(|issue| (issue, String::new())),
            }
        });
        (self.guide, self.stop) = (Vec::new(), None);
        cx.spawn_in(window, async move |this, cx| {
            let read = read.await;
            let _ = this.update_in(cx, |this, window, cx| {
                match read {
                    Ok((shown, patch)) => this.show(shown, &patch, window, cx),
                    Err(error) => this.error = Some(error.into()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn show(&mut self, shown: Value, patch: &str, window: &mut Window, cx: &mut Context<ForgePage>) {
        let body = shown["body"].as_str().unwrap_or("").to_string();
        self.body = Some(cx.new(|cx| TextViewState::markdown(&body, cx).selectable(true)));
        let title = shown["title"].as_str().unwrap_or("").to_string();
        self.title.update(cx, |input, cx| input.set_value(title, window, cx));
        let files = if patch.is_empty() { Vec::new() } else { DiffFile::parse(patch).unwrap_or_default() };
        self.diff.update(cx, |state, cx| state.set_files(files, cx));
        (self.shown, self.error) = (Some(shown), None);
    }

    fn number(&self) -> Option<u64> {
        self.shown.as_ref().and_then(|shown| shown["number"].as_u64())
    }

    /// Runs a `gh` write off the UI thread, then reads the shown pull request or issue and the list again.
    fn act(&mut self, action: impl FnOnce(&str, &std::path::Path, u64) -> Result<(), String> + Send + 'static, window: &mut Window, cx: &mut Context<ForgePage>) {
        let Some(number) = self.number() else { return };
        let (gh, dir) = (self.gh.clone(), self.dir.clone());
        self.busy = true;
        let task = cx.background_spawn(async move { action(&gh, &dir, number) });
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.busy = false;
                match result {
                    Ok(()) => {
                        this.open(number, window, cx);
                        this.refresh(cx);
                    }
                    Err(error) => this.error = Some(error.into()),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Sends what `input` holds through `action` and empties it.
    fn submit(&mut self, input: Entity<InputState>, action: impl FnOnce(&str, &std::path::Path, u64, &str) -> Result<(), String> + Send + 'static, window: &mut Window, cx: &mut Context<ForgePage>) {
        let text = input.read(cx).value().trim().to_string();
        if text.is_empty() {
            return;
        }
        input.update(cx, |input, cx| input.set_value("", window, cx));
        self.act(move |gh, dir, number| action(gh, dir, number, &text), window, cx);
    }

    /// Links the shown pull request or issue to the session.
    pub fn link(&mut self, cx: &mut Context<ForgePage>) {
        let Some(number) = self.number() else { return };
        let kind = if self.kind == Kind::Issues { "issue" } else { "pr" };
        self.session.update(cx, |session, cx| session.link(kind, number, cx));
        cx.notify();
    }

    /// Asks a side turn of the session's agent for a tour of the shown pull request, then steps to its first stop.
    pub fn start_guide(&mut self, window: &mut Window, cx: &mut Context<ForgePage>) {
        let Some(number) = self.number() else { return };
        let (gh, dir) = (self.gh.clone(), self.dir.clone());
        let command = session::command_of(&self.session.read(cx).meta);
        self.guiding = true;
        cx.spawn_in(window, async move |this, cx| {
            let patch = cx.background_spawn({
                let dir = dir.clone();
                async move { forge::diff(&gh, &dir, number) }
            });
            let patch: String = patch.await.unwrap_or_default().chars().take(64_000).collect();
            let ask = format!(
                "Write a guided tour of this pull request for a reviewer: 3 to 8 stops in reading order. Reply with only the stops, one a line, as `path:line: what to look at`, where line is a line number in the new version of the file.\n\n{patch}"
            );
            let reply = session::side_turn(&command, &dir.to_string_lossy(), ask, cx.background_executor().timer(session::SIDE_TURN_LIMIT)).await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.guiding = false;
                match reply {
                    Ok(reply) => {
                        this.guide = stops(&reply);
                        this.tab = Tab::Code;
                        this.step(0, window, cx);
                    }
                    Err(error) => this.error = Some(format!("No guide: {error}").into()),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Shows stop `at` of the guide: its file and line scrolled into view, with its note under the line.
    pub fn step(&mut self, at: usize, _: &mut Window, cx: &mut Context<ForgePage>) {
        let Some(stop) = self.guide.get(at) else { return };
        let position = DiffLinePosition::new(stop.path.clone(), DiffSide::Modified, stop.line);
        self.diff.update(cx, |state, cx| state.scroll_to_line(position, cx));
        self.stop = Some(at);
        cx.notify();
    }

    fn render_list(&self, cx: &mut Context<ForgePage>) -> AnyElement {
        let theme = cx.theme().clone();
        let filter = self.filter.read(cx).value().to_lowercase();
        let wanted = |item: &Value| {
            let text = format!("#{} {} {}", item["number"], item["title"].as_str().unwrap_or(""), item["author"]["login"].as_str().unwrap_or("")).to_lowercase();
            filter.is_empty() || text.contains(&filter)
        };
        let mut list = v_flex().id("forge-list").w(px(420.)).flex_none().max_h_full().overflow_y_scroll().gap_0p5();
        let shown = self.number();
        if self.kind == Kind::Issues {
            for issue in self.issues.iter().filter(|issue| wanted(issue)) {
                list = list.child(self.render_issue_row(issue, shown, cx));
            }
            return list.into_any_element();
        }
        for group in GROUPS.into_iter().filter(|group| self.group.is_none_or(|picked| picked == *group)) {
            let rows: Vec<&Value> = self.prs.iter().filter(|pr| group_of(pr) == group && wanted(pr)).collect();
            if rows.is_empty() {
                continue;
            }
            list = list.child(div().pt_2().pb_1().text_xs().font_medium().text_color(theme.muted_foreground).child(format!("{group} ({})", rows.len())));
            for pr in rows {
                list = list.child(self.render_pr_row(pr, shown, cx));
            }
        }
        list.into_any_element()
    }

    fn render_pr_row(&self, pr: &Value, shown: Option<u64>, cx: &mut Context<ForgePage>) -> ListItem {
        let theme = cx.theme();
        let number = pr["number"].as_u64().unwrap_or(0);
        let (running, passed, failed) = forge::tally(&pr["statusCheckRollup"]);
        let (checks, checks_color) = match (running, failed) {
            (_, failed) if failed > 0 => (format!("{failed} failed"), theme.danger),
            (running, _) if running > 0 => (format!("{running} running"), theme.warning),
            _ if passed > 0 => ("Passed".to_string(), theme.success),
            _ => ("No checks".to_string(), theme.muted_foreground),
        };
        let review = match pr["reviewDecision"].as_str().unwrap_or("") {
            "APPROVED" => "Approved",
            "CHANGES_REQUESTED" => "Changes",
            "REVIEW_REQUIRED" => "Review",
            _ => "No review",
        };
        let merge = if forge::blocked_reason(pr).is_none() { "Ready" } else { "Blocked" };
        let layers = forge::stack(&self.prs, number);
        let place = layers.iter().position(|layer| *layer == number).unwrap_or(0) + 1;
        let cell = |text: String, width: f32| div().flex_none().w(px(width)).truncate().text_xs().child(text);
        ListItem::new(SharedString::from(format!("pr-{number}")))
            .selected(shown == Some(number))
            .py_1()
            .child(
                v_flex()
                    .min_w_0()
                    .child(
                        h_flex()
                            .gap_2()
                            .child(div().flex_none().text_xs().text_color(theme.muted_foreground).child(format!("#{number}")))
                            .child(div().flex_1().min_w_0().truncate().text_size(TEXT).child(pr["title"].as_str().unwrap_or("").to_string()))
                            .when(layers.len() > 1, |row| row.child(Badge::new(Tone::Neutral, format!("{place}/{}", layers.len())))),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .text_color(theme.muted_foreground)
                            .child(cell(pr["author"]["login"].as_str().unwrap_or("").to_string(), 90.))
                            .child(cell(checks, 80.).text_color(checks_color))
                            .child(cell(review.to_string(), 70.))
                            .child(cell(merge.to_string(), 56.))
                            .child(cell(format!("+{} -{}", pr["additions"], pr["deletions"]), 80.)),
                    ),
            )
            .on_click(cx.listener(move |this, _, window, cx| this.open(number, window, cx)))
    }

    fn render_issue_row(&self, issue: &Value, shown: Option<u64>, cx: &mut Context<ForgePage>) -> ListItem {
        let theme = cx.theme();
        let number = issue["number"].as_u64().unwrap_or(0);
        let labels: Vec<&str> = issue["labels"].as_array().into_iter().flatten().filter_map(|label| label["name"].as_str()).collect();
        ListItem::new(SharedString::from(format!("issue-{number}")))
            .selected(shown == Some(number))
            .py_1()
            .child(
                v_flex()
                    .min_w_0()
                    .child(
                        h_flex()
                            .gap_2()
                            .child(div().flex_none().text_xs().text_color(theme.muted_foreground).child(format!("#{number}")))
                            .child(div().flex_1().min_w_0().truncate().text_size(TEXT).child(issue["title"].as_str().unwrap_or("").to_string())),
                    )
                    .child(div().text_xs().truncate().text_color(theme.muted_foreground).child(format!("{} {}", issue["author"]["login"].as_str().unwrap_or(""), labels.join(", ")))),
            )
            .on_click(cx.listener(move |this, _, window, cx| this.open(number, window, cx)))
    }

    fn render_detail(&self, cx: &mut Context<ForgePage>) -> AnyElement {
        let Some(shown) = self.shown.clone() else {
            return div().flex_1().into_any_element();
        };
        let theme = cx.theme().clone();
        let number = self.number().unwrap_or(0);
        let kind = if self.kind == Kind::Issues { "issue" } else { "pr" };
        let linked = self.session.read(cx).meta.links.contains(&(kind.to_string(), number));
        let link = arc::button("forge-link", Variant::Secondary, if linked { "Linked to this session" } else { "Link to this session" })
            .disabled(linked)
            .on_click(cx.listener(|this, _, _, cx| this.link(cx)));
        let url = shown["url"].as_str().unwrap_or("").to_string();
        let header = h_flex()
            .gap_2()
            .child(div().flex_none().text_color(theme.muted_foreground).child(format!("#{number}")))
            .child(div().flex_1().min_w_0().truncate().text_lg().font_semibold().child(shown["title"].as_str().unwrap_or("").to_string()))
            .child(link)
            .child(arc::icon_button("forge-open-github", Variant::Ghost, IconName::ExternalLink, "Open on GitHub").on_click(move |_, _, cx| cx.open_url(&url)));
        let mut detail = v_flex().id("forge-detail").flex_1().min_w_0().h_full().gap_3().child(header);
        if self.kind == Kind::Issues {
            return detail.overflow_y_scroll().children(self.body.as_ref().map(body)).child(self.render_comments(&shown, cx)).child(self.render_composer("issue", cx)).into_any_element();
        }
        let tab = |id: &'static str, label: &'static str, tab: Tab, cx: &mut Context<ForgePage>| {
            arc::button(id, Variant::Ghost, label).selected(self.tab == tab).on_click(cx.listener(move |this, _, _, cx| {
                this.tab = tab;
                cx.notify();
            }))
        };
        detail = detail.child(h_flex().gap_1().child(tab("forge-summary", "Summary", Tab::Summary, cx)).child(tab("forge-timeline", "Timeline", Tab::Timeline, cx)).child(tab(
            "forge-code",
            "Code",
            Tab::Code,
            cx,
        )));
        let body = match self.tab {
            Tab::Summary => self.render_summary(&shown, cx),
            Tab::Timeline => v_flex()
                .id("forge-timeline-body")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .gap_3()
                .child(self.render_comments(&shown, cx))
                .child(self.render_threads(&shown, cx))
                .child(self.render_review_form(cx))
                .into_any_element(),
            Tab::Code => self.render_code(cx),
        };
        detail.child(body).into_any_element()
    }

    fn render_summary(&self, pr: &Value, cx: &mut Context<ForgePage>) -> AnyElement {
        let theme = cx.theme().clone();
        let number = self.number().unwrap_or(0);
        let busy = self.busy;
        let blocked = forge::blocked_reason(pr);
        let merge = arc::button("forge-merge", Variant::Primary, "Merge").disabled(busy).dropdown_menu({
            let page = cx.entity().downgrade();
            let can_merge = blocked.is_none();
            move |menu, _, _| {
                let item = |label: &'static str, enabled: bool, action: fn(&str, &std::path::Path, u64) -> Result<(), String>| {
                    let page = page.clone();
                    PopupMenuItem::new(label).disabled(!enabled).on_click(move |_, window, cx| {
                        let _ = page.update(cx, |page, cx| page.act(action, window, cx));
                    })
                };
                menu.item(item("Squash and merge", can_merge, |gh, dir, n| forge::merge(gh, dir, n, "squash", false)))
                    .item(item("Create a merge commit", can_merge, |gh, dir, n| forge::merge(gh, dir, n, "merge", false)))
                    .item(item("Rebase and merge", can_merge, |gh, dir, n| forge::merge(gh, dir, n, "rebase", false)))
                    .separator()
                    .item(item("Update branch", true, forge::update_branch))
                    .item(item("Merge when ready (auto-merge)", !can_merge, |gh, dir, n| forge::merge(gh, dir, n, "squash", true)))
            }
        });
        let blocked_line = div()
            .id("forge-blocked")
            .test_support()
            .text_size(TEXT)
            .text_color(if blocked.is_some() { theme.warning } else { theme.success })
            .child(blocked.clone().unwrap_or_else(|| "Ready to merge.".into()));
        let checks = pr["statusCheckRollup"].as_array().cloned().unwrap_or_default();
        let (running, passed, failed) = forge::tally(&pr["statusCheckRollup"]);
        let checks_button = arc::button("forge-checks", Variant::Secondary, format!("Checks: {passed} passed, {failed} failed, {running} running"));
        let checks_popover = Popover::new("forge-checks-popover").anchor(Anchor::TopLeft).trigger(checks_button).content(move |_, _, cx| {
            let theme = cx.theme();
            let rows = checks.iter().map(|check| {
                let (word, color) = match forge::outcome(check) {
                    Outcome::Passed => ("passed", theme.success),
                    Outcome::Failed => ("failed", theme.danger),
                    Outcome::Running => ("running", theme.warning),
                };
                let url = forge::check_url(check).to_string();
                h_flex()
                    .id(SharedString::from(format!("check-{}", forge::check_name(check))))
                    .test_support()
                    .gap_2()
                    .cursor_pointer()
                    .child(div().w(px(56.)).text_color(color).child(word))
                    .child(div().flex_1().truncate().child(forge::check_name(check).to_string()))
                    .on_click(move |_, _, cx| cx.open_url(&url))
            });
            v_flex().id("forge-checks-list").w(px(360.)).gap_1().text_size(TEXT).children(rows)
        });
        let layers = forge::stack(&self.prs, number);
        let stack = (layers.len() > 1).then(|| {
            let place = layers.iter().position(|layer| *layer == number).unwrap_or(0) + 1;
            let titles: Vec<(u64, String, String)> = layers
                .iter()
                .filter_map(|layer| self.prs.iter().find(|pr| pr["number"].as_u64() == Some(*layer)))
                .map(|pr| (pr["number"].as_u64().unwrap_or(0), pr["title"].as_str().unwrap_or("").to_string(), pr["baseRefName"].as_str().unwrap_or("").to_string()))
                .collect();
            let page = cx.entity().downgrade();
            Popover::new("forge-stack").anchor(Anchor::TopLeft).trigger(arc::button("forge-stack-chip", Variant::Secondary, format!("{place}/{}", layers.len()))).content(move |_, _, _| {
                let rows = titles.iter().enumerate().map(|(ix, (number, title, base))| {
                    let (page, number) = (page.clone(), *number);
                    h_flex().id(("stack-layer", ix)).gap_2().cursor_pointer().child(format!("{}. #{number} {title}", ix + 1)).child(div().text_xs().child(format!("onto {base}"))).on_click(
                        move |_, window, cx| {
                            let _ = page.update(cx, |page, cx| page.open(number, window, cx));
                        },
                    )
                });
                v_flex().w(px(360.)).gap_1().text_size(TEXT).children(rows)
            })
        });
        let breakdown = forge::breakdown(&pr["files"]).into_iter().map(|(kind, files, added, removed)| {
            v_flex()
                .p_2()
                .min_w(px(96.))
                .rounded(theme.radius)
                .border_1()
                .border_color(theme.border)
                .child(div().text_xs().text_color(theme.muted_foreground).child(format!("{kind}, {files} file{}", if files == 1 { "" } else { "s" })))
                .child(h_flex().gap_2().text_size(TEXT).child(div().text_color(theme.success).child(format!("+{added}"))).child(div().text_color(theme.danger).child(format!("-{removed}"))))
        });
        let names = |list: &Value, key: &str| list.as_array().into_iter().flatten().filter_map(|item| item[key].as_str().map(String::from)).collect::<Vec<_>>().join(", ");
        let reviewers = names(&pr["reviewRequests"], "login");
        let labels = names(&pr["labels"], "name");
        let save_title = arc::button("forge-save-title", Variant::Secondary, "Rename").disabled(busy).on_click(cx.listener(|this, _, window, cx| {
            let input = this.title.clone();
            this.submit(input, |gh, dir, n, text| forge::edit(gh, dir, n, "title", text), window, cx)
        }));
        let add_reviewer = arc::button("forge-add-reviewer", Variant::Secondary, "Add").disabled(busy).on_click(cx.listener(|this, _, window, cx| {
            let input = this.reviewer.clone();
            this.submit(input, |gh, dir, n, text| forge::edit(gh, dir, n, "add-reviewer", text), window, cx)
        }));
        let add_label = arc::button("forge-add-label", Variant::Secondary, "Add").disabled(busy).on_click(cx.listener(|this, _, window, cx| {
            let input = this.label.clone();
            this.submit(input, |gh, dir, n, text| forge::edit(gh, dir, n, "add-label", text), window, cx)
        }));
        let muted = |text: String| div().text_xs().text_color(theme.muted_foreground).child(text);
        v_flex()
            .id("forge-summary-body")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .gap_3()
            .child(muted(format!("{} wants to merge {} into {}", pr["author"]["login"].as_str().unwrap_or(""), pr["headRefName"].as_str().unwrap_or(""), pr["baseRefName"].as_str().unwrap_or(""))))
            .child(h_flex().gap_2().child(div().flex_1().child(Input::new(&self.title).small())).child(save_title))
            .child(h_flex().gap_2().children(stack).child(checks_popover).child(merge))
            .child(blocked_line)
            .child(h_flex().gap_2().flex_wrap().children(breakdown))
            .child(
                v_flex()
                    .gap_1()
                    .child(muted(format!("Reviewers: {}", if reviewers.is_empty() { "none requested" } else { &reviewers })))
                    .child(h_flex().gap_2().child(div().flex_1().child(Input::new(&self.reviewer).small())).child(add_reviewer)),
            )
            .child(
                v_flex()
                    .gap_1()
                    .child(muted(format!("Labels: {}", if labels.is_empty() { "none" } else { &labels })))
                    .child(h_flex().gap_2().child(div().flex_1().child(Input::new(&self.label).small())).child(add_label)),
            )
            .children(self.body.as_ref().map(body))
            .into_any_element()
    }

    fn render_comments(&self, shown: &Value, cx: &mut Context<ForgePage>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let comments = shown["comments"].as_array().cloned().unwrap_or_default();
        let rows = comments.into_iter().enumerate().map(|(ix, comment)| {
            let id = comment["id"].as_str().unwrap_or("").to_string();
            let reactions: Vec<String> =
                comment["reactionGroups"].as_array().into_iter().flatten().filter_map(|group| Some(format!("{} {}", group["content"].as_str()?, group["users"]["totalCount"]))).collect();
            let react = arc::button(("react", ix), Variant::Ghost, "+1").disabled(self.busy || id.is_empty()).on_click(cx.listener(move |this, _, window, cx| {
                let id = id.clone();
                this.act(move |gh, dir, _| forge::react(gh, dir, &id, "+1"), window, cx);
            }));
            v_flex()
                .gap_1()
                .p_2()
                .rounded(theme.radius)
                .border_1()
                .border_color(theme.border)
                .child(div().text_xs().text_color(theme.muted_foreground).child(comment["author"]["login"].as_str().unwrap_or("").to_string()))
                .child(div().text_size(TEXT).child(comment["body"].as_str().unwrap_or("").to_string()))
                .child(h_flex().gap_2().text_xs().text_color(theme.muted_foreground).child(reactions.join("  ")).child(react))
        });
        v_flex().gap_2().children(rows)
    }

    fn render_threads(&self, pr: &Value, cx: &mut Context<ForgePage>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let threads = pr["threads"].as_array().cloned().unwrap_or_default();
        let rows = threads.into_iter().enumerate().map(|(ix, thread)| {
            let id = thread["id"].as_str().unwrap_or("").to_string();
            let resolved = thread["isResolved"] == true;
            let place = format!("{}:{}", thread["path"].as_str().unwrap_or(""), thread["line"]);
            let comments = thread["comments"]["nodes"].as_array().cloned().unwrap_or_default();
            let lines = comments.iter().map(|comment| div().text_size(TEXT).child(format!("{}: {}", comment["author"]["login"].as_str().unwrap_or(""), comment["body"].as_str().unwrap_or(""))));
            let resolve =
                arc::button(("resolve-thread", ix), Variant::Ghost, if resolved { "Resolved" } else { "Resolve" }).disabled(resolved || self.busy).on_click(cx.listener(move |this, _, window, cx| {
                    let id = id.clone();
                    this.act(move |gh, dir, _| forge::resolve_thread(gh, dir, &id), window, cx);
                }));
            v_flex()
                .gap_1()
                .p_2()
                .rounded(theme.radius)
                .border_1()
                .border_color(theme.border)
                .when(resolved, |this| this.opacity(0.6))
                .child(h_flex().gap_2().child(div().flex_1().text_xs().text_color(theme.muted_foreground).child(place)).child(resolve))
                .children(lines)
        });
        v_flex().gap_2().children(rows)
    }

    fn render_review_form(&self, cx: &mut Context<ForgePage>) -> impl IntoElement {
        let verdict = |id: &'static str, label: &'static str, verdict: &'static str, cx: &mut Context<ForgePage>| {
            arc::button(id, Variant::Secondary, label).disabled(self.busy).on_click(cx.listener(move |this, _, window, cx| {
                let input = this.comment.clone();
                let text = input.read(cx).value().trim().to_string();
                input.update(cx, |input, cx| input.set_value("", window, cx));
                this.act(move |gh, dir, n| forge::review(gh, dir, n, verdict, &text), window, cx);
            }))
        };
        let comment = arc::button("forge-comment", Variant::Secondary, "Comment").disabled(self.busy).on_click(cx.listener(|this, _, window, cx| {
            let input = this.comment.clone();
            this.submit(input, |gh, dir, n, text| forge::comment(gh, dir, "pr", n, text), window, cx)
        }));
        v_flex().gap_2().child(Input::new(&self.comment).small()).child(h_flex().gap_2().child(comment).child(verdict("forge-approve", "Approve", "approve", cx)).child(verdict(
            "forge-request-changes",
            "Request changes",
            "request-changes",
            cx,
        )))
    }

    fn render_composer(&self, kind: &'static str, cx: &mut Context<ForgePage>) -> impl IntoElement {
        let send = arc::button("forge-issue-comment", Variant::Secondary, "Comment").disabled(self.busy).on_click(cx.listener(move |this, _, window, cx| {
            let input = this.comment.clone();
            this.submit(input, move |gh, dir, n, text| forge::comment(gh, dir, kind, n, text), window, cx)
        }));
        h_flex().gap_2().child(div().flex_1().child(Input::new(&self.comment).small())).child(send)
    }

    fn render_code(&self, cx: &mut Context<ForgePage>) -> AnyElement {
        let theme = cx.theme().clone();
        let annotations = self.stop.and_then(|at| self.guide.get(at)).map(|stop| DiffAnnotation::line(("guide", 0usize), DiffLinePosition::new(stop.path.clone(), DiffSide::Modified, stop.line)));
        let note: SharedString = self.stop.and_then(|at| self.guide.get(at)).map(|stop| stop.note.clone()).unwrap_or_default().into();
        let accent = theme.primary;
        let diff = Diff::new(&self.diff)
            .flex_1()
            .min_h_0()
            .annotations(annotations)
            .render_annotation(move |_, _, _| div().px_2().py_1().border_l_2().border_color(accent).text_size(TEXT).child(note.clone()).into_any_element());
        let stepper = match self.stop {
            Some(at) => {
                let stop = &self.guide[at];
                let count = self.guide.len();
                h_flex()
                    .gap_2()
                    .text_size(TEXT)
                    .child(arc::button("guide-previous", Variant::Ghost, "Previous").disabled(at == 0).on_click(cx.listener(move |this, _, window, cx| this.step(at - 1, window, cx))))
                    .child(div().flex_1().min_w_0().truncate().child(format!("Stop {}/{count}: {}:{}", at + 1, stop.path, stop.line)))
                    .child(arc::button("guide-next", Variant::Ghost, "Next").disabled(at + 1 == count).on_click(cx.listener(move |this, _, window, cx| this.step(at + 1, window, cx))))
            }
            None => h_flex().child(
                arc::button("guide-start", Variant::Secondary, if self.guiding { "Writing the guide..." } else { "Guide me through it" })
                    .disabled(self.guiding)
                    .on_click(cx.listener(|this, _, window, cx| this.start_guide(window, cx))),
            ),
        };
        v_flex().flex_1().min_h_0().gap_2().child(stepper).child(diff).into_any_element()
    }
}

/// The group a pull request lists under.
fn group_of(pr: &Value) -> &'static str {
    if pr["isDraft"] == true {
        return "Draft";
    }
    match pr["reviewDecision"].as_str().unwrap_or("") {
        "CHANGES_REQUESTED" => "Changes requested",
        "APPROVED" => "Approved",
        _ => "Waiting for review",
    }
}

/// The guide's stops from the side turn's reply: each line `path:line: note`, maybe in a list or backticks; other
/// lines are left out.
pub fn stops(reply: &str) -> Vec<Stop> {
    let mut stops = Vec::new();
    for line in reply.lines() {
        let mut line = line.trim().trim_start_matches(['-', '*']).trim();
        if let Some((marker, rest)) = line.split_once(". ")
            && marker.chars().all(|c| c.is_ascii_digit())
        {
            line = rest;
        }
        let line = line.replace('`', "");
        let mut parts = line.splitn(3, ':');
        let (Some(path), Some(number), note) = (parts.next(), parts.next(), parts.next()) else { continue };
        let Ok(number) = number.trim().parse::<usize>() else { continue };
        stops.push(Stop { path: path.trim().to_string(), line: number, note: note.unwrap_or("").trim().to_string() });
    }
    stops
}

impl Render for ForgePage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<ForgePage>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let kind = |id: &'static str, label: &'static str, kind: Kind, cx: &mut Context<ForgePage>| {
            arc::button(id, Variant::Ghost, label).selected(self.kind == kind).on_click(cx.listener(move |this, _, _, cx| this.show_kind(kind, cx)))
        };
        let mut header = h_flex()
            .gap_2()
            .child(kind("forge-pull-requests", "Pull requests", Kind::PullRequests, cx))
            .child(kind("forge-issues", "Issues", Kind::Issues, cx))
            .child(div().flex_1().child(Input::new(&self.filter).small()));
        if self.kind == Kind::PullRequests {
            let picked = self.group;
            let page = cx.entity().downgrade();
            header = header.child(arc::button("forge-group", Variant::Ghost, picked.unwrap_or("All groups")).dropdown_menu(move |mut menu, _, _| {
                for group in std::iter::once(None).chain(GROUPS.map(Some)) {
                    let page = page.clone();
                    menu = menu.item(PopupMenuItem::new(group.unwrap_or("All groups")).checked(picked == group).on_click(move |_, _, cx| {
                        let _ = page.update(cx, |page, cx| {
                            page.group = group;
                            cx.notify();
                        });
                    }));
                }
                menu
            }));
        }
        header = header
            .child(arc::icon_button("forge-refresh", Variant::Ghost, IconName::RefreshCw, "Refresh").on_click(cx.listener(|this, _, _, cx| this.refresh(cx))))
            .child(arc::button("close-forge", Variant::Ghost, "Done").on_click(cx.listener(|_, _, _, cx| cx.emit(ForgeEvent::Close))));
        let empty = self.loaded && if self.kind == Kind::Issues { self.issues.is_empty() } else { self.prs.is_empty() };
        let body = if empty && self.error.is_none() {
            let (title, description) = match self.kind {
                Kind::PullRequests => ("No open pull requests", "Pull requests open in this repository show here."),
                Kind::Issues => ("No open issues", "Issues open in this repository show here."),
            };
            div().flex_1().child(arc::EmptyState::new("forge-empty", IconName::Github, title).description(description)).into_any_element()
        } else {
            h_flex().flex_1().min_h_0().items_start().gap_4().child(self.render_list(cx)).child(self.render_detail(cx)).into_any_element()
        };
        v_flex()
            .id("forge-page")
            .size_full()
            .p_4()
            .gap_3()
            .child(header)
            .children(self.error.clone().map(|error| div().id("forge-error").text_size(TEXT).text_color(theme.danger).child(error)))
            .child(body)
    }
}

/// A pull request's or issue's text, which anyone can write on a public repository.
fn body(state: &Entity<TextViewState>) -> TextView {
    TextView::new(state).on_link_click(|url, _, _, cx| {
        if forge::is_web(url) {
            cx.open_url(url);
        }
    })
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use gpui_kit::component::diff::{DiffLinePosition, DiffSide};
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{AnyWindowHandle, AppContext as _, Context, Entity, TestAppContext, Window, px, size};

    use super::{ForgePage, Kind, Tab, stops};
    use crate::forge;
    use crate::session::Session;
    use crate::store::Store;

    #[test]
    fn the_guide_reads_one_stop_a_line() {
        let reply = "Here is the tour:\n`src/api.rs:12: the new endpoint`\n- src/db.rs:40: where it stores\n3. src/main.rs:7: wiring\nno stop here";
        let stops = stops(reply);
        assert_eq!(stops.iter().map(|stop| (stop.path.as_str(), stop.line)).collect::<Vec<_>>(), [("src/api.rs", 12), ("src/db.rs", 40), ("src/main.rs", 7)]);
        assert_eq!(stops[0].note, "the new endpoint");
    }

    /// The page over a session in a fresh folder, with a fake `gh` that gives `answers`; `agent` runs the side turns.
    fn open(name: &str, answers: &[(&str, &str)], agent: Vec<String>, cx: &mut TestAppContext) -> (AnyWindowHandle, Entity<ForgePage>, Entity<Session>) {
        cx.update(gpui_kit::init);
        cx.executor().allow_parking();
        let root = std::env::temp_dir().join(format!("ade-m10-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let gh = crate::forge::tests::fake_gh(&root.join("bin"), answers).to_string_lossy().into_owned();
        let store = Rc::new(RefCell::new(Store::open(&root.join("store")).unwrap()));
        let meta = Session::new_meta(&root.to_string_lossy(), agent);
        let mut views = None;
        let window = cx.open_window(size(px(1200.), px(800.)), |window, cx| {
            let session = cx.new(|cx| Session::open(store, meta, cx).unwrap());
            let page = cx.new(|cx| ForgePage::new(session.clone(), gh, Kind::PullRequests, window, cx));
            views = Some((page.clone(), session));
            gpui_kit::base::Root::new(page, window, cx)
        });
        let (page, session) = views.unwrap();
        (window.into(), page, session)
    }

    /// Runs the executor, with `gh`'s real processes, until `done`.
    fn wait(cx: &mut TestAppContext, page: &Entity<ForgePage>, done: impl Fn(&ForgePage) -> bool) {
        for _ in 0..500 {
            cx.run_until_parked();
            if cx.update(|cx| done(page.read(cx))) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("the page did not get there: {:?}", cx.update(|cx| page.read(cx).error.clone()));
    }

    fn update(cx: &mut TestAppContext, window: AnyWindowHandle, page: &Entity<ForgePage>, change: impl FnOnce(&mut ForgePage, &mut Window, &mut Context<ForgePage>)) {
        cx.update_window(window, |_, window, cx| page.update(cx, |page, cx| change(page, window, cx))).unwrap();
    }

    const PR: &str = r#"{"number":7,"title":"Add API","url":"https://github.com/me/api/pull/7","headRefName":"api","baseRefName":"main","mergeStateStatus":"BLOCKED","reviewDecision":"","isDraft":false,"statusCheckRollup":[{"name":"build","conclusion":"SUCCESS"},{"name":"test","conclusion":"FAILURE","detailsUrl":"https://ci/test"}],"files":[{"path":"src/api.rs","additions":3,"deletions":0}],"comments":[],"reviews":[]}"#;
    const DIFF: &str = "diff --git a/src/api.rs b/src/api.rs\n--- a/src/api.rs\n+++ b/src/api.rs\n@@ -1,2 +1,5 @@\n fn a() {}\n+fn b() {}\n+fn c() {}\n+fn d() {}\n fn e() {}\n";
    const THREADS: &str = r#"{"data":{"repository":{"pullRequest":{"reviewThreads":{"nodes":[]}}}}}"#;

    fn answers(list: &str) -> [(&str, &str); 4] {
        [("pr list", list), ("pr view 7", PR), ("pr diff 7", DIFF), ("api graphql", THREADS)]
    }

    #[gpui_kit::test]
    fn with_a_fake_gh_the_pull_request_page_lists_the_checks_and_the_merge_menu_names_the_blocking_reason(cx: &mut TestAppContext) {
        let list = format!("[{PR}]");
        let (window, page, _) = open("forge-page", &answers(&list), vec!["/nonexistent/agent".into()], cx);
        wait(cx, &page, |page| page.loaded);
        assert_eq!(cx.update(|cx| page.read(cx).prs.len()), 1);
        update(cx, window, &page, |page, window, cx| page.open(7, window, cx));
        wait(cx, &page, |page| page.shown.is_some());
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert!(window.try_find("forge-blocked").is_some(), "the blocking reason shows under the merge menu");
            window.click("forge-checks", cx);
            window.render_frame(cx);
            assert!(window.try_find("check-test").is_some() && window.try_find("check-build").is_some(), "the checks popover lists each check");
        })
        .unwrap();
        let reason = cx.update(|cx| forge::blocked_reason(page.read(cx).shown.as_ref().unwrap()));
        assert_eq!(reason.as_deref(), Some("1 required check failed."));
    }

    #[gpui_kit::test]
    fn a_fake_side_turn_with_three_stops_steps_the_diff_to_each_file_and_line(cx: &mut TestAppContext) {
        let dir = std::env::temp_dir().join(format!("ade-m10-guide-agent-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let agent = dir.join("guide-agent.sh");
        // printf, not echo: sh's echo turns the JSON's \n into a line break.
        let chunk = |text: &str| {
            format!(
                r#"printf '%s\n' '{{"jsonrpc":"2.0","method":"session/update","params":{{"sessionId":"s","update":{{"sessionUpdate":"agent_message_chunk","content":{{"type":"text","text":"{text}"}}}}}}}}'"#
            )
        };
        let script = format!(
            "read -r line; echo '{{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{{\"protocolVersion\":1}}}}'\nread -r line; echo '{{\"jsonrpc\":\"2.0\",\"id\":2,\"result\":{{\"sessionId\":\"s\"}}}}'\nread -r line\n{}\n{}\n{}\necho '{{\"jsonrpc\":\"2.0\",\"id\":3,\"result\":{{\"stopReason\":\"end_turn\"}}}}'\ncat > /dev/null\n",
            chunk(r"src/api.rs:2: the new function\n"),
            chunk(r"src/api.rs:3: its helper\n"),
            chunk(r"src/api.rs:4: the last one\n"),
        );
        std::fs::write(&agent, script).unwrap();
        let list = format!("[{PR}]");
        let (window, page, _) = open("forge-guide", &answers(&list), vec!["sh".into(), agent.to_string_lossy().into_owned()], cx);
        update(cx, window, &page, |page, window, cx| page.open(7, window, cx));
        wait(cx, &page, |page| page.shown.is_some());
        update(cx, window, &page, |page, window, cx| page.start_guide(window, cx));
        wait(cx, &page, |page| !page.guide.is_empty());
        let stops: Vec<(String, usize)> = cx.update(|cx| page.read(cx).guide.iter().map(|stop| (stop.path.clone(), stop.line)).collect());
        assert_eq!(stops, [("src/api.rs".to_string(), 2), ("src/api.rs".to_string(), 3), ("src/api.rs".to_string(), 4)]);
        for at in 0..3 {
            if at > 0 {
                cx.update_window(window, |_, window, cx| window.click("guide-next", cx)).unwrap();
            }
            cx.update_window(window, |_, window, cx| {
                window.render_frame(cx);
                assert_eq!(page.read(cx).stop, Some(at));
                assert!(page.read(cx).tab == Tab::Code);
                let position = DiffLinePosition::new("src/api.rs", DiffSide::Modified, at + 2);
                assert!(page.read(cx).diff.read(cx).has_line(&position), "stop {at} is a line of the diff it scrolled to");
            })
            .unwrap();
        }
    }

    #[gpui_kit::test]
    fn linking_an_issue_to_a_session_stores_the_link_in_the_index(cx: &mut TestAppContext) {
        let issue = r#"{"number":12,"title":"Crash on start","author":{"login":"ann"},"state":"OPEN","labels":[],"comments":[],"body":"It crashes.","url":"https://github.com/me/api/issues/12"}"#;
        let list = format!("[{issue}]");
        let (window, page, session) = open("forge-issue", &[("issue list", &list), ("issue view 12", issue), ("pr list", "[]")], vec!["/nonexistent/agent".into()], cx);
        update(cx, window, &page, |page, _, cx| page.show_kind(Kind::Issues, cx));
        wait(cx, &page, |page| !page.issues.is_empty());
        update(cx, window, &page, |page, window, cx| page.open(12, window, cx));
        wait(cx, &page, |page| page.shown.is_some());
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.click("forge-link", cx);
        })
        .unwrap();
        let (id, store) = cx.update(|cx| (session.read(cx).meta.id.clone(), session.read(cx).store()));
        let root = store.borrow().root.clone();
        assert_eq!(Store::open(&root).unwrap().session(&id).unwrap().links, [("issue".to_string(), 12)], "the link is in index.log");
    }
}
