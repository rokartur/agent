//! A `mermaid` fence of a reply as its diagram (`MermaidDiagram` in `transcript-markdown.tsx`). It is drawn as a
//! picture: nothing the agent wrote in it can load, run or lead anywhere.

use std::sync::Arc;

use gpui_kit::base::ScrollbarAxis;
use gpui_kit::prelude::*;
use gpui_kit::{Context, Hsla, Image, ImageFormat, ObjectFit, RenderImage, Rgba, Role, SMOOTH_SVG_SCALE_FACTOR, SharedString, Subscription, SvgRenderer, Task, Window, div, img, px, rgb};

use super::prose::plain;
use crate::look::{Look, look, mono_family, radius, text};
use crate::ui::kit::scroll_area::ScrollArea;

const UNKNOWN: &str = "This is not a diagram type the renderer knows.";
const FAILED: &str = "The diagram could not be rendered.";

/// The colors of a diagram: the web's renderer has its own, which are for a light ground; a dark one has the theme's.
#[derive(Clone, PartialEq)]
struct Colors {
    ground: String,
    ink: String,
    fill: String,
    inner: String,
    border: String,
}

impl Colors {
    fn of(look: &Look) -> Colors {
        let hex = |color: Hsla| {
            let color = Rgba::from(look.background.blend(color));
            let part = |part: f32| (part * 255.).round() as u8;
            format!("#{:02x}{:02x}{:02x}", part(color.r), part(color.g), part(color.b))
        };
        if look.dark {
            Colors { ground: hex(look.background), ink: hex(look.foreground), fill: hex(look.surface_muted), inner: hex(look.surface), border: hex(look.border_strong) }
        } else {
            let fixed = |color: u32| hex(rgb(color).into());
            Colors { ground: fixed(0xffffff), ink: fixed(0x1f1f1f), fill: fixed(0xf3f3f3), inner: fixed(0xe6e6e6), border: fixed(0x8a8a8a) }
        }
    }
}

/// The drawing of `source`.
fn drawing(source: &str, colors: &Colors) -> Result<String, String> {
    let theme = serde_json::json!({
        "theme": "base",
        "securityLevel": "strict",
        "fontFamily": "Inter, system-ui, sans-serif",
        "maxEdges": 2048,
        // The room the web's renderer gives a node and between two; this one draws a node 12 px wider for its height.
        "flowchart": { "minNodeWidth": 0, "padding": 12, "nodeSpacing": 48, "rankSpacing": 48, "diagramPadding": 8 },
        "themeVariables": {
            "useGradient": false, "nodeBorder": colors.border,
            "background": colors.ground, "primaryColor": colors.fill, "primaryBorderColor": colors.border, "primaryTextColor": colors.ink,
            "secondaryColor": colors.inner, "tertiaryColor": colors.ground, "lineColor": colors.ink, "textColor": colors.ink, "titleColor": colors.ink,
            "edgeLabelBackground": colors.ground, "clusterBkg": colors.inner, "clusterBorder": colors.border, "noteBkgColor": colors.fill,
            "noteTextColor": colors.ink, "noteBorderColor": colors.border, "signalColor": colors.ink, "labelTextColor": colors.ink
        }
    });
    let engine = merman::MermaidEngine::new().with_site_config(merman::SourcePresentationConfig::from_value(theme));
    let mut request = merman::SvgRequest::default().with_prefer_shoal_layout(false);
    request.pipeline = Some(merman::svg::SvgPipeline::resvg_safe());
    match merman::Renderer::new().with_presentation_engine(engine).render(merman::RenderRequest::svg(source.trim(), merman::OperationControl::new(), request)) {
        Ok(merman::RenderOutput::Svg(Some(drawing))) => Ok(drawing.svg().to_string()),
        Ok(_) | Err(merman::RenderError::NoDiagram) => Err(UNKNOWN.into()),
        // Text of no known type comes back as a parser's error, told from the others by its words alone.
        Err(error) => Err(Some(error.to_string()).filter(|text| text != "No Mermaid diagram type detected").unwrap_or(UNKNOWN.into())),
    }
}

fn picture(source: &str, colors: &Colors, svg: SvgRenderer) -> Result<Arc<RenderImage>, String> {
    let drawing = drawing(source, colors)?;
    Image::from_bytes(ImageFormat::Svg, drawing.into_bytes()).to_image_data(svg).map_err(|_| FAILED.to_string())
}

pub struct Diagram {
    source: SharedString,
    colors: Colors,
    drawn: Option<Result<Arc<RenderImage>, SharedString>>,
    _drawing: Task<()>,
    _look: Subscription,
}

impl Diagram {
    pub fn new(source: SharedString, cx: &mut Context<Diagram>) -> Diagram {
        cx.on_release(|diagram, cx| diagram.forget(cx)).detach();
        let looks = cx.observe_global::<Look>(|diagram, cx| {
            let colors = Colors::of(look(cx));
            if colors != diagram.colors {
                diagram.colors = colors;
                diagram.draw(cx);
            }
        });
        let mut diagram = Diagram { source, colors: Colors::of(look(cx)), drawn: None, _drawing: Task::ready(()), _look: looks };
        diagram.draw(cx);
        diagram
    }

    /// A row keeps its place while the fence in it is replaced.
    pub fn follow(&mut self, source: &SharedString, cx: &mut Context<Diagram>) {
        if self.source != *source {
            self.source = source.clone();
            self.forget(cx);
            self.draw(cx);
        }
    }

    fn forget(&mut self, cx: &mut gpui_kit::App) {
        if let Some(Ok(image)) = self.drawn.take() {
            cx.drop_image(image, None);
        }
    }

    fn draw(&mut self, cx: &mut Context<Diagram>) {
        let (source, colors, svg) = (self.source.clone(), self.colors.clone(), cx.svg_renderer());
        let drawn = cx.background_spawn(async move { picture(&source, &colors, svg) });
        self._drawing = cx.spawn(async move |this, cx| {
            let drawn = drawn.await;
            let _ = this.update(cx, |this, cx| {
                this.forget(cx);
                this.drawn = Some(drawn.map_err(SharedString::from));
                cx.notify();
            });
        });
    }
}

impl Render for Diagram {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Diagram>) -> impl IntoElement {
        let ground = div().id("mermaid").data("mermaid", "").min_w_0();
        let look = look(cx);
        let (says, color) = match &self.drawn {
            Some(Ok(image)) => {
                let size = image.size(0);
                let own = |side: i32| px(side as f32 / SMOOTH_SVG_SCALE_FACTOR);
                let picture = img(image.clone()).id("diagram").data("tag", "svg").role(Role::Image).aria_label("Mermaid diagram").w(own(size.width.0)).max_w_full().object_fit(ObjectFit::Contain);
                // A diagram wider than the reply shrinks to it, its height with it.
                let picture = picture.map(|mut picture| {
                    picture.style().aspect_ratio = Some(size.width.0 as f32 / size.height.0.max(1) as f32);
                    picture
                });
                return ground.child(div().flex().w_full().justify_center().child(picture));
            }
            Some(Err(problem)) => (SharedString::from(format!("Unable to render diagram: {problem}")), look.danger),
            None => ("Drawing the diagram…".into(), look.text_secondary),
        };
        let source = text(div(), 400, 12., 16.).p(px(8.)).rounded(radius::MD).bg(look.surface_muted).font_family(mono_family(cx)).child(plain(self.source.clone()));
        let says = text(div(), 400, 12., 16.).text_color(color).child(plain(says));
        ground.child(div().flex().flex_col().gap(px(4.)).child(says).child(ScrollArea::plain("source", ScrollbarAxis::Horizontal).child(source)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[gpui_kit::test]
    fn a_diagram_becomes_a_picture_and_another_text_says_why_not(cx: &mut gpui_kit::TestAppContext) {
        let svg = cx.update(|cx| cx.svg_renderer());
        let colors = Colors { ground: "#ffffff".into(), ink: "#111111".into(), fill: "#eeeeee".into(), inner: "#dddddd".into(), border: "#cccccc".into() };
        for source in ["graph TD; A-->B", "\nsequenceDiagram\n Alice->>Bob: hi\n", "pie\n \"a\" : 3\n \"b\" : 4"] {
            assert!(picture(source, &colors, svg.clone()).unwrap().size(0).width.0 > 40, "{source}");
        }
        assert_eq!(picture("not a diagram at all", &colors, svg).err().as_deref(), Some(UNKNOWN));
    }
}
