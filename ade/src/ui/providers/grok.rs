//! The key an account of Grok Build signs in with, as a reference to the Keychain or 1Password (`grok-key.tsx`).

use ade_host::providers::grok::provider_grok_key;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Window, div, px};

use super::parts::{Told, alert, field, muted, reference, ruled, title, typed};
use super::secrets;
use crate::ui::kit::button::Button;
use crate::ui::kit::input::Input;
use crate::ui::settings::forms::Draft;
use crate::ui::settings::layout::follow;
use crate::{host, query};

pub fn key(account: &str, locked: bool, window: &mut Window, cx: &mut App) -> AnyElement {
    let key = format!("grok-connection/{account}");
    let of = account.to_string();
    let held = query::blocking(key.clone(), move |app| provider_grok_key(app.state(), app.state(), app.state(), of.clone(), None), cx);
    follow(&held, window, cx);
    let configured = held.data(cx).map(|configured| **configured);
    let told = Told::of(window, cx);
    let draft = field("reference", "", "keychain:service or op://vault/item/field", &told, window, cx);
    let (input, value) = (draft.read(cx).input.clone(), typed(&draft, cx));
    let (valid, off) = (reference(&value), locked || configured.is_none() || told.read(cx).busy);
    let save = {
        let (told, account) = (told.clone(), account.to_string());
        move |value: String, cx: &mut App| {
            let (key, account) = (key.clone(), account.clone());
            let status = format!("provider-status/cursor/{account}");
            let change = move |cx: &mut App| host::blocking(move |app| provider_grok_key(app.state(), app.state(), app.state(), account, Some(value)), cx);
            let kept = move |configured: bool, cx: &mut App| {
                query::set(&key, configured, cx);
                query::invalidate(&status, cx);
            };
            Told::save(&told, change, kept, cx);
        }
    };
    let submit = (valid && !off).then(|| {
        let save = save.clone();
        std::rc::Rc::new(move |typed: String, _: &mut Window, cx: &mut App| save(typed.trim().into(), cx)) as std::rc::Rc<dyn Fn(String, &mut Window, &mut App)>
    });
    Draft::on_submit(&draft, submit, cx);
    let about = if configured == Some(true) { "This account uses CURSOR_API_KEY. Remove the reference to sign in with a browser." } else { "Sign in with a browser or save a secret reference for this account." };
    let buttons = {
        let (put, clear, reference) = (save.clone(), save, value.clone());
        div()
            .flex()
            .gap(px(8.))
            .child(Button::new("save").label("Save reference").disabled(off || !valid).on_click(move |_, _, cx| put(reference.clone(), cx)))
            .children((configured == Some(true)).then(|| Button::new("remove").label("Remove reference").disabled(off).on_click(move |_, _, cx| clear(String::new(), cx))))
    };
    let form = div()
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(Input::new(&input, "CURSOR_API_KEY reference").labelled().disabled(off))
        .children(secrets::source(&input, off, true, window, cx))
        .children((!value.is_empty() && !valid).then(|| alert("Use a Keychain or 1Password reference. Do not paste a key.")))
        .child(buttons)
        .children(account.is_empty().then(|| muted("The default account also uses CURSOR_API_KEY from Variables. Remove it there to disable fallback.", cx)));
    let error = Told::said(&told, value, cx).and_then(Result::err).or_else(|| held.error(cx).cloned());
    ruled("Grok Build connection", 12., cx)
        .child(title(format!("Connection · {}", if account.is_empty() { "Default" } else { account })))
        .child(muted(format!("{about} Changing credentials stops running sessions for this account and keeps their history."), cx))
        .child(form)
        .children(error.map(alert))
        .into_any_element()
}
