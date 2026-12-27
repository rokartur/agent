//! One control alone in a window, to hold it against the web's: `ADE_PIECE=button`, and `LOOK=pieces web/look/run.sh`.
//! A page here is the twin of `web/look/pieces/<name>.tsx`, which shows the same variants at the same places.

mod button;
mod type_scale;

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, SharedString, Window};

type Page = fn(&mut Window, &mut App) -> AnyElement;

const PAGES: &[(&str, Page)] = &[("button", button::page), ("type_scale", type_scale::page)];

pub struct Piece(Option<Page>, SharedString);

impl Piece {
    pub fn new(name: String) -> Piece {
        Piece(PAGES.iter().find(|(of, _)| *of == name).map(|(_, page)| *page), name.into())
    }
}

impl Render for Piece {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Piece>) -> impl IntoElement {
        let page = match self.0 {
            Some(page) => page(window, cx),
            None => format!("No piece {}", self.1).into_any_element(),
        };
        super::root(cx).child(page)
    }
}
