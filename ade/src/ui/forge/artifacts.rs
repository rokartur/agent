//! The Artifacts tab: the pull request's Markdown and HTML files. HTML opens as source; its preview is a page of the
//! system's web view that may run its scripts but has no origin, no network and no way out.

use ade_host::forge::{self, ForgeCiAction, ForgeItem, ForgeScope};
use ade_host::shell::AppHandle;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, Entity, Role, SharedString, Subscription, Window, div, px};
use gpui_webview::WebView;

use super::detail::{Detail, column};
use super::model::artifact_document;
use super::parts::{boxed, plain, sm, xs};
use crate::i18n::tr;
use crate::look::{look, mono_family, radius};
use crate::query::{self, Held};
use crate::ui::icons::icon;
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::empty_state::EmptyState;
use crate::ui::kit::markdown::Markdown;

pub struct Artifact {
    session: String,
    number: u64,
    path: String,
    open: bool,
    preview: bool,
    read: Option<(Held<String>, Subscription)>,
    page: Option<Result<Entity<WebView>, String>>,
}

fn is_html(path: &str) -> bool {
    let path = path.to_ascii_lowercase();
    path.ends_with(".html") || path.ends_with(".htm")
}

impl Artifact {
    fn new(session: String, number: u64, path: String) -> Artifact {
        let preview = !is_html(&path);
        Artifact { session, number, path, open: false, preview, read: None, page: None }
    }

    fn toggle(&mut self, cx: &mut Context<Artifact>) {
        self.open = !self.open;
        if self.open && self.read.is_none() {
            let (session, number, path) = (self.session.clone(), self.number, self.path.clone());
            let read = query::query(
                format!("forge-artifact/{session}/{number}/{path}"),
                move |app: AppHandle| forge::forge_ci(app.state(), ForgeScope::Session(session.clone()), number, ForgeCiAction::Artifact { path: path.clone() }),
                cx,
            );
            let seen = query::watch(&read, cx);
            self.read = Some((read, seen));
        }
        if !self.open {
            self.page = None;
        }
        cx.notify();
    }

    fn set_preview(&mut self, preview: bool, cx: &mut Context<Artifact>) {
        self.preview = preview;
        // The page is a native view over the window, which would stay without its place.
        self.page = None;
        cx.notify();
    }

    fn page(&mut self, html: &str, window: &mut Window, cx: &mut Context<Artifact>) -> AnyElement {
        let made = self.page.get_or_insert_with(|| {
            let builder = wry::WebViewBuilder::new()
                .with_html(artifact_document(html, true))
                .with_incognito(true)
                .with_navigation_handler(|url| url.starts_with("about:") || url.starts_with("data:text/html"))
                .with_new_window_req_handler(|_, _| wry::NewWindowResponse::Deny);
            WebView::build(builder, window, cx).map(|page| crate::pages::part(page, cx)).map_err(|error| format!("Cannot open a web view: {error}"))
        });
        match made {
            Ok(page) => {
                crate::pages::step_aside(page, window, cx);
                page.clone().into_any_element()
            }
            Err(error) => sm(div()).p(px(12.)).text_color(look(cx).text_secondary).child(error.clone()).into_any_element(),
        }
    }
}

impl Render for Artifact {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Artifact>) -> impl IntoElement {
        let look = look(cx).tokens.clone();
        let html = is_html(&self.path);
        let path = SharedString::from(self.path.clone());
        let read = self.read.as_ref().filter(|_| self.open).map(|(read, _)| (read.data(cx).cloned(), read.error(cx).cloned()));
        let (text, error) = read.unwrap_or_default();
        let mono = mono_family(cx);
        let source = |text: &str| xs(div()).font_family(mono.clone()).child(text.to_string());
        let shown = text.map(|text| match (html, self.preview) {
            (false, true) => Markdown::new("text", text.to_string()).into_any_element(),
            (false, false) => source(&text).into_any_element(),
            (true, false) => div()
                .h(px(384.))
                .w_full()
                .rounded(radius::MD)
                .border_1()
                .border_color(look.border)
                .overflow_hidden()
                .child(div().id("source").size_full().overflow_y_scroll().p(px(12.)).child(source(&text).text_size(px(13.)).line_height(px(19.5))))
                .into_any_element(),
            (true, true) => {
                let page = self.page(&text, window, cx);
                div().h(px(384.)).w_full().rounded(radius::MD).border_1().border_color(look.border).overflow_hidden().child(page).into_any_element()
            }
        });
        let (opened, preview) = (self.open, self.preview);
        let side = |id: &'static str, label: &'static str, to: bool, cx: &mut Context<Artifact>| {
            Button::new(id).variant(Variant::Ghost).size_of(Size::Sm).label(tr(label, cx)).pressed(preview == to).on_click(cx.listener(move |this, _, _, cx| this.set_preview(to, cx)))
        };
        let sides = opened
            .then(|| div().id("sides").role(Role::Group).aria_label(path.clone()).flex().gap(px(4.)).child(side("source-side", "Source", false, cx)).child(side("preview-side", "Preview", true, cx)));
        let title = plain("open", path.clone(), cx.listener(|this, _: &gpui_kit::ClickEvent, _, cx| this.toggle(cx)), window, cx).aria_expanded(opened).flex_1().min_w_0().truncate().child(path);
        boxed(cx)
            .id("artifact")
            .role(Role::ListItem)
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(sm(div()).flex().items_center().gap(px(8.)).child(title).children(sides))
            .children(error.map(|error| sm(div()).text_color(look.danger).child(error)))
            .children(shown)
    }
}

impl Detail {
    pub fn artifacts(&mut self, shown: &ForgeItem, _: &mut Window, cx: &mut Context<Detail>) -> AnyElement {
        let (session, number) = (self.session.clone(), self.number);
        if shown.artifacts.is_empty() {
            let none = EmptyState::new("no-artifacts", tr("No artifacts for this revision", cx)).icon(icon("file-text", 20.));
            return div().flex().flex_1().items_center().justify_center().child(none).into_any_element();
        }
        let rows = shown.artifacts.iter().map(|path| self.artifacts.entry(path.clone()).or_insert_with(|| cx.new(|_| Artifact::new(session.clone(), number, path.clone()))).clone().into_any_element());
        column("artifacts", rows.collect::<Vec<_>>())
    }
}
