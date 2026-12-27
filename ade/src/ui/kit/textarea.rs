//! `@rokartur/ui/textarea`: a text of many lines. Its [`TextareaState`] says how many it shows (`rows`), or how it grows
//! with its text (`auto_grow`).

use gpui_kit::component::input as kit;
use gpui_kit::prelude::*;
use gpui_kit::{App, Edges, Entity, Focusable as _, SharedString, Window, px};
pub use kit::TextareaState;

use super::input::{Field, field_methods, frame, inner_style};

#[derive(IntoElement)]
pub struct Textarea {
    state: Entity<TextareaState>,
    field: Field,
}

field_methods!(Textarea);

impl Textarea {
    pub fn new(state: &Entity<TextareaState>, label: impl Into<SharedString>) -> Textarea {
        Textarea { state: state.clone(), field: Field { label: label.into(), ..Field::default() } }
    }
}

impl RenderOnce for Textarea {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let focus = self.state.focus_handle(cx);
        // The engine keeps 10 px beside the text and 8 over it, so that a drag from its edge still selects.
        let edges = Edges { left: px(2.), right: px(2.), ..Edges::default() };
        let mut inside = kit::Textarea::new(&self.state).appearance(false).bordered(false).disabled(self.field.disabled).readonly(self.field.read_only).aria_label(self.field.label.clone());
        let style = inner_style(&self.field, edges, cx);
        gpui_kit::Styled::style(&mut inside).refine(&style);
        frame(self.state.entity_id(), self.field, &focus, 80., inside, window, cx)
    }
}
