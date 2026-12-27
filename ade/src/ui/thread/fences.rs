//! The fences of a reply that are more than code: a `ui` block and a Mermaid diagram (`transcript-ui.tsx`,
//! `MermaidDiagram` in `transcript-markdown.tsx`).

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Window, div};

use super::diagram::Diagram;
use super::prose::plain;
use super::ui_block::{self, Kept, Refusal};
use crate::look::{look, text};
use crate::prefs;
use crate::ui::kit::code_viewer::CodeViewer;
use crate::ui::kit::markdown::Fence;

/// What stands for `fence`, None where it stays code. A fence still coming stays code until its end, a diagram until
/// the end of the whole reply.
pub fn draw(fence: &Fence, streaming: bool, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    if fence.open {
        return None;
    }
    match fence.language.as_ref() {
        "mermaid" if !streaming => {
            let diagram = window.use_keyed_state("mermaid", cx, |_, cx| Diagram::new(fence.code.clone(), cx));
            diagram.update(cx, |diagram, cx| diagram.follow(&fence.code, cx));
            Some(diagram.into_any_element())
        }
        "ui" => {
            let kept = window.use_keyed_state("ui", cx, |_, _| Kept::default());
            let read = kept.update(cx, |kept, _| kept.read(&fence.code));
            match read.as_ref() {
                Ok(node) => Some(ui_block::draw(node, window, cx)),
                Err(Refusal::Unread) => None,
                Err(Refusal::Invalid(message)) => {
                    let code = CodeViewer::fence("fence", "ui", "", fence.code.clone(), false).transcript().wrap(prefs::get(cx).word_wrap);
                    let says = text(div(), 400, 14., 20.).text_color(look(cx).warning).child(plain(format!("ui block: {message}")));
                    Some(div().min_w_0().child(code).child(says).into_any_element())
                }
            }
        }
        _ => None,
    }
}
