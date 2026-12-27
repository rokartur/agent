//! The color of a field's placeholder where a page has a muted color of its own, as `--text-muted` on the usage and the
//! bots' pages. The kit's fields take the theme's at every render, so this writes over it before they paint.

use gpui_kit::base::input::{InputBaseState, InputEditorStyle, InputModeKind};
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::{AnyElement, App, Bounds, Element, ElementId, Entity, GlobalElementId, Hsla, InspectorElementId, IntoElement, LayoutId, Pixels, Window};

type Tint = Box<dyn Fn(&mut App)>;

pub struct Tinted {
    inside: AnyElement,
    tint: Option<Tint>,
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
    let state = state.clone();
    let tint = color.map(|color| {
        Box::new(move |cx: &mut App| {
            let theme = cx.theme();
            let style = InputEditorStyle {
                foreground: theme.foreground,
                muted_foreground: color,
                border: theme.border,
                selection: theme.selection,
                caret: theme.caret,
                highlight_styles: theme.highlight_theme.clone(),
                ..InputEditorStyle::default()
            };
            state.update(cx, |state, _| state.set_editor_style(style));
        }) as Tint
    });
    Tinted { inside: inside.into_any_element(), tint, exact: false }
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

    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, (): &mut (), (): &mut (), window: &mut Window, cx: &mut App) {
        self.inside.paint(window, cx);
    }
}
