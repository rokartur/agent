//! A `mermaid` fence of a reply as its diagram (`MermaidDiagram` in `transcript-markdown.tsx`). It is drawn as a
//! picture: nothing the agent wrote in it can load, run or lead anywhere.

use std::sync::Arc;

use gpui_kit::prelude::*;
use gpui_kit::{Context, Rgba, SharedString, Subscription, SvgRenderer, Task, Window, canvas, div, px, rgb};

use super::prose::plain;
use crate::look::{Look, fade, look, mono_family, radius, text};
use crate::ui::mermaid::{self, Colors, Picture};

const UNKNOWN: &str = "This is not a diagram type the renderer knows.";
const FAILED: &str = "The diagram could not be rendered.";

/// The colors of a diagram: the web's renderer has its own, which are for a light ground; a dark one has the theme's.
fn colors(look: &Look) -> Colors {
    let accent = rgb(0x5b7bd5);
    let [ground, ink, fill, inner, border, muted] = if look.dark {
        [look.background, look.foreground, look.surface_muted, look.surface, look.border_strong, look.text_secondary].map(Rgba::from)
    } else {
        [0xffffff, 0x1f1f1f, 0xf3f3f3, 0xe6e6e6, 0x8a8a8a, 0x6e6e6e].map(rgb)
    };
    Colors { ground, ink, fill, inner, border, accent, muted }
}

fn picture(source: &str, colors: &Colors, width: Option<f32>, svg: SvgRenderer) -> Result<Arc<Picture>, String> {
    let drawing = mermaid::draw(source.trim(), colors, width, &svg).map_err(|error| if error == mermaid::UNKNOWN { UNKNOWN.into() } else { error })?;
    Picture::new(&drawing, &svg).map(Arc::new).ok_or_else(|| FAILED.into())
}

pub struct Diagram {
    source: SharedString,
    colors: Colors,
    /// The room a reply has for it, its width without a limit, and the limit it was drawn for.
    room: Option<f32>,
    natural: f32,
    width: Option<f32>,
    drawn: Option<Result<Arc<Picture>, SharedString>>,
    _drawing: Task<()>,
    _look: Subscription,
}

impl Diagram {
    pub fn new(source: SharedString, cx: &mut Context<Diagram>) -> Diagram {
        cx.on_release(|diagram, cx| diagram.forget(cx)).detach();
        let looks = cx.observe_global::<Look>(|diagram, cx| {
            let now = colors(look(cx));
            if now != diagram.colors {
                diagram.colors = now;
                diagram.draw(cx);
            }
        });
        let mut diagram = Diagram { source, colors: colors(look(cx)), room: None, natural: 0., width: None, drawn: None, _drawing: Task::ready(()), _look: looks };
        diagram.draw(cx);
        diagram
    }

    /// A row keeps its place while the fence in it is replaced.
    pub fn follow(&mut self, source: &SharedString, cx: &mut Context<Diagram>) {
        if self.source != *source {
            self.source = source.clone();
            (self.natural, self.width) = (0., None);
            self.forget(cx);
            self.draw(cx);
        }
    }

    fn forget(&mut self, cx: &mut gpui_kit::App) {
        if let Some(Ok(image)) = self.drawn.take() {
            image.forget(cx);
        }
    }

    /// Draws it again where the room it has asks for another shape than it was drawn in.
    fn fit(&mut self, cx: &mut Context<Diagram>) {
        let wanted = self.room.filter(|room| *room > 0. && *room < self.natural);
        if self.drawn.is_some() && wanted != self.width {
            self.width = wanted;
            self.draw(cx);
        }
    }

    fn draw(&mut self, cx: &mut Context<Diagram>) {
        let (source, colors, width, svg) = (self.source.clone(), self.colors.clone(), self.width, cx.svg_renderer());
        let drawn = cx.background_spawn(async move { picture(&source, &colors, width, svg) });
        self._drawing = cx.spawn(async move |this, cx| {
            let drawn = drawn.await;
            let _ = this.update(cx, |this, cx| {
                let own = drawn.as_ref().map_or(0., |image| image.size().width.as_f32());
                if this.width.is_none() {
                    this.natural = own;
                } else if own >= this.natural {
                    // It has one shape only.
                    (this.natural, this.width) = (0., None);
                }
                this.forget(cx);
                this.drawn = Some(drawn.map_err(SharedString::from));
                this.fit(cx);
                cx.notify();
            });
        });
    }
}

impl Render for Diagram {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Diagram>) -> impl IntoElement {
        let this = cx.weak_entity();
        let room = canvas(
            move |bounds, _, cx| {
                let _ = this.update(cx, |this, cx| {
                    if this.room.replace(bounds.size.width.as_f32()) != Some(bounds.size.width.as_f32()) {
                        this.fit(cx);
                    }
                });
            },
            |_, (), _, _| {},
        );
        let ground = div().id("mermaid").data("mermaid", "").relative().min_w_0().child(room.absolute().inset_0());
        let look = look(cx);
        let (says, color) = match &self.drawn {
            // A diagram wider than the reply shrinks to it, its height with it.
            Some(Ok(image)) => return ground.child(div().flex().w_full().justify_center().child(mermaid::shown(image, window, cx).aria_label("Mermaid diagram").max_w_full())),
            Some(Err(problem)) => (SharedString::from(format!("Unable to render diagram: {problem}")), look.danger),
            None => ("Drawing the diagram…".into(), look.text_secondary),
        };
        let source =
            text(div(), 400, 12., 16.).p(px(8.)).rounded(radius::MD).bg(look.surface_muted).text_color(fade(look.foreground, 0.9)).font_family(mono_family(cx)).child(plain(self.source.clone()));
        let says = text(div(), 400, 12., 16.).text_color(color).child(plain(says));
        ground.child(div().flex().flex_col().gap(px(4.)).child(says).child(source))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[gpui_kit::test]
    fn a_diagram_becomes_a_picture_and_another_text_says_why_not(cx: &mut gpui_kit::TestAppContext) {
        let (svg, colors) = (cx.update(|cx| cx.svg_renderer()), mermaid::greys());
        for source in ["graph TD; A-->B", "\nsequenceDiagram\n Alice->>Bob: hi\n", "pie\n \"a\" : 3\n \"b\" : 4"] {
            assert!(picture(source, &colors, None, svg.clone()).unwrap().size().width > px(20.), "{source}");
        }
        assert_eq!(picture("not a diagram at all", &colors, None, svg).err().as_deref(), Some(UNKNOWN));
    }
}
