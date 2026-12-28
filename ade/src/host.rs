//! The window's side of the host (`ade_host::shell`): it answers what the host asks of a window, passes on what the
//! host says, and tells it which windows are open. A view reaches the host with `app(cx)` and hears it with `on`.

use std::collections::BTreeMap;
use std::future::Future;
use std::rc::Rc;

use ade_host::desktop::menu::{Action as MenuAction, Item, Native};
use ade_host::shell::{AppHandle, Edit, Event, Request, State, WindowAct, WindowState, task};
use ade_host::{desktop, notice};
use gpui_kit::component::input;
use gpui_kit::{
    Action, AnyWindowHandle, App, AppContext as _, Context, Entity, EventEmitter, Global, KeyBinding, KeyBindingContextPredicate, Menu, MenuItem, OsAction, PathPromptOptions, SharedString,
    Subscription, SystemMenuType, SystemNotification, Task, Unbind, Window, actions,
};
use serde::de::DeserializeOwned;

use crate::ui::keys;

/// Emits every event of the host.
pub struct Shell {
    app: AppHandle,
    windows: BTreeMap<String, AnyWindowHandle>,
    /// `None` until the host's launch has an answer to quitting.
    leaving: bool,
    /// The keys the menu shows now, by the name of their action.
    menu_keys: Vec<(String, &'static str)>,
}

impl EventEmitter<Event> for Shell {}

struct Shared(Entity<Shell>);

impl Global for Shared {}

/// The window menu's own items, by the host's name of the action.
#[derive(Clone, PartialEq, Debug, serde::Deserialize, schemars::JsonSchema, Action)]
#[action(namespace = host)]
pub struct MenuItemChosen(pub String);

actions!(host, [About, Hide, HideOthers, ShowAll, Quit, Minimize, ZoomWindow, BringAllToFront, PasteAsText, StartSpeaking, StopSpeaking]);

pub fn app(cx: &App) -> AppHandle {
    cx.global::<Shared>().0.read(cx).app.clone()
}

/// The host's state of type `T`.
pub fn state<T: Send + Sync + 'static>(cx: &App) -> State<'static, T> {
    app(cx).state()
}

/// Takes `requests` from now on, for as long as the app runs.
pub fn install(app: AppHandle, requests: async_channel::Receiver<Request>, cx: &mut App) {
    let shell = cx.new(|_| Shell { app, windows: BTreeMap::new(), leaving: false, menu_keys: Vec::new() });
    cx.set_global(Shared(shell));
    cx.spawn(async move |cx| {
        while let Ok(request) = requests.recv().await {
            cx.update(|cx| serve(request, cx));
        }
    })
    .detach();
    cx.on_system_notification_response(|response, cx| notice::clicked(&crate::host::app(cx), &response.tag));
    cx.on_app_quit(|cx| {
        if runs(cx) {
            ade_host::stop(&crate::host::app(cx));
        }
        async {}
    })
    .detach();
    bind_menu(cx);
    #[cfg(all(target_os = "macos", not(test)))]
    answer_termination(cx);
}

/// Calls `heard` with the payload of each event `name` of the host for this window. One that `T` cannot read is said
/// in the log and passed over.
pub fn on<T: DeserializeOwned, V: 'static>(name: &'static str, cx: &mut Context<V>, mut heard: impl FnMut(&mut V, T, &mut Context<V>) + 'static) -> Subscription {
    let shell = cx.global::<Shared>().0.clone();
    cx.subscribe(&shell, move |view, _, event: &Event, cx| {
        if event.name != name {
            return;
        }
        match serde_json::from_value(event.payload.clone()) {
            Ok(payload) => heard(view, payload, cx),
            Err(error) => eprintln!("ade: {name}: {error}"),
        }
    })
}

/// `on` for a view that acts on its window, and hears only what is for that window or for all.
pub fn on_in<T: DeserializeOwned, V: 'static>(name: &'static str, window: &mut Window, cx: &mut Context<V>, mut heard: impl FnMut(&mut V, T, &mut Window, &mut Context<V>) + 'static) -> Subscription {
    let shell = cx.global::<Shared>().0.clone();
    let label = label(window, cx);
    cx.subscribe_in(&shell, window, move |view, _, event: &Event, window, cx| {
        if event.name != name || event.window.as_ref().is_some_and(|window| *window != label) {
            return;
        }
        match serde_json::from_value(event.payload.clone()) {
            Ok(payload) => heard(view, payload, window, cx),
            Err(error) => eprintln!("ade: {name}: {error}"),
        }
    })
}

/// Runs a call that waits, off the main thread: `call(app, |app| async move { ipc::send_prompt(app, …).await }, cx)`.
pub fn call<T: Send + 'static, F: Future<Output = T> + Send + 'static>(work: impl FnOnce(AppHandle) -> F + Send + 'static, cx: &App) -> Task<T> {
    cx.background_spawn(answer(task::spawn(work(app(cx)))))
}

/// Runs a call that reads the disk or waits for a lock, off the main thread.
pub fn blocking<T: Send + 'static>(work: impl FnOnce(AppHandle) -> T + Send + 'static, cx: &App) -> Task<T> {
    let app = app(cx);
    cx.background_spawn(answer(task::spawn_blocking(move || work(app))))
}

async fn answer<T>(running: task::Handle<T>) -> T {
    match running.await {
        Ok(answer) => answer,
        // A test's host has only the states its test needs. A call that wants another prints its panic and never answers,
        // or the test would fail whenever that panic came before its end.
        Err(_) if cfg!(test) => std::future::pending().await,
        Err(error) => panic!("a host call ended early: {error}"),
    }
}

/// Enters `window` as `label` and keeps the host told of its focus and size.
pub fn opened(label: &str, window: &mut Window, cx: &mut App) {
    let shell = cx.global::<Shared>().0.clone();
    let handle = window.window_handle();
    let app = shell.update(cx, |shell, _| {
        shell.windows.insert(label.into(), handle);
        shell.app.clone()
    });
    app.opened(label, state_of(window));
    crate::app_icon::opened(window, cx);
    // Kept by the callback below, which lives as long as the window.
    let watcher = cx.new(|cx| Watcher {
        _changes: {
            let (activated, resized) = ((label.to_string(), app.clone()), (label.to_string(), app));
            [
                cx.observe_window_activation(window, move |_, window, _| activated.1.opened(&activated.0, state_of(window))),
                cx.observe_window_bounds(window, move |_, window, _| resized.1.opened(&resized.0, state_of(window))),
            ]
        },
    });
    let name = label.to_string();
    window.on_window_should_close(cx, move |window, cx| {
        let _ = &watcher;
        may_close(&name, window, cx)
    });
    let (name, id) = (label.to_string(), handle.window_id());
    cx.on_window_closed(move |cx, closed| {
        if closed != id {
            return;
        }
        let shell = cx.global::<Shared>().0.clone();
        if shell.update(cx, |shell, _| shell.windows.remove(&name)).is_some() {
            ade_host::window_closed(&crate::host::app(cx), &name);
        }
    })
    .detach();
}

fn state_of(window: &Window) -> WindowState {
    WindowState { focused: window.is_window_active(), fullscreen: window.is_fullscreen() }
}

struct Watcher {
    _changes: [Subscription; 2],
}

/// The label `window` was opened under.
pub fn label(window: &Window, cx: &App) -> String {
    let id = window.window_handle().window_id();
    let shell = cx.global::<Shared>().0.read(cx);
    shell.windows.iter().find(|(_, handle)| handle.window_id() == id).map_or_else(|| "main".into(), |(label, _)| label.clone())
}

/// This window as the host's commands take their caller.
pub fn caller(window: &Window, cx: &App) -> ade_host::shell::Window {
    app(cx).caller(&label(window, cx))
}

/// The labels of the open windows, the main one first.
#[cfg(feature = "driver")]
pub fn labels(cx: &App) -> Vec<String> {
    let mut labels: Vec<String> = cx.global::<Shared>().0.read(cx).windows.keys().cloned().collect();
    labels.sort_by_key(|label| (label != "main", label.clone()));
    labels
}

pub fn window(label: &str, cx: &App) -> Option<AnyWindowHandle> {
    cx.global::<Shared>().0.read(cx).windows.get(label).copied()
}

fn serve(request: Request, cx: &mut App) {
    match request {
        Request::Run(run) => run(),
        Request::Event(event) => {
            #[cfg(feature = "driver")]
            crate::e2e::served(&event);
            crate::query::heard(&event, cx);
            let shell = cx.global::<Shared>().0.clone();
            shell.update(cx, |_, cx| cx.emit(event));
        }
        Request::Window(label, act) => {
            let Some(handle) = window(&label, cx) else { return };
            // In the next turn: the window may be the one that asked.
            cx.defer(move |cx| {
                let _ = handle.update(cx, |_, window, cx| match act {
                    WindowAct::Close => press_close(&label, window, cx),
                    act => perform(act, window, cx),
                });
            });
        }
        Request::Badge(count) => crate::badge::set(count, cx),
        Request::Notify { key, title, body } => {
            #[cfg(all(target_os = "macos", not(test)))]
            ade_core::badge::allow();
            cx.show_system_notification(SystemNotification { tag: key.into(), title: title.into(), body: body.into(), actions: Vec::new() });
        }
        Request::Menu => set_menu(cx),
        Request::Pick { window: label, folder, start, answer } => {
            #[cfg(feature = "driver")]
            if let Some(chosen) = cx.default_global::<Chosen>().0.take() {
                let _ = answer.try_send(Ok(chosen.into_iter().next()));
                return;
            }
            let Some(handle) = window(&label, cx) else { return };
            // In the next turn: the window may be the one that asked.
            cx.defer(move |cx| {
                let _ = handle.update(cx, |_, window, cx| crate::chooser::pick(start, folder, answer, window, cx));
            });
        }
        Request::Page(spec, answer) => crate::pages::open(*spec, answer, cx),
        Request::View(label, act) => crate::pages::act(&label, act, cx),
        Request::ForgetProfile(folder) => crate::pages::forget_profile(&folder),
        Request::Exit(code) => {
            if code == 0 {
                end(cx);
            } else {
                ade_host::stop(&app(cx));
                std::process::exit(code);
            }
        }
    }
}

/// The files the end to end tests choose next, in place of the system's chooser.
#[cfg(feature = "driver")]
#[derive(Default)]
pub struct Chosen(pub Option<Vec<std::path::PathBuf>>);

#[cfg(feature = "driver")]
impl Global for Chosen {}

/// What was picked in the system's chooser of files or folders; nothing when it was cancelled.
pub fn choose(options: PathPromptOptions, cx: &mut App) -> Task<Result<Vec<std::path::PathBuf>, String>> {
    #[cfg(feature = "driver")]
    if let Some(chosen) = cx.default_global::<Chosen>().0.take() {
        return Task::ready(Ok(chosen));
    }
    let picked = cx.prompt_for_paths(options);
    cx.background_spawn(async move {
        match picked.await {
            Ok(Ok(paths)) => Ok(paths.unwrap_or_default()),
            Ok(Err(error)) => Err(error.to_string()),
            Err(_) => Ok(Vec::new()),
        }
    })
}

/// The size of the whole interface, set by the View menu; `look` multiplies it into the rem.
fn perform(act: WindowAct, window: &mut Window, cx: &mut App) {
    match act {
        WindowAct::Raise => {
            // Closing the window hides the app, and only an activation the system grants would show it again.
            #[cfg(target_os = "macos")]
            if let Some(main) = objc2_foundation::MainThreadMarker::new() {
                objc2_app_kit::NSApplication::sharedApplication(main).unhideWithoutActivation();
            }
            #[cfg(not(target_os = "macos"))]
            crate::hiding::show(window);
            cx.activate(true);
            window.activate_window();
        }
        WindowAct::Focus => window.activate_window(),
        WindowAct::Hide => {
            #[cfg(target_os = "macos")]
            cx.hide();
            #[cfg(not(target_os = "macos"))]
            crate::hiding::hide(window);
        }
        WindowAct::Close => window.remove_window(),
        WindowAct::Minimize => window.minimize_window(),
        WindowAct::Fullscreen(on) => {
            if window.is_fullscreen() != on {
                window.toggle_fullscreen();
            }
        }
        WindowAct::Zoom(scale) => crate::look::zoom(scale as f32, cx),
        WindowAct::Reload => {
            crate::query::invalidate("", cx);
            window.refresh();
        }
        WindowAct::Edit(edit) => {
            keys::release_undo(window, cx);
            window.dispatch_action(edit_action(edit), cx);
        }
        WindowAct::Menu(..) => window.dispatch_action(Box::new(crate::ui::OpenApplicationMenu), cx),
    }
}

fn edit_action(edit: Edit) -> Box<dyn Action> {
    match edit {
        Edit::Undo => Box::new(input::Undo),
        Edit::Redo => Box::new(input::Redo),
        Edit::Cut => Box::new(input::Cut),
        Edit::Copy => Box::new(input::Copy),
        Edit::Paste => Box::new(input::Paste),
        Edit::PasteAndMatchStyle => Box::new(PasteAsText),
        Edit::Delete => Box::new(input::Delete),
        Edit::SelectAll => Box::new(input::SelectAll),
    }
}

/// An accelerator of the host's menu, `CmdOrCtrl+Shift+V`, as gpui writes a keystroke.
fn keystroke(accelerator: &str) -> String {
    let parts: Vec<String> = accelerator
        .split('+')
        .map(|part| match part {
            "CmdOrCtrl" => if cfg!(target_os = "macos") { "cmd" } else { "ctrl" }.into(),
            "Command" => "cmd".into(),
            part => part.to_lowercase(),
        })
        .collect();
    parts.join("-")
}

fn menu_items(items: Vec<Item>, shown: &mut Vec<(String, Box<dyn Action>)>, cx: &App) -> Vec<MenuItem> {
    items
        .into_iter()
        .map(|item| match item {
            Item::Separator => MenuItem::Separator,
            Item::Label(text) => MenuItem::action(text, MenuItemChosen(String::new())).disabled(true),
            Item::Submenu { text, items } => MenuItem::submenu(Menu::new(text).items(menu_items(items, shown, cx))),
            Item::Action { action, text, accelerator } => {
                let chosen = MenuItemChosen(action.name().into());
                let key = match keys::menu_command(action.name()) {
                    Some(command) => keys::menu_key(command, cx),
                    None => accelerator.map(keystroke),
                };
                shown.extend(key.map(|key| (key, chosen.boxed_clone())));
                MenuItem::action(text, chosen)
            }
            Item::Native { role, text } => {
                if role == Native::Quit {
                    shown.extend(keys::menu_key("ade::Quit", cx).map(|key| (key, Quit.boxed_clone())));
                }
                native(role, text)
            }
        })
        .collect()
}

fn native(role: Native, text: String) -> MenuItem {
    match role {
        Native::About => MenuItem::action(text, About),
        Native::Services => MenuItem::os_submenu(text, SystemMenuType::Services),
        Native::Hide => MenuItem::action(text, Hide),
        Native::HideOthers => MenuItem::action(text, HideOthers),
        Native::ShowAll => MenuItem::action(text, ShowAll),
        Native::Quit => MenuItem::action(text, Quit),
        Native::Undo => MenuItem::os_action(text, input::Undo, OsAction::Undo),
        Native::Redo => MenuItem::os_action(text, input::Redo, OsAction::Redo),
        Native::Cut => MenuItem::os_action(text, input::Cut, OsAction::Cut),
        Native::Copy => MenuItem::os_action(text, input::Copy, OsAction::Copy),
        Native::Paste => MenuItem::os_action(text, input::Paste, OsAction::Paste),
        Native::Delete => MenuItem::action(text, input::Delete),
        Native::SelectAll => MenuItem::os_action(text, input::SelectAll, OsAction::SelectAll),
        Native::StartSpeaking => MenuItem::action(text, StartSpeaking),
        Native::StopSpeaking => MenuItem::action(text, StopSpeaking),
        Native::Minimize => MenuItem::action(text, Minimize),
        Native::Zoom => MenuItem::action(text, ZoomWindow),
        Native::BringAllToFront => MenuItem::action(text, BringAllToFront),
    }
}

/// Builds the menu bar from the host's, in the window's language and with the user's keys. It only shows the keys: a press
/// is the keymap's (`ui::keys`), so they are bound where no view ever is.
pub fn set_menu(cx: &mut App) {
    // A view's test runs over a host without a desktop.
    if app(cx).try_state::<desktop::Desktop>().is_none() {
        return;
    }
    let mut shown = Vec::new();
    let menus: Vec<Menu> = desktop::application_menu(&app(cx)).into_iter().map(|top| Menu::new(SharedString::from(top.text)).items(menu_items(top.items, &mut shown, cx))).collect();
    let nowhere: Rc<KeyBindingContextPredicate> = Rc::new(KeyBindingContextPredicate::Identifier("ApplicationMenu".into()));
    let bind = |key: &str, action: Box<dyn Action>, cx: &App| KeyBinding::load(key, action, Some(nowhere.clone()), false, None, cx).ok();
    let shell = cx.global::<Shared>().0.clone();
    let now = shown.iter().map(|(key, action)| (key.clone(), action.name())).collect();
    let before = shell.update(cx, |shell, _| std::mem::replace(&mut shell.menu_keys, now));
    // The menu shows the first key of an action that is still bound.
    let unbound = before.iter().filter_map(|(key, action)| bind(key, Box::new(Unbind((*action).into())), cx));
    let bindings: Vec<KeyBinding> = unbound.chain(shown.into_iter().filter_map(|(key, action)| bind(&key, action, cx))).collect();
    cx.bind_keys(bindings);
    cx.set_menus(menus);
}

fn bind_menu(cx: &mut App) {
    cx.on_action(|MenuItemChosen(name): &MenuItemChosen, cx| {
        if keys::left_to_the_view() {
            return;
        }
        if let Some(action) = MenuAction::ALL.into_iter().find(|action| action.name() == name) {
            desktop::menu_event(&app(cx), action);
        }
    });
    cx.on_action(|_: &Hide, cx| cx.hide());
    cx.on_action(|_: &HideOthers, cx| cx.hide_other_apps());
    cx.on_action(|_: &ShowAll, cx| cx.unhide_other_apps());
    cx.on_action(|_: &Quit, cx| {
        if !keys::left_to_the_view() {
            quit(cx);
        }
    });
    cx.on_action(|_: &Minimize, cx| in_window(cx, |window, _| window.minimize_window()));
    cx.on_action(|_: &ZoomWindow, cx| in_window(cx, |window, _| window.zoom_window()));
    cx.on_action(|_: &BringAllToFront, cx| cx.activate(true));
    cx.on_action(|_: &About, _| about());
    #[cfg(target_os = "macos")]
    cx.bind_keys([KeyBinding::new("cmd-h", Hide, None), KeyBinding::new("alt-cmd-h", HideOthers, None), KeyBinding::new("cmd-m", Minimize, None)]);
}

fn in_window(cx: &mut App, act: impl FnOnce(&mut Window, &mut App) + 'static) {
    cx.defer(|cx| {
        if let Some(window) = cx.active_window() {
            let _ = window.update(cx, |_, window, cx| act(window, cx));
        }
    });
}

#[cfg(target_os = "macos")]
fn about() {
    let app = objc2_app_kit::NSApplication::sharedApplication(objc2_foundation::MainThreadMarker::new().expect("gpui runs on the main thread"));
    app.orderFrontStandardAboutPanel(None);
}

#[cfg(not(target_os = "macos"))]
fn about() {}

/// Whether the host started: over a store it cannot read only the recovery window opens.
fn runs(cx: &App) -> bool {
    app(cx).try_state::<ade_host::Launch>().is_some()
}

/// The app ends now, whatever is open or not saved.
pub fn end(cx: &mut App) {
    let shell = cx.global::<Shared>().0.clone();
    shell.update(cx, |shell, _| shell.leaving = true);
    ade_host::window::exiting();
    cx.quit();
}

/// Quits once what the user wrote is saved. While a turn runs the main window asks first, with the overlay of `ui::quit`.
pub fn quit(cx: &mut App) {
    if !runs(cx) || window("main", cx).is_none() {
        return end(cx);
    }
    let asks = ade_host::quitting(&app(cx)) == ade_host::Leave::Ask;
    let _ = app(cx).emit_to("main", if asks { "quit" } else { "quit-menu" }, ());
}

/// The Dock, a logout or another app asks this one to end: whether it may at once. Else it asks its user or saves
/// first, and ends by itself.
#[cfg(all(target_os = "macos", not(test)))]
fn may_end(cx: &mut App) -> bool {
    if cx.global::<Shared>().0.read(cx).leaving || !runs(cx) || window("main", cx).is_none() {
        return true;
    }
    if !crate::ui::drafts::pending(cx) && !ade_host::window::working(app(cx).state()) && crate::ui::settings::memory::can_leave(cx) {
        ade_host::window::exiting();
        return true;
    }
    quit(cx);
    false
}

/// gpui's delegate has no `applicationShouldTerminate:`, so AppKit would end the app without a question.
#[cfg(all(target_os = "macos", not(test)))]
fn answer_termination(cx: &App) {
    use std::cell::OnceCell;

    use objc2::ffi::class_addMethod;
    use objc2::runtime::{AnyObject, Imp, Sel};
    use objc2::{msg_send, sel};
    thread_local!(static APP: OnceCell<gpui_kit::AsyncApp> = const { OnceCell::new() });
    extern "C-unwind" fn should_terminate(_: &AnyObject, _: Sel, _: *mut AnyObject) -> usize {
        // NSTerminateNow is 1, NSTerminateCancel 0.
        APP.with(|app| app.get().is_none_or(|app| app.clone().update(may_end))) as usize
    }
    APP.with(|app| drop(app.set(cx.to_async())));
    let application = objc2_app_kit::NSApplication::sharedApplication(objc2_foundation::MainThreadMarker::new().expect("gpui runs on the main thread"));
    // SAFETY: the method has the signature AppKit calls it with (an NSUInteger for the sender), and is added to the class
    // of gpui's delegate on the thread that calls it.
    unsafe {
        let delegate: *mut AnyObject = msg_send![&application, delegate];
        if let Some(delegate) = delegate.as_ref() {
            let class = std::ptr::from_ref(delegate.class()).cast_mut();
            let method: extern "C-unwind" fn(&AnyObject, Sel, *mut AnyObject) -> usize = should_terminate;
            class_addMethod(class, sel!(applicationShouldTerminate:), std::mem::transmute::<extern "C-unwind" fn(&AnyObject, Sel, *mut AnyObject) -> usize, Imp>(method), c"Q@:@".as_ptr());
        }
    }
}

/// What the window's close button and the menu's Close Window do.
pub fn press_close(label: &str, window: &mut Window, cx: &mut App) {
    if may_close(label, window, cx) {
        window.remove_window();
    }
}

/// The user closes `window`: whether it may go. A main window whose work goes on only hides.
pub fn may_close(label: &str, window: &mut Window, cx: &mut App) -> bool {
    if label != "main" || cx.global::<Shared>().0.read(cx).leaving {
        return true;
    }
    match ade_host::closing(&app(cx)) {
        // The window goes with the app, once what it holds is saved.
        ade_host::Leave::Now => {
            quit(cx);
            false
        }
        ade_host::Leave::Hide => {
            perform(WindowAct::Hide, window, cx);
            false
        }
        ade_host::Leave::Ask => {
            let _ = app(cx).emit_to("main", "quit", ());
            false
        }
    }
}

#[cfg(test)]
pub mod tests {
    use gpui_kit::TestAppContext;

    use super::*;

    /// The app over a host with no state but what `ready` puts there, for a view's test.
    pub fn host(cx: &mut TestAppContext, ready: impl FnOnce(&AppHandle)) -> AppHandle {
        // The host answers from threads of its own whenever it is ready, which gpui's test clock takes for a mistake
        // unless the test may wait.
        cx.executor().allow_parking();
        let (app, requests) = ade_host::shell::app();
        // A call may outlive its test. The last handle would close the requests on that call's thread, and wake a task
        // of the ended test there. States are kept to the end of the process in the same way.
        std::mem::forget(app.clone());
        ready(&app);
        cx.update(|cx| {
            gpui_kit::init(cx);
            crate::storage::install(None, cx);
            crate::prefs::install(cx);
            crate::query::install(cx);
            install(app.clone(), requests, cx);
        });
        app
    }

    struct Listener {
        heard: Vec<u32>,
        _events: Subscription,
    }

    #[gpui_kit::test]
    async fn a_view_hears_the_events_it_names(cx: &mut TestAppContext) {
        let app = host(cx, |_| {});
        let listener = cx.new(|cx| Listener { heard: Vec::new(), _events: on("count", cx, |this: &mut Listener, count: u32, _| this.heard.push(count)) });
        app.emit("count", 1).unwrap();
        app.emit("other", 2).unwrap();
        app.emit("count", "no number").unwrap();
        app.emit("count", 3).unwrap();
        cx.run_until_parked();
        assert_eq!(listener.read_with(cx, |listener, _| listener.heard.clone()), [1, 3]);
    }

    #[test]
    fn an_accelerator_reads_as_a_keystroke() {
        let first = if cfg!(target_os = "macos") { "cmd" } else { "ctrl" };
        assert_eq!(
            [keystroke("CmdOrCtrl+Shift+V"), keystroke("CmdOrCtrl+-"), keystroke("Ctrl+Command+F"), keystroke("F11")],
            [format!("{first}-shift-v"), format!("{first}--"), "ctrl-cmd-f".into(), "f11".into()]
        );
    }
}
