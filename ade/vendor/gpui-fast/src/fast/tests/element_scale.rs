//! Agent's addition: `fast/element_scale.rs`: what an element with a `scale` paints is scaled around its middle, its
//! layout and what is beside it are not, and the frame after it is scaled no more shows it whole again.

use std::sync::Arc;

use super::oracle::GlyphBoxTextSystem;
use crate::{
    AppContext as _, Bounds, Context, IntoElement, NoopTextSystem, ParentElement as _, Render, ScaledPixels, Styled as _, TestAppContext, Window, black, div, point, px, red, size,
};

struct Pressed(f32);

impl Render for Pressed {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let inside = div().absolute().left(px(20.)).top(px(20.)).size(px(10.)).rounded(px(4.)).border_2().border_color(black()).bg(red());
        let around = div().absolute().left(px(100.)).top(px(100.)).size(px(100.)).overflow_hidden().bg(black()).text_size(px(10.)).child("A");
        div().size_full().child(around.child(inside).scale(self.0)).child(div().absolute().size(px(10.)).bg(red()))
    }
}

fn at(x: f32, y: f32, side: f32) -> Bounds<ScaledPixels> {
    Bounds::new(point(ScaledPixels(x), ScaledPixels(y)), size(ScaledPixels(side), ScaledPixels(side)))
}

#[test]
fn a_scaled_element_is_painted_around_its_middle() {
    let mut cx = TestAppContext::with_text_system(Arc::new(GlyphBoxTextSystem(NoopTextSystem)));
    let window = cx.add_window(|_, _| Pressed(0.5));
    let drawn = |cx: &mut TestAppContext| {
        cx.update_window(window.into(), |_, window, cx| {
            window.draw(cx).clear(cx);
            let scene = &window.rendered_frame.scene;
            let quads: Vec<_> = scene.quads.iter().map(|quad| (quad.bounds, quad.corner_radii.top_left.0, quad.border_widths.left.0, quad.content_mask.bounds)).collect();
            (quads, scene.monochrome_sprites[0].transformation.rotation_scale[0][0])
        })
        .unwrap()
    };
    // A device pixel is half a point here.
    let (quads, letters) = drawn(&mut cx);
    // A rounded quad with an opaque middle is drawn as that middle, without corners, and pieces around it.
    let find = |quads: &[(Bounds<ScaledPixels>, f32, f32, Bounds<ScaledPixels>)], bounds| *quads.iter().filter(|quad| quad.0 == bounds).max_by(|a, b| a.1.total_cmp(&b.1)).unwrap_or_else(|| panic!("no {bounds:?} in {quads:#?}"));
    find(&quads, at(250., 250., 100.));
    find(&quads, at(0., 0., 20.));
    let inside = find(&quads, at(270., 270., 10.));
    assert_eq!((inside.1, inside.2), (4., 2.));
    assert!(at(270., 270., 10.).contains(&inside.3.origin), "{:?}", inside.3);
    assert_eq!(letters, 0.5);

    window.update(&mut cx, |pressed, _, cx| { pressed.0 = 1.; cx.notify() }).unwrap();
    let (quads, letters) = drawn(&mut cx);
    find(&quads, at(200., 200., 200.));
    assert_eq!(find(&quads, at(240., 240., 20.)).1, 8.);
    assert_eq!(letters, 1.);
}

struct Moved;

impl Render for Moved {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let pill = div().absolute().left(px(-300.)).top(px(5.)).w(px(60.)).h(px(28.)).rounded(px(14.)).bg(red()).translate(px(320.), px(0.));
        div().size_full().child(div().absolute().left(px(10.)).top(px(10.)).w(px(60.)).h(px(100.)).overflow_hidden().child(pill))
    }
}

#[test]
fn what_a_move_brings_into_sight_keeps_its_corners_and_is_cut_at_the_edge() {
    let mut cx = TestAppContext::with_text_system(Arc::new(GlyphBoxTextSystem(NoopTextSystem)));
    let window = cx.add_window(|_, _| Moved);
    let quads = cx
        .update_window(window.into(), |_, window, cx| {
            window.draw(cx).clear(cx);
            window.rendered_frame.scene.quads.iter().map(|quad| (quad.corner_radii.top_left.0, quad.content_mask.bounds)).collect::<Vec<_>>()
        })
        .unwrap();
    // It stands from 30 to 90 and is seen up to 70, in device pixels from 60 to 140.
    let inner: Vec<_> = quads.iter().filter(|quad| quad.0 == 0.).collect();
    assert_eq!(inner.len(), 1, "{quads:?}");
    assert!(inner[0].1.left().0 > 70. && inner[0].1.right().0 == 140., "{quads:?}");
    assert!(quads.iter().all(|quad| quad.1.left().0 >= 60. && quad.1.right().0 <= 140.), "{quads:?}");
}
