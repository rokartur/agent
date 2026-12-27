//! Drawing on a picture before it is sent (`annotate-dialog.tsx`): by hand, arrows, rectangles, labels and an eraser over
//! it, and then a copy with the marks in it. The model is in `annotate`.

use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::component::input as kit;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Bounds, Context, CursorStyle, Entity, FocusHandle, Focusable as _, Font, FontWeight, Hsla, KeyDownEvent, Keystroke, LineCap, LineJoin, MouseButton, MouseDownEvent, PathBuilder,
    PathStyle, Pixels, Point, RenderImage, Rgba, Role, SharedString, StrokeOptions, Subscription, SvgRenderer, SvgSize, Task, TextRun, Window, base, canvas, div, img, point, px, size,
};

use super::annotate::{At, Form, History, INKS, Ink, LABEL, LINE_HEIGHT, STROKE, Shape, Size, Step, Tool, add_point, arrow_head, at, clamp, png_name, scale, stroke_steps};
use super::columns::shaped;
use super::kind::extension;
use crate::i18n::{tr, tr_with};
use crate::look::{look, radius, text};
use crate::ui::icons::icon;
use crate::ui::keys;
use crate::ui::kit::button::{Button, Variant};
use crate::ui::kit::dialog::{Dialog, Handle, Header, body};
use crate::ui::kit::{focus_ring, focus_visible, press, tooltip};

const NAMES: [&str; 6] = ["Accent", "Red", "Amber", "Green", "White", "Black"];
/// Where the line of a label stands under its top, as a part of its height.
const BASELINE: f32 = 0.8;
/// The edge around a label, as a part of its height.
const EDGE: f32 = 1. / 7.;

fn glyph(tool: Tool) -> &'static str {
    match tool {
        Tool::Draw => "pencil",
        Tool::Arrow => "arrow-up-right",
        Tool::Rectangle => "square",
        Tool::Text => "a-large-small",
        Tool::Erase => "eraser",
    }
}

fn color(ink: Ink, accent: Hsla) -> Hsla {
    match ink {
        Ink::Accent => accent,
        Ink::Rgb(rgb) => gpui_kit::rgb(rgb).into(),
    }
}

/// The tone of a label's edge: the opposite one, so that it reads on any picture.
fn edge(ink: Ink) -> Hsla {
    if ink == Ink::Rgb(0xffffff) { gpui_kit::black() } else { gpui_kit::white() }
}

fn label_font(window: &Window) -> Font {
    Font { weight: FontWeight::SEMIBOLD, ..window.text_style().font() }
}

struct Label {
    at: At,
    /// Where it was asked for, in the frame of the picture.
    place: Point<Pixels>,
    field: Entity<kit::InputState>,
    _hears: Subscription,
}

type Done = Rc<dyn Fn(String, Vec<u8>, &mut Window, &mut App)>;

struct Annotate {
    name: String,
    /// None while it is read, an error for one that is no picture.
    picture: Option<Result<Arc<RenderImage>, SharedString>>,
    history: History,
    tool: Tool,
    ink: Ink,
    /// The shape under the pointer, before it joins the others.
    draft: Option<Shape>,
    erasing: bool,
    label: Option<Label>,
    saving: bool,
    error: Option<SharedString>,
    /// Where the picture was drawn last.
    frame: Bounds<Pixels>,
    focus: FocusHandle,
    dialog: Option<Handle>,
    done: Done,
    _working: Task<()>,
    _keys: Subscription,
}

impl Annotate {
    fn natural(&self) -> Option<Size> {
        let Some(Ok(picture)) = &self.picture else { return None };
        let size = picture.size(0);
        Some((size.width.0 as f32, size.height.0 as f32))
    }

    /// Pixels of the picture for one of the window.
    fn zoom(&self) -> f32 {
        self.natural().map_or(1., |natural| scale(natural, (self.frame.size.width.into(), self.frame.size.height.into())))
    }

    fn to_picture(&self, place: Point<Pixels>) -> Option<At> {
        let (width, height) = self.natural()?;
        let shown = self.frame;
        if shown.size.width <= px(0.) || shown.size.height <= px(0.) {
            return None;
        }
        Some(at((place.x - shown.left()) / shown.size.width * width, (place.y - shown.top()) / shown.size.height * height))
    }

    fn erase(&mut self, point: At, window: &Window) {
        let (reach, font) = (6. * self.zoom(), label_font(window));
        self.history.erase(point, reach, |text, size| shaped(text, px(size), font.clone(), window).into());
    }

    fn end_label(&mut self, keep: bool, window: &mut Window, cx: &mut Context<Annotate>) {
        let Some(label) = self.label.take() else { return };
        let text = label.field.read(cx).value().trim().to_string();
        if keep && !text.is_empty() {
            let mut shapes = self.history.shapes.clone();
            shapes.push(Shape { ink: self.ink, form: Form::Text { size: LABEL * self.zoom(), at: label.at, text } });
            self.history.commit(shapes);
        }
        if label.field.focus_handle(cx).is_focused(window) {
            self.focus.focus(window, cx);
        }
        cx.notify();
    }

    fn press(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Annotate>) {
        let (Some(natural), Some(point)) = (self.natural(), self.to_picture(event.position)) else { return };
        if self.saving {
            return;
        }
        // A press elsewhere keeps the label that was being typed.
        self.end_label(true, window, cx);
        let (from, width) = (clamp(point, natural), STROKE * self.zoom());
        let form = match self.tool {
            Tool::Draw => Form::Stroke { width, points: vec![from] },
            Tool::Arrow => Form::Arrow { width, from, to: from },
            Tool::Rectangle => Form::Rectangle { width, from, to: from },
            Tool::Erase => {
                self.erasing = true;
                self.erase(point, window);
                return cx.notify();
            }
            Tool::Text => {
                let field = cx.new(|cx| kit::InputState::new(window, cx));
                let hears = cx.subscribe_in(&field, window, |view, _, event: &kit::InputEvent, window, cx| match event {
                    kit::InputEvent::PressEnter { .. } | kit::InputEvent::Blur => view.end_label(true, window, cx),
                    kit::InputEvent::Change | kit::InputEvent::Focus => cx.notify(),
                });
                let focus = field.focus_handle(cx);
                self.label = Some(Label { at: from, place: event.position - self.frame.origin, field, _hears: hears });
                // The press itself gives the keyboard to the dialog first.
                window.defer(cx, move |window, cx| focus.focus(window, cx));
                return cx.notify();
            }
        };
        self.draft = Some(Shape { ink: self.ink, form });
        cx.notify();
    }

    fn drag(&mut self, place: Point<Pixels>, window: &mut Window, cx: &mut Context<Annotate>) {
        let (Some(natural), Some(point)) = (self.natural(), self.to_picture(place)) else { return };
        if self.erasing {
            self.erase(point, window);
        }
        let spacing = 1.5 * self.zoom();
        match self.draft.as_mut().map(|shape| &mut shape.form) {
            Some(Form::Stroke { points, .. }) => add_point(points, point, natural, spacing),
            Some(Form::Arrow { to, .. } | Form::Rectangle { to, .. }) => *to = clamp(point, natural),
            _ => {}
        }
        cx.notify();
    }

    fn release(&mut self, cx: &mut Context<Annotate>) {
        self.erasing = false;
        cx.notify();
        let Some(shape) = self.draft.take() else { return };
        // An arrow too short for a head was a click, and so was a rectangle thinner than its line.
        let keep = match &shape.form {
            Form::Rectangle { width, from, to } => (from.x - to.x).abs().min((from.y - to.y).abs()) >= *width,
            Form::Arrow { width, from, to } => arrow_head(*from, *to, *width).is_some(),
            _ => true,
        };
        if keep {
            let mut shapes = self.history.shapes.clone();
            shapes.push(shape);
            self.history.commit(shapes);
        }
    }

    fn close(&self, window: &mut Window, cx: &mut App) {
        if let Some(dialog) = self.dialog.clone() {
            window.defer(cx, move |window, cx| dialog.close(window, cx));
        }
    }

    fn finish(&mut self, window: &mut Window, cx: &mut Context<Annotate>) {
        let Some(Ok(picture)) = &self.picture else { return };
        if self.saving {
            return;
        }
        if self.history.shapes.is_empty() {
            return self.close(window, cx);
        }
        (self.saving, self.error) = (true, None);
        cx.notify();
        let (picture, shapes, accent, svg) = (picture.clone(), self.history.shapes.clone(), look(cx).system_accent, cx.svg_renderer());
        let marked = cx.background_spawn(async move { mark(&picture, &shapes, accent, svg) });
        self._working = cx.spawn_in(window, async move |this, cx| {
            let marked = marked.await;
            let _ = this.update_in(cx, |view, window, cx| {
                view.saving = false;
                match marked {
                    Some(png) => {
                        view.close(window, cx);
                        let (done, name) = (view.done.clone(), png_name(&view.name));
                        window.defer(cx, move |window, cx| done(name, png, window, cx));
                    }
                    None => view.error = Some(tr("The drawing could not be saved. Try again or cancel.", cx)),
                }
                cx.notify();
            });
        });
    }

    fn undo(&mut self, cx: &mut Context<Annotate>) {
        self.history.undo();
        cx.notify();
    }

    /// A key pressed in the dialog, before a control in it or the dialog has it; false leaves it to them.
    fn key(&mut self, stroke: &Keystroke, window: &mut Window, cx: &mut Context<Annotate>) -> bool {
        let modifiers = stroke.modifiers;
        if stroke.key == "escape" && !modifiers.modified() && self.focus.is_focused(window) {
            if let Some(dialog) = self.dialog.clone() {
                window.defer(cx, move |window, cx| dialog.escape(window, cx));
            }
            return true;
        }
        // Without a picture the tools are off, and their keys with them. In a label the keys are text.
        if self.natural().is_none() || self.label.is_some() || self.saving || !self.focus.contains_focused(window, cx) {
            return false;
        }
        if (modifiers.platform || modifiers.control) && !modifiers.shift && stroke.key == "z" {
            self.undo(cx);
        } else if modifiers.platform || modifiers.control || modifiers.alt {
            return false;
        } else if stroke.key == "enter" && self.focus.is_focused(window) {
            // On a button it presses that one.
            self.finish(window, cx);
        } else if let Some(tool) = Tool::of_key(&stroke.key) {
            self.tool = tool;
            cx.notify();
        } else {
            return false;
        }
        true
    }

    fn toolbar(&self, window: &mut Window, cx: &mut Context<Annotate>) -> AnyElement {
        let ready = self.natural().is_some();
        let tools: Vec<_> = Tool::ALL
            .into_iter()
            .map(|(tool, label, key)| {
                let name = tr(label, cx);
                let tip = SharedString::from(format!("{name} ({key})"));
                Square { id: label, name, tip, glyph: glyph(tool), pressed: Some(self.tool == tool), disabled: !ready }.element(
                    cx.listener(move |view, _, _, cx| {
                        view.tool = tool;
                        cx.notify();
                    }),
                    window,
                    cx,
                )
            })
            .collect();
        let accent = look(cx).system_accent;
        let colors: Vec<_> = INKS
            .into_iter()
            .zip(NAMES)
            .map(|(ink, name)| {
                let (chosen, name) = (self.ink == ink, tr(name, cx));
                let focus = window.use_keyed_state(name.clone(), cx, |_, cx| cx.focus_handle()).read(cx).clone();
                let ring = (chosen || focus_visible(&focus, window)).then(|| div().absolute().inset(px(-5.)).rounded_full().border_2().border_color(accent));
                let dot = base::Button::new(name.clone())
                    .track_focus(&focus)
                    .accessibility_label(name.clone())
                    .aria_toggled(if chosen { gpui_kit::Toggled::True } else { gpui_kit::Toggled::False })
                    .disabled(!ready)
                    .relative()
                    .size(px(20.))
                    .rounded_full()
                    .border_1()
                    .border_color(gpui_kit::black().opacity(0.2))
                    .bg(color(ink, accent))
                    .when(!ready, |dot| dot.opacity(0.4))
                    .on_click(cx.listener(move |view, _, _, cx| {
                        view.ink = ink;
                        cx.notify();
                    }))
                    .children(ring);
                tooltip::title(dot, name)
            })
            .collect();
        let undo = Square { id: "undo", name: tr("Undo", cx), tip: tr("Undo (⌘Z)", cx), glyph: "undo-2", pressed: None, disabled: !self.history.can_undo() };
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(12.))
            .child(div().id("tools").role(Role::Group).aria_label(tr("Drawing tool", cx)).flex().gap(px(4.)).children(tools))
            .child(div().id("colors").role(Role::Group).aria_label(tr("Stroke color", cx)).flex().items_center().gap(px(6.)).children(colors))
            .child(undo.element(cx.listener(|view, _, _, cx| view.undo(cx)), window, cx))
            .child(div().flex_1())
            .child(Button::new("cancel").variant(Variant::Ghost).label(tr("Cancel", cx)).disabled(self.saving).on_click(cx.listener(|view, _, window, cx| view.close(window, cx))))
            .child(Button::new("done").variant(Variant::Primary).label(tr("Done", cx)).disabled(!ready).loading(self.saving).on_click(cx.listener(|view, _, window, cx| view.finish(window, cx))))
            .into_any_element()
    }

    /// The picture as large as the window lets it, with the marks over it.
    fn stage(&self, picture: &Arc<RenderImage>, window: &mut Window, cx: &mut Context<Annotate>) -> AnyElement {
        let (width, height) = self.natural().unwrap_or((1., 1.));
        let room = window.viewport_size();
        // The panel has a border of 1 px and a padding of 16.
        let wide = (f32::from(room.width) * 0.96).min(1152.) - 34.;
        let fit = (wide / width).min(f32::from(room.height) * 0.7 / height).min(1.);
        let shown = size(px(width * fit), px(height * fit));
        let accent = look(cx).system_accent;
        let shapes: Vec<Shape> = self.history.shapes.iter().chain(&self.draft).cloned().collect();
        let this = cx.weak_entity();
        let ink = canvas(
            move |bounds, _, cx| {
                let _ = this.update(cx, |view, _| view.frame = bounds);
            },
            move |bounds, (), window, cx| {
                for shape in &shapes {
                    draw(shape, bounds.origin, fit, accent, window, cx);
                }
            },
        );
        let field = self.label.as_ref().map(|label| {
            let field = kit::Input::new(&label.field).appearance(false).bordered(false).p_0().aria_label(tr("Text label", cx));
            text(div(), 400, LABEL, LABEL * 1.5)
                .absolute()
                .left(label.place.x)
                .top(label.place.y)
                .min_w(px(96.))
                .w(px(250.))
                .rounded(px(4.))
                .border_1()
                .border_color(gpui_kit::white().opacity(0.6))
                .bg(gpui_kit::black().opacity(0.4))
                .px(px(4.))
                .text_color(color(self.ink, accent))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .capture_key_down(cx.listener(|view, event: &KeyDownEvent, window, cx| {
                    // It drops the label, not the drawing.
                    if event.keystroke.key == "escape" {
                        view.end_label(false, window, cx);
                        cx.stop_propagation();
                        window.prevent_default();
                    }
                }))
                .child(field)
        });
        let follow = (self.draft.is_some() || self.erasing).then(|| {
            let (moved, ended) = (cx.weak_entity(), cx.weak_entity());
            press::follow(
                CursorStyle::Crosshair,
                move |at, window, cx| drop(moved.update(cx, |view, cx| view.drag(at, window, cx))),
                move |_, _, cx| drop(ended.update(cx, |view, cx| view.release(cx))),
            )
        });
        div()
            .relative()
            .self_center()
            .w(shown.width)
            .h(shown.height)
            .child(img(picture.clone()).size_full().rounded(radius::MD))
            .child(
                div()
                    .id("drawing")
                    .data("width", width)
                    .data("height", height)
                    .role(Role::Image)
                    .aria_label(tr_with("Drawing on {name}", &[("name", &self.name)], cx))
                    .absolute()
                    .inset_0()
                    .cursor(if self.tool == Tool::Text { CursorStyle::IBeam } else { CursorStyle::Crosshair })
                    .on_mouse_down(MouseButton::Left, cx.listener(|view, event, window, cx| view.press(event, window, cx)))
                    .child(ink.size_full()),
            )
            .children(field)
            .children(follow)
            .into_any_element()
    }
}

/// A button of 32 px with a glyph.
struct Square {
    id: &'static str,
    name: SharedString,
    tip: SharedString,
    glyph: &'static str,
    pressed: Option<bool>,
    disabled: bool,
}

impl Square {
    fn element(self, click: impl Fn(&gpui_kit::ClickEvent, &mut Window, &mut App) + 'static, window: &mut Window, cx: &mut App) -> AnyElement {
        let focus = window.use_keyed_state(self.id, cx, |_, cx| cx.focus_handle()).read(cx).clone();
        let ring = focus_visible(&focus, window).then(|| focus_ring(radius::MD, 0., 1., cx));
        let look = look(cx);
        let (over, strong, on) = (look.surface_muted, look.foreground, self.pressed == Some(true));
        let button = base::Button::new(self.id)
            .track_focus(&focus)
            .accessibility_label(self.name)
            .disabled(self.disabled)
            .relative()
            .flex()
            .items_center()
            .justify_center()
            .size(px(32.))
            .rounded(radius::MD)
            .text_color(if on { strong } else { look.text_secondary })
            .when(on, |button| button.bg(over))
            .when_some(self.pressed, |button, pressed| button.aria_toggled(if pressed { gpui_kit::Toggled::True } else { gpui_kit::Toggled::False }))
            .when(self.disabled, |button| button.opacity(0.4))
            .when(!self.disabled, |button| button.hover(move |style| style.bg(over).text_color(strong)))
            .on_click(click)
            .child(icon(self.glyph, 16.))
            .children(ring);
        tooltip::title(button, self.tip).into_any_element()
    }
}

/// Paints one shape over the picture that begins at `origin` and is shown `fit` large.
fn draw(shape: &Shape, origin: Point<Pixels>, fit: f32, accent: Hsla, window: &mut Window, cx: &mut App) {
    let to = |place: At| origin + point(px(place.x * fit), px(place.y * fit));
    let ink = color(shape.ink, accent);
    let line =
        |width: f32| PathBuilder::default().with_style(PathStyle::Stroke(StrokeOptions { line_width: width * fit, line_cap: LineCap::Round, line_join: LineJoin::Round, ..StrokeOptions::default() }));
    let mut paint = |path: PathBuilder| {
        if let Ok(path) = path.build() {
            window.paint_path(path, ink);
        }
    };
    match &shape.form {
        Form::Stroke { width, points } => {
            let mut path = line(*width);
            for step in stroke_steps(points) {
                match step {
                    Step::Move(place) => path.move_to(to(place)),
                    Step::Line(place) => path.line_to(to(place)),
                    Step::Curve(control, place) => path.curve_to(to(place), to(control)),
                }
            }
            paint(path);
        }
        Form::Rectangle { width, from, to: end } => {
            let mut path = line(*width);
            path.add_polygon(&[to(*from), to(at(end.x, from.y)), to(*end), to(at(from.x, end.y))], true);
            paint(path);
        }
        Form::Arrow { width, from, to: end } => {
            let Some(head) = arrow_head(*from, *end, *width) else { return };
            let mut shaft = line(*width);
            shaft.move_to(to(*from));
            shaft.line_to(to(head.base));
            paint(shaft);
            let mut tip = PathBuilder::fill();
            tip.add_polygon(&[to(*end), to(head.left), to(head.right)], true);
            paint(tip);
        }
        Form::Text { size, at: place, text } => {
            let height = px(size * fit);
            let shape_line = |color: Hsla| {
                let run = TextRun { len: text.len(), font: label_font(window), color, background_color: None, underline: None, strikethrough: None };
                window.text_system().shape_line(text.clone().into(), height, &[run], None)
            };
            let (back, front) = (shape_line(edge(shape.ink)), shape_line(ink));
            // The line box is laid so that the baseline is where the copy has it.
            let room = height * LINE_HEIGHT;
            let baseline = (room - front.ascent - front.descent) / 2. + front.ascent;
            let corner = to(*place) + point(px(0.), height * BASELINE - baseline);
            // The engine has no outline of a text: the same text all around it is one.
            let reach = height * EDGE / 2.;
            for turn in 0..16 {
                let (sin, cos) = (turn as f32 * std::f32::consts::PI / 8.).sin_cos();
                let _ = back.paint(corner + point(reach * cos, reach * sin), room, gpui_kit::TextAlign::Left, None, window, cx);
            }
            let _ = front.paint(corner, room, gpui_kit::TextAlign::Left, None, window, cx);
        }
    }
}

/// The marks as a drawing of the picture's size.
fn drawing(shapes: &[Shape], (width, height): Size, accent: Hsla) -> String {
    use std::fmt::Write as _;
    let hex = |color: Hsla| {
        let color = Rgba::from(color);
        let part = |part: f32| (part * 255.).round() as u8;
        format!("#{:02x}{:02x}{:02x}", part(color.r), part(color.g), part(color.b))
    };
    let mut out = format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}" viewBox="0 0 {width} {height}" fill="none" stroke-linecap="round" stroke-linejoin="round">"#);
    for shape in shapes {
        let ink = hex(color(shape.ink, accent));
        // Writing into a String cannot fail.
        let _ = match &shape.form {
            Form::Stroke { width, points } => {
                let path: String = stroke_steps(points)
                    .into_iter()
                    .map(|step| match step {
                        Step::Move(to) => format!("M{} {}", to.x, to.y),
                        Step::Line(to) => format!("L{} {}", to.x, to.y),
                        Step::Curve(control, to) => format!("Q{} {} {} {}", control.x, control.y, to.x, to.y),
                    })
                    .collect();
                write!(out, r#"<path d="{path}" stroke="{ink}" stroke-width="{width}"/>"#)
            }
            Form::Rectangle { width, from, to } => {
                write!(out, r#"<path d="M{} {}L{} {}L{} {}L{} {}Z" stroke="{ink}" stroke-width="{width}"/>"#, from.x, from.y, to.x, from.y, to.x, to.y, from.x, to.y)
            }
            Form::Arrow { width, from, to } => {
                let Some(head) = arrow_head(*from, *to, *width) else { continue };
                let shaft = write!(out, r#"<path d="M{} {}L{} {}" stroke="{ink}" stroke-width="{width}"/>"#, from.x, from.y, head.base.x, head.base.y);
                shaft.and_then(|()| write!(out, r#"<path d="M{} {}L{} {}L{} {}Z" fill="{ink}"/>"#, to.x, to.y, head.left.x, head.left.y, head.right.x, head.right.y))
            }
            Form::Text { size, at, text } => write!(
                out,
                r#"<text x="{}" y="{}" xml:space="preserve" font-family="'.SF NS', 'System Font', system-ui, sans-serif" font-weight="600" font-size="{size}" fill="{ink}" stroke="{}" stroke-width="{}" paint-order="stroke">{}</text>"#,
                at.x,
                at.y + size * BASELINE,
                hex(edge(shape.ink)),
                size * EDGE,
                quick_xml::escape::escape(text)
            ),
        };
    }
    out + "</svg>"
}

/// The picture with the marks in it, as a PNG of the same size.
fn mark(picture: &RenderImage, shapes: &[Shape], accent: Hsla, svg: SvgRenderer) -> Option<Vec<u8>> {
    let natural = picture.size(0);
    let marks = svg.parse_svg(drawing(shapes, (natural.width.0 as f32, natural.height.0 as f32), accent).as_bytes()).ok()?;
    let marks = svg.render_parsed(&marks, SvgSize::ExactSize(natural)).ok()?;
    let (under, over) = (picture.as_bytes(0)?, marks.as_bytes(0)?);
    let mut out = Vec::with_capacity(under.len());
    // Both are blue, green, red and the straight alpha.
    for (under, over) in under.as_chunks::<4>().0.iter().zip(over.as_chunks::<4>().0) {
        let (below, above) = (f32::from(under[3]) / 255., f32::from(over[3]) / 255.);
        let alpha = above + below * (1. - above);
        for part in [2, 1, 0] {
            let mixed = if alpha > 0. { (f32::from(over[part]) * above + f32::from(under[part]) * below * (1. - above)) / alpha } else { 0. };
            out.push(mixed.round() as u8);
        }
        out.push((alpha * 255.).round() as u8);
    }
    let whole = image::RgbaImage::from_raw(natural.width.0 as u32, natural.height.0 as u32, out)?;
    let mut png = std::io::Cursor::new(Vec::new());
    whole.write_to(&mut png, image::ImageFormat::Png).ok()?;
    Some(png.into_inner())
}

impl Render for Annotate {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Annotate>) -> impl IntoElement {
        let line = |id: &'static str, role: Role, line: SharedString| div().id(id).role(role).aria_label(line.clone()).child(line);
        let toolbar = self.toolbar(window, cx);
        let content = match self.picture.clone() {
            None => line("opening", Role::Status, tr("Opening the picture…", cx)).into_any_element(),
            Some(Err(error)) => line("failed", Role::Alert, error).into_any_element(),
            Some(Ok(picture)) => self.stage(&picture, window, cx),
        };
        body().id("annotate").flex().flex_col().gap(px(12.)).child(toolbar).children(self.error.clone().map(|error| line("error", Role::Alert, error))).child(content)
    }
}

/// Opens the drawing on the picture in `bytes`. `done` gets the name and the PNG of the marked copy; leaving without a mark
/// calls nothing.
pub fn annotate(name: String, bytes: Vec<u8>, done: impl Fn(String, Vec<u8>, &mut Window, &mut App) + 'static, window: &mut Window, cx: &mut App) {
    let svg = cx.svg_renderer();
    let file = name.clone();
    let decoding = cx.background_spawn(async move {
        // A drawing has no pixels of its own to draw on.
        if extension(&file) == "svg" { Err(String::new()) } else { super::image::decode(&file, bytes, svg) }
    });
    let view = cx.new(|cx| {
        cx.on_release(|view: &mut Annotate, cx| {
            if let Some(Ok(picture)) = view.picture.take() {
                cx.drop_image(picture, None);
            }
        })
        .detach();
        let opening = cx.spawn(async move |this, cx| {
            let decoded = decoding.await;
            let _ = this.update(cx, |view: &mut Annotate, cx| {
                view.picture = Some(decoded.map_err(|_| tr("This image cannot be opened for drawing.", cx)));
                cx.notify();
            });
        });
        let (this, own) = (cx.weak_entity(), window.window_handle());
        let heard = cx.intercept_keystrokes(move |event, window, cx| {
            if window.window_handle() == own && !keys::taken(cx) && this.update(cx, |view, cx| view.key(&event.keystroke, window, cx)).unwrap_or(false) {
                keys::take(cx);
            }
        });
        Annotate {
            name: name.clone(),
            picture: None,
            history: History::default(),
            tool: Tool::Draw,
            ink: INKS[1],
            draft: None,
            erasing: false,
            label: None,
            saving: false,
            error: None,
            frame: Bounds::default(),
            focus: cx.focus_handle(),
            dialog: None,
            done: Rc::new(done),
            _working: opening,
            _keys: heard,
        }
    });
    let (shown, asked, focus) = (view.clone(), view.clone(), view.read(cx).focus.clone());
    let title = tr_with("Draw on {name}", &[("name", &name)], cx);
    let label = title.clone();
    let dialog = Dialog::new(move |dialog, _, cx| {
        let description = tr("Mark the picture, then choose Done to attach the marked copy.", cx);
        div().child(Header::new(dialog).title(title.clone()).description(description)).child(shown.clone())
    })
    .name(label)
    .holds_focus(&focus)
    .on_ask(move |_, window, cx| {
        asked.update(cx, |view, cx| {
            if view.label.is_some() {
                view.end_label(false, window, cx);
                return false;
            }
            !view.saving
        })
    })
    .w(px(1152.))
    .max_w((window.viewport_size().width * 0.96).min(px(1152.)))
    .open(window, cx);
    view.update(cx, |view, _| view.dialog = Some(dialog));
}

#[cfg(test)]
mod tests {
    use gpui_kit::TestAppContext;

    use super::*;

    fn plain(width: u32, height: u32, rgb: [u8; 3]) -> Vec<u8> {
        let picture = image::RgbImage::from_pixel(width, height, image::Rgb(rgb));
        let mut png = std::io::Cursor::new(Vec::new());
        picture.write_to(&mut png, image::ImageFormat::Png).unwrap();
        png.into_inner()
    }

    #[gpui_kit::test]
    fn the_marks_are_painted_into_a_copy_of_the_same_size(cx: &mut TestAppContext) {
        let svg = cx.update(|cx| cx.svg_renderer());
        let picture = super::super::image::decode("a.png", plain(320, 200, [32, 96, 160]), svg.clone()).unwrap();
        let shapes = [
            Shape { ink: INKS[1], form: Form::Stroke { width: 4., points: vec![at(64., 100.), at(160., 100.), at(256., 100.)] } },
            Shape { ink: INKS[3], form: Form::Arrow { width: 4., from: at(64., 50.), to: at(256., 50.) } },
            Shape { ink: Ink::Accent, form: Form::Rectangle { width: 4., from: at(10., 150.), to: at(300., 190.) } },
            Shape { ink: INKS[4], form: Form::Text { size: 20., at: at(20., 10.), text: "<a & b>".into() } },
        ];
        let accent = gpui_kit::rgb(0x0a84ff).into();
        let png = mark(&picture, &shapes, accent, svg).unwrap();
        let copy = image::load_from_memory(&png).unwrap().to_rgba8();
        assert_eq!(copy.dimensions(), (320, 200));
        let color = |x, y| copy.get_pixel(x, y).0;
        assert_eq!(
            [color(160, 100), color(128, 50), color(160, 150), color(4, 4), color(160, 170)],
            [[239, 68, 68, 255], [34, 197, 94, 255], [10, 132, 255, 255], [32, 96, 160, 255], [32, 96, 160, 255]]
        );
        // The label is there.
        assert!((20..100).any(|x| (10..32).any(|y| color(x, y) == [255, 255, 255, 255])));
    }
}
