use ade_host::media::{MediaPermissions, MediaSources, Permission, WindowSource};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, SharedString, Window, div, px};

use crate::ui::desktop::capture::{self, Mode};
use crate::ui::desktop::updates::everything::{Item, Kind, Machine, Plan, Progress, Progresses, Skipped};
use crate::ui::desktop::updates::everything_dialog::{self, Phase};
use crate::ui::desktop::{Question, open_question};
use crate::ui::kit::button::Button;

pub fn page(_: &mut Window, _: &mut App) -> AnyElement {
    let buttons = ["question", "window", "recording", "saving", "ready", "ended"].map(|name| Button::new(name).label(name).on_click(move |_, window, cx| open(name, window, cx)));
    div().p(px(24.)).flex().items_start().gap(px(8.)).children(buttons).into_any_element()
}

fn open(name: &str, window: &mut Window, cx: &mut App) {
    match name {
        "question" => {
            let repository = crate::ui::desktop::prompt_link::Repository { host: "github.com".into(), path: "example/widgets".into(), url: "https://github.com/example/widgets".into() };
            open_question(&Question::MissingRepository { repository, destination: "~/widgets".into() }, |_| (), window, cx);
        }
        "ready" => drop(everything_dialog::sample(plan(), Phase::Ready, Progresses::default(), window, cx)),
        "ended" => {
            let said =
                [("provider:codex", Progress::Failed("npm is missing.".into())), ("app", Progress::Done("Ready. Restarts last.".into())), ("agent:studio", Progress::Done(SharedString::default()))];
            everything_dialog::sample(plan(), Phase::Ended, said.into_iter().map(|(id, how)| (id.into(), how)).collect(), window, cx);
        }
        _ => {
            let window_of = |(at, name): (usize, &str)| WindowSource { id: at as u32 + 1, app: name.into(), title: String::new(), label: name.into() };
            let sources = MediaSources { windows: ["Notes", "Safari"].into_iter().enumerate().map(window_of).collect(), devices: Vec::new(), notes: Vec::new() };
            let permissions = MediaPermissions { screen_recording: Permission::Denied, accessibility: Permission::Granted, microphone: None, full_disk_access: None };
            let (mode, saving) = if name == "window" { (Some(Mode::Window), None) } else { (None, Some(name == "saving")) };
            capture::sample(mode, sources, permissions, saving, window, cx);
        }
    }
}

fn plan() -> Plan {
    let item = |id: &str, kind, machine: &str, name: &'static str, from: &str, to: Option<&str>| Item {
        id: id.into(),
        kind,
        machine: machine.into(),
        name: name.into(),
        from: from.into(),
        to: to.map(Into::into),
    };
    let here = vec![item("provider:codex", Kind::Provider, "local", "@openai/codex", "0.90.0", Some("0.91.0")), item("app", Kind::App, "local", "Agent", "0.1.149", Some("0.1.150"))];
    let there = vec![item("agent:studio", Kind::Agent, "studio", "agent", "0.1.149", None)];
    Plan {
        machines: vec![Machine { id: "local".into(), label: "This computer".into(), items: here }, Machine { id: "studio".into(), label: "Studio".into(), items: there }],
        skipped: vec![Skipped { label: "box".into(), reason: "Not connected.".into() }],
    }
}
