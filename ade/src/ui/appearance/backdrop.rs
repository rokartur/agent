//! The picture behind an empty session, chosen in Settings → Appearance (`backdrop.tsx`). It is worked out away from
//! the window's thread for the size of its pane, one picture at a time, and painted in the theme's own text color.

use std::cell::RefCell;
use std::sync::Arc;

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Bounds, Context, Corners, Entity, Pixels, RenderImage, Size, Task, Window, canvas, div, px, size};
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
    dimmed: Option<Dimmed>,
    width: f32,
}

/// The cells as an image, `side` pixels to a cell: the renderer draws an enlarged image softly, and these are dots.
fn bake(cells: &[u8], key: &Key, scale: f32) -> RenderImage {
    let Key { request: Request { columns, rows, .. }, side, ink: [r, g, b], .. } = *key;
    let side = side as usize;
    let part: Vec<f32> = (0..columns)
        .map(|column| {
            let x = (column as f32 + 0.5) * side as f32 / scale;
            key.opacity * key.dimmed.map_or(1., |dimmed| dimmed.at(x, key.width))
        })
        .collect();
    let mut pixels = Vec::with_capacity(columns * rows * side * side * 4);
    for row in cells.chunks(columns) {
        let from = pixels.len();
        for (cell, part) in row.iter().zip(&part) {
            let alpha = (f32::from(*cell) * part).round() as u8;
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
    fn want(&mut self, key: Key, scale: f32, cx: &mut Context<Self>) {
        if self.drawing.is_some() || self.shown.as_ref().is_some_and(|(shown, _)| *shown == key) {
            return;
        }
        let request = key.request;
        let ready = kept(request);
        self.drawing = Some(cx.spawn(async move |this, cx| {
            let (key, cells, image) = cx
                .background_spawn(async move {
                    let cells = ready.unwrap_or_else(|| Arc::new(scenes::draw(request.scene, request.columns, request.rows)));
                    let image = Arc::new(bake(&cells, &key, scale));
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
    // How far the picture reaches, for the end to end tests: a little over the edge, by a part of a cell.
    let reach = state.read(cx).shown.as_ref().map(|(key, _)| {
        let side = key.side as f32 / window.scale_factor();
        div().data("tag", "canvas").absolute().top_0().left_0().w(px(key.request.columns as f32 * side)).h(px(key.request.rows as f32 * side))
    });
    let drawn = canvas(
        move |bounds: Bounds<Pixels>, window, cx| {
            let scale = window.scale_factor();
            // Whole pixels of the display, so every cell is as large as the next.
            let side = (cell * scale).round().max(1.);
            let cells = |length: Pixels| (f32::from(length) * scale / side).ceil() as usize;
            let request = Request { scene, columns: cells(bounds.size.width), rows: cells(bounds.size.height) };
            if request.columns > 0 && request.rows > 0 {
                let key = Key { request, side: side as u32, ink, opacity, dimmed, width: f32::from(bounds.size.width) };
                state.update(cx, |picture, cx| picture.want(key, scale, cx));
            }
            let shown = state.read(cx).shown.as_ref().filter(|(key, _)| key.request.scene == scene);
            shown.map(|(key, image)| {
                let side = key.side as f32 / scale;
                (image.clone(), size(px(key.request.columns as f32 * side), px(key.request.rows as f32 * side)))
            })
        },
        move |bounds: Bounds<Pixels>, shown: Option<(Arc<RenderImage>, Size<Pixels>)>, window, _| {
            if let Some((image, size)) = shown {
                window.with_content_mask(Some(gpui_kit::ContentMask { bounds }), |window| {
                    let _ = window.paint_image(bounds, Bounds { origin: bounds.origin, size }, Corners::all(corner), image, 0, false);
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
    fn a_cell_is_whole_pixels_of_the_display() {
        let request = Request { scene: Scene::Moon, columns: 2, rows: 1 };
        let key = Key { request, side: 2, ink: [1, 2, 3], opacity: 0.5, dimmed: None, width: 2. };
        let image = bake(&[200, 0], &key, 2.);
        assert_eq!(image.as_bytes(0).unwrap(), [[3, 2, 1, 100], [3, 2, 1, 100], [3, 2, 1, 0], [3, 2, 1, 0]].concat().repeat(2));
    }
}
