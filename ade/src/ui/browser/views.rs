//! What the browser tab shows besides the page: the start page, a page that failed or crashed, and the rows over the
//! page for a pick, a refused address or a download (`browser-views.tsx`).

use std::rc::Rc;

use ade_host::browser::RecentPage;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Div, Role, SharedString, Window, div, px};

use super::api::Problem;
use crate::i18n::{tr, tr_with};
use crate::look::{duration, look, radius, text};
use crate::ui::icons::icon;
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::empty_state::EmptyState;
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

fn heading(name: &'static str, cx: &App) -> impl IntoElement + use<> {
    text(div(), 500, 14., 20.).id(name).role(Role::Heading).aria_level(2).child(tr(name, cx))
}

/// `servers` is none until the first look ends.
pub fn start_page(recent: &[RecentPage], servers: Option<&[Server]>, asked: &Asked, window: &mut Window, cx: &mut App) -> AnyElement {
    let secondary = look(cx).text_secondary;
    let empty =
        EmptyState::new("start", tr("Open a page", cx)).icon(icon("globe", 24.)).description(tr("Type an address, a search or a file path above, or open a server running in this worktree.", cx));
    let listed: AnyElement = match servers {
        None => div().id("looking").role(Role::Status).text_color(secondary).child(tr("Looking for servers…", cx)).into_any_element(),
        Some([]) => div().text_color(secondary).child(tr("No local servers found in this worktree.", cx)).into_any_element(),
        Some(servers) => div()
            .id("servers")
            .role(Role::List)
            .flex()
            .flex_wrap()
            .gap(px(8.))
            .children(servers.iter().map(|server| {
                let (asked, address) = (asked.clone(), format!("http://localhost:{}", server.port));
                Button::new(("server", usize::from(server.port)))
                    .variant(Variant::Secondary)
                    .size_of(Size::Sm)
                    .label(format!("localhost:{} · {}", server.port, server.command))
                    .on_click(move |_, window, cx| asked(Ask::Open(address.clone()), window, cx))
            }))
            .into_any_element(),
    };
    let shown: Vec<AnyElement> = recent.iter().take(RECENT_SHOWN).enumerate().map(|(index, page)| recent_page(index, page, asked, window, cx)).collect();
    let section = || div().flex().flex_col().gap(px(4.));
    text(div(), 400, 14., 20.)
        .id("start-page")
        .size_full()
        .flex()
        .flex_col()
        .gap(px(24.))
        .overflow_y_scroll()
        .p(px(16.))
        .child(div().id("empty").role(Role::Group).aria_label(tr("Browser start page", cx)).child(empty))
        .child(section().id("local").role(Role::Region).aria_label(tr("Local servers", cx)).child(heading("Local servers", cx)).child(listed))
        .when(!shown.is_empty(), |page| {
            let asked = asked.clone();
            let clear = Button::new("clear").variant(Variant::Ghost).size_of(Size::Sm).label(tr("Clear", cx)).on_click(move |_, window, cx| asked(Ask::Forget(None), window, cx));
            page.child(
                section()
                    .id("visited")
                    .role(Role::Region)
                    .aria_label(tr("Recently visited", cx))
                    .child(div().flex().items_center().justify_between().child(heading("Recently visited", cx)).child(clear))
                    .child(div().id("recent").role(Role::List).flex().flex_col().children(shown)),
            )
        })
        .into_any_element()
}

fn recent_page(index: usize, page: &RecentPage, asked: &Asked, window: &mut Window, cx: &mut App) -> AnyElement {
    let look = look(cx);
    let (muted, secondary) = (look.surface_muted, look.text_secondary);
    let name: SharedString = if page.title.is_empty() { page.url.clone() } else { page.title.clone() }.into();
    let (open, forget) = (asked.clone(), asked.clone());
    let (to, gone) = (page.url.clone(), page.url.clone());
    let label = tr_with("Forget {name}", &[("name", &name)], cx);
    let row = div()
        .id(("page", index))
        .role(Role::Button)
        .aria_label(name.clone())
        .tab_index(0)
        .flex_1()
        .min_w_0()
        .px(px(8.))
        .py(px(4.))
        .cursor_pointer()
        .child(div().truncate().child(name))
        .when(!page.title.is_empty(), |row| row.child(text(div(), 400, 12., 16.).truncate().text_color(secondary).child(page.url.clone())))
        .on_click(move |_, window, cx| open(Ask::Open(to.clone()), window, cx));
    div()
        .id(("visited", index))
        .role(Role::ListItem)
        .flex()
        .items_center()
        .gap(px(4.))
        .rounded(radius::MD)
        .hover(move |style| style.bg(muted))
        .transition_colors(duration::FAST)
        .child(tip(row, page.url.clone().into()))
        .child(div().id(("forget", index)).child(in_small(tool(("forget", index), label, "close", window, cx), 5.).on_click(move |_, window, cx| forget(Ask::Forget(Some(gone.clone())), window, cx))))
        .into_any_element()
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
    fn a_problem_names_the_host_or_the_files_path() {
        assert_eq!(host_of("http://127.0.0.1:9/x"), "127.0.0.1:9");
        assert_eq!(host_of("file:///tmp/site/index%20page.html"), "/tmp/site/index page.html");
        assert_eq!(host_of("nowhere"), "nowhere");
        assert!(is_web("HTTPS://example.com") && !is_web("tauri://localhost/") && !is_web("http"));
    }
}
