//! @rokartur/ui (`~/Developer/ui`, the Arc design system on React) rebuilt on gpui-kit at ADE's desktop density: controls
//! 28 px high, icon buttons 24 x 24, icons 16 px. Colors are its `styles.css` tokens in `assets/theme.json`, so the kit's
//! inputs, menus, popovers, tabs and dialogs take the same look; the items below are the ones the kit draws differently.

mod alert;
mod badge;
mod button;
mod empty_state;

pub use alert::Alert;
pub use badge::Badge;
pub use button::{Variant, button, danger_button, icon_button};
pub use empty_state::EmptyState;

use gpui_kit::component::{ActiveTheme as _, Colorize as _, Theme, v_flex};
use gpui_kit::*;

/// Sidebar rows, menu rows, the title, message text.
pub const TEXT: Pixels = px(13.);
/// Buttons with a label and sidebar rows.
pub const CONTROL: Pixels = px(28.);
/// Icon-only buttons.
pub const CONTROL_SMALL: Pixels = px(24.);
pub const SIDEBAR_WIDTH: Pixels = px(256.);
/// The sidebar's and the panes' top bars, as T3 Code's.
pub const BAR: Pixels = px(52.);
pub const MENU_ROW: Pixels = px(32.);

/// The status colors of badges, alerts and tags.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tone {
    Neutral,
    Info,
    Warning,
    Danger,
}

impl Tone {
    /// Info is the neutral accent, as in @rokartur/ui: the foreground, not a hue.
    fn color(self, theme: &Theme) -> Hsla {
        match self {
            Tone::Neutral => theme.secondary_foreground,
            Tone::Info => theme.foreground,
            Tone::Warning => theme.warning,
            Tone::Danger => theme.danger,
        }
    }
}

/// A panel: cards, the composer field, setup and permission prompts.
pub fn card(cx: &App) -> Div {
    let theme = cx.theme();
    v_flex().rounded(theme.radius_lg).border_1().border_color(theme.border).bg(theme.background).shadow(resting_shadow(cx))
}

/// Over a pane a key moved focus into; `focused` is the pane's own check, so the ring shows only for keyboard focus.
pub fn focus_ring(focused: bool, window: &Window, cx: &App) -> Option<Div> {
    let theme = cx.theme();
    (focused && window.last_input_was_keyboard()).then(|| div().absolute().inset_0().rounded(theme.radius_lg).border_2().border_color(theme.ring))
}

/// `shadow-resting`: a card at rest.
pub fn resting_shadow(cx: &App) -> Vec<BoxShadow> {
    if cx.theme().is_dark() { vec![shadow(0.18, 0.5, 1.)] } else { vec![shadow(0.035, 0.5, 1.)] }
}

/// `shadow-floating`: menus and popovers.
pub fn floating_shadow(cx: &App) -> Vec<BoxShadow> {
    if cx.theme().is_dark() { vec![shadow(0.34, 11., 28.)] } else { vec![shadow(0.105, 10., 24.), shadow(0.045, 1.5, 5.)] }
}

/// `color-mix(in oklab, color share, base)`, the form @rokartur/ui tints every tone with.
fn tint(color: Hsla, share: f32, base: Hsla) -> Hsla {
    color.mix_oklab(base, share)
}

fn shadow(alpha: f32, y: f32, blur: f32) -> BoxShadow {
    BoxShadow { color: hsla(0., 0., 0., alpha), offset: point(px(0.), px(y)), blur_radius: px(blur), spread_radius: px(0.), inset: false }
}

#[cfg(test)]
mod tests {
    use gpui_kit::component::{IconName, v_flex};
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{AppContext as _, Context, IntoElement, ParentElement as _, Render, Role, TestAppContext, Window, px, size};

    use super::{Alert, EmptyState, Tone, Variant, button, icon_button};

    struct Gallery;

    impl Render for Gallery {
        fn render(&mut self, _: &mut Window, _: &mut Context<Gallery>) -> impl IntoElement {
            v_flex()
                .child(button("save", Variant::Primary, "Save"))
                .child(icon_button("close", Variant::Ghost, IconName::Close, "Close"))
                .child(Alert::new("failed", Tone::Danger, "The push failed."))
                .child(Alert::new("rate", Tone::Warning, "Rate limited."))
                .child(EmptyState::new("empty", IconName::Inbox, "No sessions yet").description("Start one."))
        }
    }

    #[gpui_kit::test]
    fn the_items_keep_their_sizes_names_and_roles(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let window = cx.open_window(size(px(400.), px(600.)), |window, cx| {
            let gallery = cx.new(|_| Gallery);
            gpui_kit::base::Root::new(gallery, window, cx)
        });
        cx.update_window(window.into(), |_, window, cx| {
            window.render_frame(cx);
            assert_eq!(window.find("save").bounds().size.height, px(28.));
            let close = window.find("close");
            assert_eq!((close.bounds().size, close.label()), (size(px(24.), px(24.)), Some("Close")));
            assert_eq!(window.find("failed").role(), Some(Role::Alert));
            assert_eq!(window.find("rate").role(), Some(Role::Status));
            let (title, description) = (window.find("empty-title").bounds(), window.find("empty-description").bounds());
            assert!(description.top() >= title.bottom());
        })
        .unwrap();
    }
}
