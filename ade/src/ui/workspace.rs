//! The main window: the sidebar, the title bar, the panes and the pages in their place.

use gpui_kit::prelude::*;
use gpui_kit::{Context, Window, div};

use crate::look::look;

pub struct Workspace;

impl Workspace {
    pub fn new(_: &mut Window, _: &mut Context<Workspace>) -> Workspace {
        Workspace
    }
}

impl Render for Workspace {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Workspace>) -> impl IntoElement {
        let look = look(cx);
        div().size_full().bg(look.background).text_color(look.foreground).font(look.sans.clone())
    }
}
