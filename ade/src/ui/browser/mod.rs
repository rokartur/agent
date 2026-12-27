//! The browser tab and the floating page over the chat (`browser-*.ts*`, `floating-browser.tsx`, `agent-browsers.ts`).

mod address;
mod keys;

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
pub fn profiles(_: &gpui_kit::App) -> Vec<(String, gpui_kit::SharedString)> {
    vec![("default".into(), "Default".into()), ("incognito".into(), "Incognito".into())]
}
