use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Entity, RenderOnce, Window, div, px};

use crate::ui::onboarding::fresh_start::{FreshStart, banner};

/// The notice over a message field of its width, which it overlaps.
#[derive(IntoElement)]
struct Notice(f32, Entity<FreshStart>);

impl RenderOnce for Notice {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        // Each keeps its own measure.
        let shown = window.with_id(gpui_kit::ElementId::from(self.0 as usize), |window| banner(&self.1, window, cx));
        div().id(self.0 as usize).flex().flex_col().w(px(self.0)).pb(px(25.)).children(shown)
    }
}

pub fn page(window: &mut Window, cx: &mut App) -> AnyElement {
    let fresh = window.use_keyed_state("fresh", cx, |_, cx| cx.new(|_| FreshStart::new("a".into(), true, true)));
    let fresh = fresh.read(cx).clone();
    div().flex().flex_col().gap(px(24.)).p(px(24.)).children([736., 520., 420., 300.].map(|width| Notice(width, fresh.clone()))).into_any_element()
}
