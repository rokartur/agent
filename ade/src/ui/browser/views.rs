//! What the browser tab shows besides the page: the start page, a page that failed or crashed, and the rows over the
//! page for a pick, a refused address or a download (`browser-views.tsx`).

use std::rc::Rc;

use ade_host::browser::RecentPage;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Div, MouseButton, Role, SharedString, Stateful, Window, div, px};

use super::api::Problem;
use crate::i18n::{tr, tr_with};
use crate::look::{fade, look, radius, text};
use crate::ui::environments::model::{ago, now_ms};
use crate::ui::icons::icon;
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::empty_state::EmptyState;
use crate::ui::kit::surface::{accent, icon_button, small_button};
use crate::ui::kit::tooltip::tip;
use crate::ui::terminal::find::{in_small, tool};

/// How many recent pages the start page lists.
pub const RECENT_SHOWN: usize = 8;

/// A server of the session's folder, or a port of another computer forwarded for it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Server {
    pub port: u16,
    pub command: String,
}

/// The host of `url` for a sentence, a file's path, or the address itself.
fn host_of(url: &str) -> String {
    let Ok(parsed) = url::Url::parse(url) else { return url.into() };
    if parsed.scheme() == "file" {
        return percent_encoding::percent_decode_str(parsed.path()).decode_utf8_lossy().into_owned();
    }
    match parsed.host_str() {
        Some(host) => parsed.port().map_or_else(|| host.to_string(), |port| format!("{host}:{port}")),
        None => url.into(),
    }
}

pub fn is_web(url: &str) -> bool {
    let scheme = url.split("://").next().unwrap_or_default();
    url.contains("://") && (scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https"))
}

/// The words for a problem: its title and what it says.
pub fn words(problem: &Problem, cx: &App) -> (SharedString, SharedString) {
    let place = |key: &str, url: &str| tr_with(key, &[("host", &host_of(url))], cx);
    match problem {
        Problem::Unreachable { url } => (
            tr("This page can't be reached", cx),
            if url.starts_with("file:") {
                place("{host} could not be opened. It may have moved, or its folder is no longer shared.", url)
            } else {
                place("{host} did not answer, or the address is wrong.", url)
            },
        ),
        Problem::Crashed { .. } => (tr("This page stopped working", cx), tr("Its process ended. Reload to start it again.", cx)),
        Problem::Blocked { url } => {
            (tr("Address not opened", cx), tr(if is_web(url) { "The preview does not open Agent's own pages." } else { "The preview opens http and https pages and files on this computer." }, cx))
        }
        Problem::Download { .. } => (tr("Download not saved", cx), tr("The preview does not save files. Open the page in your browser to download it.", cx)),
    }
}

/// What the start page asks of its tab.
pub enum Ask {
    Open(String),
    /// Forgets one page, or every page for none.
    Forget(Option<String>),
}

pub type Asked = Rc<dyn Fn(Ask, &mut Window, &mut App)>;

/// The name over a list, with its icon and what can be done with all of it.
fn heading(name: &'static str, glyph: &str, action: Option<Button>, cx: &App) -> impl IntoElement + use<> {
    let words = text(div(), 500, 14., 20.).id(name).role(Role::Heading).aria_level(2).flex_1().child(tr(name, cx));
    div().flex().h(px(20.)).items_center().gap(px(8.)).text_color(look(cx).text_muted).child(icon(glyph, 16.)).child(words).children(action)
}

/// A framed list, a line between its rows (`DiscoveryList`).
fn framed(id: &'static str, rows: Vec<Stateful<Div>>, cx: &App) -> impl IntoElement + use<> {
    let look = look(cx);
    let line = fade(look.border, 0.6);
    let rows = rows.into_iter().enumerate().map(move |(at, row)| row.role(Role::ListItem).when(at > 0, |row| row.border_t_1().border_color(line)));
    div().id(id).role(Role::List).flex().flex_col().overflow_hidden().rounded(radius::XL).border_1().border_color(fade(look.border, 0.7)).bg(look.background).children(rows)
}

/// The part of a row that opens its page.
fn opens(name: SharedString, detail: SharedString, address: String, asked: &Asked, cx: &App) -> Stateful<Div> {
    let (look, asked) = (look(cx), asked.clone());
    let over = fade(accent(look), 0.4);
    let said = format!("{name} {detail}");
    let title = text(div(), 500, 14., 20.).truncate().text_color(look.foreground).child(name);
    let detail = text(div(), 400, 12., 16.).truncate().text_color(look.text_muted).child(detail);
    div()
        .id("open")
        .role(Role::Button)
        .aria_label(said)
        .tab_index(0)
        .flex()
        .flex_1()
        .min_w_0()
        .items_center()
        .gap(px(12.))
        .p(px(12.))
        .cursor_pointer()
        .hover(move |row| row.bg(over))
        .child(icon("globe", 16.).text_color(look.text_muted))
        .child(div().flex_1().min_w_0().flex().flex_col().child(title).child(detail))
        .on_click(move |_, window, cx| asked(Ask::Open(address.clone()), window, cx))
}

/// `servers` is none until the first look ends.
pub fn start_page(recent: &[RecentPage], servers: Option<&[Server]>, asked: &Asked, cx: &mut App) -> AnyElement {
    let servers = servers.unwrap_or_default();
    let page = div().id("start-page").role(Role::Group).aria_label(tr("Browser start page", cx)).size_full();
    if recent.is_empty() && servers.is_empty() {
        return page.child(no_preview(cx)).into_any_element();
    }
    let visited: Vec<_> = recent.iter().take(RECENT_SHOWN).enumerate().map(|(index, page)| recent_page(index, page, asked, cx)).collect();
    let open: Vec<_> = servers
        .iter()
        .map(|server| {
            let place = format!("localhost:{}", server.port);
            div().id(("server", usize::from(server.port))).flex().child(opens(server.command.clone().into(), place.clone().into(), format!("http://{place}"), asked, cx))
        })
        .collect();
    let section = |name: &'static str| div().id(name).role(Role::Region).aria_label(tr(name, cx)).flex().flex_col().gap(px(12.));
    let all = asked.clone();
    let clear = small_button("clear", "x", tr("Clear", cx), Variant::Ghost).on_click(move |_, window, cx| all(Ask::Forget(None), window, cx));
    let note = text(div(), 400, 12., 16.).px(px(4.)).text_color(look(cx).text_muted).child(tr("Select a live local server to open it in this browser tab.", cx));
    let lists = div()
        .flex()
        .flex_col()
        .w_full()
        .max_w(px(576.))
        .mx_auto()
        .gap(px(24.))
        .when(!visited.is_empty(), |lists| lists.child(section("Recently used").child(heading("Recently used", "clock", Some(clear), cx)).child(framed("recent", visited, cx))))
        .when(!open.is_empty(), |lists| lists.child(section("Local servers").child(heading("Local servers", "server", None, cx)).child(framed("servers", open, cx)).child(note)));
    page.overflow_y_scroll().px(px(20.)).py(px(32.)).child(lists).into_any_element()
}

/// Nothing to offer yet: the globe on the first of three cards, and what brings something here.
fn no_preview(cx: &App) -> impl IntoElement + use<> {
    let look = look(cx);
    let card = || div().absolute().bottom_0().size(px(36.)).rounded(radius::MD).border_1().border_color(look.border).bg(look.surface);
    let cards = div()
        .relative()
        .size(px(36.))
        .mb(px(24.))
        .child(card().left(px(-6.)).bottom(px(2.)).scale(0.84))
        .child(card().left(px(6.)).bottom(px(2.)).scale(0.84))
        .child(card().flex().items_center().justify_center().text_color(look.text_muted).child(icon("globe", 18.)));
    let words = tr("Type a URL above, or run a dev script. Local servers this thread starts will show up here automatically.", cx);
    div()
        .flex()
        .size_full()
        .flex_col()
        .items_center()
        .justify_center()
        .p(px(24.))
        .text_center()
        .child(cards)
        .child(text(div(), 600, 20., 28.).text_color(look.foreground).child(tr("No preview yet", cx)))
        .child(text(div(), 400, 14., 20.).mt(px(4.)).max_w(px(384.)).text_color(look.text_muted).child(words))
}

/// An address without its scheme, as it stands under a page's title.
fn short(url: &str) -> String {
    url.split_once("://").map_or(url, |(_, rest)| rest).trim_end_matches('/').to_string()
}

fn recent_page(index: usize, page: &RecentPage, asked: &Asked, cx: &App) -> Stateful<Div> {
    let place = short(&page.url);
    let name: SharedString = if page.title.is_empty() { place.clone() } else { page.title.clone() }.into();
    let when = (page.visited > 0).then(|| ago(page.visited, now_ms()));
    let detail = [(!page.title.is_empty()).then_some(place), when].into_iter().flatten().collect::<Vec<_>>().join(" · ");
    let label = tr_with("Forget {name}", &[("name", &name)], cx);
    let (asks, gone) = (asked.clone(), page.url.clone());
    let forget = icon_button("forget", "x", 14., label).finish(|button| button.opacity(0.).group_hover("visited", |button| button.opacity(1.)).focus_visible(|button| button.opacity(1.)));
    let forget = forget.on_click(move |_, window, cx| asks(Ask::Forget(Some(gone.clone())), window, cx));
    div()
        .id(("visited", index))
        .group("visited")
        .relative()
        .flex()
        .child(tip(opens(name, detail.into(), page.url.clone(), asked, cx).pr(px(40.)), page.url.clone().into()))
        .child(div().absolute().right(px(12.)).top_0().bottom_0().flex().items_center().on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()).child(forget))
}

/// A page that failed or crashed, in its place.
pub fn problem_view(problem: &Problem, retry: impl Fn(&mut Window, &mut App) + 'static, cx: &App) -> AnyElement {
    let (title, description) = words(problem, cx);
    let crashed = matches!(problem, Problem::Crashed { .. });
    let shown = EmptyState::new("reason", title)
        .icon(icon(if crashed { "circle-alert" } else { "triangle-alert" }, 24.))
        .description(description)
        .action(Button::new("retry").variant(Variant::Secondary).label(tr(if crashed { "Reload" } else { "Try again" }, cx)).on_click(move |_, window, cx| retry(window, cx)))
        .h_full();
    div().id("problem").role(Role::Group).aria_label(tr("Page problem", cx)).size_full().child(shown).into_any_element()
}

/// A row under the address bar, as each of them stands.
pub fn row(cx: &App) -> Div {
    text(div(), 400, 12., 16.).flex().flex_none().items_center().gap(px(8.)).border_b_1().border_color(look(cx).border_subtle).px(px(12.)).py(px(4.))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Notice {
    OpenOutside,
    Dismiss,
}

/// A refused address or a download, in a row over the page.
pub fn notice_bar(problem: &Problem, act: impl Fn(Notice, &mut Window, &mut App) + 'static, window: &mut Window, cx: &mut App) -> AnyElement {
    let secondary = look(cx).text_secondary;
    let (title, description) = words(problem, cx);
    let download = matches!(problem, Problem::Download { .. });
    let act = Rc::new(act);
    let (outside, dismiss) = (act.clone(), act);
    let said =
        div().id("said").flex_1().min_w_0().truncate().child(gpui_kit::StyledText::new(format!("{title}. {description}")).with_highlights([(0..title.len() + 1, gpui_kit::FontWeight::MEDIUM.into())]));
    row(cx)
        .id("notice")
        .role(Role::Status)
        .child(div().flex_none().text_color(secondary).child(icon(if download { "info" } else { "triangle-alert" }, 14.)))
        .child(tip(said, problem.url().to_string().into()))
        .when(download && is_web(problem.url()), |bar| {
            bar.child(Button::new("outside").variant(Variant::Ghost).size_of(Size::Sm).label(tr("Open in your browser", cx)).on_click(move |_, window, cx| outside(Notice::OpenOutside, window, cx)))
        })
        .child(in_small(tool("dismiss-notice", tr("Dismiss", cx), "close", window, cx), 3.5).on_click(move |_, window, cx| dismiss(Notice::Dismiss, window, cx)))
        .into_any_element()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Picking {
    Comment,
    Area,
    Cancel,
}

/// The row while the user picks an element on the page.
pub fn pick_bar(commenting: bool, act: impl Fn(Picking, &mut Window, &mut App) + 'static, cx: &App) -> AnyElement {
    let look = look(cx);
    let (secondary, foreground) = (look.text_secondary, look.foreground);
    let act = Rc::new(act);
    let button = |id: &'static str, label: &'static str, does: Picking| {
        let act = act.clone();
        Button::new(id).variant(Variant::Ghost).size_of(Size::Sm).label(tr(label, cx)).on_click(move |_, window, cx| act(does, window, cx))
    };
    row(cx)
        .id("pick")
        .role(Role::Status)
        .child(div().flex_none().text_color(secondary).child(icon("inspector", 14.)))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .child(tr(if commenting { "Click an element to comment. Escape cancels." } else { "Click an element to attach it to the message. Escape cancels." }, cx)),
        )
        .child(button("comment", "Comment", Picking::Comment).when(commenting, |button| button.text_color(foreground)))
        .child(button("area", "Select area", Picking::Area))
        .child(button("cancel", "Cancel", Picking::Cancel))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_stands_without_its_scheme() {
        assert_eq!(short("https://example.com/"), "example.com");
        assert_eq!(short("http://localhost:3000/one?x=1#y"), "localhost:3000/one?x=1#y");
        assert_eq!(short("nowhere"), "nowhere");
    }

    #[test]
    fn a_problem_names_the_host_or_the_files_path() {
        assert_eq!(host_of("http://127.0.0.1:9/x"), "127.0.0.1:9");
        assert_eq!(host_of("file:///tmp/site/index%20page.html"), "/tmp/site/index page.html");
        assert_eq!(host_of("nowhere"), "nowhere");
        assert!(is_web("HTTPS://example.com") && !is_web("tauri://localhost/") && !is_web("http"));
    }
}
