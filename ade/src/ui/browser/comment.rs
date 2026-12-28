//! A comment on the element the user picked or on a part of the page, over a picture of it (`browser-comment.tsx`).

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::component::input::{InputEvent, TextareaState};
use gpui_kit::prelude::*;
use gpui_kit::{
    App, Bounds, Context, CursorStyle, Entity, Focusable as _, Image, ImageFormat, MouseButton, MouseMoveEvent, MouseUpEvent, Pixels, Role, SharedString, Window, black, canvas, div, img, px,
    relative, white,
};

use super::api::Shot;
use super::capture::{self, Area, Attachment, Picked};
use crate::i18n::tr;
use crate::look::{fade, look, radius, text};
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::dialog::{self, Dialog, Handle, Header};
use crate::ui::kit::overlay::Initial;
use crate::ui::kit::textarea::Textarea;

const LONGEST: usize = 4000;

type Attach = Rc<dyn Fn(Vec<Attachment>, &mut Window, &mut App)>;

struct Comment {
    shot: Shot,
    pick: Option<Picked>,
    image: Arc<Image>,
    text: Entity<TextareaState>,
    area: Option<Area>,
    /// Where the pointer began, in the picture's pixels.
    drag: Option<(f64, f64)>,
    /// Where the picture lies in the window.
    place: Rc<Cell<Bounds<Pixels>>>,
    error: SharedString,
    saving: Rc<Cell<bool>>,
    attach: Attach,
}

/// Asks for a comment on `pick`, or on an area the user drags over the picture for none.
pub fn open(shot: Shot, pick: Option<Picked>, attach: impl Fn(Vec<Attachment>, &mut Window, &mut App) + 'static, window: &mut Window, cx: &mut App) -> Handle {
    let name = tr(if pick.is_some() { "Comment on element" } else { "Comment on area" }, cx);
    let saving: Rc<Cell<bool>> = Rc::default();
    let comment = {
        let (saving, attach) = (saving.clone(), Rc::new(attach));
        let placeholder = tr("Describe the change…", cx);
        cx.new(|cx| {
            let text = cx.new(|cx| TextareaState::new(window, cx).placeholder(placeholder));
            cx.subscribe_in(&text, window, |_: &mut Comment, text, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::Change) {
                    let value = text.read(cx).value();
                    if value.chars().count() > LONGEST {
                        let kept: String = value.chars().take(LONGEST).collect();
                        text.update(cx, |text, cx| text.set_value(kept, window, cx));
                    }
                    cx.notify();
                }
            })
            .detach();
            let image = Arc::new(Image::from_bytes(ImageFormat::Png, shot.data.to_vec()));
            Comment { shot, pick, image, text, area: None, drag: None, place: Rc::default(), error: SharedString::default(), saving, attach }
        })
    };
    let focus = comment.read(cx).text.focus_handle(cx);
    Dialog::of(&comment, |comment, handle, window, cx| comment.content(handle, window, cx))
        .name(name)
        .initial_focus(Initial::This(focus))
        .on_ask(move |_, _, _| !saving.get())
        .w_auto()
        .max_w(px((f32::from(window.viewport_size().width) * 0.94).min(960.)))
        .open(window, cx)
}

impl Comment {
    /// The place of the window's point in the picture's pixels.
    fn point(&self, at: gpui_kit::Point<Pixels>) -> (f64, f64) {
        let place = self.place.get();
        let share = |at: Pixels, from: Pixels, length: Pixels, most: u32| f64::from(f32::from(at - from) / f32::from(length).max(1.)) * f64::from(most);
        (share(at.x, place.origin.x, place.size.width, self.shot.width), share(at.y, place.origin.y, place.size.height, self.shot.height))
    }

    fn drag_to(&mut self, at: gpui_kit::Point<Pixels>, cx: &mut Context<Comment>) {
        if let Some(start) = self.drag {
            self.area = capture::area(start, self.point(at), (self.shot.width, self.shot.height));
            cx.notify();
        }
    }

    fn save(&mut self, handle: &Handle, window: &mut Window, cx: &mut Context<Comment>) {
        if self.saving.get() || self.pick.is_none() && self.area.is_none() {
            return;
        }
        self.saving.set(true);
        self.error = SharedString::default();
        cx.notify();
        let note = capture::comment(&self.shot, self.pick.as_ref(), &self.text.read(cx).value(), self.area);
        let (shot, area, handle) = (self.shot.clone(), self.area, handle.clone());
        let picture = cx.background_spawn(async move {
            match area {
                Some(area) => capture::crop(&shot.data, area).map(|png| Attachment::png(format!("{}-area.png", shot.name.trim_end_matches(".png")), png.into())),
                None => Ok(Attachment::png(shot.name, shot.data)),
            }
        });
        cx.spawn_in(window, async move |this, cx| {
            let picture = picture.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.saving.set(false);
                match picture {
                    Ok(picture) => {
                        let attach = this.attach.clone();
                        window.defer(cx, move |window, cx| {
                            handle.close(window, cx);
                            attach(vec![note, picture], window, cx);
                        });
                    }
                    Err(error) => this.error = tr(&error, cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn picture(&self, window: &Window, cx: &mut Context<Comment>) -> impl IntoElement + use<> {
        let view = window.viewport_size();
        let (width, height) = (self.shot.width as f32, self.shot.height as f32);
        let room = (f32::from(view.width) * 0.94).min(960.) - 34.;
        let scale = (room / width).min(f32::from(view.height) * 0.5 / height).min(1.);
        let (place, comment) = (self.place.clone(), cx.entity());
        let picks = self.pick.is_some();
        let measure = canvas(
            move |bounds, _, _| place.set(bounds),
            move |_, (), window, _| {
                let (moved, released) = (comment.clone(), comment);
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                    if phase.capture() {
                        moved.update(cx, |comment, cx| comment.drag_to(event.position, cx));
                    }
                });
                window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                    if phase.capture() && released.read(cx).drag.is_some() {
                        released.update(cx, |comment, cx| {
                            comment.drag_to(event.position, cx);
                            comment.drag = None;
                            comment.text.focus_handle(cx).focus(window, cx);
                        });
                    }
                });
            },
        );
        let marks = self.area.map(|area| {
            let (left, top) = (area.x as f32 / width, area.y as f32 / height);
            let (wide, high) = (area.width as f32 / width, area.height as f32 / height);
            let shade = || div().absolute().bg(fade(black(), 0.45));
            [
                shade().left_0().top_0().w_full().h(relative(top)),
                shade().left_0().top(relative(top + high)).w_full().bottom_0(),
                shade().left_0().top(relative(top)).w(relative(left)).h(relative(high)),
                shade().left(relative(left + wide)).top(relative(top)).right_0().h(relative(high)),
                div().absolute().left(relative(left)).top(relative(top)).w(relative(wide)).h(relative(high)).border_1().border_color(black()),
                div().absolute().left(relative(left)).top(relative(top)).w(relative(wide)).h(relative(high)).border_2().border_color(white()),
            ]
        });
        div()
            .id("picture")
            .role(Role::Image)
            .aria_label(tr("Page preview", cx))
            .relative()
            .mx_auto()
            .flex_none()
            .w(px(width * scale))
            .h(px(height * scale))
            .rounded(radius::MD)
            .overflow_hidden()
            .cursor(if picks { CursorStyle::Arrow } else { CursorStyle::Crosshair })
            .child(img(self.image.clone()).size_full())
            .child(measure.absolute().inset_0())
            .children(marks.into_iter().flatten())
            .when(!picks, |picture| {
                picture.on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|comment, event: &gpui_kit::MouseDownEvent, window, cx| {
                        window.prevent_default();
                        if !comment.saving.get() {
                            (comment.drag, comment.area) = (Some(comment.point(event.position)), None);
                            cx.notify();
                        }
                    }),
                )
            })
    }

    fn content(&mut self, handle: &Handle, window: &mut Window, cx: &mut Context<Comment>) -> gpui_kit::Div {
        let look = look(cx);
        let (secondary, border, background) = (look.text_secondary, look.border_subtle, look.background);
        let mono = look.mono.family.clone();
        let picked = self.pick.is_some();
        let saving = self.saving.get();
        let empty = self.text.read(cx).value().trim().is_empty();
        let (cancelled, saved) = (handle.clone(), handle.clone());
        let selector = self.pick.as_ref().map(|pick| text(div(), 400, 12., 16.).truncate().font_family(mono).child(pick.element.selector.clone()));
        let size = self.area.map(|area| format!("{} × {} px", area.width, area.height)).unwrap_or_default();
        let field = Textarea::new(&self.text, tr("Comment", cx)).plain(px(8.)).min_w(px(256.)).h(px(58.)).rounded(radius::MD).border_color(border).bg(background);
        let buttons = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .children(crate::ui::diff::voice::comment(&self.text, window, cx))
            .child(text(div(), 400, 12., 16.).id("size").role(Role::Status).flex_1().text_color(secondary).child(size))
            .child(Button::new("cancel").variant(Variant::Ghost).size_of(Size::Sm).label(tr("Cancel", cx)).disabled(saving).on_click(move |_, window, cx| cancelled.close(window, cx)))
            .child(
                Button::new("attach")
                    .size_of(Size::Sm)
                    .label(tr("Attach to draft", cx))
                    .disabled(saving || !picked && self.area.is_none() || empty)
                    .on_click(cx.listener(move |comment, _, window, cx| comment.save(&saved, window, cx))),
            );
        let picture = self.picture(window, cx);
        let header = Header::new(handle)
            .title(tr(if picked { "Comment on element" } else { "Comment on area" }, cx))
            .description(tr(if picked { "Attach the element details and this screenshot to your draft." } else { "Drag on the image to select the part to attach." }, cx));
        div().child(header).child(
            dialog::body()
                .flex()
                .flex_col()
                .gap(px(12.))
                .children(selector)
                .child(picture)
                .child(field)
                .when(!self.error.is_empty(), |body| body.child(div().id("error").role(Role::Alert).child(self.error.clone())))
                .child(buttons),
        )
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::base::Root;
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{Empty, Modifiers, TestAppContext, VisualTestContext, point, size};

    use super::*;
    use crate::look::{self, Choice};

    #[gpui_kit::test]
    fn a_drag_over_the_picture_selects_the_part(cx: &mut TestAppContext) {
        crate::host::tests::host(cx, |_| {});
        cx.update(|cx| {
            gpui_kit::init(cx);
            crate::ui::kit::install(cx);
        });
        let window = cx.open_window(size(px(900.), px(700.)), |window, cx| {
            look::install(Choice { reduced_motion: true, ..Choice::default() }, window, cx);
            let view = cx.new(|_| Empty);
            Root::new(view, window, cx)
        });
        let mut png = std::io::Cursor::new(Vec::new());
        image::RgbImage::from_pixel(400, 200, image::Rgb([32, 96, 160])).write_to(&mut png, image::ImageFormat::Png).unwrap();
        let shot = Shot { name: "page.png".into(), data: png.into_inner().into(), width: 400, height: 200, url: "http://localhost/".into() };
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.update(|window, cx| {
            window.inspect(true);
            open(shot, None, |_, _, _| {}, window, cx);
        });
        cx.run_until_parked();
        let picture = |cx: &mut VisualTestContext| {
            cx.update(|window, cx| {
                window.render_frame(cx);
                window.inspected().iter().find(|node| node.id.as_deref() == Some("picture")).expect("the picture").bounds
            })
        };
        let size_of = |cx: &mut VisualTestContext| {
            cx.update(|window, cx| {
                window.render_frame(cx);
                window.inspected().iter().filter_map(|node| node.text.clone()).find(|text| text.ends_with(" px"))
            })
        };
        let place = picture(&mut cx);
        let at = |x: f32, y: f32| point(place.origin.x + place.size.width * x, place.origin.y + place.size.height * y);
        cx.simulate_mouse_move(at(0.75, 0.75), None, Modifiers::none());
        cx.simulate_mouse_down(at(0.75, 0.75), MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_move(at(0.25, 0.25), Some(MouseButton::Left), Modifiers::none());
        assert_eq!(size_of(&mut cx).as_deref(), Some("200 × 100 px"));
        cx.simulate_mouse_up(at(0.25, 0.25), MouseButton::Left, Modifiers::none());
        assert_eq!(size_of(&mut cx).as_deref(), Some("200 × 100 px"));
    }
}
