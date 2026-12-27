use ade_host::updates::cli::CliStatus;
use ade_host::updates::state::initial;
use ade_host::updates::{Channel, CliUpdate, Status, UpdateState};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Window, div, px};

use crate::ui::desktop::updates::{Updates, about};
use crate::ui::palette::chip_line;

pub fn page(window: &mut Window, cx: &mut App) -> AnyElement {
    let section = window.use_keyed_state("section", cx, |_, cx| {
        let app = UpdateState { status: Status::Available, available_version: Some("0.1.150".into()), ..initial("0.1.149", Channel::Latest, None) };
        let cli = CliUpdate {
            status: CliStatus::Failed,
            program: Some("/usr/local/bin/agent".into()),
            version_before: Some("0.1.149".into()),
            version_after: Some("0.1.149".into()),
            output: vec!["agent 0.1.149".into(), "Cannot reach GitHub to check for updates.".into()],
            exit_code: Some(1),
            message: Some("agent update exited with 1: Cannot reach GitHub to check for updates.".into()),
            revision: 4,
        };
        about::sample(Updates::with(app, cli), "No update is downloaded yet.", cx)
    });
    let section = section.read(cx).clone();
    let chips = |field, names: &[&'static str], chosen| {
        chip_line(field, names.iter().map(|name| ((*name).into(), *name == chosen, Box::new(|_: &mut Window, _: &mut App| ()) as Box<dyn Fn(&mut Window, &mut App)>)).collect(), cx)
    };
    let filters = div().mt(px(24.)).child(chips("status", &["Idle", "Needs you", "Working"], "Working")).child(chips("agent", &["claude", "codex"], ""));
    div().p(px(24.)).w(px(640.)).child(section).child(filters).into_any_element()
}
