//! Settings → About: the running version, the channel shared with the Agent CLI and a confirmation before it changes, the
//! check, and the update of the CLI that `agent serve` runs, with its output and a way to stop it
//! (`update-settings.tsx`). A button waits while its command runs.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use ade_host::updates::{Channel, Status};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, AnyView, App, Context, Div, Entity, Role, SharedString, Subscription, Task, Window, div, px};

use super::everything_dialog::open_update_everything;
use super::{CHANNELS, Updates, channel_label, check, cli_line, run_cli, set_channel, status_line, switch_notice, updates};
use crate::i18n::tr;
use crate::look::{look, mono_family, radius, text};
use crate::ui::environments::OfflineCommand;
use crate::ui::environments::parts::{sm, words, xs};
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::dialog::{Dialog, Handle, Header, body};
use crate::ui::kit::markdown::prose;
use crate::ui::kit::select::{Choice, Select};
use crate::ui::settings::policy::{linked, managed_by, policy};

/// Which of the section's commands run, the app's check or channel switch and the CLI's start or stop: their buttons wait,
/// and the other part's stay free, so Stop always answers.
struct About {
    app: bool,
    cli: bool,
    error: SharedString,
    states: Entity<Updates>,
    _changes: Subscription,
    /// Keeps "5 min ago" true.
    _clock: Task<()>,
}

impl About {
    fn new(states: Entity<Updates>, cx: &mut Context<About>) -> About {
        let clock = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(30)).await;
                if this.update(cx, |_, cx| cx.notify()).is_err() {
                    return;
                }
            }
        });
        About { app: false, cli: false, error: SharedString::default(), _changes: cx.observe(&states, |_, _, cx| cx.notify()), states, _clock: clock }
    }

    /// Runs a command of the app, one at a time.
    fn run<T: 'static>(&mut self, command: impl FnOnce(&mut App) -> Task<Result<T, String>>, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.app, true) {
            return;
        }
        self.error = SharedString::default();
        cx.notify();
        let answer = command(cx);
        cx.spawn(async move |this, cx| {
            let failure = answer.await.err().unwrap_or_default();
            let _ = this.update(cx, |this, cx| {
                (this.app, this.error) = (false, failure.into());
                cx.notify();
            });
        })
        .detach();
    }

    fn run_cli(&mut self, start: bool, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.cli, true) {
            return;
        }
        self.error = SharedString::default();
        cx.notify();
        let answer = run_cli(start, cx);
        cx.spawn(async move |this, cx| {
            answer.await;
            let _ = this.update(cx, |this, cx| {
                this.cli = false;
                cx.notify();
            });
        })
        .detach();
    }

    /// Asks before another channel is saved.
    fn pick(&mut self, channel: Channel, window: &mut Window, cx: &mut Context<Self>) {
        let state = self.states.read(cx).app.clone();
        let Some(state) = state.filter(|state| !self.app && state.channel != channel) else { return };
        let title = SharedString::from(format!("Switch to {}?", channel_label(channel)));
        let (name, notice, about) = (title.clone(), SharedString::from(switch_notice(&state, channel)), cx.weak_entity());
        let content = move |dialog: &Handle, _: &mut Window, _: &mut App| {
            let (cancels, switches, about) = (dialog.clone(), dialog.clone(), about.clone());
            let cancel = Button::new("cancel").variant(Variant::Ghost).label("Cancel").on_click(move |_, window, cx| cancels.close(window, cx));
            let switch = Button::new("switch").label("Switch").on_click(move |_, window, cx| {
                switches.close(window, cx);
                let _ = about.update(cx, |about, cx| about.run(|cx| set_channel(channel, cx), cx));
            });
            let buttons = div().flex().justify_end().gap(px(8.)).child(cancel).child(switch);
            div().child(Header::new(dialog).title(title.clone()).description(notice.clone())).child(body().child(buttons))
        };
        Dialog::new(content).name(name).open(window, cx);
    }
}

fn now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as f64
}

/// A name with a line under it, and its control on the right.
fn row(title: impl Into<SharedString>, line: impl IntoElement, control: impl IntoElement, cx: &App) -> Div {
    let words = div().flex().flex_col().gap(px(2.)).min_w_0().child(text(div(), 500, 14., 20.).child(title.into())).child(sm().text_color(look(cx).text_secondary).child(line));
    div().flex().items_start().justify_between().gap(px(16.)).child(words).child(div().flex_none().child(control))
}

impl Render for About {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (state, cli) = (self.states.read(cx).app.clone(), self.states.read(cx).cli.clone());
        let current = state.as_ref().map_or(Channel::Latest, |state| state.channel);
        let status = state.as_ref().map(|state| state.status);
        let busy = matches!(status, Some(Status::Checking | Status::Downloading | Status::Verifying | Status::Installing));
        let allowed = policy(cx).map(|policy| policy.channels);
        let may = |channel: Channel| allowed.as_ref().is_none_or(|channels| channels.contains(&channel));

        let version = div()
            .flex()
            .flex_col()
            .gap(px(2.))
            .child(text(div(), 500, 14., 20.).child("Version"))
            .child(sm().text_color(look(cx).text_secondary).child(format!("Agent {}", state.as_ref().map(|state| state.current_version.as_str()).unwrap_or_default())));

        let about = cx.weak_entity();
        let channels = Select::new("update-channel", "Update channel", channel_label(current))
            .options(CHANNELS.map(|(channel, label, _)| Choice::new(label, label).disabled(!may(channel))))
            .disabled(!CHANNELS.iter().any(|(channel, ..)| *channel != current && may(*channel)))
            .on_change(move |label, window, cx| {
                if let Some((channel, ..)) = CHANNELS.iter().find(|(_, name, _)| *name == label.as_ref()) {
                    let _ = about.update(cx, |about, cx| about.pick(*channel, window, cx));
                }
            });
        let says = state.as_ref().and_then(|state| CHANNELS.iter().find(|(channel, ..)| *channel == state.channel)).map_or("", |(.., says)| says);
        let managed = allowed.as_ref().filter(|channels| channels.len() < CHANNELS.len()).and_then(|_| managed_by(window, cx));
        let mut channel = row("Update channel", says, channels, cx);
        if let Some(managed) = managed {
            channel = div().flex().flex_col().gap(px(2.)).child(channel).child(sm().child(managed));
        }

        let line = status_line(state.as_ref(), now());
        let line = div().id("update-status").role(Role::Status).aria_label(line.clone()).child(linked("update-status-words", line, cx));
        let checks = Button::new("check")
            .variant(Variant::Secondary)
            .size_of(Size::Sm)
            .label("Check for updates")
            .disabled(status.is_none_or(|status| status == Status::Disabled) || busy || self.app)
            .loading(status == Some(Status::Checking))
            .on_click(cx.listener(|this, _, _, cx| this.run(check, cx)));

        let (said, running) = cli_line(cli.as_ref());
        let offline = OfflineCommand::of(&said).filter(|_| !running);
        let said = div().id("cli-update-status").role(Role::Status).aria_label(said.clone()).child(linked("cli-update-words", said, cx));
        let runs = Button::new("cli")
            .variant(if running { Variant::Ghost } else { Variant::Secondary })
            .size_of(Size::Sm)
            .label(if running { "Stop" } else { "Update CLI" })
            .disabled(self.cli)
            .on_click(cx.listener(move |this, _, _, cx| this.run_cli(!running, cx)));
        let output = cli.map(|cli| cli.output.join("\n")).filter(|output| !output.is_empty()).map(|output| {
            let (family, muted) = (mono_family(cx), look(cx).surface_muted);
            xs().id("cli-output").role(Role::Group).aria_label("agent update output").max_h(px(160.)).overflow_y_scroll().rounded(radius::MD).bg(muted).p(px(8.)).font_family(family).child(words(
                "cli-output-words",
                output,
                cx,
            ))
        });

        let everything = Button::new("everything").variant(Variant::Secondary).size_of(Size::Sm).label(tr("Update everything…", cx)).on_click(|_, _, cx| open_update_everything(cx));
        let every = prose(tr("This app, the Agent CLI, provider CLIs and agent on your other computers.", cx), 14., 20., look(cx).text_secondary).pretty();
        let error =
            (!self.error.is_empty()).then(|| sm().id("error").role(Role::Alert).aria_label(self.error.clone()).text_color(look(cx).danger).child(linked("error-words", self.error.clone(), cx)));
        div()
            .id("about-updates")
            .role(Role::Region)
            .aria_label("About")
            .flex()
            .flex_col()
            .gap(px(16.))
            .child(version)
            .child(channel)
            .child(row("Updates", line, checks, cx))
            .child(div().flex().flex_col().gap(px(8.)).child(row("Agent CLI", said, runs, cx)).children(offline).children(output))
            .child(row(tr("Update everything", cx), every, everything, cx))
            .children(error)
    }
}

/// The section, for the About page of the settings.
pub fn section(window: &mut Window, cx: &mut App) -> AnyElement {
    window
        .use_keyed_state("about-updates", cx, |_, cx| {
            let states = updates(cx);
            About::new(states, cx)
        })
        .into_any_element()
}

/// The section with these states and this error, for the comparison with the web.
pub fn sample(states: Updates, error: &'static str, cx: &mut App) -> AnyView {
    let states = cx.new(|_| states);
    cx.new(|cx| {
        let mut about = About::new(states, cx);
        about.error = error.into();
        about
    })
    .into()
}

#[cfg(test)]
mod tests {
    use ade_host::updates::cli::CliStatus;
    use ade_host::updates::{CliUpdate, UpdateState};
    use gpui_kit::TestAppContext;

    use super::super::super::stage::{press, says, stage, until, wait};
    use super::super::tests::at;
    use super::*;

    #[gpui_kit::test]
    fn the_section_says_how_the_app_and_the_cli_stand_and_asks_before_a_switch(cx: &mut TestAppContext) {
        let (_stage, cx) = stage(cx, Vec::new(), |app, root| assert!(app.manage(ade_host::updates::init(app, root, false))), |_, cx| Some(cx.new(|cx| About::new(updates(cx), cx)).into()));
        let states = cx.update(|_, cx| updates(cx));
        until(cx, |cx| states.read_with(cx, |states, _| states.cli.is_some()));
        states.update(cx, |states, cx| {
            states.app = Some(UpdateState { available_version: Some("0.1.150".into()), ..at(Status::Available) });
            let line = "Installing agent 0.1.150".to_string();
            states.cli = Some(CliUpdate {
                status: CliStatus::Running,
                program: None,
                version_before: Some("0.1.149".into()),
                version_after: None,
                output: vec![line],
                exit_code: None,
                message: None,
                revision: 1,
            });
            cx.notify();
        });
        for line in ["Agent 0.1.149", "Agent 0.1.150 is available.", "Updating the agent CLI from 0.1.149…", "Installing agent 0.1.150", "Stop", "Releases only."] {
            assert!(says(line, cx), "{line}");
        }
        press("Update channel", cx);
        cx.simulate_keystrokes("down enter");
        until(cx, |cx| says("Switch to Pre-release?", cx));
        press("Cancel", cx);
        wait(cx, 500);
        assert!(!says("Switch to Pre-release?", cx) && says("Releases only.", cx));
    }
}
