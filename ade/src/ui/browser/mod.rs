//! The browser tab and the floating page over the chat (`browser-*.ts*`, `floating-browser.tsx`, `agent-browsers.ts`).

mod address;
mod agents;
mod api;
mod capture;
mod comment;
mod device_bar;
mod draw;
mod floating;
mod import;
mod keys;
mod menu;
pub mod prefs;
mod recording;
mod servers;
mod settings;
mod strip;
mod tab;
mod viewport;
mod views;

pub use self::agents::{close as close_agent, watch};
pub use self::floating::Floating;
pub use self::servers::ServersStatus;
pub use self::settings::settings_page;
pub use self::tab::Browser;
#[cfg(feature = "driver")]
pub use self::tab::told;

/// The window agents' tabs show in.
const MAIN: &str = ade_host::browser::automation::WINDOW;

/// Hands files to the composer of `session`, for the message the user writes next.
fn attach(session: &str, files: Vec<capture::Attachment>, cx: &mut gpui_kit::App) {
    use super::composer::attachments::{Sized, Source, attach_to_composer};
    let files = files.into_iter().map(|file| (Sized { name: file.name, size: file.data.len() as u64, kind: file.kind.into() }, Source::Bytes(file.data)));
    attach_to_composer(session, files.collect(), cx);
}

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
