//! WebKitGTK and WebView2 run a script of the app's in the page alone, so a script of every document takes the question
//! over to the frame and its answer back.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use gpui_kit::{App, Entity};
use gpui_webview::WebView;
use serde_json::{Value, json};

/// Runs in every document of a page. A script element is let through by the policy of a frame that runs scripts, `eval`
/// is not.
pub const LISTENS: &str = r#"addEventListener("message", (event) => {
  const { probe, script } = event.data ?? {};
  if (!probe) return;
  event.stopImmediatePropagation();
  if (window === top) {
    (window.__probed ??= {})[probe] = event.data;
    return;
  }
  const run = document.createElement("script");
  run.textContent = `__probe = ${script}`;
  document.documentElement.append(run);
  run.remove();
  parent.postMessage({ probe, ...window.__probe }, "*");
});"#;

/// How often and how many times the page is asked whether its frame has answered.
const LOOKS: (Duration, usize) = (Duration::from_millis(20), 250);

static ASKED: AtomicU64 = AtomicU64::new(0);

/// `{ value }` with the script's value as JSON, or `{ error }`.
fn caught(script: &str) -> String {
    format!("(() => {{ try {{ return {{ value: JSON.stringify(({script}) ?? null) }}; }} catch (error) {{ return {{ error: String(error) }}; }} }})()")
}

fn evaluate(view: &Entity<WebView>, script: &str, cx: &App) -> Option<async_channel::Receiver<String>> {
    let (said, result) = async_channel::bounded(1);
    view.read(cx).raw().evaluate_script_with_callback(script, move |value| drop(said.try_send(value))).ok()?;
    Some(result)
}

/// What `caught` gave; None while there is nothing.
fn told(answer: &str) -> Option<Result<String, String>> {
    let answer = serde_json::from_str::<Value>(answer).ok().filter(Value::is_object)?;
    Some(answer["value"].as_str().map(String::from).ok_or_else(|| answer["error"].as_str().unwrap_or("the script gave no text").into()))
}

pub fn run(name: &str, script: &str, inside: bool, cx: &mut App) -> Option<async_channel::Receiver<Result<String, String>>> {
    let view = super::view(name, cx)?;
    let (said, result) = async_channel::bounded(1);
    if !inside {
        let answer = evaluate(&view, &caught(script), cx)?;
        cx.spawn(async move |_| {
            let answer = answer.recv().await.ok().and_then(|answer| told(&answer));
            let _ = said.try_send(answer.unwrap_or_else(|| Err("the script gave no text".into())));
        })
        .detach();
        return Some(result);
    }
    let id = format!("probe {}", ASKED.fetch_add(1, Ordering::Relaxed));
    let question = json!({ "probe": id, "script": caught(script) });
    let asks = format!("frames.length ? (frames[0].postMessage({question}, \"*\"), null) : {{ error: \"the page has no frame\" }}");
    let looks = format!("window.__probed?.[{}] ?? null", json!(id));
    let mut answer = evaluate(&view, &asks, cx)?;
    let view = view.downgrade();
    cx.spawn(async move |cx| {
        for _ in 0..LOOKS.1 {
            let Ok(text) = answer.recv().await else { return };
            if let Some(told) = told(&text) {
                let _ = said.try_send(told);
                return;
            }
            cx.background_executor().timer(LOOKS.0).await;
            let Some(next) = view.upgrade().and_then(|view| cx.update(|cx| evaluate(&view, &looks, cx))) else { return };
            answer = next;
        }
        let _ = said.try_send(Err("the frame did not answer".into()));
    })
    .detach();
    Some(result)
}

pub fn click(name: &str, x: f64, y: f64, cx: &mut App) -> Option<()> {
    let view = super::view(name, cx)?;
    crate::pages::click(view.read(cx).raw(), x, y);
    Some(())
}

pub fn wheel(name: &str, x: f64, y: f64, by: i32, cx: &mut App) -> Option<()> {
    let view = super::view(name, cx)?;
    crate::pages::wheel(view.read(cx).raw(), x, y, by);
    Some(())
}
