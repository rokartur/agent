//! The fences of a reply that are more than code: a `ui` block and a Mermaid diagram (`transcript-ui.tsx`,
//! `MermaidDiagram` in `transcript-markdown.tsx`).

use gpui_kit::{AnyElement, App, Window};

use crate::ui::kit::markdown::Fence;

/// What stands for `fence`, None where it stays code. A block still coming stays code until its end.
pub fn draw(fence: &Fence, _streaming: bool, _: &mut Window, _: &mut App) -> Option<AnyElement> {
    let _ = &fence.code;
    None
}
