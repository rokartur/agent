//! A Mermaid text as an SVG, for a reply and for a file: drawn by pele, the renderer of the web, in an engine that has
//! nothing but the text and the widths of its words. What the web leaves to CSS is written out for the SVG renderer.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::prelude::*;
use gpui_kit::{
    App, Bounds, Context as Cx, Corners, DevicePixels, Div, ParsedSvg, Pixels, RenderImage, Rgba, Role, SMOOTH_SVG_SCALE_FACTOR, Size, Stateful, SvgRenderer, SvgSize, SvgTextFont, Task, Window,
    canvas, div, px,
};
use rquickjs::{CatchResultExt, Context, Function, Runtime};

/// What pele says of a text that is no diagram.
pub const UNKNOWN: &str = "No diagram type detected";

/// `assets/pele`: version 1.13.0, which `web/package.json` has too.
const PELE: &str = include_str!("../../assets/pele/pele.js");

/// As `mount` of pele does it for an element of `width`: what has another shape in less room takes it where its own is
/// too wide.
const DRAW: &str = r#"
(source, width) => {
    const known = new Map();
    const measurer = {
        width(text, size, style) {
            const key = size + "/" + style + "/" + text;
            let width = known.get(key);
            if (width === undefined) known.set(key, (width = measure(text, style & 24 ? size / 1.2 : size, !!(style & 1), !!(style & 2), !!(style & 4))));
            return width;
        },
    };
    const options = { measurer, links: false, images: false, linkSchemes: [], imageSchemes: [], autoDirection: false, limit: 65536, outputLimit: 2 << 20, maxEdges: 2048 };
    if (!pele.detectType(source)) throw new Error("No diagram type detected");
    let drawing = pele.render(source, options);
    if (width > 0 && width < drawing.width && pele.render(source, { ...options, maxWidth: 1 }).svg !== drawing.svg)
        drawing = pele.render(source, { ...options, maxWidth: width });
    if (drawing.width > 16384 || drawing.height > 16384 || drawing.width * drawing.height > 32 * 1024 * 1024) throw new Error("Diagram too large");
    return drawing.svg;
}
"#;

const LIMIT: Duration = Duration::from_secs(6);
const STACK: usize = 8 << 20;

/// What `sans-serif` and `monospace` are to Chromium, on macOS and elsewhere.
const SANS: &str = "Helvetica, Arial, sans-serif";
const MONO: &str = "Menlo, Consolas, monospace";

#[derive(Clone, PartialEq)]
pub struct Colors {
    pub ground: Rgba,
    pub ink: Rgba,
    /// Of a node, and of what holds nodes.
    pub fill: Rgba,
    pub inner: Rgba,
    pub border: Rgba,
    pub accent: Rgba,
    pub muted: Rgba,
}

/// The drawing of `source`, or why there is none. `width` is the room it has, where it has to fit in one.
pub fn draw(source: &str, colors: &Colors, width: Option<f32>, svg: &SvgRenderer) -> Result<String, String> {
    // Neither the engine nor what it runs are made for the small stacks of the threads that draw.
    let drawn = std::thread::scope(|scope| {
        let drawing = std::thread::Builder::new().name("mermaid".into()).stack_size(2 * STACK).spawn_scoped(scope, || run(source, width.unwrap_or(0.), svg.clone()));
        drawing.map_err(|error| error.to_string())?.join().map_err(|_| "The renderer stopped.".to_string())?
    })?;
    Ok(styled(&drawn, colors))
}

fn run(source: &str, width: f32, svg: SvgRenderer) -> Result<String, String> {
    let js = |error: rquickjs::Error| error.to_string();
    let runtime = Runtime::new().map_err(js)?;
    runtime.set_memory_limit(512 << 20);
    runtime.set_max_stack_size(STACK);
    let until = Instant::now() + LIMIT;
    runtime.set_interrupt_handler(Some(Box::new(move || Instant::now() > until)));
    let context = Context::full(&runtime).map_err(js)?;
    let measure = move |text: String, size: f32, bold: bool, italic: bool, mono: bool| -> f64 {
        let font = SvgTextFont { family: if mono { MONO } else { SANS }, size, weight: if bold { "bold" } else { "normal" }, style: if italic { "italic" } else { "normal" } };
        svg.measure_text_width(&text, &font).map_or(0., f64::from)
    };
    context.with(|ctx| {
        ctx.globals().set("measure", Function::new(ctx.clone(), measure).map_err(js)?).map_err(js)?;
        let said = |error: rquickjs::CaughtError| match &error {
            rquickjs::CaughtError::Exception(exception) => exception.message().unwrap_or_else(|| error.to_string()),
            _ => error.to_string(),
        };
        ctx.eval::<(), _>(PELE).catch(&ctx).map_err(said)?;
        let draw: Function = ctx.eval(DRAW).catch(&ctx).map_err(said)?;
        draw.call((source, width)).catch(&ctx).map_err(said)
    })
}

/// `svg` with its variables replaced by what they stand for in `colors`, and without the CSS an SVG renderer passes over.
fn styled(svg: &str, colors: &Colors) -> String {
    let css = |color: Rgba| {
        let part = |part: f32| (part * 255.).round() as u8;
        format!("rgba({},{},{},{})", part(color.r), part(color.g), part(color.b), color.a)
    };
    let mut values: HashMap<&str, String> = HashMap::from([
        ("--pele-bg", css(colors.ground)),
        ("--pele-fg", css(colors.ink)),
        ("--pele-line", css(colors.ink)),
        ("--pele-surface", css(colors.fill)),
        ("--pele-surface-alt", css(colors.inner)),
        ("--pele-border", css(colors.border)),
        ("--pele-accent", css(colors.accent)),
        ("--pele-muted", css(colors.muted)),
        ("--pele-font", SANS.into()),
        ("--pele-font-mono", MONO.into()),
    ]);
    let root = svg.split('>').next().unwrap_or_default();
    let style = attribute(root, "style").unwrap_or_default();
    let mut size = "16px";
    for (name, value) in style.split(';').filter_map(|line| line.split_once(':')) {
        match name {
            "font" => size = value.split(' ').next().unwrap_or(size),
            name if name.starts_with("--") => {
                values.insert(name, value.into());
            }
            _ => {}
        }
    }
    let ground = format!(r#"color="{}" font-size="{size}" font-family="{SANS}""#, css(colors.ink));
    let whole = svg.replacen(&format!(r#"style="{style}""#), &ground, 1);
    let mut drawn = String::with_capacity(whole.len());
    for (at, tag) in whole.split('<').enumerate() {
        if at > 0 {
            drawn.push('<');
        }
        match tag.split_once('>') {
            Some((tag, text)) if tag.contains("style=\"") || tag.contains("var(") => {
                drawn.push_str(&round(&resolved(tag, &values)));
                drawn.push('>');
                drawn.push_str(text);
            }
            _ => drawn.push_str(tag),
        }
    }
    drawn
}

fn attribute<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let start = tag.find(&format!(" {name}=\""))? + name.len() + 3;
    Some(&tag[start..start + tag[start..].find('"')?])
}

/// `text` with the values of its functions: `var`, and the mixes and sums pele writes.
fn resolved(text: &str, values: &HashMap<&str, String>) -> String {
    let Some((at, name)) = ["var(", "color-mix(", "calc("].iter().filter_map(|name| Some((text.find(name)?, *name))).min() else { return text.into() };
    let inside = &text[at + name.len()..];
    let mut depth = 0;
    let end = inside.find(|letter| {
        depth += i32::from(letter == '(') - i32::from(letter == ')');
        depth < 0
    });
    let Some(end) = end else { return text.into() };
    let (inside, rest) = (&inside[..end], &inside[end + 1..]);
    let value = match name {
        "var(" => {
            let (name, other) = inside.split_once(',').unwrap_or((inside, ""));
            resolved(values.get(name.trim()).map_or(other, String::as_str), values)
        }
        "color-mix(" => mixed(&resolved(inside, values)).unwrap_or_else(|| "none".into()),
        _ => {
            let inside = resolved(inside, values);
            inside.split('+').map(|part| part.trim().trim_end_matches("px").parse::<f32>().ok()).sum::<Option<f32>>().map_or(inside.clone(), |sum| sum.to_string())
        }
    };
    format!("{}{value}{}", &text[..at], resolved(rest, values))
}

/// `in srgb,A 50%,B`, of colors as `styled` writes them.
fn mixed(inside: &str) -> Option<String> {
    let parts: Vec<f32> = inside.split(|letter: char| !letter.is_ascii_digit() && letter != '.').filter(|part| !part.is_empty()).filter_map(|part| part.parse().ok()).collect();
    let [r, g, b, a, share, r2, g2, b2, a2] = parts[..] else { return None };
    let share = share / 100.;
    let alpha = a * share + a2 * (1. - share);
    let part = |one: f32, other: f32| if alpha > 0. { (one * a * share + other * a2 * (1. - share)) / alpha } else { 0. };
    Some(format!("rgba({},{},{},{alpha})", part(r, r2).round(), part(g, g2).round(), part(b, b2).round()))
}

/// `tag` with the round corners of its style as its attribute, the only place an SVG renderer looks for them.
fn round(tag: &str) -> String {
    let Some(style) = attribute(tag, "style") else { return tag.into() };
    let corner = |name: &str| style.split(';').filter_map(|line| line.split_once(':')).filter(|(own, _)| own.trim() == name).map(|(_, value)| value.trim()).next_back();
    let mut tag = tag.to_string();
    for name in ["rx", "ry"] {
        let Some(value) = corner(name).map(str::to_string) else { continue };
        match attribute(&tag, name).map(str::to_string) {
            Some(own) => tag = tag.replacen(&format!(r#" {name}="{own}""#), &format!(r#" {name}="{value}""#), 1),
            None => {
                let end = tag.find([' ', '/']).unwrap_or(tag.len());
                tag.insert_str(end, &format!(r#" {name}="{value}""#));
            }
        }
    }
    tag
}

/// A drawing as a picture. Where it has less room than it needs, it is drawn anew in that size, as a page does with an SVG.
pub struct Picture {
    svg: ParsedSvg,
    image: Arc<RenderImage>,
}

impl Picture {
    pub fn new(drawing: &str, svg: &SvgRenderer) -> Option<Picture> {
        let parsed = svg.parse_svg(drawing.as_bytes()).ok()?;
        let image = svg.render_parsed(&parsed, 1.).ok()?;
        Some(Picture { svg: parsed, image })
    }

    pub fn size(&self) -> Size<Pixels> {
        self.image.size(0).map(|side| px(side.0 as f32 / SMOOTH_SVG_SCALE_FACTOR))
    }

    pub fn forget(&self, cx: &mut App) {
        cx.drop_image(self.image.clone(), None);
    }
}

/// `picture` at its own size, or as wide as what it is in.
pub fn shown(picture: &Arc<Picture>, window: &mut Window, cx: &mut App) -> Stateful<Div> {
    let fitted = window.use_keyed_state("fitted", cx, |_, cx| {
        cx.on_release(|fitted: &mut Fitted, cx| fitted.forget(cx)).detach();
        Fitted { of: picture.clone(), size: Size::default(), image: None, _drawing: Task::ready(()) }
    });
    let own = picture.size();
    let of = picture.clone();
    let paint = canvas(
        move |bounds, window, cx| fitted.update(cx, |fitted, cx| fitted.fit(of, bounds, window, cx)),
        |bounds, image, window, _| {
            let _ = window.paint_image(bounds, bounds, Corners::default(), image, 0, false);
        },
    );
    let mut shown = div().id("diagram").data("tag", "svg").role(Role::Image).w(own.width).child(paint.size_full());
    shown.style().aspect_ratio = Some(own.width / own.height.max(px(1.)));
    shown
}

/// The picture in the size it has on the screen, when that is not its own.
struct Fitted {
    of: Arc<Picture>,
    size: Size<DevicePixels>,
    image: Option<Arc<RenderImage>>,
    _drawing: Task<()>,
}

impl Fitted {
    fn forget(&mut self, cx: &mut App) {
        if let Some(image) = self.image.take() {
            cx.drop_image(image, None);
        }
    }

    /// What to show in `bounds`; until it is drawn for them, what there is.
    fn fit(&mut self, of: Arc<Picture>, bounds: Bounds<Pixels>, window: &Window, cx: &mut Cx<Fitted>) -> Arc<RenderImage> {
        let scale = window.scale_factor();
        let wanted = bounds.size.map(|side| DevicePixels((side.as_f32() * scale).round() as i32));
        if !Arc::ptr_eq(&self.of, &of) {
            self.forget(cx);
            (self.of, self.size) = (of.clone(), Size::default());
        }
        if wanted == of.image.size(0) || wanted.width.0 <= 0 || wanted.height.0 <= 0 {
            return of.image.clone();
        }
        if self.size != wanted {
            self.size = wanted;
            let svg = cx.svg_renderer();
            let picture = of.clone();
            let drawing = cx.background_spawn(async move { svg.render_parsed(&picture.svg, SvgSize::ExactSize(wanted)).ok() });
            self._drawing = cx.spawn(async move |this, cx| {
                let drawn = drawing.await;
                let _ = this.update(cx, |this, cx| {
                    this.forget(cx);
                    this.image = drawn;
                    cx.notify();
                });
            });
        }
        self.image.clone().unwrap_or_else(|| of.image.clone())
    }
}

/// Colors for a test.
#[cfg(test)]
pub fn greys() -> Colors {
    let [ground, ink, fill, inner, border, accent, muted] = [0xffffff, 0x111111, 0xeeeeee, 0xdddddd, 0xcccccc, 0x5b7bd5, 0x666666].map(gpui_kit::rgb);
    Colors { ground, ink, fill, inner, border, accent, muted }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_functions_of_css_become_values() {
        let values = HashMap::from([("--a", "rgba(255,0,0,1)".to_string()), ("--b", "var(--none,var(--a))".into()), ("--c", "rgba(255,255,255,1)".into())]);
        assert_eq!(resolved(r#"x fill="var(--b)" stroke="var(--no,#fff)" y"#, &values), r##"x fill="rgba(255,0,0,1)" stroke="#fff" y"##);
        assert_eq!(resolved("fill:color-mix(in srgb,var(--a) 50%,var(--c));", &values), "fill:rgba(255,128,128,1);");
        assert_eq!(resolved("stroke-width:calc(2px + 1.5px);", &values), "stroke-width:3.5;");
        assert_eq!(round(r#"rect x="1" style="rx:4px"/"#), r#"rect rx="4px" x="1" style="rx:4px"/"#);
        assert_eq!(round(r#"rect rx="2" style="rx:4px;rx:6px""#), r#"rect rx="6px" style="rx:4px;rx:6px""#);
    }

    #[gpui_kit::test]
    fn every_kind_of_diagram_is_drawn_without_css(cx: &mut gpui_kit::TestAppContext) {
        let (svg, colors) = (cx.update(|cx| cx.svg_renderer()), greys());
        for source in [
            "graph TD; A-->B; B<-->C",
            "sequenceDiagram\n Alice->>Bob: hi",
            "classDiagram\n Animal <|-- Duck\n Animal : +int age",
            "stateDiagram-v2\n [*] --> Still\n Still --> [*]",
            "erDiagram\n CUSTOMER ||--o{ ORDER : places",
            "gantt\n title Plan\n dateFormat YYYY-MM-DD\n section A\n One :a1, 2026-01-01, 30d",
            "pie\n \"a\" : 3\n \"b\" : 4",
            "mindmap\n root((middle))\n  one\n  two",
            "timeline\n title Years\n 2025 : One\n 2026 : Two",
            "journey\n title Day\n section Go\n Make tea: 5: Me",
            "gitGraph\n commit\n branch other\n commit",
            "quadrantChart\n A: [0.3, 0.6]",
            "xychart-beta\n bar [1, 2, 3]",
            "graph TD\n subgraph one\n A-->B\n end\n style A fill:#f9f,stroke:#333,stroke-width:4px,rx:9px",
        ] {
            let drawing = draw(source, &colors, None, &svg).unwrap_or_else(|error| panic!("{source}: {error}"));
            assert!(!["var(", "color-mix(", "calc("].iter().any(|css| drawing.contains(css)), "{drawing}");
            assert!(gpui_kit::Image::from_bytes(gpui_kit::ImageFormat::Svg, drawing.clone().into_bytes()).to_image_data(svg.clone()).is_ok(), "{drawing}");
        }
        assert!(draw("not a diagram", &colors, None, &svg).unwrap_err().contains(UNKNOWN));
    }
}
