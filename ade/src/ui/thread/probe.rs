//! What the end to end tests ask of a page inside a transcript, by the title of its frame: the value of a script in the
//! page or in the document its frame shows, which the page itself cannot reach, and a click there as a hand makes it.
//! Only a build with the `driver` feature has it.

use gpui_kit::{App, Entity, Global, SharedString, WeakEntity};
use gpui_webview::WebView;

#[cfg(target_os = "macos")]
mod mac;
#[cfg(not(target_os = "macos"))]
mod other;

#[cfg(target_os = "macos")]
use mac as platform;
#[cfg(not(target_os = "macos"))]
use other as platform;
#[cfg(not(target_os = "macos"))]
pub use other::LISTENS;

#[derive(Default)]
struct Shown(Vec<(SharedString, WeakEntity<WebView>)>);

impl Global for Shown {}

pub fn keep(name: impl Into<SharedString>, view: &Entity<WebView>, cx: &mut App) {
    let shown = &mut cx.default_global::<Shown>().0;
    shown.retain(|(_, view)| view.upgrade().is_some());
    shown.push((name.into(), view.downgrade()));
}

/// The lowest page called `name`: one above it in the thread may be made again after it.
fn view(name: &str, cx: &mut App) -> Option<Entity<WebView>> {
    let named: Vec<_> = cx.default_global::<Shown>().0.iter().filter(|(own, _)| own == name).filter_map(|(_, view)| view.upgrade()).collect();
    named.into_iter().max_by(|one, other| f32::from(one.read(cx).bounds().top()).total_cmp(&other.read(cx).bounds().top().into()))
}

/// The value of `script` as JSON, `inside` in the first frame of the page.
pub fn run(name: &str, script: &str, inside: bool, cx: &mut App) -> Option<async_channel::Receiver<Result<String, String>>> {
    platform::run(name, script, inside, cx)
}

/// Presses the left button at a point of the page, which then counts as the user's own click.
pub fn click(name: &str, x: f64, y: f64, cx: &mut App) -> Option<()> {
    platform::click(name, x, y, cx)
}

/// Turns the wheel by `by` px, down is positive, over a point of the page.
pub fn wheel(name: &str, x: f64, y: f64, by: i32, cx: &mut App) -> Option<()> {
    platform::wheel(name, x, y, by, cx)
}
