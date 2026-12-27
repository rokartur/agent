//! The browser tab and the floating page over the chat (`browser-*.ts*`, `floating-browser.tsx`, `agent-browsers.ts`).

mod address;
mod api;
mod capture;
mod device_bar;
mod keys;
mod menu;
pub mod prefs;
mod strip;
mod viewport;
mod views;

use ade_core::layout::Tab;

use super::unbuilt::unbuilt;

unbuilt!(
    /// A browser tab, one an agent opened included; its instance and profile are in the tab.
    Browser(tab: Tab, session: Option<String>)
);
unbuilt!(
    /// The page an agent wants seen, in a small window over the chat.
    Floating(session: String, url: String, agent: Option<String>)
);

/// Follows the pages agents open for the main window: it says `Go::AgentTabs` and `Go::FloatPage` for the session in
/// front (`agent-browsers.ts`, `open-page`).
pub fn watch(_: &mut gpui_kit::Window, _: &mut gpui_kit::App) {}

/// Closes the page of an agent whose tab the user closed.
pub fn close_agent(_id: String, _: &mut gpui_kit::Window, _: &mut gpui_kit::App) {}

/// Every profile a tab can open in, by id and name: the built-in two, then the user's (`allProfiles`).
pub fn profiles(cx: &gpui_kit::App) -> Vec<(String, gpui_kit::SharedString)> {
    prefs::get(cx).all_profiles().into_iter().map(|profile| (profile.id, profile.name.into())).collect()
}

/// A random id as `crypto.randomUUID` writes one, which the host asks of a tab.
fn uuid() -> String {
    let hex = super::random_hex();
    // The digits that name the version and the variant of a random one.
    let variant = ["8", "9", "a", "b"][usize::from(hex.as_bytes()[16]) % 4];
    format!("{}-{}-4{}-{variant}{}-{}", &hex[..8], &hex[8..12], &hex[13..16], &hex[17..20], &hex[20..])
}
