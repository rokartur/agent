//! The pull requests and issues linked to a session as a surface of the right panel, after T3 Code's
//! `ThreadPullRequestsPanel.tsx` (MIT, `web/public/licenses/t3-code-MIT.txt`), and the dialog that links one.

use std::collections::BTreeMap;
use std::time::Duration;

use ade_host::forge::{ForgeLink, ForgeSettings};
use gpui_kit::base::ScrollbarAxis;
use gpui_kit::component::input::InputState;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, ClickEvent, ClipboardItem, Context, Entity, Focusable as _, FontWeight, Role, SharedString, Subscription, Window, div, px};

use super::data::{self, Watching};
use super::links::{Open, kind_of};
use super::links_model::{Checks, checks_state, checks_text, link_state};
use super::model::{is_web, link_facts, opens_in_app, parse_item_url};
use super::parts::input;
use super::thread_links::check_icon;
use crate::i18n::tr;
use crate::look::{fade, look, mono_family, radius, text};
use crate::query::{self, Held};
use crate::ui::icons::icon;
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::context_menu::context_menu;
use crate::ui::kit::dialog::{Dialog, Handle, Header, body};
use crate::ui::kit::dropdown_menu::dropdown_menu;
use crate::ui::kit::input::Input;
use crate::ui::kit::menu::{Item, Items as Menu};
use crate::ui::kit::overlay::Initial;
use crate::ui::kit::scroll_area::ScrollArea;
use crate::ui::kit::surface::{accent, footer, nothing, small_button, tiny};
use crate::ui::kit::{tabular, tooltip};
use crate::ui::repeat::{self, Repeat};

pub struct LinkedSurface {
    session: String,
    links: Held<Vec<ForgeLink>>,
    settings: Held<ForgeSettings>,
    watching: Entity<Watching>,
    /// Why a watch did not start or stop, by pull request, until the next try.
    problems: BTreeMap<u64, String>,
    open: Open,
    _repeat: Repeat,
    _seen: [Subscription; 3],
}

impl LinkedSurface {
    pub fn new(session: String, open: Open, cx: &mut Context<LinkedSurface>) -> LinkedSurface {
        let (links, settings, watching) = (data::links(&session, cx), data::settings(cx), data::watching(cx));
        let seen = [query::watch(&links, cx), query::watch(&settings, cx), cx.observe(&watching, |_, _, cx| cx.notify())];
        let repeat = repeat::every(Duration::from_secs(120), cx, |list: &mut LinkedSurface, cx| list.links.update(cx, |links, cx| links.refetch(cx)));
        LinkedSurface { session, links, settings, watching, problems: BTreeMap::new(), open, _repeat: repeat, _seen: seen }
    }

    fn watch(&mut self, number: u64, on: bool, cx: &mut Context<LinkedSurface>) {
        let asked = data::toggle_watch(&self.session, number, on, cx);
        cx.spawn(async move |this, cx| {
            let said = asked.await.unwrap_or_else(|error| error);
            let _ = this.update(cx, |this, cx| {
                this.problems.insert(number, said);
                query::invalidate(&data::links_key(&this.session), cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// Opens the item; the setting sends a pull request link to the app's own page, Cmd or Ctrl to the browser.
    fn opens(&self, link: &ForgeLink) -> impl Fn(gpui_kit::Modifiers, &mut Window, &mut App) + Clone + 'static {
        let (session, url, open, settings) = (self.session.clone(), link.url.clone(), self.open.clone(), self.settings.clone());
        let (kind, number) = (kind_of(link), link.number);
        move |modifiers, window, cx| {
            let in_app = opens_in_app(&modifiers, &settings.data(cx).map(|settings| (**settings).clone()).unwrap_or_default());
            if !in_app && is_web(&url) { data::open_link(&session, &url, window, cx) } else { open(kind, number, window, cx) }
        }
    }

    fn actions(&self, link: &ForgeLink, cx: &mut Context<LinkedSurface>) -> impl Fn(Menu, &mut Window, &mut App) -> Menu + Clone + 'static {
        let (this, open, link, session) = (cx.weak_entity(), self.opens(link), link.clone(), self.session.clone());
        move |mut items, _, cx| {
            let number = link.number;
            if is_web(&link.url) {
                let url = link.url.clone();
                items = items.item(Item::new(tr("Copy link", cx)).icon("link").on_select(move |_, cx| cx.write_to_clipboard(ClipboardItem::new_string(url.clone()))));
            }
            let open = open.clone();
            items = items.item(Item::new(tr("Open", cx)).icon("arrow-up-right").on_select(move |window, cx| open(gpui_kit::Modifiers::default(), window, cx)));
            // A watch that runs can always be stopped, even when the host cannot be read just now.
            if link.kind == "pr" && (link.state == "OPEN" || link.watching) {
                let (this, on) = (this.clone(), !link.watching);
                let (glyph, word) = if on { ("eye", "Watch for changes") } else { ("eye-off", "Stop watching") };
                items = items.item(Item::new(tr(word, cx)).icon(glyph).on_select(move |_, cx| {
                    let _ = this.update(cx, |list, cx| list.watch(number, on, cx));
                }));
            }
            let (session, kind) = (session.clone(), kind_of(&link));
            items.item(Item::new(tr("Unlink from thread", cx)).icon("x").on_select(move |_, cx| data::set_linked(&session, kind, number, false, cx).detach()))
        }
    }

    fn row(&self, link: &ForgeLink, cx: &mut Context<LinkedSurface>) -> AnyElement {
        let (number, pull) = (link.number, link.kind == "pr");
        let (open, actions) = (self.opens(link), self.actions(link, cx));
        let look = look(cx).clone();
        let shown = link_state(&link.state, link.pull.as_ref());
        let (glyph, tone) = match (pull, link.state.as_str()) {
            (true, _) => (shown.icon, (shown.color)(&look)),
            (false, "CLOSED") => ("check", (link_state("MERGED", None).color)(&look)),
            (false, "OPEN") => ("circle-dot", look.success),
            _ => ("circle-dot", look.text_muted),
        };
        let conflicts = link.pull.as_ref().is_some_and(|pull| pull.conflicting && link.state == "OPEN");
        let clash = conflicts.then(|| div().absolute().right(px(-4.)).bottom(px(-4.)).rounded_full().bg(look.background).text_color(look.warning).child(icon("triangle-alert", 12.)));
        let mark = div().relative().flex_none().text_color(tone).child(icon(glyph, 16.)).children(clash);

        let checks = link.pull.as_ref().filter(|_| link.state == "OPEN").map(|pull| pull.checks.as_slice()).unwrap_or_default();
        let state = checks_state(checks);
        let checks =
            (state != Checks::None).then(|| tooltip::tip(div().id("checks").role(Role::Image).aria_label(checks_text(checks)).child(check_icon(state, 14., &look)), checks_text(checks).into()));
        let watched = link.watching.then(|| {
            tooltip::tip(
                div().id("watched").role(Role::Image).aria_label(tr("Watching", cx)).child(icon("eye", 14.)),
                tr("Watching: the agent wakes when checks finish, someone comments, or the branch conflicts", cx),
            )
        });
        let mono = mono_family(cx);
        let size = link.pull.as_ref().filter(|pull| pull.additions + pull.deletions > 0).map(|pull| {
            let count = tiny(div(), cx).id("size").role(Role::Group).aria_label(format!("{} additions, {} deletions", pull.additions, pull.deletions));
            let count = count.ml_auto().flex().flex_none().gap(px(4.)).font_family(mono.clone()).font_features(tabular());
            count.child(div().text_color(look.success).child(format!("+{}", pull.additions))).child(div().text_color(look.danger).child(format!("-{}", pull.deletions)))
        });
        let lead = text(div(), 400, 12., 16.).flex_none().font_family(mono.clone()).text_color(look.text_muted).child(format!("#{number}"));
        let title = text(div(), 400, 14., 20.).min_w_0().truncate().text_color(look.foreground).child(link.title.clone());
        let signs = tiny(div(), cx).flex().flex_none().items_center().gap(px(4.)).children(watched).children(checks);
        let head = div().flex().min_w_0().items_center().gap(px(6.)).child(lead).child(title).child(signs).children(size);
        let meta = tiny(div(), cx).flex().min_w_0().truncate();
        let meta = match &link.pull {
            Some(pull) => meta.font_family(mono).child(format!("{} → {}", pull.branch, pull.base)),
            None if !pull && !link.assignees.is_empty() => meta.child(format!("{} · {}", link_facts(link), link.assignees.join(", "))),
            None => meta.child(link_facts(link)),
        };

        let word = if pull { "PR" } else { "Issue" };
        // An issue that could not be read has no page to go to.
        let unread = !pull && !link.error.is_empty() && link.url.is_empty();
        let button = gpui_kit::base::Button::new("open")
            .accessibility_label(format!("{word} #{number} {}", link.title))
            .justify_start()
            .disabled(unread)
            .flex()
            .flex_1()
            .min_w_0()
            .items_center()
            .gap(px(8.))
            .cursor_pointer()
            .child(mark)
            .child(div().flex_1().min_w_0().flex().flex_col().child(head).child(meta))
            .on_click(move |event: &ClickEvent, window, cx| open(event.modifiers(), window, cx));
        let over = fade(accent(&look), 0.6);
        let name = format!("{} #{number}", tr("Actions for", cx));
        let more = dropdown_menu("more")
            .trigger(move |trigger| {
                let button =
                    Button::new("actions").track_focus(&trigger.focus).variant(Variant::Ghost).size_of(Size::Sm).size(px(20.)).min_h_0().p_0().icon("ellipsis", 14.).name(name).expanded(trigger.open);
                let shown = trigger.open;
                button.finish(move |button| button.when(!shown, |button| button.opacity(0.).group_hover("link", |button| button.opacity(1.)).focus_visible(|button| button.opacity(1.))))
            })
            .content(actions.clone());
        let row = div()
            .id("row")
            .group("link")
            .relative()
            .flex()
            .w_full()
            .items_center()
            .gap(px(8.))
            .rounded(radius::MD)
            .py(px(4.))
            .pl(px(8.))
            .pr(px(4.))
            .hover(move |row| row.bg(over))
            .child(button)
            .child(div().absolute().right(px(4.)).bottom(px(4.)).child(more));

        let line = |id: &'static str, line: SharedString, color| tiny(div(), cx).id(id).pl(px(32.)).pr(px(8.)).pb(px(4.)).text_color(color).child(line);
        let note = if pull { self.watching.read(cx).note(&self.session, number, cx) } else { SharedString::default() };
        let problem = self.problems.get(&number).filter(|problem| !problem.is_empty()).cloned();
        div()
            .id(SharedString::from(format!("{}-{number}", link.kind)))
            .data("link", format!("{}-{number}", link.kind))
            .role(Role::ListItem)
            .flex()
            .flex_col()
            .child(context_menu(row, actions))
            .when(!note.is_empty(), |row| row.child(line("note", note.clone(), look.text_muted).role(Role::Status).aria_label(format!("Watch of #{number}: {note}"))))
            .when_some(problem, |row, problem| row.child(line("problem", problem.clone().into(), look.warning).role(Role::Alert).aria_label(problem)))
            .when(!link.error.is_empty(), |row| row.child(line("error", link.error.clone().into(), look.warning)))
            .into_any_element()
    }

    fn section(&self, name: &'static str, links: &[&ForgeLink], cx: &mut Context<LinkedSurface>) -> AnyElement {
        let heading = text(div(), 500, 12., 16.).id("heading").role(Role::Heading).px(px(8.)).py(px(4.)).text_color(look(cx).text_muted).child(tr(name, cx));
        let rows: Vec<_> = links.iter().map(|link| self.row(link, cx)).collect();
        div().id(name).flex().flex_col().child(heading).children(rows).into_any_element()
    }
}

impl Render for LinkedSurface {
    fn render(&mut self, _: &mut Window, cx: &mut Context<LinkedSurface>) -> impl IntoElement {
        let ground = div().id("linked").flex().flex_col().size_full();
        let (links, error) = (self.links.data(cx).cloned(), self.links.error(cx).cloned());
        let Some(links) = links else {
            let (words, role) = error.map_or_else(|| (tr("Loading linked items…", cx), Role::Status), |error| (error, Role::Alert));
            let color = if role == Role::Alert { look(cx).danger } else { look(cx).text_muted };
            return ground.items_center().justify_center().p(px(24.)).child(text(div(), 400, 12., 16.).id("said").role(role).aria_label(words.clone()).text_color(color).child(words));
        };
        let link = |id, session: String| move |button: Button| button.data("link-item", id).on_click(move |_, window, cx| link_dialog(session.clone(), window, cx));
        if links.is_empty() {
            let note = tr("Pull requests the agent opens from this thread land here. Link one yourself from a URL or a number.", cx);
            let button = Button::new("link-item").variant(Variant::Secondary).size_of(Size::Sm).gap(px(6.)).icon("plus", 14.).label(tr("Link pull request", cx));
            return ground.child(nothing("link", tr("No linked pull requests", cx), Some(note), cx).child(link("empty", self.session.clone())(button)));
        }
        let (pulls, issues): (Vec<_>, Vec<_>) = links.iter().partition(|link| link.kind == "pr");
        let mut list = div().id("list").role(Role::List).aria_label(tr("Linked pull requests and issues", cx)).flex().flex_col().p(px(6.));
        if !issues.is_empty() {
            list = list.child(self.section("Issues", &issues, cx));
        }
        if !pulls.is_empty() && !issues.is_empty() {
            let line = fade(look(cx).border, 0.6);
            list = list.child(div().mt(px(8.)).pt(px(4.)).border_t_1().border_color(line).child(self.section("Pull requests", &pulls, cx)));
        } else {
            list = list.children(pulls.iter().map(|link| self.row(link, cx)).collect::<Vec<_>>());
        }
        let open = pulls.iter().filter(|link| link.state == "OPEN").count();
        let sums = div().flex().min_w_0().gap(px(8.)).font_features(tabular());
        let sums = sums.when(!pulls.is_empty(), |sums| sums.child(format!("{} linked", pulls.len())).child(format!("{open} open")));
        let button = link("footer", self.session.clone())(small_button("link-item", "plus", tr("Link pull request", cx), Variant::Ghost)).font_weight(FontWeight::MEDIUM);
        let area = ScrollArea::plain("linked-items", ScrollbarAxis::Vertical).name(tr("Linked items", cx)).flex_1().min_h_0().child(list);
        ground.child(area).child(footer(cx).px(px(8.)).child(sums).child(button))
    }
}

/// What the dialog says of the text in it: nothing while it can be linked.
fn refusal(typed: &str) -> Option<&'static str> {
    if typed.trim().is_empty() {
        return Some("Paste a pull request URL or enter 123 / #123.");
    }
    parse_item_url(typed).is_none().then_some("Use a pull request URL, 123, or #123.")
}

struct LinkOne {
    session: String,
    typed: Entity<InputState>,
    /// Enter was pressed, or the text was changed: what is wrong with it is said from then on.
    touched: bool,
    linking: bool,
    error: Option<SharedString>,
    handle: Option<Handle>,
    _typing: Subscription,
}

fn link_dialog(session: String, window: &mut Window, cx: &mut App) {
    let hint = tr("Pull request URL or #42", cx);
    let form = cx.new(|cx| {
        let (typed, typing) = input(window, cx, Some(hint), |form: &mut LinkOne, window, cx| form.submit(window, cx));
        LinkOne { session, typed, touched: false, linking: false, error: None, handle: None, _typing: typing }
    });
    let (view, asked, focus) = (form.clone(), form.clone(), form.read(cx).typed.read(cx).focus_handle(cx));
    let handle = Dialog::new(move |handle, _, cx| {
        let header = Header::new(handle).title(tr("Link pull request", cx)).description(tr("Paste a pull request URL or enter 123 / #123.", cx));
        div().child(header).child(body().child(view.clone()))
    })
    .name("Link pull request")
    .initial_focus(Initial::This(focus))
    .w(px(440.))
    .on_ask(move |_, _, cx| !asked.read(cx).linking)
    .open(window, cx);
    form.update(cx, |form, _| form.handle = Some(handle));
}

impl LinkOne {
    fn submit(&mut self, window: &mut Window, cx: &mut Context<LinkOne>) {
        self.touched = true;
        cx.notify();
        let Some((kind, number)) = parse_item_url(&self.typed.read(cx).value()).filter(|_| !self.linking) else { return };
        (self.linking, self.error) = (true, None);
        let linked = data::set_linked(&self.session, kind, number, true, cx);
        cx.spawn_in(window, async move |this, cx| {
            let linked = linked.await;
            let _ = this.update_in(cx, |form, window, cx| {
                form.linking = false;
                match linked {
                    Ok(()) => {
                        if let Some(handle) = form.handle.clone() {
                            window.defer(cx, move |window, cx| handle.close(window, cx));
                        }
                    }
                    Err(error) => form.error = Some(error.into()),
                }
                cx.notify();
            });
        })
        .detach();
    }
}

impl Render for LinkOne {
    fn render(&mut self, _: &mut Window, cx: &mut Context<LinkOne>) -> impl IntoElement {
        let typed = self.typed.read(cx).value();
        let refused = refusal(&typed);
        let said = refused.filter(|_| self.touched || !typed.is_empty()).map(|line| tr(line, cx)).or_else(|| self.error.clone());
        let field = Input::new(&self.typed, tr("Pull request URL or number", cx)).disabled(self.linking).error(said);
        let cancel = Button::new("cancel").variant(Variant::Secondary).size_of(Size::Sm).label(tr("Cancel", cx)).disabled(self.linking).on_click(cx.listener(|form, _, window, cx| {
            if let Some(handle) = form.handle.clone() {
                handle.close(window, cx);
            }
        }));
        let word = if self.linking { "Linking..." } else { "Link" };
        let link = Button::new("link").size_of(Size::Sm).label(tr(word, cx)).disabled(self.linking || refused.is_some()).on_click(cx.listener(|form, _, window, cx| form.submit(window, cx)));
        div().flex().flex_col().gap(px(16.)).child(field).child(div().flex().justify_end().gap(px(8.)).child(cancel).child(link))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_dialog_takes_a_number_or_an_address_of_a_pull_request() {
        assert!(refusal("  ").is_some_and(|line| line.starts_with("Paste")));
        assert!(refusal("main").is_some_and(|line| line.starts_with("Use")));
        for fine in ["7", "#7", "https://github.com/me/api/pull/7"] {
            assert_eq!(refusal(fine), None);
        }
    }
}
