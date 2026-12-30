//! What General keeps on this device (`settings-general.tsx`): how diffs open, the sidebar's links and the details
//! card, the confirmations, what a screen reader hears, the language and the clock. At a project's scope the rows are
//! read-only, because no project overrides them.
//! Adapted from T3 Code, apps/web/src/components/settings/SettingsPanels.tsx at
//! 3f4e5a218213c8885d9fe10f2c4478829385e5fc.
//! Copyright (c) 2026 T3 Tools Inc. MIT license in ade/web/public/licenses/t3-code-MIT.txt.

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Window, div};
use jiff::civil::date;

pub(super) use super::device::restore_defaults;
use super::device::{Toggle, combo, guard, reason, toggle};
use super::layout::{Group, Row, Section};
use super::{others, sidebar};
use crate::i18n::{self, tr, tr_with};
use crate::prefs::{self, Announcements, ConfirmQuit, DiffColors, DiffLayout, TimestampFormat};
use crate::ui::kit::switch::Switch;

pub(super) fn device(read_only: bool, window: &mut Window, cx: &mut App) -> Vec<AnyElement> {
    let locked = |cx: &App| if read_only { Some(reason(cx)) } else { None };
    let sidebar_title = tr("Sidebar", cx);
    let confirm = Section::new(tr("Confirmations", cx));
    let confirm = match locked(cx) {
        Some(reason) => confirm.description(reason),
        None => confirm,
    };
    let reader = Section::new("Accessibility");
    let reader = match locked(cx) {
        Some(reason) => reader.description(reason),
        None => reader,
    };
    vec![
        Section::new(tr("Diffs", cx)).child(Group::new().children(diffs(read_only, window, cx))).into_any_element(),
        Section::new(sidebar_title).child(Group::new().children(sidebar_rows(read_only, window, cx))).into_any_element(),
        confirm.child(Group::new().id("confirmations").children(confirmations(read_only, window, cx))).into_any_element(),
        reader.child(Group::new().children(accessibility(read_only, window, cx))).into_any_element(),
        Section::new(tr("Display", cx)).child(Group::new().children(display(read_only, window, cx))).into_any_element(),
    ]
}

fn diffs(read_only: bool, window: &mut Window, cx: &mut App) -> Vec<AnyElement> {
    let now = prefs::get(cx).clone();
    let title = tr("Diff layout", cx);
    let options = vec![(DiffLayout::Stacked, tr("Unified", cx)), (DiffLayout::Split, tr("Split", cx))];
    let choice = combo(title.clone(), now.diff_layout, options, read_only, |value, cx| prefs::change(cx, |prefs| prefs.diff_layout = value));
    let layout = Row::new(title.clone()).id("diff-layout").description(tr("Stacked or side-by-side lines", cx)).control(guard(read_only, title, choice, window, cx));
    let title = tr("Diff colors", cx);
    let options = vec![(DiffColors::RedGreen, tr("Red and green", cx)), (DiffColors::BlueOrange, tr("Blue and orange", cx))];
    let choice = combo(title.clone(), now.diff_color_scheme, options, read_only, |value, cx| prefs::change(cx, |prefs| prefs.diff_color_scheme = value));
    let colors = Row::new(title.clone()).id("diff-color-scheme").description(tr("Colors for added and removed lines", cx)).control(guard(read_only, title, choice, window, cx));
    let whitespace = Toggle {
        id: "hide-whitespace-changes",
        title: "Hide whitespace changes",
        description: "Ignore whitespace when comparing files.",
        name: None,
        reset: None,
        on: |prefs| &mut prefs.diff_ignore_whitespace,
    };
    let collapsed = Toggle {
        id: "default-diff-file-state",
        title: "Collapse files by default",
        description: "Start with file names and expand files as needed.",
        name: None,
        reset: None,
        on: |prefs| &mut prefs.diff_files_collapsed,
    };
    vec![layout.into_any_element(), colors.into_any_element(), toggle(whitespace, read_only, window, cx), toggle(collapsed, read_only, window, cx)]
}

fn sidebar_rows(read_only: bool, window: &mut Window, cx: &mut App) -> Vec<AnyElement> {
    let title = tr("Navigation entries", cx);
    let entries = window.use_keyed_state("navigation", cx, |_, cx| crate::ui::sidebar::Navigation::new(cx));
    let words = tr("Choose which links appear in the sidebar. Settings always stays visible. Saved on this device.", cx);
    let entries = Row::new(title.clone()).id("navigation-entries").description(words).control(guard(read_only, title, entries, window, cx));

    // Shown by this device's choice, else by what settings.json or an organization says.
    let field = super::view(None, cx).data(cx).and_then(|view| view.pages.iter().flat_map(|page| &page.fields).find(|field| field.path == ["thread_details"]).cloned());
    let locked = field.as_ref().is_some_and(|field| field.locked);
    let shared = field.is_none_or(|field| field.value != false);
    let chosen = prefs::get(cx).thread_details;
    let shown = if locked { shared } else { chosen.unwrap_or(shared) };
    let title = tr("Thread details", cx);
    let switch = Switch::new("switch", shown).name(title.clone()).disabled(locked || read_only).on_change(|on, _, cx| prefs::change(cx, |prefs| prefs.thread_details = Some(on)));
    let words = tr("Show a card with the thread's details beside the chat.", cx);
    let details = Row::new(title.clone()).id("thread-details").description(words).managed(locked).control(guard(read_only, title, switch, window, cx));
    let details =
        if chosen.is_some() && !locked && !read_only { details.reset(tr("Reset thread details to default", cx), |_, cx| prefs::change(cx, |prefs| prefs.thread_details = None)) } else { details };

    let title = tr("Thread details items", cx);
    let items = others::details_items(window, cx);
    let words = tr("Choose and reorder the items shown in thread details.", cx);
    let items = Row::new(title.clone()).id("thread-details-items").description(words).control(guard(read_only, title, items, window, cx));
    vec![entries.into_any_element(), details.into_any_element(), items.into_any_element()]
}

fn confirmations(read_only: bool, window: &mut Window, cx: &mut App) -> Vec<AnyElement> {
    let rows = sidebar::confirmations(cx);
    // The group says why above it; its rows only take no input.
    let own = sidebar::listed(rows, cx).relative().when(read_only, |rows| rows.child(div().id("inert").absolute().inset_0().occlude().cursor_not_allowed()));
    let now = prefs::get(cx).confirm_quit;
    let title = tr("Quit shortcut", cx);
    let options = vec![(ConfirmQuit::Direct, tr("Quit immediately", cx)), (ConfirmQuit::Hold, tr("Hold or press twice", cx)), (ConfirmQuit::DoubleClick, tr("Press twice", cx))];
    let choice = combo(title.clone(), now, options, read_only, |value, cx| prefs::change(cx, |prefs| prefs.confirm_quit = value));
    let words = tr("Choose how to quit with the keyboard. The application menu always quits immediately.", cx);
    let quit = Row::new(title.clone()).id("quit-confirmation").description(words).control(guard(read_only, title, choice, window, cx));
    let quit = if now != ConfirmQuit::default() && !read_only {
        quit.reset(tr("Reset quit shortcut to default", cx), |_, cx| prefs::change(cx, |prefs| prefs.confirm_quit = Default::default()))
    } else {
        quit
    };
    let terminal = Toggle {
        id: "terminal-close-confirmation",
        title: "Terminal close confirmation",
        description: "Ask before closing terminals and stopping their running processes.",
        name: Some("Confirm terminal closing"),
        reset: Some("Reset terminal close confirmation to default"),
        on: |prefs| &mut prefs.confirm_terminal_close,
    };
    vec![own.into_any_element(), quit.into_any_element(), toggle(terminal, read_only, window, cx)]
}

/// In English on every language's page, as in the web: the catalogs have no words for it.
fn accessibility(read_only: bool, window: &mut Window, cx: &mut App) -> Vec<AnyElement> {
    let title = "Screen reader announcements";
    let options = vec![(Announcements::Status, "Status only".into()), (Announcements::Messages, "Status and messages".into()), (Announcements::Everything, "Status, messages and tools".into())];
    let choice = combo(title.into(), prefs::get(cx).screen_reader_announcements, options, read_only, |value, cx| prefs::change(cx, |prefs| prefs.screen_reader_announcements = value));
    let spoken = Row::new(title).id("screen-reader-announcements").description("Choose what to announce as a turn runs. Reasoning stays private.");
    let spoken = spoken.control(guard(read_only, title.into(), choice, window, cx));
    let titled = Toggle {
        id: "screen-reader-window-title",
        title: "Turn status in window title",
        description: "Include the active session’s progress and requests in the window title.",
        name: None,
        reset: None,
        on: |prefs| &mut prefs.screen_reader_window_title,
    };
    vec![spoken.into_any_element(), toggle(titled, read_only, window, cx)]
}

fn display(read_only: bool, window: &mut Window, cx: &mut App) -> Vec<AnyElement> {
    let usage = Toggle {
        id: "usage-limits-show-used",
        title: "Show usage consumed",
        description: "Fill usage limit bars from 0% to 100% used instead of draining the remaining allowance.",
        name: None,
        reset: Some("Reset usage limit bar direction to default"),
        on: |prefs| &mut prefs.usage_limits_show_used,
    };
    let usage = toggle(usage, read_only, window, cx);

    let title = tr("Language", cx);
    let chosen = i18n::chosen(cx);
    let options = std::iter::once((i18n::SYSTEM, tr("System default", cx))).chain(i18n::LANGUAGES.iter().map(|(code, name)| (*code, (*name).into())));
    let now = i18n::LANGUAGES.iter().map(|(code, _)| *code).find(|code| *code == chosen).unwrap_or(i18n::SYSTEM);
    let choice = combo(title.clone(), now, options.collect(), read_only, |code, cx| choose_language(Some(code.into()), cx));
    let language = Row::new(title.clone()).id("language").description(tr("System default follows your browser or OS language.", cx)).control(guard(read_only, title, choice, window, cx));
    let language = if prefs::get(cx).language.is_some() && !read_only { language.reset(tr("Reset language to default", cx), |_, cx| choose_language(None, cx)) } else { language };

    let title = tr("Time format", cx);
    let now = prefs::get(cx).timestamp_format;
    let options = vec![(TimestampFormat::Locale, tr("System default", cx)), (TimestampFormat::TwelveHour, tr("12-hour", cx)), (TimestampFormat::TwentyFourHour, tr("24-hour", cx))];
    let choice = combo(title.clone(), now, options, read_only, |value, cx| prefs::change(cx, |prefs| prefs.timestamp_format = value));
    // A quarter past three in the afternoon, which reads differently in every clock.
    let sample = date(2026, 1, 1).at(15, 15, 0, 0).to_zoned(jiff::tz::TimeZone::system()).map_or(0, |at| at.timestamp().as_millisecond() as u64);
    let sample = i18n::time_of_day(sample, false, cx);
    let time = Row::new(title.clone())
        .id("time-format")
        .description(tr("System default follows your browser or OS clock preference.", cx))
        .status(Some(tr_with("Example: {time}", &[("time", &sample)], cx)))
        .control(guard(read_only, title, choice, window, cx));
    let time = if now != TimestampFormat::Locale && !read_only {
        time.reset(tr("Reset time format to default", cx), |_, cx| prefs::change(cx, |prefs| prefs.timestamp_format = Default::default()))
    } else {
        time
    };
    vec![usage, language.into_any_element(), time.into_any_element()]
}

/// The device's own language, or none to follow the shared setting; every window speaks it at once.
fn choose_language(code: Option<String>, cx: &mut App) {
    prefs::change(cx, |prefs| prefs.language = code);
    super::start::apply_language(cx);
}
