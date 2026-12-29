//! The picture behind an empty session, chosen in Settings → Appearance (`backdrop.tsx`). It is worked out away from
//! the window's thread for the size of the window, one picture at a time, and painted in the theme's own text color.
//! A panel that slides in or out moves its pane over the picture, and never has it drawn anew.

use std::cell::RefCell;
use std::ops::Range;
use std::sync::Arc;

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Bounds, Context, Corners, Entity, Pixels, RenderImage, Task, Window, canvas, div, point, px, relative, size};
use image::{Frame, RgbaImage};

use super::scenes::{self, Scene};
use crate::look::{color, look};

/// The side of a cell, before it is rounded to whole pixels of the display.
const CELL: f32 = 1.5;
/// How many pictures are kept: every preview of the settings, and a few sessions.
const KEPT: usize = 24;
/// What the web gives a page without a conversation's width: 28 rem.
pub const HOME: Pixels = px(448.);

/// A picture in cells.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Request {
    scene: Scene,
    columns: usize,
    rows: usize,
}

type Cells = Arc<Vec<u8>>;

thread_local! {
    static CELLS: RefCell<Vec<(Request, Cells)>> = const { RefCell::new(Vec::new()) };
}

fn kept(request: Request) -> Option<Cells> {
    CELLS.with_borrow(|kept| kept.iter().find(|(known, _)| *known == request).map(|(_, cells)| cells.clone()))
}

fn keep(request: Request, cells: Cells) {
    CELLS.with_borrow_mut(|kept| {
        kept.push((request, cells));
        if kept.len() > KEPT {
            kept.remove(0);
        }
    });
}

/// Where the text and the composer are, the picture is dimmed so far that muted text still has 4.5 to 1 on a solid
/// part of it in the dark theme.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Dimmed {
    /// The width of the text in the middle, and of the room at the end that it leaves for the thread's details.
    content: f32,
    inset: f32,
}

impl Dimmed {
    /// How much of the picture is left at `x` of a pane `width` wide.
    fn at(self, x: f32, width: f32) -> f32 {
        const LEFT: f32 = 0.22;
        // In the room beside the text the picture starts over, from an edge like the one it ends with.
        let chat = (width - self.inset).max(1.);
        let x = x % chat;
        let from = (chat - self.content) / 2.;
        // It comes up in the margin beside the text, and only part of the way in one too narrow for that.
        let rise = from.clamp(80., 160.);
        let out = (from - x).max(x - (chat - from)).max(0.);
        LEFT + (1. - LEFT) * (out / rise).min(1.)
    }
}

/// Everything a painted picture comes from.
#[derive(Clone, Debug, PartialEq)]
struct Key {
    request: Request,
    /// A cell's side in pixels of the display.
    side: u32,
    ink: [u8; 3],
    opacity: f32,
}

/// The cells as an image, `side` pixels to a cell: the renderer draws an enlarged image softly, and these are dots.
fn bake(cells: &[u8], key: &Key) -> RenderImage {
    let Key { request: Request { columns, rows, .. }, side, ink: [r, g, b], opacity } = *key;
    let side = side as usize;
    let mut pixels = Vec::with_capacity(columns * rows * side * side * 4);
    for row in cells.chunks(columns) {
        let from = pixels.len();
        for cell in row {
            let alpha = (f32::from(*cell) * opacity).round() as u8;
            // The renderer takes blue first.
            for _ in 0..side {
                pixels.extend_from_slice(&[b, g, r, alpha]);
            }
        }
        let line = pixels.len() - from;
        for _ in 1..side {
            pixels.extend_from_within(pixels.len() - line..);
        }
    }
    let image = RgbaImage::from_raw((columns * side) as u32, (rows * side) as u32, pixels).unwrap_or_default();
    RenderImage::new(vec![Frame::new(image)])
}

#[derive(Default)]
struct Picture {
    shown: Option<(Key, Arc<RenderImage>)>,
    /// One picture at a time: while a window is dragged larger, the sizes it passed through are not drawn.
    drawing: Option<Task<()>>,
}

impl Picture {
    /// Sees to it that `key` is shown, now or once it is drawn.
    fn want(&mut self, key: Key, cx: &mut Context<Self>) {
        if self.drawing.is_some() || self.shown.as_ref().is_some_and(|(shown, _)| *shown == key) {
            return;
        }
        let request = key.request;
        let ready = kept(request);
        self.drawing = Some(cx.spawn(async move |this, cx| {
            let (key, cells, image) = cx
                .background_spawn(async move {
                    let cells = ready.unwrap_or_else(|| Arc::new(scenes::draw(request.scene, request.columns, request.rows)));
                    let image = Arc::new(bake(&cells, &key));
                    (key, cells, image)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if kept(request).is_none() {
                    keep(request, cells);
                }
                this.drawing = None;
                if let Some((_, old)) = this.shown.replace((key, image)) {
                    cx.drop_image(old, None);
                }
                // The element may have another size by now, and even its picture.
                cx.notify();
            });
        }));
    }
}

/// The columns of a picture whose first one starts at `left` of a pane `width` wide, in runs that show as much of it.
fn strips(dimmed: Dimmed, columns: usize, side: f32, left: f32, width: f32) -> Vec<(Range<usize>, f32)> {
    let mut strips: Vec<(Range<usize>, f32)> = Vec::new();
    for column in 0..columns {
        let x = left + (column as f32 + 0.5) * side;
        if x + side < 0. || x - side > width {
            continue;
        }
        let part = dimmed.at(x.max(0.), width);
        match strips.last_mut() {
            Some((run, shown)) if *shown == part => run.end = column + 1,
            _ => strips.push((column..column + 1, part)),
        }
    }
    strips
}

/// `dimmed` makes it as large as the window instead of its element, and keeps it to the element's right edge, where
/// what a scene is about stands.
fn picture(scene: Scene, cell: f32, corner: Pixels, dimmed: Option<Dimmed>, window: &mut Window, cx: &mut App) -> AnyElement {
    let state: Entity<Picture> = window.use_keyed_state("backdrop", cx, |_, cx| {
        cx.on_release(|picture: &mut Picture, cx| {
            if let Some((_, image)) = picture.shown.take() {
                cx.drop_image(image, None);
            }
        })
        .detach();
        Picture::default()
    });
    let look = look(cx);
    let [r, g, b, _] = color::of(look.foreground);
    let ink = [r, g, b].map(|channel| (channel * 255.).round() as u8);
    // Dark dots on a light page weigh more than light ones on a dark page.
    let opacity = if look.dark { 1. } else { 0.5 };
    let whole = dimmed.map(|_| window.viewport_size());
    // How far the picture reaches, for the end to end tests: a little over the edge, by a part of a cell.
    let reach = state.read(cx).shown.as_ref().map(|(key, _)| {
        let side = key.side as f32 / window.scale_factor();
        let reach = div().data("tag", "canvas").absolute().w(px(key.request.columns as f32 * side)).h(px(key.request.rows as f32 * side));
        match whole {
            Some(whole) => reach.top(relative(0.5)).mt(-whole.height / 2.).left(relative(1.)).ml(-whole.width),
            None => reach.top_0().left_0(),
        }
    });
    let drawn = canvas(
        move |bounds: Bounds<Pixels>, window, cx| {
            let scale = window.scale_factor();
            // Whole pixels of the display, so every cell is as large as the next.
            let side = (cell * scale).round().max(1.);
            let cells = |length: Pixels| (f32::from(length) * scale / side).ceil() as usize;
            let covered = whole.unwrap_or(bounds.size);
            let request = Request { scene, columns: cells(covered.width), rows: cells(covered.height) };
            if request.columns > 0 && request.rows > 0 {
                let key = Key { request, side: side as u32, ink, opacity };
                state.update(cx, |picture, cx| picture.want(key, cx));
            }
            let shown = state.read(cx).shown.as_ref().filter(|(key, _)| key.request.scene == scene);
            shown.map(|(key, image)| {
                let side = key.side as f32 / scale;
                (image.clone(), key.request, side)
            })
        },
        move |bounds: Bounds<Pixels>, shown: Option<(Arc<RenderImage>, Request, f32)>, window, _| {
            let Some((image, Request { columns, rows, .. }, side)) = shown else { return };
            let size = size(px(columns as f32 * side), px(rows as f32 * side));
            let (Some(dimmed), Some(whole)) = (dimmed, whole) else {
                window.with_content_mask(Some(gpui_kit::ContentMask { bounds }), |window| {
                    let _ = window.paint_image(bounds, Bounds { origin: bounds.origin, size }, Corners::all(corner), image, 0, false);
                });
                return;
            };
            let scale = window.scale_factor();
            let on_pixel = |at: Pixels| px((f32::from(at) * scale).round() / scale);
            let origin = point(on_pixel(bounds.right() - whole.width), on_pixel(bounds.center().y - whole.height / 2.));
            let picture = Bounds { origin, size };
            for (columns, part) in strips(dimmed, columns, side, f32::from(origin.x - bounds.left()), bounds.size.width.into()) {
                let strip = Bounds { origin: point(origin.x + px(columns.start as f32 * side), bounds.top()), size: gpui_kit::size(px(columns.len() as f32 * side), bounds.size.height) };
                window.with_content_mask(Some(gpui_kit::ContentMask { bounds: strip }), |window| {
                    window.with_element_opacity(Some(part), |window| {
                        let _ = window.paint_image(picture, picture, Corners::default(), image.clone(), 0, false);
                    });
                });
            }
        },
    )
    .size_full();
    div().relative().size_full().child(drawn).children(reach).into_any_element()
}

/// The picture of a card of the settings, as large as the element it is put in.
pub fn preview(scene: Scene, corner: Pixels, window: &mut Window, cx: &mut App) -> AnyElement {
    picture(scene, 0.5, corner, None, window, cx)
}

/// The background an empty session has by the settings, to be the first child of the element it lies in. `content` is
/// the width of the text in its middle, `inset` the room at its end that the text leaves for the thread's details.
pub fn behind(content: Pixels, inset: Pixels, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    let shown = super::appearance(cx);
    let scene = shown.shown.backdrop.filter(|_| !shown.effective.high_contrast)?;
    let dimmed = Dimmed { content: content.into(), inset: inset.into() };
    Some(
        div()
            .id("backdrop")
            .data("class", "chat-backdrop")
            .data("backdrop", scene.id())
            .absolute()
            .inset_0()
            .overflow_hidden()
            .child(picture(scene, CELL, px(0.), Some(dimmed), window, cx))
            .into_any_element(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_picture_is_dimmed_behind_the_text() {
        let dimmed = Dimmed { content: 448., inset: 0. };
        let at = |x| (dimmed.at(x, 1200.) * 100.).round();
        // The margin is 376 wide: whole at its edge, and up to 160 of it on the way down.
        assert_eq!([at(0.), at(216.), at(296.), at(376.), at(600.), at(824.), at(984.)], [100., 100., 61., 22., 22., 22., 100.]);
        let narrow = Dimmed { content: 448., inset: 0. };
        assert_eq!((narrow.at(0., 488.) * 100.).round(), 42.);
        // Beside the thread's details it starts over.
        assert_eq!(Dimmed { inset: 300., ..dimmed }.at(1210., 1500.), Dimmed { inset: 300., ..dimmed }.at(10., 1500.));
    }

    #[test]
    fn a_pane_shows_its_part_of_the_picture_in_strips() {
        let dimmed = Dimmed { content: 448., inset: 0. };
        // A window 1200 wide with 300 of it under a sidebar: the first 200 columns are not painted.
        let strips = strips(dimmed, 800, 1.5, -300., 900.);
        assert_eq!((strips[0].0.start, strips.last().unwrap().0.end), (199, 800));
        assert!(strips.windows(2).all(|pair| pair[0].0.end == pair[1].0.start && pair[0].1 != pair[1].1));
        // The text's part is one strip, and so is each margin up to where the picture fades.
        assert_eq!(strips.iter().filter(|(columns, _)| columns.len() > 40).map(|(_, part)| (part * 100.).round()).collect::<Vec<_>>(), [100., 22., 100.]);
    }

    #[test]
    fn a_cell_is_whole_pixels_of_the_display() {
        let request = Request { scene: Scene::Moon, columns: 2, rows: 1 };
        let key = Key { request, side: 2, ink: [1, 2, 3], opacity: 0.5 };
        let image = bake(&[200, 0], &key);
        assert_eq!(image.as_bytes(0).unwrap(), [[3, 2, 1, 100], [3, 2, 1, 100], [3, 2, 1, 0], [3, 2, 1, 0]].concat().repeat(2));
    }
}
