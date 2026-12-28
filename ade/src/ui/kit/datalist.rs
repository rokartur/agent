//! What the system's `<datalist>` was: known values offered under a text field while it is typed in, to pick with the
//! arrows and Enter, or the pointer.

use std::rc::Rc;

use gpui_kit::component::input::InputState;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Entity, Focusable as _, Keystroke, MouseButton, Role, SharedString, Window, deferred, div, px};

use crate::look::{look, radius, text};
use crate::ui::keys;

const OFFERED: usize = 8;

/// An `<option>`: what the field takes, and what is said about it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer {
    pub value: SharedString,
    pub about: SharedString,
}

/// The offers that have what is typed in them; one that stands there whole needs none.
fn matching(known: &[Offer], typed: &str) -> Vec<Offer> {
    let typed = typed.trim().to_lowercase();
    if typed.is_empty() || known.iter().any(|offer| offer.value.to_lowercase() == typed) {
        return Vec::new();
    }
    let has = |words: &SharedString| words.to_lowercase().contains(&typed);
    known.iter().filter(|offer| has(&offer.value) || has(&offer.about)).take(OFFERED).cloned().collect()
}

/// Takes the offer at this place of the list.
type Take = Rc<dyn Fn(usize, &mut Window, &mut App)>;

fn put<T: 'static>(state: &Entity<T>, value: T, cx: &mut App) {
    state.update(cx, |state, cx| {
        *state = value;
        cx.notify();
    });
}

/// The list named `name` for the field of `input`, a child of the `relative` box around it, `top` px under the box's top.
pub fn datalist(name: &'static str, input: &Entity<InputState>, known: &[Offer], top: f32, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    let focus = input.focus_handle(cx);
    let typed = input.read(cx).value();
    let marked = window.use_keyed_state("marked", cx, |_, _| None::<usize>);
    let left = window.use_keyed_state("dismissed", cx, |_, _| None::<SharedString>);
    let asked = focus.is_focused(window) && left.read(cx).as_ref() != Some(&typed);
    let found = Rc::new(if asked { matching(known, &typed) } else { Vec::new() });
    let at = marked.read(cx).filter(|at| *at < found.len());
    let take: Take = {
        let (found, input, marked) = (found.clone(), input.clone(), marked.clone());
        Rc::new(move |at, window, cx| {
            input.update(cx, |input, cx| input.set_value(found[at].value.clone(), window, cx));
            put(&marked, None, cx);
        })
    };
    let (count, picks) = (found.len(), take.clone());
    let pressed = move |key: &Keystroke, window: &mut Window, cx: &mut App| {
        if count == 0 || key.modifiers.modified() {
            return false;
        }
        match (key.key.as_str(), at) {
            ("down", _) => put(&marked, Some(at.map_or(0, |at| (at + 1) % count)), cx),
            ("up", _) => put(&marked, Some(at.map_or(count - 1, |at| (at + count - 1) % count)), cx),
            ("escape", _) => put(&left, Some(typed.clone()), cx),
            ("enter", Some(at)) => picks(at, window, cx),
            _ => return false,
        }
        true
    };
    keys::inside(&focus, pressed, window, cx);
    if found.is_empty() {
        return None;
    }
    let (border, ground, over, quiet) = (look(cx).border, look(cx).surface_raised, look(cx).surface_muted, look(cx).text_secondary);
    let rows = found.iter().enumerate().map(|(row, offer)| {
        let take = take.clone();
        text(div(), 400, 14., 20.)
            .id(row)
            .role(Role::ListBoxOption)
            .aria_label(offer.value.clone())
            .aria_selected(at == Some(row))
            .flex()
            .gap(px(8.))
            .rounded(radius::MD)
            .px(px(8.))
            .py(px(4.))
            .cursor_pointer()
            .hover(move |style| style.bg(over))
            .when(at == Some(row), |line| line.bg(over))
            // Before the press takes the focus from the field.
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
                take(row, window, cx);
            })
            .child(div().flex_none().child(offer.value.clone()))
            .when(!offer.about.is_empty(), |line| line.child(div().flex_1().min_w_0().truncate().text_color(quiet).child(offer.about.clone())))
    });
    let list = div()
        .id(name)
        .role(Role::ListBox)
        .aria_label(name)
        .absolute()
        .top(px(top))
        .left_0()
        .right_0()
        .occlude()
        .rounded(radius::LG)
        .border_1()
        .border_color(border)
        .bg(ground)
        .p(px(4.))
        .shadow(vec![crate::look::shadow(0.12, 4., 16., 0.)])
        .children(rows.collect::<Vec<_>>());
    Some(deferred(list).with_priority(1).into_any_element())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_value_is_offered_by_any_part_and_not_when_it_stands_there_whole() {
        let offer = |value: &'static str, about: &'static str| Offer { value: value.into(), about: about.into() };
        let known = [offer("gpt-5", ""), offer("meta/llama", ""), offer("studio", "me@10.0.0.2")];
        let values = |typed: &str| matching(&known, typed).into_iter().map(|offer| offer.value.to_string()).collect::<Vec<_>>();
        assert_eq!((values("GPT"), values("10.0"), values("LAMA ")), (vec!["gpt-5".into()], vec!["studio".into()], vec!["meta/llama".into()]));
        assert!(values("gpt-5").is_empty() && values("").is_empty() && values("none").is_empty());
    }
}
