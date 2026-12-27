//! The browser tab and the floating page over the chat (`browser-*.ts*`, `floating-browser.tsx`, `agent-browsers.ts`).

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
