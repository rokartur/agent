//! The keymap: the commands, `keybindings.json`, what a key runs where, the shortcut sheet and its settings
//! (`keys*.ts*`, `hotkeys.ts`, `panel-keys.ts`, `shortcuts.tsx`).
//!
//! # A window
//!
//! `install(window, cx)` once: from then on every key press of the window is decided here, before the focused view sees
//! it. A press that is a command's goes out as `nav::go(Go::Command(id), …)` and no further; every other press goes on
//! untouched. The window tells what only it knows, as often as it changes:
//!
//! - `values(window, [("rightPanelOpen", true)], cx)` for the conditions of the rules: `rightPanelOpen`, `terminalOpen`,
//!   `previewOpen`, `multipleThreads`, `draftThreadRoute`, `turnRunning`, `usagePageOpen`, `modelPickerOpen`. A name
//!   never said is false. A name said here wins over the focus.
//! - `skip(window, ["ade::Quit"], cx)` for the commands it does by itself or not at all: their keys go on untouched, and
//!   no other command takes them. For a key it holds, as Quit's, its own key listener asks `pressing("ade::Quit", cx)`.
//! - `offer_undo(window, on, cx)` while the sidebar offers to undo a thread action, and `release_undo(window, cx)` when
//!   a text field changes without a key press, as by dictation.
//!
//! # A view
//!
//! Where a key works depends on the focus, read from the `key_context` of the focused element and those around it:
//!
//! - `Terminal`, `Editor` (the file editor), `Browser` (a browser tab, its address field too), `Diff`, `Preview` (a file
//!   or HTML preview), `Composer` (the message field, not the form around it; with `ComposerEmpty` while it is empty).
//! - `Thread` on the scrolling log alone: it counts only as the innermost context, so that a button inside a row has its
//!   own keys. A focusable element inside the log needs a context of its own for that.
//! - `Input` on whatever takes text; the kit's fields have it.
//! - `Overlay` (the kit's dialogs and popovers), `Menu`, `Select`, `Combobox`, `List`, `Tree`: the plain keys and escape
//!   are theirs, and Ctrl+C backs out of the first two. The kit's controls have them.
//! - Views with a key of their own that a command has too: `CliTurn` (a message field during a turn of the CLI: Ctrl+B),
//!   `CliHistory` (one that searches the CLI's history: Ctrl+R), `CliWorktree` (Mod+Shift+B), `SavedSessions` (Ctrl+A, B,
//!   D, P and R), `ModelRow` and `VoiceModels` (Mod+D), `SideQuestion` (Ctrl+C).
//!
//! `hint(command, cx)` is a command's key for a tooltip or a menu.
//!
//! gpui calls the first key listener in the capture phase even for a press taken here, so a `capture_key_down` must not
//! assume that every press it hears is still free.

mod commands;
mod dispatch;
mod file;
mod press;
mod rules;
pub mod settings;
mod settings_model;
mod sheet;

use std::collections::{BTreeMap, HashMap};
use std::rc::{Rc, Weak};

use ade_host::keybindings::KeyFile;
use gpui_kit::base::{Root, TextSelection};
use gpui_kit::prelude::*;
use gpui_kit::{AnyWindowHandle, App, Entity, FocusHandle, Global, Keystroke, KeystrokeEvent, SharedString, Subscription, Window, WindowId};

use self::dispatch::{Decision, Focus, Keyboard, Undo, backs_out};
pub use self::press::Press;
#[cfg(feature = "driver")]
pub use self::press::sent;
use self::rules::{Context, KeyState};
pub use self::rules::{Spec, Stroke};
use super::kit::toast_stack::{self, Toast};
use super::kit::{dialog, overlay};
use super::nav::{self, Go};
use crate::{prefs, query};

const MAC: bool = cfg!(target_os = "macos");

/// A command by its id, the one `keybindings.json` names: `ade::NewSession`, or `script.<id>.run` of a project.
pub type Command = SharedString;

struct Keys {
    file: query::Held<KeyFile>,
    /// What the file last held, None before it was read.
    read: Option<Rc<KeyFile>>,
    /// The rules in force over the defaults, and over those with the navigation keys of 0.1.138.
    states: [Rc<KeyState>; 2],
    windows: HashMap<WindowId, WindowKeys>,
    /// The press being dispatched, or the last one.
    now: Press,
    /// It went to a command or to a view that `take`s its keys.
    taken: bool,
}

impl Global for Keys {}

struct WindowKeys {
    values: BTreeMap<SharedString, bool>,
    skip: Vec<Command>,
    undo: Undo,
    recorder: Option<Weak<Heard>>,
    sheet: Option<dialog::Handle>,
    handle: AnyWindowHandle,
    /// The problem of the file a toast told of last.
    warned: Option<String>,
    _activation: Entity<Activation>,
}

struct Activation(#[allow(dead_code)] Subscription);

/// Decides the key presses of `window` from now on.
pub fn install(window: &mut Window, cx: &mut App) {
    if !cx.has_global::<Keys>() {
        start(cx);
    }
    let id = window.window_handle().window_id();
    if cx.global::<Keys>().windows.contains_key(&id) {
        return;
    }
    let activation = cx.new(|cx| {
        Activation(cx.observe_window_activation(window, move |_, window, cx| {
            // A press meant for another app is not to be recorded, and a file saved there may have been missed.
            if window.is_window_active() {
                file::reload(cx);
            } else if let Some(heard) = cx.global_mut::<Keys>().windows.get_mut(&id).and_then(|keys| keys.recorder.take()).and_then(|heard| heard.upgrade()) {
                heard(Recorded::Cancelled, window, cx);
            }
        }))
    });
    let keys = WindowKeys { values: BTreeMap::new(), skip: Vec::new(), undo: Undo::default(), recorder: None, sheet: None, handle: window.window_handle(), warned: None, _activation: activation };
    cx.global_mut::<Keys>().windows.insert(id, keys);
    warn(cx);
}

fn start(cx: &mut App) {
    let file = file::held(cx);
    let states = [false, true].map(|navigation| Rc::new(file::state(None, commands::context(MAC, navigation))));
    cx.observe(&file, |_, cx| changed(cx)).detach();
    cx.set_global(Keys { file, read: None, states, windows: HashMap::new(), now: Press::default(), taken: false });
    cx.intercept_keystrokes(heard).detach();
    cx.on_window_closed(|cx, id| drop(cx.global_mut::<Keys>().windows.remove(&id))).detach();
    press::listen();
    // The file may have been read before, by whoever asked first.
    changed(cx);
}

fn changed(cx: &mut App) {
    let keys = cx.global::<Keys>();
    let Some(file) = keys.file.data(cx).filter(|file| keys.read.as_ref() != Some(*file)).cloned() else { return };
    let states = [false, true].map(|navigation| Rc::new(file::state(Some(&file), commands::context(MAC, navigation))));
    let keys = cx.global_mut::<Keys>();
    (keys.read, keys.states) = (Some(file), states);
    crate::host::set_menu(cx);
    cx.refresh_windows();
    warn(cx);
}

/// Says in each window why keybindings.json cannot be used as written, with a way to open it (`keys-warning.tsx`).
fn warn(cx: &mut App) {
    let Some(state) = state(cx) else { return };
    let windows = cx.global_mut::<Keys>().windows.values_mut();
    let due: Vec<_> = windows.filter_map(|keys| Some((keys.handle, file::warning(state.issues(), &mut keys.warned)?))).collect();
    for (window, message) in due {
        cx.defer(move |cx| {
            let toast = Toast::warning("Invalid keybindings configuration").id("keybindings-config").description(message);
            let _ = window.update(cx, |_, window, cx| toast_stack::show(toast.action("Open keybindings.json", |_, window, cx| settings::open_file(window, cx)), window, cx));
        });
    }
}

fn of_window<R>(window: &mut Window, cx: &mut App, act: impl FnOnce(&mut WindowKeys) -> R) -> R {
    install(window, cx);
    let id = window.window_handle().window_id();
    act(cx.global_mut::<Keys>().windows.get_mut(&id).expect("the window is installed"))
}

/// Says what only the window knows, for the conditions of the rules; what it said before under other names stays.
pub fn values(window: &mut Window, values: impl IntoIterator<Item = (&'static str, bool)>, cx: &mut App) {
    of_window(window, cx, |keys| keys.values.extend(values.into_iter().map(|(name, value)| (name.into(), value))));
}

/// The commands whose keys the window leaves alone from now on, in place of those named before.
pub fn skip<C: Into<Command>>(window: &mut Window, commands: impl IntoIterator<Item = C>, cx: &mut App) {
    of_window(window, cx, |keys| keys.skip = commands.into_iter().map(Into::into).collect());
}

/// Whether the sidebar offers to undo a thread action; each new offer has the undo key first, in a text field too.
pub fn offer_undo(window: &mut Window, on: bool, cx: &mut App) {
    of_window(window, cx, |keys| keys.undo.offer(on));
}

/// Text changed without a key press: the field's undo is its own again.
pub fn release_undo(window: &mut Window, cx: &mut App) {
    let id = window.window_handle().window_id();
    if cx.has_global::<Keys>()
        && let Some(keys) = cx.global_mut::<Keys>().windows.get_mut(&id)
    {
        keys.undo.release();
    }
}

pub(in crate::ui) fn context(cx: &App) -> &'static Context {
    commands::context(MAC, prefs::get(cx).ade_navigation_keys)
}

/// `keybindings.json`'s rules in force and what cannot be used of the file; None before the first window is installed.
pub(in crate::ui) fn state(cx: &App) -> Option<Rc<KeyState>> {
    Some(cx.try_global::<Keys>()?.states[usize::from(prefs::get(cx).ade_navigation_keys)].clone())
}

/// The commands of the window, with their titles in English.
pub fn commands(cx: &App) -> &'static [Spec] {
    &context(cx).commands
}

/// Every key of a command under the user's `keybindings.json`, the one a hint shows first.
pub fn strokes(command: &str, cx: &App) -> Vec<Stroke> {
    state(cx).map(|state| rules::strokes_of(&state.rules, command)).unwrap_or_default()
}

/// The key of a command as a hint shows it, None for one without.
pub fn hint(command: &str, cx: &App) -> Option<SharedString> {
    strokes(command, cx).first().map(|stroke| rules::label(stroke, MAC).into())
}

/// The command that does the same as an item of the application menu (`ade_host::desktop::menu::Action::name`).
pub fn menu_command(item: &str) -> Option<&'static str> {
    Some(match item {
        "settings" => "ade::OpenSettings",
        "paste-as-text" => "desktop::PasteAsText",
        "reload" => "desktop::Reload",
        "force-reload" => "desktop::ForceReload",
        "custom-frontend" => "desktop::CustomFrontend",
        "restore-frontend" => "desktop::RestoreFrontend",
        "zoom-reset" => "desktop::ZoomReset",
        "zoom-in" => "desktop::ZoomIn",
        "zoom-out" => "desktop::ZoomOut",
        "toggle-full-screen" => "desktop::ToggleFullScreen",
        "quit" => "ade::Quit",
        _ => return None,
    })
}

/// The key the application menu shows for a command, as gpui writes a keystroke. The menu stands before the first window
/// is installed, with the default keys.
pub fn menu_key(command: &str, cx: &App) -> Option<String> {
    let first = match state(cx) {
        Some(state) => rules::strokes_of(&state.rules, command).into_iter().next(),
        None => context(cx).defaults_of(command).into_iter().next().map(|rule| rule.stroke),
    };
    first.map(|stroke| rules::dash_key(&stroke, "cmd"))
}

/// Whether the key press being dispatched is `command`'s first key, for a window that skips the command and does it by
/// itself, as Quit's hold.
pub fn pressing(command: &str, cx: &App) -> bool {
    let first = strokes(command, cx).into_iter().next();
    first.is_some_and(|stroke| cx.global::<Keys>().now.matches(&stroke))
}

/// The key press being dispatched is the view's: nothing else gets it. A view whose keys come before those of the text
/// field in it hears them through `cx.intercept_keystrokes`, which calls every view in turn, so each asks `taken` first.
pub fn take(cx: &mut App) {
    if cx.has_global::<Keys>() {
        cx.global_mut::<Keys>().taken = true;
        // What is deferred runs once the press has been dispatched.
        cx.defer(|cx| cx.global_mut::<Keys>().taken = false);
    }
    cx.stop_propagation();
}

/// Whether an input method still has the key. The engine says so of any key without a character; Enter and Tab may come
/// without one and are whole.
pub fn composing(stroke: &Keystroke) -> bool {
    !matches!(stroke.key.as_str(), "enter" | "tab") && stroke.is_ime_in_progress()
}

type Pressed = Rc<dyn Fn(&Keystroke, &mut Window, &mut App) -> bool>;

struct Inside {
    pressed: Pressed,
    _heard: Subscription,
}

/// Hands the keys pressed inside `root` to `pressed` before a field there takes them; it answers whether the key was
/// its own.
pub fn inside(root: &FocusHandle, pressed: impl Fn(&Keystroke, &mut Window, &mut App) -> bool + 'static, window: &mut Window, cx: &mut App) {
    let pressed: Pressed = Rc::new(pressed);
    let (root, first) = (root.clone(), pressed.clone());
    let keys = window.use_keyed_state("keys", cx, |_, cx| {
        let this = cx.weak_entity();
        let heard = cx.intercept_keystrokes(move |event, window, cx| {
            let Some(pressed) = this.read_with(cx, |keys: &Inside, _| keys.pressed.clone()).ok() else { return };
            if !composing(&event.keystroke) && root.contains_focused(window, cx) && pressed(&event.keystroke, window, cx) {
                cx.stop_propagation();
            }
        });
        Inside { pressed: first, _heard: heard }
    });
    keys.update(cx, |keys, _| keys.pressed = pressed);
}

/// Whether the key press being dispatched is a command's or another view's already.
pub fn taken(cx: &App) -> bool {
    cx.try_global::<Keys>().is_some_and(|keys| keys.taken)
}

/// Whether the key press being dispatched repeats a key that is held down.
pub fn held(cx: &App) -> bool {
    cx.try_global::<Keys>().is_some_and(|keys| keys.now.held)
}

/// Whether the application menu's action comes from a key press the keymap knew and left to the focused view, which the
/// menu must not run then.
pub fn left_to_the_view() -> bool {
    press::was_left()
}

// --- The recorder ------------------------------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub enum Recorded {
    /// A key as `keybindings.json` writes it.
    Key(String),
    /// Backspace or delete: the command is to have no key.
    Cleared,
    /// Escape, tab, or the window lost the keyboard.
    Cancelled,
}

type Heard = dyn Fn(Recorded, &mut Window, &mut App);

/// Records while it is held.
pub struct Recording(#[allow(dead_code)] Rc<Heard>);

/// The next key press goes to `heard` instead of a command, until the answer is dropped.
pub fn record(window: &mut Window, cx: &mut App, heard: impl Fn(Recorded, &mut Window, &mut App) + 'static) -> Recording {
    let heard: Rc<Heard> = Rc::new(heard);
    of_window(window, cx, |keys| keys.recorder = Some(Rc::downgrade(&heard)));
    Recording(heard)
}

fn recorded(press: &Press) -> Option<Recorded> {
    let plain = !(press.ctrl || press.alt || press.meta);
    match press.place.as_str() {
        _ if press.held || press.composing => None,
        "tab" if plain => Some(Recorded::Cancelled),
        "escape" if plain && !press.shift => Some(Recorded::Cancelled),
        "backspace" | "delete" if plain && !press.shift => Some(Recorded::Cleared),
        _ => Some(Recorded::Key(press.recorded())),
    }
}

// --- A key press -------------------------------------------------------------------------------------------------

fn heard(event: &KeystrokeEvent, window: &mut Window, cx: &mut App) {
    let id = window.window_handle().window_id();
    // A modifier let go alone is a keystroke of gpui's, but no press.
    if event.keystroke.is_modifier_key() || overlay::answered(cx) || !cx.global::<Keys>().windows.contains_key(&id) {
        return;
    }
    let press = press::current(&event.keystroke);
    let focus = Focus(&event.context_stack);
    let (state, context) = (state(cx).expect("the window is installed"), context(cx));
    let modal = window.root::<Root>().flatten().is_some() && dialog::any_open(window, cx);
    let keys = cx.global_mut::<Keys>();
    keys.now = press.clone();
    let here = keys.windows.get_mut(&id).expect("the window is installed");
    if let Some(heard) = here.recorder.as_ref().and_then(Weak::upgrade) {
        if let Some(recorded) = recorded(&press) {
            // Tab moves on to the next control as it always does.
            if press.place != "tab" || recorded != Recorded::Cancelled {
                take(cx);
            }
            heard(recorded, window, cx);
        } else {
            take(cx);
        }
        return;
    }
    let keyboard = Keyboard { rules: &state.rules, spec: &|id| context.spec(id), mac: MAC, focus, values: &here.values, skip: &here.skip, modal };
    let decision = keyboard.decide(&press, &mut here.undo);
    // Off macOS Ctrl+C is copy, and the engine does not tell whether a field has a selection.
    let copies = !MAC && keyboard.focus.is_in(&["Input"]);
    if backs_out(&press, &keyboard.focus) && !copies && !TextSelection::has_selection(window, cx) {
        take(cx);
        if !press.held {
            window.defer(cx, |window, cx| {
                window.dispatch_keystroke(Keystroke::parse("escape").expect("escape is a key"), cx);
            });
        }
        return;
    }
    match decision {
        Decision::Unknown | Decision::Skipped => {}
        Decision::Left => press::leave(),
        Decision::Taken(command) => {
            take(cx);
            if let Some(command) = command {
                nav::go(Go::Command(command), window, cx);
            }
        }
    }
}

/// Shows the sheet of keyboard shortcuts, once.
pub fn sheet(window: &mut Window, cx: &mut App) {
    let shown = of_window(window, cx, |keys| keys.sheet.clone());
    if shown.is_none_or(|sheet| !sheet.is_open(cx)) {
        let sheet = sheet::open(window, cx);
        of_window(window, cx, |keys| keys.sheet = Some(sheet));
    }
}

/// Shows `text` as what keybindings.json holds, for a piece that is held against the web's.
#[cfg(feature = "driver")]
pub fn pretend(path: &'static str, text: &'static str, window: &mut Window, cx: &mut App) {
    install(window, cx);
    if file::path(cx).is_none_or(|shown| shown != path) {
        cx.defer(move |cx| file::pretend(path, text, cx));
    }
}

#[cfg(test)]
#[path = "mod_tests.rs"]
mod tests;
