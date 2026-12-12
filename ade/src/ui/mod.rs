//! @rokartur/ui (`~/Developer/ui`) rebuilt on gpui-kit at Linear's density: `TEXT` 13 px, `CONTROL` 32 px, `CONTROL_SMALL`
//! 28 px, radii 8 and 12 px. Colors are its `styles.css` tokens in `assets/theme.json`.

pub mod activity;
pub mod annotate;
pub mod browser;
pub mod composer;
pub mod diff;
pub mod dock;
pub mod editor;
pub mod files;
pub mod forge;
pub mod ghostty;
pub mod history;
pub mod icons;
pub mod lane;
pub mod model_picker;
pub mod overview;
pub mod palette;
pub mod projects;
pub mod schedules;
pub mod settings;
pub mod sidebar;
pub mod surface;
pub mod term;
pub mod theme;
pub mod themes;
pub mod thread;
pub mod usage;
pub mod workspace;

mod alert;
mod badge;
mod button;
mod empty_state;

pub use alert::Alert;
pub use badge::Badge;
pub use button::{Variant, button, danger_button, icon_button, tab, tabs};
pub use empty_state::EmptyState;

use gpui_kit::base::{Transition, transition};
use gpui_kit::component::{ActiveTheme as _, Colorize as _, Icon, IconName, StyledExt as _, Theme, h_flex, v_flex};
use gpui_kit::*;

/// Sidebar rows, menu rows, the title.
pub const TEXT: Pixels = px(13.);
/// Message and composer text.
pub const BODY: Pixels = px(14.);
/// Buttons with a label, inputs and sidebar rows.
pub const CONTROL: Pixels = px(32.);
/// Icon-only buttons.
pub const CONTROL_SMALL: Pixels = px(28.);
pub const SIDEBAR_WIDTH: Pixels = px(240.);
/// `font-display`: empty state titles and headings.
pub const DISPLAY_FONT: &str = "Geist";
/// The sidebar's and the panes' top bars, as T3 Code's.
pub const BAR: Pixels = px(44.);
pub const MENU_ROW: Pixels = px(32.);
/// Forms on a page: a field wider than this reads as a rule across the window.
pub const FORM_WIDTH: Pixels = px(640.);

/// A page's top row: its title, then the caller's controls. One height on every page, so a row of tabs does not sit
/// lower than a row of buttons.
pub fn page_header(title: &'static str) -> Div {
    h_flex().flex_none().h(BAR).gap_2().child(div().flex_1().text_lg().font_semibold().child(title))
}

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

/// @rokartur/ui's input: `control-md` high, 12 px side padding, `text-sm`. The kit's medium size has the height and padding.
pub fn input(state: &Entity<gpui_kit::component::input::InputState>) -> gpui_kit::component::input::Input {
    gpui_kit::component::input::Input::new(state).text_size(TEXT)
}

/// Over a pane a key moved focus into; `focused` is the pane's own check, so the ring shows only for keyboard focus.
pub fn focus_ring(focused: bool, window: &Window, cx: &App) -> Option<Div> {
    let theme = cx.theme();
    (focused && window.last_input_was_keyboard()).then(|| div().absolute().inset_0().rounded(theme.radius_lg).border_2().border_color(theme.ring))
}

/// A disclosure's chevron: right when closed, down when open, turning between the two over `duration_fast`.
#[derive(IntoElement)]
pub struct Chevron {
    id: ElementId,
    open: bool,
    small: bool,
}

pub fn chevron(id: impl Into<ElementId>, open: bool) -> Chevron {
    Chevron { id: id.into(), open, small: false }
}

impl Chevron {
    /// 14 px, beside 12 px text.
    pub fn small(mut self) -> Chevron {
        self.small = true;
        self
    }
}

impl RenderOnce for Chevron {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let motion = cx.theme().motion_tokens();
        let policy = Transition::new(motion.duration_fast).easing(motion.easing_move.clone());
        let turn = transition(self.id, if self.open { 0.25 } else { 0. }, policy, window, cx);
        let icon = Icon::new(IconName::ChevronRight).flex_none().rotate(percentage(turn));
        if self.small { icon.size_3p5() } else { icon.size_4() }
    }
}

/// Fades `element` in as it first draws, rising `distance_short` into place over `duration_normal`. It sets the
/// element's `top`, so an absolute element goes in a wrapper that carries its place.
pub fn appear<E: Styled + IntoElement + 'static>(id: impl Into<ElementId>, element: E, cx: &App) -> AnyElement {
    if cx.reduce_motion() {
        return element.into_any_element();
    }
    let motion = cx.theme().motion_tokens();
    let (easing, rise) = (motion.easing_enter.clone(), motion.distance_short.0);
    let animation = Animation::new(motion.duration_normal).with_easing(move |progress| easing.sample(progress));
    element.relative().with_animation(id, animation, move |element, shown| element.top(rems(rise * (1. - shown))).opacity(shown)).into_any_element()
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

/// `blur` is the CSS one; GPUI's shader takes the gaussian's deviation, half of it.
fn shadow(alpha: f32, y: f32, blur: f32) -> BoxShadow {
    BoxShadow { color: hsla(0., 0., 0., alpha), offset: point(px(0.), px(y)), blur_radius: px(blur / 2.), spread_radius: px(0.), inset: false }
}

#[cfg(test)]
mod tests {
    use gpui_kit::component::{IconName, v_flex};
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{AppContext as _, Context, IntoElement, ParentElement as _, Render, Role, TestAppContext, Window, px, size};

    use super::{Alert, CONTROL, CONTROL_SMALL, EmptyState, Tone, Variant, button, icon_button};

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
            assert_eq!(window.find("save").bounds().size.height, CONTROL);
            let close = window.find("close");
            assert_eq!((close.bounds().size, close.label()), (size(CONTROL_SMALL, CONTROL_SMALL), Some("Close")));
            assert_eq!(window.find("failed").role(), Some(Role::Alert));
            assert_eq!(window.find("rate").role(), Some(Role::Status));
            let (title, description) = (window.find("empty-title").bounds(), window.find("empty-description").bounds());
            assert!(description.top() >= title.bottom());
        })
        .unwrap();
    }
}
