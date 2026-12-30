//! The color of a field's placeholder where a page has a muted color of its own, as `--text-muted` on the usage and the
//! bots' pages. The kit's fields take the theme's at every render, so this writes over it before they paint.

use std::rc::Rc;

use gpui_kit::base::input::{InputBaseState, InputEditorStyle, InputModeKind};
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::{AnyElement, App, Bounds, Element, ElementId, Empty, Entity, GlobalElementId, Hsla, InspectorElementId, IntoElement, LayoutId, Pixels, Window, transparent_black};

use crate::look::{fade, look};

type Tint = Box<dyn Fn(&mut App)>;
type Under = Box<dyn FnOnce(Bounds<Pixels>, &mut Window, &mut App)>;

pub struct Tinted {
    inside: AnyElement,
    tint: Option<Tint>,
    under: Option<Under>,
    exact: bool,
}

impl Tinted {
    /// Its lines start where layout puts them, not on the next whole pixel: of several, each then falls on the browser's row.
    pub fn exact(mut self) -> Tinted {
        self.exact = true;
        self
    }
}

/// `inside`, the field of `state`, with its placeholder in `color`; without one in the theme's.
pub fn tinted<M: InputModeKind>(inside: impl IntoElement, state: &Entity<InputBaseState<M>>, color: Option<Hsla>) -> Tinted {
    restyled(inside, state, color.map(|color| move |style: &mut InputEditorStyle| style.muted_foreground = color))
}

/// `inside`, the text of `state`, without the kit's own fold marks and without anything under its letters: no selection,
/// no line of the caret, no color of its numbers. `under` paints these, once the lines are laid out.
pub fn unmarked<M: InputModeKind>(inside: impl IntoElement, state: &Entity<InputBaseState<M>>, under: impl FnOnce(Bounds<Pixels>, &mut Window, &mut App) + 'static) -> Tinted {
    let change = move |style: &mut InputEditorStyle| {
        style.fold_icon_renderer = Some(Rc::new(|_, _| Empty.into_any_element()));
        style.editor_active_line = None;
        style.editor_gutter_background = Some(transparent_black());
        style.selection = transparent_black();
    };
    Tinted { under: Some(Box::new(under)), ..restyled(inside, state, Some(change)) }
}

fn restyled<M: InputModeKind>(inside: impl IntoElement, state: &Entity<InputBaseState<M>>, change: Option<impl Fn(&mut InputEditorStyle) + 'static>) -> Tinted {
    let state = state.clone();
    let tint = change.map(|change| {
        Box::new(move |cx: &mut App| {
            let theme = cx.theme();
            let mut style = InputEditorStyle {
                foreground: theme.foreground,
                muted_foreground: theme.muted_foreground,
                background: theme.highlight_theme.style.editor_background.unwrap_or(theme.background),
                border: theme.border,
                selection: theme.selection,
                caret: theme.caret,
                highlight_styles: theme.highlight_theme.clone(),
                editor_active_line: theme.highlight_theme.style.editor_active_line,
                editor_gutter_background: theme.highlight_theme.style.editor_gutter_background,
                ..InputEditorStyle::default()
            };
            change(&mut style);
            state.update(cx, |state, _| state.set_editor_style(style));
        }) as Tint
    });
    Tinted { inside: inside.into_any_element(), tint, under: None, exact: false }
}

/// The color a browser gives a placeholder that has none of its own: half of the text's.
pub fn faint(cx: &App) -> Hsla {
    fade(look(cx).foreground, 0.5)
}

impl Element for Tinted {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, ()) {
        let layout = self.inside.request_layout(window, cx);
        // Now the field has rendered and set the theme's; its text is shaped later, in prepaint.
        if let Some(tint) = &self.tint {
            tint(cx);
        }
        (layout, ())
    }

    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, (): &mut (), window: &mut Window, cx: &mut App) {
        if self.exact {
            window.with_exact_bounds(|window| self.inside.prepaint(window, cx));
        } else {
            self.inside.prepaint(window, cx);
        }
    }

    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, bounds: Bounds<Pixels>, (): &mut (), (): &mut (), window: &mut Window, cx: &mut App) {
        if let Some(under) = self.under.take() {
            under(bounds, window, cx);
        }
        self.inside.paint(window, cx);
    }
}
