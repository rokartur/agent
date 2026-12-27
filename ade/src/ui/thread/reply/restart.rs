//! Restarting a session's agent from the palette (`session-restart.ts`): only the message field of the session can show
//! the agent's own question before it reloads, so the palette asks it.

use std::collections::HashMap;
use std::rc::Rc;

use gpui_kit::{App, Global, Window};

type Review = Rc<dyn Fn(&mut Window, &mut App)>;

#[derive(Default)]
struct Fields {
    last: usize,
    fields: HashMap<String, (usize, Review)>,
}

impl Global for Fields {}

/// A field that can be asked, until it is given to [`forget`].
pub struct Registered(String, usize);

pub fn register(session: impl Into<String>, review: impl Fn(&mut Window, &mut App) + 'static, cx: &mut App) -> Registered {
    let (session, fields) = (session.into(), cx.default_global::<Fields>());
    fields.last += 1;
    fields.fields.insert(session.clone(), (fields.last, Rc::new(review)));
    Registered(session, fields.last)
}

/// The field is gone. One that has registered for the same session since stays.
pub fn forget(field: Registered, cx: &mut App) {
    let fields = &mut cx.default_global::<Fields>().fields;
    if fields.get(&field.0).is_some_and(|(number, _)| *number == field.1) {
        fields.remove(&field.0);
    }
}

/// Asks before the agent of `session` restarts; None when no field of it shows.
pub fn of(session: &str, cx: &App) -> Option<Rc<dyn Fn(&mut Window, &mut App)>> {
    cx.try_global::<Fields>()?.fields.get(session).map(|(_, review)| review.clone())
}

#[cfg(test)]
mod tests {
    use gpui_kit::TestAppContext;

    use super::*;

    #[gpui_kit::test]
    fn a_field_that_closes_does_not_take_the_next_one_with_it(cx: &mut TestAppContext) {
        cx.update(|cx| {
            let first = register("s", |_, _| {}, cx);
            let second = register("s", |_, _| {}, cx);
            forget(first, cx);
            assert!(of("s", cx).is_some());
            forget(second, cx);
            assert!(of("s", cx).is_none());
        });
    }
}
