//! What stands in for a view whose area is not ported yet. It goes with the last of them.

use gpui_kit::prelude::*;
use gpui_kit::{App, Div, div};

pub fn note(name: &str, cx: &App) -> Div {
    div().size_full().flex().items_center().justify_center().text_color(crate::look::look(cx).text_muted).child(format!("{name} is not ported yet"))
}

/// A view that says it is not ported, with the constructor its area promises.
macro_rules! unbuilt {
    ($(#[$doc:meta])* $name:ident ( $($arg:ident : $kind:ty),* )) => {
        $(#[$doc])*
        pub struct $name {
            focus: gpui_kit::FocusHandle,
        }

        impl $name {
            pub fn new($(_: $kind,)* _: &mut gpui_kit::Window, cx: &mut gpui_kit::Context<$name>) -> $name {
                $name { focus: cx.focus_handle() }
            }
        }

        impl gpui_kit::Focusable for $name {
            fn focus_handle(&self, _: &gpui_kit::App) -> gpui_kit::FocusHandle {
                self.focus.clone()
            }
        }

        impl gpui_kit::Render for $name {
            fn render(&mut self, _: &mut gpui_kit::Window, cx: &mut gpui_kit::Context<$name>) -> impl gpui_kit::IntoElement {
                use gpui_kit::InteractiveElement as _;
                crate::ui::unbuilt::note(stringify!($name), cx).track_focus(&self.focus)
            }
        }

        impl crate::ui::tabs::TabContent for $name {}
    };
}
pub(crate) use unbuilt;
