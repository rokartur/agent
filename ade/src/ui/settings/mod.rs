//! The settings (`settings-*.ts*`). A page of them that another area draws comes from that area.

mod catalog;
pub mod hosts;
pub mod inheritance;
pub mod nav_model;
pub mod routes;
pub mod search;
pub mod sections;

use gpui_kit::Focusable as _;

use super::unbuilt::unbuilt;

unbuilt!(
    /// Page::Settings.
    SettingsPage(at: Option<String>)
);

impl SettingsPage {
    /// Goes to a page or a row, as `Page::Settings` names it.
    pub fn reveal(&mut self, _at: &str, window: &mut gpui_kit::Window, cx: &mut gpui_kit::Context<SettingsPage>) {
        self.focus_handle(cx).focus(window, cx);
    }
}
