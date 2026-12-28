//! Agent's addition: an interface drawn larger or smaller than the platform's logical pixels, as a browser zooms a page.
//! Everything inside the window (layout, hit tests, events, text) knows only its own pixels; what goes to the platform
//! or comes from it is turned over here.

use crate::{App, Bounds, FileDropEvent, Pixels, PlatformInput, Point, ScrollDelta, Window};

impl Window {
    /// How many of the platform's logical pixels one pixel of this window's interface is.
    pub fn interface_scale(&self) -> f32 {
        self.interface_scale
    }

    /// Draws the interface so many times larger than its pixels say. The window keeps its size on the screen, so less
    /// of the interface fits in it.
    pub fn set_interface_scale(&mut self, scale: f32, cx: &mut App) {
        if self.interface_scale != scale && scale.is_finite() && scale > 0. {
            self.interface_scale = scale;
            cx.text_system().set_text_scale(scale);
            self.bounds_changed(cx);
        }
    }

    /// A place in the platform's pixels, in the interface's.
    pub(crate) fn own_point(&self, at: Point<Pixels>) -> Point<Pixels> {
        at.map(|side| side / self.interface_scale)
    }

    /// A place in the interface's pixels, in the platform's.
    pub(crate) fn platform_bounds(&self, bounds: Bounds<Pixels>) -> Bounds<Pixels> {
        bounds.map(|side| side * self.interface_scale)
    }

    /// `event` as the interface hears it.
    pub(crate) fn input_from_platform(&self, mut event: PlatformInput) -> PlatformInput {
        if self.interface_scale == 1. {
            return event;
        }
        let turn = |at: &mut Point<Pixels>| *at = self.own_point(*at);
        match &mut event {
            PlatformInput::KeyDown(_) | PlatformInput::KeyUp(_) | PlatformInput::ModifiersChanged(_) => {}
            PlatformInput::MouseDown(event) => turn(&mut event.position),
            PlatformInput::MouseUp(event) => turn(&mut event.position),
            PlatformInput::MousePressure(event) => turn(&mut event.position),
            PlatformInput::MouseMove(event) => turn(&mut event.position),
            PlatformInput::MouseExited(event) => turn(&mut event.position),
            PlatformInput::Scroll(event) => {
                turn(&mut event.position);
                if let ScrollDelta::Pixels(delta) = &mut event.delta {
                    turn(delta);
                }
            }
            PlatformInput::Pinch(event) => turn(&mut event.position),
            PlatformInput::LongPress(event) => {
                turn(&mut event.start_position);
                turn(&mut event.position);
            }
            PlatformInput::TouchDrag(event) => {
                turn(&mut event.start_position);
                turn(&mut event.position);
            }
            PlatformInput::BackGesture(event) => turn(&mut event.start_position),
            PlatformInput::FileDrop(event) => match event {
                FileDropEvent::Entered { position, .. } | FileDropEvent::Pending { position } | FileDropEvent::Submit { position } => turn(position),
                _ => {}
            },
            PlatformInput::Touch(event) => {
                turn(&mut event.position);
                event.predicted_position.iter_mut().for_each(turn);
            }
        }
        event
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        Context, InteractiveElement as _, IntoElement, Modifiers, MouseButton, ParentElement as _,
        Render, Styled as _, TestAppContext, VisualTestContext, Window, div, point, px,
    };

    struct Corner(usize);

    impl Render for Corner {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let press = cx.listener(|this: &mut Self, _: &crate::MouseDownEvent, _, _| this.0 += 1);
            div().size_full().child(
                div()
                    .absolute()
                    .top(px(100.))
                    .left(px(100.))
                    .size(px(10.))
                    .on_mouse_down(MouseButton::Left, press),
            )
        }
    }

    #[crate::test]
    fn an_interface_twice_as_large_has_half_the_room_and_hears_where_it_is_pressed(
        cx: &mut TestAppContext,
    ) {
        let (corner, cx) = cx.add_window_view(|_, _| Corner(0));
        let pressed = |at: f32, cx: &mut VisualTestContext| {
            cx.run_until_parked();
            cx.simulate_mouse_down(point(px(at), px(at)), MouseButton::Left, Modifiers::default());
            corner.update(cx, |corner, _| std::mem::take(&mut corner.0))
        };
        assert_eq!((pressed(105., cx), pressed(210., cx)), (1, 0));
        let (room, dense) = cx.update(|window, _| (window.viewport_size(), window.scale_factor()));
        cx.update(|window, cx| window.set_interface_scale(2., cx));
        let now = cx.update(|window, _| (window.viewport_size(), window.scale_factor()));
        assert_eq!(now, (room.map(|side| side / 2.), dense * 2.));
        assert_eq!((pressed(105., cx), pressed(210., cx)), (0, 1));
    }
}
