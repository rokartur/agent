//! The providers a user wrote into the Agent CLI's settings (`cli-custom-providers.tsx`): read here, edited there.

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, FontWeight, SharedString, Window, div, px};
use serde::Deserialize;
use serde_json::Value;

use super::parts::{alert, line, muted, small, status, summary};
use crate::i18n::{tr, tr_with};
use crate::look::{look, text};
use crate::query::Held;
use crate::ui::kit::button::Variant;
use crate::ui::settings::layout::Section;

#[derive(Deserialize)]
struct Custom {
    hidden: bool,
    providers: Vec<Provider>,
}

#[derive(Deserialize)]
struct Provider {
    name: String,
    api: String,
    discover: bool,
    models: Vec<Model>,
}

#[derive(Deserialize)]
struct Model {
    id: String,
    context_window: String,
    max_tokens: String,
}

const EXAMPLE: &str = r#"{
  "custom_providers": [
    {
      "name": "local",
      "base_url": "http://127.0.0.1:1234/v1",
      "api": "openai",
      "api_key_env": "",
      "models": [
        {
          "id": "sample",
          "context_window": 32768,
          "max_tokens": 16384
        }
      ]
    }
  ]
}"#;

/// `data` is the routing's `custom`; `edit` opens the file it stands in.
pub fn section(data: &Value, held: &Held<Value>, busy: bool, disabled: bool, edit: impl Fn(&mut App) + 'static, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    let custom = Custom::deserialize(data).ok()?;
    let (reading, failed) = (held.read(cx).loading, held.error(cx).is_some());
    let mono = look(cx).mono.clone();
    let mut body = Vec::new();
    let reload = held.clone();
    let buttons = [
        small("edit", tr("Edit CLI settings in system editor", cx), Variant::Secondary).disabled(disabled).on_click(move |_, _, cx| edit(cx)).into_any_element(),
        small("reload", tr("Reload providers", cx), Variant::Secondary).disabled(reading || busy).on_click(move |_, _, cx| reload.update(cx, |held, cx| held.refetch(cx))).into_any_element(),
    ];
    body.push(line(buttons).into_any_element());
    body.extend(failed.then(|| alert(tr("The CLI settings could not be reloaded. Check the JSON in your editor.", cx)).into_any_element()));
    body.extend(custom.hidden.then(|| status(tr("Some entries are invalid or hidden. Check them in your editor.", cx)).into_any_element()));
    for (at, Provider { name, api, discover, models }) in custom.providers.into_iter().enumerate() {
        let speaks = match api.as_str() {
            "openai" => "Chat Completions",
            "anthropic" => "Messages",
            _ => "Responses",
        };
        let fold = window.with_id(("provider", at), |window| {
            let (head, open) = summary("fold", format!("{name} · {speaks}"), window, cx);
            let rows = open.then(|| {
                if discover {
                    return muted(tr("The CLI requests the model list from the provider.", cx), cx);
                }
                div().flex().flex_col().children(models.into_iter().map(|model| {
                    let sizes = tr_with("Context {window}, output {tokens}", &[("window", &model.context_window), ("tokens", &model.max_tokens)], cx);
                    let id = text(div(), 400, 14., 20.).font(mono.clone()).child(format!("{name}/{}", model.id));
                    text(div(), 400, 14., 20.).flex().flex_wrap().gap_x(px(4.)).child(id).child(format!("· {sizes}"))
                }))
            });
            div().id(("details", at)).child(head.font_weight(FontWeight::NORMAL)).children(rows)
        });
        body.push(fold.into_any_element());
    }
    let (head, open) = summary("how", tr("How to add a provider", cx), window, cx);
    let first = "Merge the example into your settings. Use a unique name without / and choose openai, anthropic or responses. A preset such as groq supplies the URL and key variable when omitted.";
    let second = "Use a trusted URL. Set api_key_env to a variable name, never a key. An empty string sends no key. Leave models empty to discover them.";
    let how = open.then(|| {
        text(div(), 400, 14., 20.)
            .child(div().child(tr(first, cx)))
            .child(div().child(tr(second, cx)))
            .child(div().id("example").flex().overflow_x_scroll().font(mono.clone()).whitespace_nowrap().child(div().flex_none().children(EXAMPLE.lines().map(|line| div().child(SharedString::from(line))))))
    });
    body.push(div().id("how to").child(head.font_weight(FontWeight::NORMAL)).children(how).into_any_element());
    let words = "Edit custom_providers in ~/.agents/settings.json on this device. Save the file, then reload the list. New sessions use your changes.";
    Some(Section::new(tr("Custom CLI providers", cx)).id("agent-custom-providers").description(tr(words, cx)).children(body).into_any_element())
}
