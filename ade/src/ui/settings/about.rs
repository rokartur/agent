//! Settings → About: the version and its updates, the `agent` command, the welcome page and the notices of what the app
//! is made with (`desktop-cli-row.tsx`, `settings-licenses.tsx`).
//! Adapted from T3 Code, apps/web/src/components/settings/CliCommandSettingsRow.tsx, OpenSourceLicenses.tsx and
//! SettingsPanels.tsx at 3f4e5a218213c8885d9fe10f2c4478829385e5fc.
//! Copyright (c) 2026 T3 Tools Inc. MIT license in ade/web/public/licenses/t3-code-MIT.txt.

use std::time::Duration;

use ade_host::desktop::{CliCommandState, desktop_cli_add_to_path, desktop_cli_install, desktop_cli_state, desktop_cli_uninstall};
use gpui_kit::base::motion::{Transition, transition};
use gpui_kit::component::scroll::ScrollbarAxis;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Role, Transformation, Window, div, percentage, px};

use super::layout::{Group, Row, Section, anchor, block, follow, hairline, press};
use super::{Place, others};
use crate::i18n::{tr, tr_with};
use crate::look::{look, radius, text};
use crate::query::{self, Held};
use crate::ui::icons::icon;
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::motion;
use crate::ui::kit::scroll_area::ScrollArea;
use crate::ui::kit::toast_stack::{self, Toast};
use crate::{PRODUCT, host};

pub(super) fn rows(place: &Place, window: &mut Window, cx: &mut App) -> Vec<AnyElement> {
    let updates = others::update_settings(place, window, cx);
    let command = cli_row(window, cx);
    let welcome = others::welcome_page(place, window, cx);
    let welcome = block(window, cx).child(welcome);
    let welcome = anchor(welcome, "welcome-page", window, cx).into_any_element();
    let app = Section::new(tr("App", cx)).id("about").child(updates).child(Group::new().children(command).child(welcome));
    let to = place.clone();
    let view = Button::new("view licenses").variant(Variant::Secondary).size_of(Size::Sm).label(tr("View licenses", cx)).on_click(move |_, window, cx| to.open("open-source-licenses", window, cx));
    let words = tr_with("Notices for dependencies, assets, and optional tools used by {app}.", &[("app", &PRODUCT)], cx);
    let licenses = Row::new(tr("Open source licenses", cx)).id("open-source-licenses").description(words).control(view);
    let legal = Section::new(tr("Legal", cx)).id("legal").child(Group::new().child(licenses));
    vec![app.into_any_element(), legal.into_any_element()]
}

// --- The `agent` command ------------------------------------------------------------------------------------------

const CLI: &str = "desktop-cli";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    Install,
    Uninstall,
    AddToPath,
}

/// What the row says about the command, in T3 Code's words with `agent` for `t3`.
fn describe(state: &CliCommandState) -> String {
    if !state.supported {
        return state.reason.clone().unwrap_or_default();
    }
    if let Some(other) = &state.shadowed_by {
        return format!("Another agent at {other} runs first in a new terminal. Remove it to use Agent's.");
    }
    let Some(installed) = &state.installed_path else {
        return match &state.existing {
            Some(existing) => format!("The agent command is already installed at {} (version {}). Agent leaves it in place and adds no second one.", existing.path, existing.version),
            None if state.bundled => "Run Agent's CLI as `agent` from any terminal.".into(),
            None => "Run Agent's CLI as `agent` from any terminal. This copy of Agent does not include the CLI, so there is nothing to install here: use the install command in the README.".into(),
        };
    };
    match &state.path_setup {
        _ if state.on_path => format!("Installed at {installed}. Open a new terminal to use it."),
        Some(setup) if setup.added => format!("Installed at {installed} and added to PATH in {}. Open a new terminal to use it.", setup.file),
        Some(_) => format!("Installed at {installed}, which is not on your PATH yet."),
        None => format!("Installed at {installed}, which is not on your PATH yet. Add its folder to your PATH to run `agent`."),
    }
}

/// Whether Add to PATH shows, and what the main button does and whether it can.
fn buttons(state: &CliCommandState) -> (bool, Option<(Action, bool)>) {
    if !state.supported {
        return (false, None);
    }
    if state.installed_path.is_some() {
        return (state.path_setup.as_ref().is_some_and(|setup| !setup.added), Some((Action::Uninstall, true)));
    }
    // Nothing to link, or a command of someone else's that the app does not replace.
    (false, Some((Action::Install, state.bundled && state.shadowed_by.is_none() && state.existing.is_none())))
}

fn change(action: Action, window: &mut Window, cx: &mut App) {
    let made = host::call(
        move |app| async move {
            match action {
                Action::Install => desktop_cli_install(app).await,
                Action::Uninstall => desktop_cli_uninstall(app).await,
                Action::AddToPath => desktop_cli_add_to_path(app).await,
            }
        },
        cx,
    );
    window
        .spawn(cx, async move |cx| {
            let made = made.await;
            let _ = cx.update(|window, cx| match made {
                Ok(state) => query::set(CLI, state, cx),
                Err(error) => {
                    let title = match action {
                        Action::Install => "Could not install agent",
                        Action::Uninstall => "Could not remove agent",
                        Action::AddToPath => "Could not add agent to PATH",
                    };
                    toast_stack::show(Toast::error(title).description(error), window, cx);
                    // What the command did before it failed shows.
                    query::invalidate(CLI, cx);
                }
            });
        })
        .detach();
}

fn cli_row(window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    let held: Held<CliCommandState> = query::query(CLI, desktop_cli_state, cx);
    follow(&held, window, cx);
    let state = held.data(cx).cloned().filter(|state| state.supported || state.reason.is_some())?;
    let busy = held.read(cx).loading;
    let (path, main) = buttons(&state);
    let row = Row::new("CLI command").id("cli-command").description(describe(&state));
    let Some((action, able)) = main else { return Some(row.into_any_element()) };
    let button = |id: &'static str, label: &'static str| Button::new(id).variant(Variant::Secondary).size_of(Size::Sm).label(label);
    let path = path.then(|| button("path", "Add to PATH").disabled(busy).on_click(|_, window, cx| change(Action::AddToPath, window, cx)));
    let main = button("main", if action == Action::Install { "Install" } else { "Remove" }).disabled(busy || !able).on_click(move |_, window, cx| change(action, window, cx));
    Some(row.control(div().flex().gap(px(8.)).children(path).child(main)).into_any_element())
}

// --- The notices --------------------------------------------------------------------------------------------------

struct Notice {
    name: &'static str,
    license: &'static str,
    /// What the app takes from it.
    usage: &'static str,
    text: &'static str,
}

const NOTICES: [Notice; 4] = [
    Notice { name: "T3 Code", license: "MIT", usage: "Parts of the interface are adapted from T3 Code.", text: include_str!("../../../web/public/licenses/t3-code-MIT.txt") },
    Notice { name: "lucide-static", license: "ISC", usage: "Icons.", text: include_str!("../../../web/public/licenses/lucide-static.txt") },
    Notice { name: "transcribe.cpp", license: "MIT", usage: "Runs the local speech models.", text: include_str!("../../../web/public/licenses/transcribe-cpp.txt") },
    Notice { name: "audio.cpp", license: "Apache-2.0, GPL-3.0", usage: "Runs the local voices, once one is downloaded.", text: include_str!("../../../web/public/licenses/audio-cpp.txt") },
];

pub(super) fn licenses(window: &mut Window, cx: &mut App) -> Vec<AnyElement> {
    let open = window.use_keyed_state("notice", cx, |_, _| None::<usize>);
    let inset = super::layout::Frame::of(window, cx).inset;
    let line = hairline(cx);
    let items: Vec<_> = NOTICES
        .iter()
        .enumerate()
        .map(|(at, notice)| {
            let shown = *open.read(cx) == Some(at);
            let open = open.clone();
            let turn = transition(
                gpui_kit::ElementId::from(("notice turn", at)),
                if shown { 0.25 } else { 0. },
                Transition::new(Duration::from_millis(150)).easing(motion::easing([0.2, 0., 0., 1.])),
                window,
                cx,
            );
            let (muted, border, sunken, mono) = {
                let look = look(cx);
                (look.text_muted, look.border, look.surface_muted, look.mono.clone())
            };
            let head = press(("notice", at), format!("{} {}", notice.name, notice.license), radius::MD, 1., window, cx);
            let head = text(head, 400, 14., 20.)
                .w_full()
                .min_w_0()
                .justify_start()
                .gap(px(8.))
                .aria_expanded(shown)
                .on_click(move |_, _, cx| {
                    open.update(cx, |open, cx| {
                        *open = (*open != Some(at)).then_some(at);
                        cx.notify();
                    })
                })
                .child(div().flex_none().text_color(muted).child(icon("chevron-right", 14.).transform(Transformation::rotate(percentage(turn)))))
                .child(div().min_w_0().truncate().font_weight(gpui_kit::FontWeight::MEDIUM).child(notice.name))
                .child(text(div(), 400, 11., 16.).flex_none().rounded_full().border_1().border_color(border).px(px(6.)).text_color(muted).child(notice.license));
            let body = shown.then(|| {
                let words = text(div(), 400, 11., 16.5).p(px(12.)).font(mono).child(notice.text);
                div().ml(px(22.)).mt(px(8.)).rounded(radius::LG).bg(sunken).overflow_hidden().child(ScrollArea::plain(("notice text", at), ScrollbarAxis::Vertical).max_h(px(288.)).child(words))
            });
            div()
                .id(("license", at))
                .role(Role::ListItem)
                .px(px(inset))
                .py(px(12.))
                .when(at > 0, |item| item.border_t_1().border_color(line))
                .child(head)
                .child(text(div(), 400, 12., 18.).ml(px(22.)).mt(px(4.)).text_color(muted).child(tr(notice.usage, cx)))
                .children(body)
        })
        .collect();
    vec![Section::new(tr("Third-party notices", cx)).child(Group::new().child(div().id("notices").role(Role::List).children(items))).into_any_element()]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn installed() -> CliCommandState {
        CliCommandState { supported: true, installed_path: Some("/usr/local/bin/agent".into()), bundled: true, ..CliCommandState::default() }
    }

    #[test]
    fn the_row_offers_what_the_command_s_state_allows() {
        let free = CliCommandState { supported: true, bundled: true, ..CliCommandState::default() };
        assert_eq!(buttons(&free), (false, Some((Action::Install, true))));
        assert_eq!(buttons(&CliCommandState { bundled: false, ..free.clone() }), (false, Some((Action::Install, false))));
        assert_eq!(buttons(&CliCommandState { shadowed_by: Some("/opt/agent".into()), ..free }), (false, Some((Action::Install, false))));
        assert_eq!(buttons(&installed()), (false, Some((Action::Uninstall, true))));
        assert_eq!(buttons(&CliCommandState::default()), (false, None));
    }

    #[test]
    fn the_row_says_where_the_command_is() {
        assert_eq!(describe(&CliCommandState { on_path: true, ..installed() }), "Installed at /usr/local/bin/agent. Open a new terminal to use it.");
        assert!(describe(&installed()).ends_with("Add its folder to your PATH to run `agent`."));
        assert_eq!(describe(&CliCommandState { reason: Some("Not here.".into()), ..CliCommandState::default() }), "Not here.");
    }
}
