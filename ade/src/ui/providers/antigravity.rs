//! Antigravity's own parts of its page: the CLI that Agent can download, how an account signs in, and its limits
//! (`antigravity-runtime.tsx`, `antigravity-auth.tsx`).

use ade_host::providers::antigravity::provider_antigravity_runtime;
use ade_host::providers::antigravity_auth::provider_antigravity_auth;
use ade_host::providers::antigravity_auth::usage::provider_antigravity_usage;
use ade_host::providers::AuthAction;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, ClickEvent, Role, SharedString, Window, div, px};
use serde::{Deserialize, Serialize};
use serde_json::json;

use super::parts::{Told, alert, failed, field, muted, put, quiet, read, ruled, small, start, status, text_in, title, typed};
use super::secrets;
use crate::host;
use crate::look::{fade, look, text};
use crate::query;
use crate::ui::kit::button::{Button, Variant};
use crate::ui::kit::checkbox::Checkbox;
use crate::ui::kit::dialog::{self, Dialog, Header};
use crate::ui::kit::input::Input;
use crate::ui::kit::select::{Choice, Select};
use crate::ui::settings::layout::{Work, follow};
use crate::ui::usage::format::date_time;

const RUNTIME: &str = "managed-runtime/antigravity";

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Runtime {
    version: Option<String>,
    path_available: bool,
}

async fn runtime_of(app: ade_host::shell::AppHandle, action: &str) -> Result<Runtime, String> {
    read(provider_antigravity_runtime(app, action.to_string(), action != "status").await?)
}

/// The CLI all its accounts share, downloaded and removed by Agent.
pub fn runtime(enabled: bool, locked: bool, window: &mut Window, cx: &mut App) -> AnyElement {
    let held = query::query(RUNTIME, |app| runtime_of(app, "status"), cx);
    follow(&held, window, cx);
    let status_of = held.data(cx).cloned();
    let version = status_of.as_ref().and_then(|status| status.version.clone());
    let remove = version.is_some();
    let about = match &status_of {
        Some(status) if status.path_available => "The agy command on PATH takes priority.",
        _ => "Agent can download the official CLI from Google. Allow at least 1.25 GiB of free space.",
    };
    let button = small("runtime", if remove { "Remove downloaded runtime" } else { "Install managed runtime" }, Variant::Secondary)
        .disabled(locked || status_of.is_none() || remove == enabled)
        .on_click(move |_, window, cx| ask(remove, window, cx));
    ruled("Antigravity runtime", 8., cx)
        .child(title("Antigravity runtime"))
        .children(held.error(cx).cloned().map(alert))
        .children(version.map(|version| status(format!("Managed runtime {version}"))))
        .child(muted(about, cx))
        .children((remove && enabled).then(|| muted("Finish running turns and disable Antigravity before removal.", cx)))
        .child(start(button))
        .into_any_element()
}

fn ask(remove: bool, window: &mut Window, cx: &mut App) {
    let work = cx.new(|_| Work::default());
    let asked = work.clone();
    let (name, about) = if remove {
        ("Remove the shared runtime?", "All Antigravity accounts on this device share this runtime. Your credentials, conversations and other CLI installations will remain.")
    } else {
        ("Install Antigravity?", "Agent will download the official CLI from Google, verify its SHA-512 checksum and install it for all Antigravity accounts on this device.")
    };
    let content = move |dialog: &dialog::Handle, window: &mut Window, cx: &mut App| {
        window.use_keyed_state("works", cx, |_, cx| cx.observe(&work, |_, _, cx| cx.notify()));
        let (busy, error) = (work.read(cx).busy, work.read(cx).error.clone());
        let (cancel, done, work) = (dialog.clone(), dialog.clone(), work.clone());
        let go = move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
            let (done, handle) = (done.clone(), window.window_handle());
            let kept = move |runtime: Runtime, cx: &mut App| {
                query::set(RUNTIME, runtime, cx);
                query::invalidate("providers", cx);
                query::invalidate("provider-status/antigravity", cx);
                cx.defer(move |cx| {
                    let _ = handle.update(cx, |_, window, cx| done.close(window, cx));
                });
            };
            Work::run(&work, |cx| host::call(move |app| runtime_of(app, if remove { "remove" } else { "install" }), cx), kept, cx);
        };
        let buttons = div()
            .flex()
            .justify_end()
            .gap(px(8.))
            .child(Button::new("cancel").variant(Variant::Secondary).label("Cancel").disabled(busy).on_click(move |_, window, cx| cancel.close(window, cx)))
            .child(Button::new("go").label(if remove { "Remove runtime" } else { "Download and install" }).disabled(busy).on_click(go));
        let body = dialog::body()
            .children((!error.is_empty()).then(|| failed(error, cx)))
            .children(busy.then(|| status(if remove { "Removing runtime…" } else { "Downloading and verifying…" })))
            .child(buttons);
        div().child(Header::new(dialog).title(name).description(about)).child(body)
    };
    Dialog::new(content).name(name).on_ask(move |_, _, cx| !asked.read(cx).busy).open(window, cx);
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
struct Profile {
    global_mcp: bool,
    method: String,
    project: String,
    location: String,
    key: String,
}

const METHODS: [(&str, &str); 4] = [("oauth-personal", "Google"), ("oauth-business", "Gemini Enterprise"), ("gemini-api-key", "Gemini API key"), ("agent-platform", "Vertex AI")];

pub struct Connection {
    pub account: String,
    pub enabled: bool,
    pub installed: bool,
    pub locked: bool,
    pub auth: std::rc::Rc<dyn Fn(AuthAction, &mut Window, &mut App)>,
    /// The connection was written: the open thread reads the accounts again.
    pub saved: std::rc::Rc<dyn Fn(&mut App)>,
}

/// What is changed beside the fields' own texts.
#[derive(Clone, Default, PartialEq)]
struct Changed {
    method: Option<String>,
    global_mcp: Option<bool>,
}

pub fn connection(of: Connection, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    let key = format!("antigravity-auth/{}", of.account);
    let account = of.account.clone();
    let held = query::blocking(key.clone(), move |app| read::<Profile>(provider_antigravity_auth(app.state(), app.state(), app.state(), account.clone(), None)?), cx);
    follow(&held, window, cx);
    if let Some(error) = held.error(cx).cloned() {
        return Some(alert(error).into_any_element());
    }
    let kept: Profile = (**held.data(cx)?).clone();
    let told = Told::of(window, cx);
    let changed = window.use_keyed_state(gpui_kit::ElementId::Name(format!("changed {}", told.read(cx).saves).into()), cx, |_, _| Changed::default());
    let Changed { method: chosen, global_mcp } = changed.read(cx).clone();
    // Another way to sign in starts with empty fields.
    let base = if chosen.is_some() { Profile { method: chosen.clone().unwrap_or_default(), ..Profile::default() } } else { kept.clone() };
    let id = |name: &str| format!("{name} {}", base.method);
    let project = field(&id("project"), &base.project, "", &told, window, cx);
    let location = field(&id("location"), &base.location, "", &told, window, cx);
    let secret = field(&id("key"), &base.key, "keychain:gemini-work", &told, window, cx);
    let form = Profile {
        global_mcp: global_mcp.unwrap_or(kept.global_mcp),
        method: base.method.clone(),
        project: text_in(&project, cx),
        location: text_in(&location, cx),
        key: typed(&secret, cx),
    };
    let dirty = form != kept || chosen.is_some();
    let (enterprise, vertex) = (form.method == "oauth-business", form.method == "agent-platform");
    let google = enterprise || form.method == "oauth-personal";
    let busy = told.read(cx).busy;
    let off = of.locked || !of.enabled || busy;

    let pick = changed.clone();
    let method = Select::new("method", "Antigravity sign-in method", form.method.clone())
        .options(METHODS.map(|(value, label)| Choice::new(value, label)))
        .disabled(off)
        .w_auto()
        .gap(px(4.))
        .px(px(8.))
        .on_change(move |method, _, cx| {
            let changed = Changed { method: Some(method.to_string()), ..pick.read(cx).clone() };
            put(&pick, changed, cx);
        });
    let mut fields = vec![div().flex().child(method).into_any_element()];
    if enterprise || vertex {
        for (draft, label) in [(&project, "GCP project"), (&location, "GCP location")] {
            fields.push(Input::new(&draft.read(cx).input.clone(), label).labelled().disabled(off).into_any_element());
        }
    }
    if !google {
        let input = secret.read(cx).input.clone();
        fields.push(Input::new(&input, "API key reference").labelled().disabled(off).into_any_element());
        fields.extend(secrets::source(&input, off, true, window, cx));
        let default = if vertex { "For Application Default Credentials, give a project and location and no key. " } else { "" };
        let variable = if vertex { "GOOGLE_API_KEY" } else { "GEMINI_API_KEY" };
        let words = format!("{default}Give keychain:<service> or op://<vault>/<item>/<field>, never the key itself. An empty field uses {variable} from Environment. Keys are read when a session starts.");
        fields.push(muted(words, cx).into_any_element());
    }
    let flip = changed.clone();
    fields.push(
        Checkbox::new("global-mcp", form.global_mcp)
            .label("Use global Gemini MCP servers in trusted projects")
            .disabled(off)
            .on_change(move |on, _, cx| {
                let changed = Changed { global_mcp: Some(on), ..flip.read(cx).clone() };
                put(&flip, changed, cx);
            })
            .into_any_element(),
    );
    fields.push(muted("Enabled servers from ~/.gemini/config/mcp_config.json may run local commands. Private sessions and model checks skip them.", cx).into_any_element());
    let save = {
        let (told, form, account, saved) = (told.clone(), form.clone(), of.account.clone(), of.saved.clone());
        small("save", "Save connection", Variant::Primary).loading(busy).disabled(off || !dirty).on_click(move |_, _, cx| {
            let (value, account, key, saved) = (json!(form), account.clone(), key.clone(), saved.clone());
            let status = format!("provider-status/antigravity/{account}");
            let change = move |cx: &mut App| host::blocking(move |app| read::<Profile>(provider_antigravity_auth(app.state(), app.state(), app.state(), account, Some(value))?), cx);
            let kept = move |profile: Profile, cx: &mut App| {
                query::set(&key, profile, cx);
                saved(cx);
                query::invalidate(&status, cx);
            };
            Told::save(&told, change, kept, cx);
        })
    };
    fields.push(start(save).into_any_element());
    let said = Told::said(&told, json!([form, dirty]).to_string(), cx).map(|said| match said {
        Ok(()) => quiet("Connection saved for new sessions.", cx).id("saved").role(Role::Status).into_any_element(),
        Err(error) => failed(error, cx).into_any_element(),
    });
    let sign_in = google.then(|| {
        let stopped = dirty || !of.installed || !of.enabled;
        let act = |action| {
            let auth = of.auth.clone();
            move |_: &ClickEvent, window: &mut Window, cx: &mut App| auth(action, window, cx)
        };
        let words = "Each account has a separate Google profile. For remote sign-in, follow the link and paste the returned code at the CLI prompt.";
        let buttons = div()
            .flex()
            .gap(px(8.))
            .child(small("sign in", "Sign in with Google", Variant::Primary).disabled(stopped).on_click(act(AuthAction::Login)))
            .child(small("sign out", "Sign out", Variant::Ghost).disabled(stopped).on_click(act(AuthAction::Logout)));
        let limits = (!stopped).then(|| limits(&of.account, window, cx));
        div().flex().flex_col().gap(px(12.)).child(muted(words, cx)).child(buttons).children(limits)
    });
    let name = if of.account.is_empty() { "Default" } else { &of.account };
    let part = ruled("Antigravity connection", 12., cx).child(title(format!("Connection · {name}"))).child(div().flex().flex_col().gap(px(12.)).children(fields)).children(said).children(sign_in);
    Some(part.into_any_element())
}

#[derive(Clone, Debug, Deserialize)]
struct UsageWindow {
    family: String,
    kind: String,
    used: f64,
    reset: Option<String>,
}

/// The account's limits, asked for with the CLI, which contacts Google.
fn limits(account: &str, window: &mut Window, cx: &mut App) -> AnyElement {
    window.with_id(SharedString::from(format!("limits {account}")), |window| {
        let work = Work::of("limits", window, cx);
        let rows = window.use_keyed_state("rows", cx, |_, _| Vec::<UsageWindow>::new());
        let (busy, error) = (work.read(cx).busy, work.read(cx).error.clone());
        let account = account.to_string();
        let (run, kept) = (work.clone(), rows.clone());
        let check = small("check limits", "Check Antigravity limits", Variant::Ghost).loading(busy).on_click(move |_, _, cx| {
            let (account, kept) = (account.clone(), kept.clone());
            let ask = move |app: ade_host::shell::AppHandle| async move { read(provider_antigravity_usage(app.state(), account, true).await?) };
            Work::run(&run, |cx| host::call(ask, cx), move |windows, cx| put(&kept, windows, cx), cx);
        });
        let (track, fill) = (fade(look(cx).foreground, 0.1), look(cx).success);
        let rows: Vec<_> = rows
            .read(cx)
            .iter()
            .enumerate()
            .map(|(at, UsageWindow { family, kind, used, reset })| {
                let meter = div()
                    .id(("meter", at))
                    .role(Role::Meter)
                    .aria_label(format!("{family} {kind}"))
                    .aria_numeric_value(*used)
                    .aria_min_numeric_value(0.)
                    .aria_max_numeric_value(100.)
                    .w(px(80.))
                    .h(px(8.))
                    .overflow_hidden()
                    .rounded_full()
                    .bg(track)
                    .child(div().h_full().rounded_full().w(gpui_kit::relative((*used as f32 / 100.).clamp(0., 1.))).bg(fill));
                let resets = reset.as_ref().and_then(|reset| reset.parse::<jiff::Timestamp>().ok()).map(|reset| div().child(format!("Resets {}", date_time(reset.as_millisecond(), cx))));
                text(div(), 400, 12., 16.).flex().items_center().gap(px(8.)).child(format!("{family} · {kind}")).child(meter).child(format!("{}% used", used.round())).children(resets)
            })
            .collect();
        div()
            .id("antigravity limits")
            .role(Role::Region)
            .aria_label("Antigravity limits")
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(muted("Check this account’s limits with agy usage. The CLI will contact Google.", cx))
            .child(start(check))
            .children((!error.is_empty()).then(|| text(failed(error, cx), 400, 12., 16.)))
            .children(rows)
            .into_any_element()
    })
}
