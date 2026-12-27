//! What a theme's CSS gives single elements of the interface. The theme guide names a few of them that stay
//! (`HOOKS` of ade/host/src/themes.rs); a view says which it draws with [`hook`]. While something asks the user, no
//! such rule applies in any window: a theme's author must not be able to dress up or blank a question. A view that
//! asks has [`Asks`] in it.

use std::collections::BTreeMap;

use gpui_kit::prelude::*;
use gpui_kit::{App, Global, StyleRefinement, TextStyleRefinement, Window, div};

use super::look;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Hook {
    Sidebar,
    Chat,
    Markdown,
    Code,
    Composer,
    /// The composer's rounded box, in what `Composer` is.
    ComposerBox,
    ComposerText,
    Details,
    Button,
}

impl Hook {
    pub const ALL: [Hook; 9] = [Hook::Sidebar, Hook::Chat, Hook::Markdown, Hook::Code, Hook::Composer, Hook::ComposerBox, Hook::ComposerText, Hook::Details, Hook::Button];

    /// The `data-` name, or `class`, by which a selector finds it, and its value.
    pub const fn mark(self) -> (&'static str, &'static str) {
        match self {
            Hook::Sidebar => ("class", "session-list"),
            Hook::Chat => ("class", "chat-body"),
            Hook::Markdown => ("class", "transcript-markdown"),
            Hook::Code => ("class", "transcript-code"),
            Hook::Composer => ("class", "composer-wrap"),
            Hook::ComposerBox => ("slot", "prompt-input"),
            Hook::ComposerText => ("class", "composer-editor"),
            Hook::Details => ("class", "thread-details"),
            Hook::Button => ("slot", "button"),
        }
    }
}

/// What the rules for one element say.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Rules {
    pub style: StyleRefinement,
    /// The `!important` ones, which win over the element under the pointer too.
    pub over: StyleRefinement,
}

pub type Elements = BTreeMap<Hook, Rules>;

/// How many things ask the user now.
#[derive(Default)]
struct Asking(usize);

impl Global for Asking {}

/// Whether the rules for elements wait until the user has answered.
pub fn paused(cx: &App) -> bool {
    cx.try_global::<Asking>().is_some_and(|asking| asking.0 > 0)
}

/// Holds the rules back for as long as it is drawn: a child of whatever asks the user something. It takes no room.
#[derive(IntoElement)]
pub struct Asks;

impl RenderOnce for Asks {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        struct Counted;
        window.use_keyed_state("asks", cx, |_, cx| {
            count(cx, |asking| asking + 1);
            cx.on_release(|_: &mut Counted, cx| count(cx, |asking| asking.saturating_sub(1))).detach();
            Counted
        });
        div().absolute().size_0()
    }
}

fn count(cx: &mut App, change: impl FnOnce(usize) -> usize) {
    let asking = cx.default_global::<Asking>();
    let before = std::mem::replace(&mut asking.0, 0);
    asking.0 = change(before);
    let turned = (before > 0) != (asking.0 > 0);
    if turned && !look(cx).choice.elements.is_empty() {
        // A window is being drawn: it is drawn again after.
        cx.defer(|cx| cx.refresh_windows());
    }
}

fn rules(hook: Hook, cx: &App) -> Option<&Rules> {
    look(cx).choice.elements.get(&hook).filter(|_| !paused(cx))
}

/// Gives `element` its name for a theme's CSS, and what that says of it. The last call on an element, for it goes over
/// what the app gave it.
pub fn hook<E: InteractiveElement + Styled>(mut element: E, hook: Hook, cx: &App) -> E {
    let (name, value) = hook.mark();
    element = element.data(name, value);
    let Some(rules) = rules(hook, cx) else { return element };
    element.style().refine(&rules.style);
    if rules.over == StyleRefinement::default() { element } else { element.style_last(rules.over.clone()) }
}

/// What the rules say of the text in an element that sets the face of its lines itself.
pub fn words(hook: Hook, cx: &App) -> TextStyleRefinement {
    let Some(rules) = rules(hook, cx) else { return TextStyleRefinement::default() };
    let mut text = rules.style.text.clone();
    text.refine(&rules.over.text);
    text
}

#[cfg(test)]
mod tests {
    use gpui_kit::{AppContext as _, Context, TestAppContext, VisualTestContext};

    use super::*;
    use crate::look::{Choice, choose};
    use crate::ui::stage;

    /// Something that may ask, so many times at once.
    struct Page(usize);

    impl Render for Page {
        fn render(&mut self, _: &mut Window, _: &mut Context<Page>) -> impl IntoElement {
            div().size_full().children((0..self.0).map(|at| div().id(at).child(Asks)))
        }
    }

    #[gpui_kit::test]
    fn the_rules_wait_for_as_long_as_something_asks(cx: &mut TestAppContext) {
        let (_home, page, cx) = stage::open(cx, |_, cx| cx.new(|_| Page(0)));
        let style = StyleRefinement { opacity: Some(0.), ..StyleRefinement::default() };
        let elements = Elements::from([(Hook::Chat, Rules { style, ..Rules::default() })]);
        cx.update(|_, cx| choose(Choice { elements, ..Choice::default() }, cx));
        let opacity = |asks: usize, cx: &mut VisualTestContext| {
            page.update(cx, |page, cx| {
                page.0 = asks;
                cx.notify();
            });
            cx.run_until_parked();
            // What a frame no longer has goes with the end of the next turn.
            cx.update(|_, _| ());
            cx.update(|_, cx| hook(div(), Hook::Chat, cx).style().opacity)
        };
        assert_eq!([0, 2, 1, 0].map(|asks| opacity(asks, cx)), [Some(0.), None, None, Some(0.)]);
    }
}
