//! Linear's component metrics, measured with computed styles on linear.app (dark, 1440 x 900).
//! Radii come from the theme: `radius` 8 for rows and fields, `radius_lg` 12 for cards and popovers.

use gpui_kit::*;

/// Sidebar rows, menu rows, the title, message text.
pub const TEXT: Pixels = px(13.);
/// Buttons and sidebar rows: 28 px high; icon buttons 28 px round.
pub const CONTROL: Pixels = px(28.);
/// Buttons inside the composer: 24 px round.
pub const CONTROL_SMALL: Pixels = px(24.);
pub const SIDEBAR_WIDTH: Pixels = px(244.);
pub const MENU_ROW: Pixels = px(32.);

/// Linear draws every border 0.5 px wide: one device pixel on a 2x display.
pub fn hairline<E: Styled>(mut element: E) -> E {
    let width = Some(px(0.5).into());
    element.style().border_widths = EdgesRefinement { top: width, right: width, bottom: width, left: width };
    element
}

/// The main card and the composer.
pub fn card_shadow() -> Vec<BoxShadow> {
    vec![shadow(0.3, 0.5, 1., 1.)]
}

/// Popovers and menus.
pub fn popover_shadow() -> Vec<BoxShadow> {
    vec![shadow(0.125, 3., 8., 0.), shadow(0.125, 2., 5., 0.), shadow(0.125, 1., 1., 0.)]
}

fn shadow(alpha: f32, y: f32, blur: f32, spread: f32) -> BoxShadow {
    BoxShadow { color: hsla(0., 0., 0., alpha), offset: point(px(0.), px(y)), blur_radius: px(blur), spread_radius: px(spread), inset: false }
}
