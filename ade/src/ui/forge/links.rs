//! The pull requests and issues a session is linked to: their state and checks, a way to each, the watch on a pull
//! request, and Unlink. A link whose status cannot be read stays, with the reason beside it. A watch says what it last
//! did under its row; when it could not start, or could not be stopped, the row says why (`forge-links.tsx`).

use std::collections::BTreeMap;
use std::rc::Rc;
use std::time::Duration;

use ade_host::forge::{ForgeLink, ForgeSettings};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Entity, Role, SharedString, Subscription, Window, div, px};

use super::data::{self, Watching};
use super::model::{is_web, link_facts, opens_in_app};
use super::parts::{plain, sm, xs};
use crate::i18n::tr;
use crate::look::look;
use crate::query::{self, Held};
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::nav::Forge;
use crate::ui::repeat::{self, Repeat};

/// Opens an item where the list stands.
pub type Open = Rc<dyn Fn(Forge, u64, &mut Window, &mut App)>;

pub struct LinkedList {
    session: String,
    /// Alone in a panel it says what it waits for and that there is nothing; over a page's list it is not there then.
    alone: bool,
    links: Held<Vec<ForgeLink>>,
    settings: Held<ForgeSettings>,
    watching: Entity<Watching>,
    /// Why a watch did not start or stop, by pull request, until the next try.
    problems: BTreeMap<u64, String>,
    open: Open,
    _repeat: Repeat,
    _seen: [Subscription; 3],
}

pub fn kind_of(link: &ForgeLink) -> Forge {
    if link.kind == "pr" { Forge::PullRequests } else { Forge::Issues }
}

impl LinkedList {
    pub fn new(session: String, alone: bool, open: Open, cx: &mut Context<LinkedList>) -> LinkedList {
        let (links, settings, watching) = (data::links(&session, cx), data::settings(cx), data::watching(cx));
        let seen = [query::watch(&links, cx), query::watch(&settings, cx), cx.observe(&watching, |_, _, cx| cx.notify())];
        let repeat = repeat::every(Duration::from_secs(120), cx, |list: &mut LinkedList, cx| list.links.update(cx, |links, cx| links.refetch(cx)));
        LinkedList { session, alone, links, settings, watching, problems: BTreeMap::new(), open, _repeat: repeat, _seen: seen }
    }

    pub fn any(&self, cx: &App) -> bool {
        self.links.data(cx).is_some_and(|links| !links.is_empty())
    }

    fn watch(&mut self, number: u64, on: bool, cx: &mut Context<LinkedList>) {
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

    fn row(&self, link: &ForgeLink, window: &mut Window, cx: &mut Context<LinkedList>) -> AnyElement {
        let (number, kind, pull) = (link.number, kind_of(link), link.kind == "pr");
        let look = look(cx).tokens.clone();
        let line = |id: String, line: SharedString, color| xs(div()).id(SharedString::from(id)).w_full().text_color(color).child(line);
        let lead: SharedString = format!("{} #{number} ", if pull { "PR" } else { "Issue" }).into();
        let title = SharedString::from(link.title.clone());
        let to = {
            let (session, url, open, settings) = (self.session.clone(), link.url.clone(), self.open.clone(), self.settings.clone());
            move |event: &gpui_kit::ClickEvent, window: &mut Window, cx: &mut App| {
                // The setting sends a pull request link to the app's own page; Cmd or Ctrl, to the browser.
                let in_app = opens_in_app(&event.modifiers(), &settings.data(cx).map(|settings| (**settings).clone()).unwrap_or_default());
                if !in_app && is_web(&url) { data::open_link(&session, &url, window, cx) } else { open(kind, number, window, cx) }
            }
        };
        let unread = link.kind == "issue" && !link.error.is_empty() && link.url.is_empty();
        let words = |row: gpui_kit::Stateful<gpui_kit::Div>| {
            row.flex().min_w_0().flex_1().items_baseline().child(xs(div()).flex_none().text_color(look.text_secondary).child(lead.clone())).child(div().min_w_0().truncate().child(title.clone()))
        };
        let name = format!("{lead}{title}");
        let id = SharedString::from(format!("open-{}-{number}", link.kind));
        let item = if unread { words(div().id(id).role(Role::Button).aria_label(name).aria_disabled(true)) } else { words(plain(id, name, to, window, cx)) };
        let note = if pull { self.watching.read(cx).note(&self.session, number, cx) } else { SharedString::default() };
        let problem = self.problems.get(&number).filter(|problem| !problem.is_empty());
        let on = !link.watching;
        let word = if link.watching { "Stop watching" } else { "Watch" };
        let session = self.session.clone();
        div()
            .id(SharedString::from(format!("{}-{number}", link.kind)))
            .role(Role::ListItem)
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(8.))
            .child(item)
            .child(xs(div()).text_color(look.text_secondary).child(link_facts(link)))
            // A watch that runs can always be stopped, even when the host cannot be read just now.
            .when(pull && (link.state == "OPEN" || link.watching), |row| {
                row.child(
                    Button::new(SharedString::from(format!("watch-{number}")))
                        .variant(Variant::Ghost)
                        .size_of(Size::Sm)
                        .label(tr(word, cx))
                        .name(format!("{word} #{number}"))
                        .pressed(link.watching)
                        .on_click(cx.listener(move |list, _, _, cx| list.watch(number, on, cx))),
                )
            })
            .child(
                Button::new(SharedString::from(format!("unlink-{}-{number}", link.kind))).variant(Variant::Ghost).size_of(Size::Sm).label(tr("Unlink", cx)).name(format!("Unlink #{number}")).on_click(
                    move |_, _, cx| {
                        data::set_linked(&session, kind, number, false, cx).detach();
                    },
                ),
            )
            .when(!note.is_empty(), |row| row.child(line(format!("note-{number}"), note.clone(), look.text_secondary).role(Role::Status).aria_label(format!("Watch of #{number}: {note}"))))
            .when_some(problem.cloned(), |row, problem| row.child(line(format!("problem-{number}"), problem.clone().into(), look.warning).role(Role::Alert).aria_label(problem)))
            .when(!link.error.is_empty(), |row| row.child(line(format!("error-{number}"), link.error.clone().into(), look.warning)))
            .into_any_element()
    }
}

impl Render for LinkedList {
    fn render(&mut self, window: &mut Window, cx: &mut Context<LinkedList>) -> impl IntoElement {
        let (links, error) = (self.links.data(cx).cloned(), self.links.error(cx).cloned());
        let list = div().id("linked").flex().flex_col().gap(px(4.));
        let said = |text: SharedString, role| div().id("said").role(role).aria_label(text.clone()).child(text);
        match links {
            Some(links) if !links.is_empty() => {
                let rows: Vec<AnyElement> = links.iter().map(|link| self.row(link, window, cx)).collect();
                sm(list).role(Role::List).aria_label(tr("Linked pull requests and issues", cx)).children(rows).into_any_element()
            }
            _ if !self.alone => gpui_kit::Empty.into_any_element(),
            None if error.is_none() => said(tr("Loading linked items…", cx), Role::Status).into_any_element(),
            None => said(error.unwrap_or_default(), Role::Alert).into_any_element(),
            Some(_) => sm(div()).text_color(look(cx).text_secondary).child(tr("No linked pull requests or issues.", cx)).into_any_element(),
        }
    }
}
