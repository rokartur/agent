//! A Mermaid file as its diagram (`file-mermaid.tsx`). It is drawn as a picture: nothing in the file can load or run.

use std::rc::Rc;
use std::sync::{Arc, LazyLock};
use std::time::Duration;

use ade_host::file_preview::PreviewStat;
use gpui_kit::base::ScrollbarAxis;
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Hsla, RenderImage, Role, SharedString, Subscription, SvgRenderer, Task, Window, base, div, img, px, relative};
use onig::Regex;

use super::image::{decode, density};
use super::view::{Load, Preview, Source, limited, load};
use crate::i18n::tr;
use crate::look::{Look, look, text};
use crate::ui::kit::dialog::{Dialog, Header, body};
use crate::ui::kit::scroll_area::ScrollArea;

/// The longest source a diagram is made of.
const MAX: u64 = 65_536;
const LIMIT: Duration = Duration::from_secs(6);
const FAILED: &str = "Unable to render the diagram. Show Mermaid source to review or simplify it.";
const BROKEN: &str = "Unable to display this diagram. Show Mermaid source to inspect it.";
const UNSAFE: &str = "This diagram includes resources, markup or custom configuration. Show Mermaid source to inspect it safely.";

/// Configuration, markup and addresses: the diagram would look or reach further than its own text says. In
/// these expressions `^` is the start of any line.
static UNSUPPORTED: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)%%\s*\{|^\s*---|<[/!a-z?]|@\s*\{|\b(?:img|image)\s*:|url\s*\(|@import|(?:https?|data|file|blob):").expect("the pattern is constant"));

fn unsupported(source: &str) -> bool {
    UNSUPPORTED.find(source).is_some()
}

/// The colors of the theme a diagram is drawn in.
#[derive(Clone, PartialEq)]
struct Colors {
    ground: String,
    ink: String,
    fill: String,
    border: String,
    muted: String,
}

impl Colors {
    fn of(look: &Look) -> Colors {
        let hex = |color: Hsla| {
            let color = gpui_kit::Rgba::from(look.surface.blend(color));
            let part = |part: f32| (part * 255.).round() as u8;
            format!("#{:02x}{:02x}{:02x}", part(color.r), part(color.g), part(color.b))
        };
        Colors { ground: hex(look.surface), ink: hex(look.foreground), fill: hex(look.surface_muted), border: hex(look.border), muted: hex(look.text_secondary) }
    }
}

/// The diagram of `source` as a drawing.
fn draw(source: &str, colors: &Colors) -> Option<String> {
    let theme = serde_json::json!({
        "theme": "base",
        "fontFamily": "Inter, system-ui, sans-serif",
        "maxEdges": 2048,
        "themeVariables": {
            "background": colors.ground, "primaryColor": colors.fill, "primaryBorderColor": colors.border, "primaryTextColor": colors.ink,
            "secondaryColor": colors.fill, "tertiaryColor": colors.ground, "lineColor": colors.ink, "textColor": colors.ink, "titleColor": colors.ink,
            "edgeLabelBackground": colors.ground, "clusterBkg": colors.ground, "clusterBorder": colors.border, "noteBkgColor": colors.fill,
            "noteTextColor": colors.ink, "noteBorderColor": colors.border, "signalColor": colors.ink, "labelTextColor": colors.muted
        }
    });
    let engine = merman::MermaidEngine::new().with_site_config(merman::SourcePresentationConfig::from_value(theme));
    let mut request = merman::SvgRequest::default().with_prefer_shoal_layout(false);
    request.pipeline = Some(merman::svg::SvgPipeline::resvg_safe());
    let drawn = merman::Renderer::new()
        .with_presentation_engine(engine)
        .render(merman::RenderRequest::svg(source, merman::OperationControl::new(), request))
        .inspect_err(|error| eprintln!("a Mermaid diagram was not drawn: {error}"))
        .ok()?;
    match drawn {
        merman::RenderOutput::Svg(Some(drawing)) => Some(drawing.svg().to_string()),
        _ => None,
    }
}

fn picture(source: &str, colors: &Colors, svg: SvgRenderer) -> Result<Arc<RenderImage>, &'static str> {
    let drawing = draw(source, colors).ok_or(FAILED)?;
    decode("diagram.svg", drawing.into_bytes(), svg).map_err(|_| BROKEN)
}

pub struct MermaidView {
    file: Source,
    source: Load<Arc<str>>,
    /// The diagram with the colors it has, or why there is none.
    diagram: Option<Result<Arc<RenderImage>, SharedString>>,
    colors: Colors,
    _loading: Task<()>,
    _drawing: Task<()>,
    _look: Subscription,
}

impl MermaidView {
    pub fn new(file: Source, cx: &mut Context<MermaidView>) -> MermaidView {
        cx.on_release(|view, cx| view.forget(cx)).detach();
        let looks = cx.observe_global::<Look>(|view, cx| {
            let colors = Colors::of(look(cx));
            if colors != view.colors {
                view.colors = colors;
                view.draw(cx);
            }
        });
        let mut view = MermaidView { file, source: Load::new(cx), diagram: None, colors: Colors::of(look(cx)), _loading: Task::ready(()), _drawing: Task::ready(()), _look: looks };
        view.start(cx);
        view
    }

    fn forget(&mut self, cx: &mut App) {
        if let Some(Ok(image)) = self.diagram.take() {
            cx.drop_image(image, None);
        }
    }

    fn start(&mut self, cx: &mut Context<MermaidView>) {
        let place = |view: &mut MermaidView, source: Load<Arc<str>>, cx: &mut Context<MermaidView>| {
            view.source = match source {
                Load::Failed(error) => Load::Failed(format!("{error} {}", tr("Show Mermaid source to inspect it.", cx)).into()),
                source => source,
            };
            view.forget(cx);
            view.draw(cx);
        };
        self._loading = load(&self.file, MAX, |bytes| Ok(super::markdown::decode(&bytes).into()), place, cx);
    }

    fn draw(&mut self, cx: &mut Context<MermaidView>) {
        let Load::Ready(source) = &self.source else { return };
        if unsupported(source) {
            self.diagram = Some(Err(tr(UNSAFE, cx)));
            return cx.notify();
        }
        let (source, colors, svg) = (source.clone(), self.colors.clone(), cx.svg_renderer());
        let place = |view: &mut MermaidView, drawn: Option<Result<Arc<RenderImage>, &'static str>>, cx: &mut Context<MermaidView>| {
            view.forget(cx);
            view.diagram = Some(drawn.unwrap_or(Err(FAILED)).map_err(|error| tr(error, cx)));
        };
        self._drawing = limited(LIMIT, move || picture(&source, &colors, svg), place, cx);
    }
}

/// The diagram at its own size.
fn diagram(image: &Arc<RenderImage>, cx: &App) -> gpui_kit::Stateful<gpui_kit::Div> {
    let size = image.size(0);
    let scale = density("diagram.svg");
    div()
        .id("diagram")
        .role(Role::Image)
        .aria_label(tr("Mermaid diagram", cx))
        .w(px(size.width.0 as f32 / scale))
        .h(px(size.height.0 as f32 / scale))
        .child(img(image.clone()).size_full().object_fit(gpui_kit::ObjectFit::Contain))
}

fn expand(image: Arc<RenderImage>, window: &mut Window, cx: &mut App) {
    let title = tr("Mermaid diagram", cx);
    let name = title.clone();
    Dialog::new(move |dialog, window, cx| {
        let shown = ScrollArea::plain("expanded", ScrollbarAxis::Both).focusable().max_h(window.viewport_size().height * 0.78).child(diagram(&image, cx).flex_none());
        div().child(Header::new(dialog).title(title.clone())).child(body().child(shown))
    })
    .name(name)
    .w_auto()
    .max_w(relative(0.94))
    .max_h(relative(0.94))
    .open(window, cx);
}

impl Preview for MermaidView {
    fn reload(&mut self, stat: Rc<PreviewStat>, _: &mut Window, cx: &mut Context<MermaidView>) {
        self.file.stat = stat;
        self.start(cx);
    }
}

impl Render for MermaidView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<MermaidView>) -> impl IntoElement {
        let frame = div().id("mermaid").key_context("Preview").track_focus(&self.file.focus).flex().flex_col().size_full();
        let note = |line: SharedString, role: Role, cx: &App| text(div(), 400, 12., 16.).id("note").role(role).aria_label(line.clone()).p(px(24.)).text_color(look(cx).text_secondary).child(line);
        if let Err(waits) = self.source.show(cx) {
            return frame.child(waits);
        }
        match &self.diagram {
            None => frame.child(note(tr("Rendering diagram…", cx), Role::Status, cx)),
            Some(Err(problem)) => frame.child(note(problem.clone(), Role::Alert, cx)),
            Some(Ok(image)) => {
                let shown = image.clone();
                let button = base::Button::new("expand")
                    .accessibility_label(tr("Expand diagram", cx))
                    .max_w_full()
                    .cursor(gpui_kit::CursorStyle::PointingHand)
                    .on_click(move |_, window, cx| expand(shown.clone(), window, cx))
                    .child(diagram(image, cx).max_w_full());
                frame.child(ScrollArea::plain("scroll", ScrollbarAxis::Both).flex_1().child(div().flex().items_start().p(px(24.)).child(button)))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn colors() -> Colors {
        let hex = |color: &str| color.to_string();
        Colors { ground: hex("#ffffff"), ink: hex("#111111"), fill: hex("#eeeeee"), border: hex("#cccccc"), muted: hex("#666666") }
    }

    #[test]
    fn a_source_that_reaches_out_is_refused() {
        for source in
            ["%%{init: {}}%%\ngraph TD", "---\ntitle: a\n---\ngraph TD", "graph TD\n A[<b>x</b>]", "graph TD\n click A \"https://a\"", "graph TD\n A@{ shape: x }", "graph TD\n style A fill:url(x)"]
        {
            assert!(unsupported(source), "{source}");
        }
        for source in ["graph TD\n A[one] --> B{two}\n %% note", "sequenceDiagram\n A->>B: hi", "graph LR\n A --- B"] {
            assert!(!unsupported(source), "{source}");
        }
    }

    #[gpui_kit::test]
    fn a_diagram_becomes_a_picture_and_a_broken_one_says_so(cx: &mut gpui_kit::TestAppContext) {
        let svg = cx.update(|cx| cx.svg_renderer());
        for source in [
            "graph TD\n A[one] --> B[two]",
            "flowchart LR\nA[Inbox] --> B[Archive]",
            "flowchart LR\n  A[Read] --> B{Known?}\n  B -->|yes| C[Show]\n  B -->|no| D[Ask]\n",
            "sequenceDiagram\n Alice->>Bob: hi",
            "pie\n \"a\" : 3\n \"b\" : 4",
        ] {
            assert!(picture(source, &colors(), svg.clone()).unwrap().size(0).width.0 > 40, "{source}");
        }
        assert_eq!(picture("not a diagram", &colors(), svg).err(), Some(FAILED));
    }
}
