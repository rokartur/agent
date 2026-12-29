//! The end to end tests' way in: a port of this computer, one JSON request a line, one JSON answer a line. The tests in
//! `ade/web/e2e` were written for the web interface and drive this one through `web/e2e/gpui`, which finds elements in
//! `tree` by role, name and text as the browser did. Only in a build with the `driver` feature, and only on ask.

mod commands;
#[cfg(target_os = "linux")]
mod front;
mod input;
#[cfg(target_os = "linux")]
mod picture;
pub mod voice;

use std::collections::HashMap;
use std::io::{BufRead as _, BufReader, Write as _};
use std::net::TcpListener;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};

use ade_host::shell::{Channel, task};
use gpui_kit::driver::Session;
use gpui_kit::prelude::*;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{
    AnyWindowHandle, App, ClipboardItem, ExternalPaths, FileDropEvent, Global, Image, ImageFormat, Keystroke, Modifiers, ModifiersChangedEvent, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, PinchEvent, PlatformInput, TouchPhase, Window, point, px,
};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::ui::files::Pages;
use crate::ui::thread::probe;
use crate::{host, look};

/// The port to listen on.
const PORT: &str = "ADE_E2E_LISTEN";

/// Starts the app with its clock held, for pictures of what moves from the first frame on.
const HELD: &str = "ADE_E2E_HELD";

/// The words that are keys to the engine.
const KEY_NAMES: [&str; 14] = ["backspace", "delete", "down", "end", "enter", "escape", "home", "left", "pagedown", "pageup", "right", "space", "tab", "up"];

/// What came of the device stream a test started.
static FRAMES: Mutex<Vec<Value>> = Mutex::new(Vec::new());

thread_local! {
    /// What takes the focus for each node of the tree a window told last: the frames after it number theirs anew.
    static FOCUSED: std::cell::RefCell<HashMap<String, Vec<Option<gpui_kit::WeakFocusHandle>>>> = Default::default();
}

thread_local! {
    /// The view that a test wants to fail, and what with.
    static FAILS: std::cell::RefCell<Option<(String, String)>> = const { std::cell::RefCell::new(None) };
}

/// Panics where the view of this name is drawn, when a test asked for that.
pub fn fails(view: &str) {
    let message = FAILS.with_borrow(|fails| fails.as_ref().filter(|(name, _)| name == view).map(|(_, message)| message.clone()));
    if let Some(message) = message {
        panic!("{message}");
    }
}

type Answer = std::sync::mpsc::Sender<Value>;

/// Whether a test holds a key that is no modifier: the system does not know of it.
pub static HOLDING: AtomicBool = AtomicBool::new(false);

/// Whether a test keeps what ends once the window loses the front.
pub static FRONT: AtomicBool = AtomicBool::new(false);

/// What a test does with the next of something: nothing (0), let it wait (1), or it waits already (2).
pub struct Hold(AtomicU8);

/// Whether the window stands for one that is still loading.
pub static LOADING: AtomicBool = AtomicBool::new(false);

/// The start of a session, and the removal of the copy of an edit.
pub static START: Hold = Hold(AtomicU8::new(0));
pub static REMOVAL: Hold = Hold(AtomicU8::new(0));

impl Hold {
    /// Waits for as long as a test holds it, which holds only the first one.
    pub async fn waits(&self, cx: &gpui_kit::AsyncApp) {
        if self.0.compare_exchange(1, 2, Ordering::Relaxed, Ordering::Relaxed).is_ok() {
            while self.0.load(Ordering::Relaxed) == 2 {
                cx.background_executor().timer(std::time::Duration::from_millis(20)).await;
            }
        }
    }
}

/// The pointer and the clicks of each window.
#[derive(Default)]
struct Drivers(HashMap<String, Session>);

impl Global for Drivers {}

pub fn listen(cx: &mut App) {
    let Some(port) = std::env::var(PORT).ok().and_then(|port| port.parse::<u16>().ok()) else { return };
    if std::env::var_os(HELD).is_some() {
        gpui_kit::hold_clock(Some(cx.background_executor().now()));
    }
    #[cfg(target_os = "linux")]
    {
        App::read_windows_with(picture::of);
        front::watch();
    }
    let listener = TcpListener::bind(("127.0.0.1", port)).expect("the port of the end to end tests is free");
    cx.set_global(Drivers::default());
    let (requests, asked) = async_channel::unbounded::<(Value, Answer)>();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let requests = requests.clone();
            std::thread::spawn(move || {
                let Ok(reading) = stream.try_clone() else { return };
                let (answer, answers) = std::sync::mpsc::channel::<Value>();
                let mut writing = stream;
                std::thread::spawn(move || {
                    for value in answers {
                        if writeln!(writing, "{value}").is_err() {
                            break;
                        }
                    }
                });
                for line in BufReader::new(reading).lines().map_while(Result::ok) {
                    let request = serde_json::from_str(&line).unwrap_or(Value::Null);
                    if requests.send_blocking((request, answer.clone())).is_err() {
                        break;
                    }
                }
            });
        }
    });
    cx.spawn(async move |cx| {
        while let Ok((request, answer)) = asked.recv().await {
            cx.update(|cx| serve(request, answer, cx));
        }
    })
    .detach();
}

fn serve(request: Value, answer: Answer, cx: &mut App) {
    let id = request["id"].clone();
    let reply = move |result: Result<Value, String>| {
        let _ = answer.send(match result {
            Ok(value) => json!({ "id": id, "value": value }),
            Err(error) => json!({ "id": id, "error": error }),
        });
    };
    let label = request["window"].as_str().unwrap_or("main").to_string();
    match request["op"].as_str() {
        Some("invoke") => {
            let (app, command, args) = (host::app(cx), request["command"].as_str().unwrap_or_default().to_string(), request["args"].clone());
            if command == "quit" {
                reply(Ok(Value::Null));
                // As the page's own command did, it asks nothing, also while a turn runs or a document is being edited.
                let saved = crate::ui::drafts::flush(cx);
                return cx
                    .spawn(async move |_| {
                        if let Err(error) = saved.await {
                            eprintln!("ade: {error}");
                        }
                        ade_host::window::quit(&app);
                    })
                    .detach();
            }
            // The window of a store that cannot be read has nothing the commands could work on.
            if app.try_state::<Mutex<ade_core::store::Store>>().is_none() {
                return reply(Err(format!("{command} needs a store that can be read")));
            }
            let running = task::spawn(async move { commands::invoke(app, &label, &command, args).await });
            cx.background_spawn(async move { reply(running.await.unwrap_or_else(|error| Err(format!("the command ended early: {error}")))) }).detach();
        }
        Some("entities") => reply(Ok(json!(cx.entity_count()))),
        #[cfg(debug_assertions)]
        Some("entity types") => reply(Ok(json!(cx.entity_types()))),
        Some("windows") => reply(Ok(json!(host::labels(cx)))),
        Some("pid") => reply(Ok(json!(std::process::id()))),
        Some("close") => reply(in_window(&label.clone(), cx, |window, cx| host::press_close(&label, window, cx)).map(|()| Value::Null)),
        // Holds the clock, moves the held one on by `by` milliseconds, draws one frame, or lets the clock run. One that is
        // moved stops where a timer ends and answers how far it still has to go.
        Some("clock") => {
            if let Some(by) = request["by"].as_f64() {
                let left = gpui_kit::advance_clock(std::time::Duration::from_secs_f64(by / 1000.));
                return reply(Ok(json!(left.map_or(0., |left| left.as_secs_f64() * 1000.))));
            }
            if let Some(held) = request["held"].as_bool() {
                gpui_kit::hold_clock(held.then(|| cx.background_executor().now()));
            }
            reply(in_window(&label, cx, |window, cx| window.draw_held_frame(cx)).map(|()| Value::Null));
        }
        Some("covered") => reply(in_window(&label, cx, |window, cx| {
            window.inspect(true);
            window.render_frame(cx);
            json!(window.inspected_covers())
        })),
        Some("tree") => reply(in_window(&label, cx, |window, cx| {
            window.inspect(true);
            window.render_frame(cx);
            let handles = window.inspected().iter().map(|node| node.focus.clone()).collect();
            FOCUSED.with_borrow_mut(|told| told.insert(label.clone(), handles));
            tree(window, cx)
        })),
        // A press may say what it is for: the window drew since the test looked, and something else may lie there now.
        Some("input") => {
            let there = match &request["on"] {
                Value::Null => Ok(true),
                on => in_window(&label, cx, |window, cx| {
                    window.render_frame(cx);
                    let shown = tree(window, cx);
                    // JavaScript sends 265.0 back as 265, which is another number to serde.
                    let sides = |of: &Value| of["box"].as_array().map(|sides| sides.iter().map(Value::as_f64).collect::<Vec<_>>());
                    shown["nodes"].as_array().is_some_and(|nodes| nodes.iter().any(|node| sides(node) == sides(on) && node["id"] == on["id"]))
                }),
            };
            reply(match there {
                Ok(true) => line(&label, request["line"].as_str().unwrap_or_default(), cx),
                Ok(false) => Err("it moved".into()),
                Err(error) => Err(error),
            });
        }
        Some("insert") => {
            // As a paste or an input method gives it: whole, into the field with the focus.
            let text = request["text"].as_str().unwrap_or_default().to_string();
            // The engine looks for a binding of the text too, and the word "home" would be the Home key: a word that
            // names a key goes in as two.
            let (first, rest) = if KEY_NAMES.contains(&text.as_str()) { text.split_at(1) } else { ("", text.as_str()) };
            reply(in_window(&label, cx, |window, cx| {
                for part in [first, rest].into_iter().filter(|part| !part.is_empty()) {
                    window.dispatch_keystroke(Keystroke { modifiers: Modifiers::default(), key: "insertion".into(), key_char: Some(part.into()) }, cx);
                }
                window.render_frame(cx);
                Value::Null
            }));
        }
        Some("modifiers") => {
            let modifiers = modifiers(&request["held"]);
            // The places of those a test named by one, such as `ShiftLeft`.
            let places: Vec<&str> = request["places"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
            crate::ui::settings::snapshots::held(&places);
            reply(in_window(&label, cx, |window, cx| {
                let capslock = window.capslock();
                window.dispatch_event(PlatformInput::ModifiersChanged(ModifiersChangedEvent { modifiers, capslock }), cx);
                Value::Null
            }));
        }
        Some("holding") => {
            HOLDING.store(request["key"] == true, Ordering::Relaxed);
            reply(Ok(Value::Null));
        }
        Some("front") => {
            FRONT.store(request["held"] == true, Ordering::Relaxed);
            reply(Ok(Value::Null));
        }
        // Holds the next one or lets it go, and answers whether one waits.
        Some(op @ ("start" | "removal")) => {
            let hold = if op == "start" { &START } else { &REMOVAL };
            if let Some(held) = request["held"].as_bool() {
                hold.0.store(held.into(), Ordering::Relaxed);
            }
            reply(Ok(json!(hold.0.load(Ordering::Relaxed) == 2)));
        }
        Some("raise") => reply(in_window(&label, cx, |window, _| {
            window.activate_window();
            Value::Null
        })),
        Some("focus") => {
            let node = request["node"].as_u64().unwrap_or(u64::MAX) as usize;
            reply(
                in_window(&label, cx, |window, cx| {
                    let focus = FOCUSED.with_borrow(|told| told.get(&label)?.get(node)?.as_ref()?.upgrade());
                    focus.ok_or_else(|| String::from("it does not take the focus")).map(|focus| focus.focus(window, cx))
                })
                .and_then(|focused| focused)
                .map(|()| Value::Null),
            );
        }
        Some("files") => {
            // As the system drags them in: over the window, then dropped at the point. `drag` stops halfway, without
            // paths the drag leaves the window again.
            let paths: Vec<std::path::PathBuf> = arg(&request, "paths").unwrap_or_default();
            let (x, y): (f32, f32) = arg(&request, "at").unwrap_or_default();
            let position = point(px(x / grown(cx)), px(y / grown(cx)));
            let mut steps = vec![FileDropEvent::Exited];
            if !paths.is_empty() {
                steps = vec![FileDropEvent::Entered { position, paths: ExternalPaths(paths.into()) }, FileDropEvent::Pending { position }];
                if request["drag"] != true {
                    steps.push(FileDropEvent::Submit { position });
                }
            }
            reply(in_window(&label, cx, |window, cx| {
                for step in steps {
                    window.dispatch_event(PlatformInput::FileDrop(step), cx);
                    window.render_frame(cx);
                }
                Value::Null
            }));
        }
        Some("previews") => reply(Ok(json!(Pages::names(cx).iter().map(|name| name.as_ref()).collect::<Vec<&str>>()))),
        Some("preview") => match Pages::run(request["name"].as_str().unwrap_or_default(), request["script"].as_str().unwrap_or_default(), cx) {
            Some(result) => cx.background_spawn(async move { reply(result.recv().await.map(Value::from).map_err(|_| "the preview is gone".into())) }).detach(),
            None => reply(Err("no such preview".into())),
        },
        // A page inside a transcript, which its own frame keeps from every other page.
        Some("frame") => match probe::run(request["name"].as_str().unwrap_or_default(), request["script"].as_str().unwrap_or_default(), request["inside"] == true, cx) {
            Some(result) => cx.background_spawn(async move { reply(result.recv().await.unwrap_or_else(|_| Err("the page is gone".into())).map(Value::from)) }).detach(),
            None => reply(Err("no such page".into())),
        },
        Some("frame_click") => {
            let (x, y) = arg(&request, "at").unwrap_or_default();
            // The web view answers the button from its own process and may call the app back: not from inside this turn.
            let name = request["name"].as_str().unwrap_or_default().to_string();
            cx.defer(move |cx| reply(probe::click(&name, x, y, cx).map(|()| Value::Null).ok_or_else(|| "no such page".into())));
        }
        Some("frame_wheel") => {
            let (x, y) = arg(&request, "at").unwrap_or_default();
            let (name, by) = (request["name"].as_str().unwrap_or_default().to_string(), request["by"].as_i64().unwrap_or_default() as i32);
            cx.defer(move |cx| reply(probe::wheel(&name, x, y, by, cx).map(|()| Value::Null).ok_or_else(|| "no such page".into())));
        }
        // A press or its release that says which click in a row it is: the driver tells it by the clock, which a busy
        // computer runs past.
        Some("press") => {
            let (x, y): (f32, f32) = arg(&request, "at").unwrap_or_default();
            let (down, click_count) = (request["down"] == true, request["count"].as_u64().unwrap_or(1) as usize);
            let button = match request["button"].as_str() {
                Some("right") => MouseButton::Right,
                Some("middle") => MouseButton::Middle,
                _ => MouseButton::Left,
            };
            let modifiers = modifiers(&request["held"]);
            reply(in_window(&label, cx, |window, cx| {
                let position = point(px(x / grown(cx)), px(y / grown(cx)));
                let event = if down {
                    PlatformInput::MouseDown(MouseDownEvent { button, position, modifiers, click_count, first_mouse: false })
                } else {
                    PlatformInput::MouseUp(MouseUpEvent { button, position, modifiers, click_count })
                };
                window.dispatch_event(event, cx);
                window.render_frame(cx);
                Value::Null
            }));
        }
        Some("pinch") => {
            let (x, y, by): (f32, f32, f32) = arg(&request, "at").unwrap_or_default();
            reply(in_window(&label, cx, |window, cx| {
                let position = point(px(x / grown(cx)), px(y / grown(cx)));
                for (delta, phase) in [(0., TouchPhase::Started), (by, TouchPhase::Moved), (0., TouchPhase::Ended)] {
                    window.dispatch_event(PlatformInput::Pinch(PinchEvent { position, delta, phase, modifiers: Modifiers::default() }), cx);
                    window.render_frame(cx);
                }
                Value::Null
            }));
        }
        Some("blur") => reply(in_window(&label, cx, |window, cx| {
            window.blur(cx);
            Value::Null
        })),
        Some("heard") => reply(Ok(json!(HEARD.lock().unwrap().get(request["channel"].as_str().unwrap_or_default())))),
        Some("voice") => reply(Ok(voice::run(&request))),
        Some("media") => {
            // What the system asks for, as `emulateMedia` of a page said it: what is left out stays.
            let mut system = cx.try_global::<look::Emulated>().copied().unwrap_or_default();
            system.dark = request["dark"].as_bool().or(system.dark);
            system.more_contrast = request["contrast"].as_bool().or(system.more_contrast);
            cx.set_global(system);
            if let Some(reduce) = request["reducedMotion"].as_bool() {
                cx.set_reduce_motion(reduce);
            }
            crate::ui::appearance::refresh(cx);
            let choice = look::look(cx).choice.clone();
            look::choose(choice, cx);
            reply(Ok(Value::Null));
        }
        Some("clipboard") => {
            if let Some(text) = request["text"].as_str() {
                cx.write_to_clipboard(ClipboardItem::new_string(text.into()));
            }
            if let Some(path) = request["image"].as_str() {
                match std::fs::read(path) {
                    Ok(bytes) => crate::clipboard::copy_image(&Image::from_bytes(ImageFormat::Png, bytes), cx),
                    Err(error) => return reply(Err(error.to_string())),
                }
            }
            if let Some(path) = request["file"].as_str() {
                copy_file(path);
            }
            reply(Ok(json!(cx.read_from_clipboard().and_then(|item| item.text()))));
        }
        // What was read aloud, unheard; `hangs` has the output hang, or go on.
        Some("sounds") => {
            if let Some(hangs) = request["hangs"].as_bool() {
                crate::ui::voice::sound::heard::hang(hangs);
            }
            reply(Ok(crate::ui::voice::sound::heard::all()));
        }
        // The size of a copied picture, as the head of a PNG has it.
        Some("picture") => {
            let entries = cx.read_from_clipboard().map(ClipboardItem::into_entries);
            let bytes = entries.into_iter().flatten().find_map(|entry| match entry {
                gpui_kit::ClipboardEntry::Image(image) => image.bytes.get(16..24).map(<[u8]>::to_vec),
                _ => None,
            });
            let side = |bytes: &[u8]| bytes.iter().fold(0_u32, |side, byte| side << 8 | u32::from(*byte));
            reply(Ok(json!(bytes.map(|bytes| [side(&bytes[..4]), side(&bytes[4..])]))));
        }
        // The text that is selected in the window.
        Some("selected") => reply(in_window(&label, cx, |window, cx| json!(gpui_kit::base::TextSelection::selected_text(window, cx)))),
        // What the Dock shows on the app's icon.
        #[cfg(target_os = "macos")]
        Some("badge") => {
            let app = objc2_app_kit::NSApplication::sharedApplication(objc2_foundation::MainThreadMarker::new().expect("gpui runs on the main thread"));
            reply(Ok(json!(app.dockTile().badgeLabel().and_then(|label| label.to_string().parse::<u32>().ok()).unwrap_or(0))));
        }
        #[cfg(not(target_os = "macos"))]
        Some("badge") => reply(Ok(json!(crate::badge::SHOWN.load(Ordering::SeqCst)))),
        // The next chooser of files answers with these.
        Some("choose") => reply(arg(&request, "paths").map(|paths| {
            cx.set_global(host::Chosen(Some(paths)));
            Value::Null
        })),
        Some("storage") => {
            let key = request["key"].as_str().unwrap_or_default();
            match &request["value"] {
                Value::String(value) => crate::storage::set(key, value.clone(), cx),
                Value::Bool(false) => crate::storage::remove(key, cx),
                _ => {}
            }
            reply(Ok(json!(crate::storage::get(key, cx))));
        }
        // A page read again: the view starts anew from what is stored, and asks for everything again.
        Some("fail") => {
            FAILS.set(request["view"].as_str().map(|view| (view.to_string(), request["message"].as_str().unwrap_or_default().to_string())));
            reply(Ok(Value::Null));
        }
        Some("reload") => {
            // The old view goes first: what the new one shares with it, like an open thread, is read again as well.
            let emptied = in_window(&label, cx, |window, cx| {
                window.replace_root(cx, |window, cx| {
                    let none = cx.new(|_| gpui_kit::EmptyView);
                    gpui_kit::component::Root::new(none, window, cx)
                });
            });
            if let Err(error) = emptied {
                return reply(Err(error));
            }
            cx.defer(move |cx| {
                // The frames of the old view hold what it showed: the one on the screen, and the one before it.
                for _ in 0..2 {
                    let _ = in_window(&label, cx, |window, cx| window.render_frame(cx));
                }
                cx.defer(move |cx| {
                    reply(in_window(&label, cx, |window, cx| {
                        window.replace_root(cx, |window, cx| {
                            let workspace = cx.new(|cx| crate::ui::workspace::Workspace::new(window, cx));
                            gpui_kit::component::Root::new(workspace, window, cx)
                        });
                        cx.defer(|cx| crate::query::invalidate("", cx));
                        Value::Null
                    }))
                });
            });
        }
        // As the close button of its title bar.
        Some("stored") => reply(Ok(json!(crate::storage::all(cx)))),
        Some("page") => {
            // A window that is still loading takes nothing of what others hand the app: `/about` stands for one.
            let route = request["page"].as_str().unwrap_or("/");
            let loading = route == "/about";
            if LOADING.swap(loading, Ordering::Relaxed) && !loading {
                for event in ["desktop-links", "opened", "desktop-control"] {
                    let _ = host::app(cx).emit_to("main", event, ());
                }
            }
            let page = match route {
                "/" | "/about" => crate::ui::nav::Go::Panes,
                route if route.starts_with("/settings") => crate::ui::nav::Go::Page(crate::ui::nav::Page::Settings(Some(route.into()))),
                route if route.starts_with("/welcome") => {
                    let review = route.contains("review=1");
                    return reply(in_window(&label, cx, |window, cx| crate::ui::onboarding::open(review, None, window, cx)).map(|()| Value::Null));
                }
                route => return reply(Err(format!("no page {route}"))),
            };
            reply(in_window(&label, cx, |window, cx| crate::ui::nav::go(page, window, cx)).map(|()| Value::Null));
        }
        // The pointer past the window's edge, where the kit's driver does not go: a held button drags on, or is let go.
        Some("outside") => {
            let (x, y): (f32, f32) = arg(&request, "at").unwrap_or_default();
            let position = point(px(x / grown(cx)), px(y / grown(cx)));
            let held = request["held"] == true;
            reply(in_window(&label, cx, |window, cx| {
                let event = if held {
                    PlatformInput::MouseMove(MouseMoveEvent { position, pressed_button: Some(MouseButton::Left), ..Default::default() })
                } else {
                    PlatformInput::MouseUp(MouseUpEvent { button: MouseButton::Left, position, click_count: 1, ..Default::default() })
                };
                window.dispatch_event(event, cx);
                window.render_frame(cx);
                Value::Null
            }));
        }
        // Keys the moment something of this name shows, sooner than a test could look for it.
        Some("once") => {
            let (name, keys) = (request["name"].as_str().unwrap_or_default().to_string(), arg::<Vec<String>>(&request, "keys").unwrap_or_default());
            cx.spawn(async move |cx| {
                for _ in 0..15_000 {
                    let done = cx.update(|cx| {
                        in_window(&label, cx, |window, cx| {
                            if !window.inspected().iter().any(|inspected| inspected.node.as_ref().and_then(|node| node.label()) == Some(name.as_str())) {
                                return false;
                            }
                            for key in &keys {
                                let _ = input::key(&json!({ "key": key }), window, cx);
                            }
                            true
                        })
                    });
                    match done {
                        Ok(false) => cx.background_executor().timer(std::time::Duration::from_millis(2)).await,
                        Ok(true) => return reply(Ok(Value::Null)),
                        Err(error) => return reply(Err(error)),
                    }
                }
                reply(Err(format!("{name} did not show")));
            })
            .detach();
        }
        // Halves of key presses, gestures and thumb buttons.
        Some(op @ ("key" | "wheel" | "thumb")) => {
            let act = match op {
                "key" => input::key,
                "wheel" => input::wheel,
                _ => input::thumb,
            };
            reply(in_window(&label, cx, |window, cx| act(&request, window, cx)).and_then(|done| done).map(|()| Value::Null));
        }
        #[cfg(target_os = "macos")]
        Some("compose") => {
            let (text, commit) = (request["text"].as_str().unwrap_or_default().to_string(), request["commit"] == true);
            let view = match in_window(&label, cx, |window, _| input::composes(window)).and_then(|view| view) {
                Ok(view) => view,
                Err(error) => return reply(Err(error)),
            };
            cx.spawn(async move |_| {
                input::compose(&view, &text, commit);
                reply(Ok(Value::Null));
            })
            .detach();
        }
        #[cfg(not(target_os = "macos"))]
        Some("compose") => {
            let (text, commit) = (request["text"].as_str().unwrap_or_default().to_string(), request["commit"] == true);
            cx.spawn(async move |cx| {
                let field = cx.update(|cx| in_window(&label, cx, |window, _| window.lend_input_handler()));
                let mut field = match field {
                    Ok(Some(field)) => field,
                    Ok(None) => return reply(Err("no field has the focus".into())),
                    Err(error) => return reply(Err(error)),
                };
                input::compose(&mut field, &text, commit);
                reply(cx.update(|cx| in_window(&label, cx, |window, _| window.return_input_handler(field))).map(|()| Value::Null));
            })
            .detach();
        }
        // A thumb button over a web page, and the end of its process.
        Some(op @ ("page_thumb" | "crash")) => {
            let at = |name: &str| request[name].as_f64().unwrap_or_default();
            let page = request["page"].as_str().unwrap_or_default();
            let Some(engine) = crate::pages::engine(page, cx) else { return reply(Err(format!("no page {page}"))) };
            let (op, back, x, y) = (op.to_string(), request["forward"] != true, at("x"), at("y"));
            cx.spawn(async move |_| {
                if op == "crash" {
                    engine.crash()
                } else {
                    engine.thumb(back, x, y)
                }
                reply(Ok(Value::Null));
            })
            .detach();
        }
        // The web pages in the window, and one call of the DevTools protocol to one of them.
        Some("pages") => reply(Ok(json!(crate::pages::list(cx)))),
        // A device's screen for `thread`, of whose frames the headers are kept, and those of the last one.
        Some("device_stream") => {
            let (app, given) = (host::app(cx), request.clone());
            let window = app.caller(&label);
            FRAMES.lock().unwrap().clear();
            let frames = Channel::new(|frame: Vec<u8>| {
                let number = |at: usize| frame.get(at..at + 4).map(|bytes| u32::from_le_bytes(bytes.try_into().unwrap_or_default()));
                let magic = String::from_utf8_lossy(frame.get(..4).unwrap_or_default());
                FRAMES.lock().unwrap().push(json!({ "magic": magic, "seq": number(4), "width": number(8), "height": number(12), "length": frame.len() }));
                true
            });
            let running = task::spawn(async move {
                let stream = ade_host::devices::device_stream_start(window, app, arg(&given, "thread")?, arg(&given, "host")?, arg(&given, "device")?, frames, Channel::new(|_| true));
                stream.await.map(|stream| json!(stream))
            });
            cx.background_spawn(async move { reply(running.await.unwrap_or_else(|error| Err(format!("the stream ended early: {error}")))) }).detach();
        }
        Some("device_frames") => reply(Ok(json!(*FRAMES.lock().unwrap()))),
        // The host's last events by name, each with the window it was for, for a test whose view shows nothing.
        Some("events") => reply(Ok(json!(*EVENTS.lock().unwrap()))),
        // The browser tabs there are, those behind another too, which the window does not draw.
        Some("tabs") => reply(Ok(json!(crate::ui::browser::told(cx)))),
        Some("call") => {
            let (answer, answered) = async_channel::bounded(1);
            let method = request["method"].as_str().unwrap_or_default().to_string();
            crate::pages::act(request["page"].as_str().unwrap_or_default(), ade_host::view::Act::Call { method, params: request["params"].clone(), answer }, cx);
            cx.spawn(async move |_| reply(answered.recv().await.unwrap_or_else(|_| Err("the page is gone".into())))).detach();
        }
        _ => reply(Err("no such request".into())),
    }
}

fn in_window<T>(label: &str, cx: &mut App, act: impl FnOnce(&mut Window, &mut App) -> T) -> Result<T, String> {
    let handle = window(label, cx)?;
    handle.update(cx, |_, window, cx| act(window, cx)).map_err(|error| error.to_string())
}

fn window(label: &str, cx: &App) -> Result<AnyWindowHandle, String> {
    host::window(label, cx).ok_or_else(|| format!("no window {label}"))
}

/// One line of the kit's driver, for the window of `label`.
fn line(label: &str, line: &str, cx: &mut App) -> Result<Value, String> {
    let handle = window(label, cx)?;
    // As in Playwright, two clicks or presses are never a double click: a driver counts those that come soon after one
    // another. The button a press holds stays with the driver that pressed it.
    let alone = line.starts_with("click ");
    let known = cx.global_mut::<Drivers>().0.remove(label).filter(|_| !line.starts_with("down "));
    let mut driver = if alone { Session::new() } else { known.unwrap_or_default() };
    driver.add_window(handle);
    let answer = driver.execute(&placed(line, grown(cx)), cx);
    #[cfg(windows)]
    if let Some((width, height)) = line.strip_prefix("resize ").and_then(|size| size.split_once(' ')) {
        let size = (width.parse().unwrap_or_default(), height.parse().unwrap_or_default());
        in_window(label, cx, |window, _| reach_past_screen(window, size))?;
    }
    if !alone {
        cx.global_mut::<Drivers>().0.insert(label.into(), driver);
    }
    let answer: Value = answer.and_then(|answer| serde_json::from_str(&answer).ok()).unwrap_or(Value::Null);
    match answer["error"].as_str() {
        Some(error) => Err(error.into()),
        None => Ok(answer),
    }
}

/// Windows cuts a window's new size to the screen's, 1024 by 768 on a runner, unless the change is not announced to it.
#[cfg(windows)]
fn reach_past_screen(window: &Window, (width, height): (f32, f32)) {
    use windows::Win32::Foundation::{HWND, RECT};
    use windows::Win32::UI::WindowsAndMessaging::{
        GetClientRect, GetSystemMetrics, GetWindowRect, SM_CXMAXTRACK, SM_CYMAXTRACK, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSENDCHANGING, SWP_NOZORDER, SetWindowPos,
    };
    use wry::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let Ok(RawWindowHandle::Win32(own)) = HasWindowHandle::window_handle(window).map(|handle| handle.as_raw()) else { return };
    let own = HWND(own.hwnd.get() as _);
    let side = |length: f32| (length * window.scale_factor()).round() as i32;
    let (wide, high) = (side(width), side(height));
    // SAFETY: plain calls on the app's own open window. The change is posted: made here, it would call back into the
    // window that is being updated.
    unsafe {
        if wide <= GetSystemMetrics(SM_CXMAXTRACK) && high <= GetSystemMetrics(SM_CYMAXTRACK) {
            return;
        }
        let (mut outer, mut inner) = (RECT::default(), RECT::default());
        if GetWindowRect(own, &mut outer).is_err() || GetClientRect(own, &mut inner).is_err() {
            return;
        }
        let (wide, high) = (wide + outer.right - outer.left - inner.right, high + outer.bottom - outer.top - inner.bottom);
        let own = own.0 as isize;
        std::thread::spawn(move || {
            // After the driver's own change, which is on its way.
            std::thread::sleep(std::time::Duration::from_millis(100));
            SetWindowPos(HWND(own as _), None, 0, 0, wide, high, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOSENDCHANGING)
        });
    }
}

/// The modifiers of these names.
fn modifiers(held: &Value) -> Modifiers {
    let held = |name: &str| held.as_array().is_some_and(|held| held.iter().any(|one| one == name));
    Modifiers { control: held("ctrl"), alt: held("alt"), shift: held("shift"), platform: held("cmd") || held("win"), function: false }
}

/// How many of the pixels the tests count in one of the interface's is. A larger interface filled more of the page's
/// pixels; the View menu's zoom gave the page fewer, as it does here.
fn grown(cx: &App) -> f32 {
    // The window of a store that cannot be read has no look.
    cx.try_global::<look::Look>().map_or(1., |_| look::grown(cx))
}

/// `line` with the numbers that stand in it as places, the two after its first word and after `to`, in the interface's
/// pixels.
fn placed(line: &str, grown: f32) -> String {
    let takes = line.split(' ').next().is_some_and(|verb| ["click", "move", "down", "up", "drag", "scroll"].contains(&verb));
    if grown == 1. || !takes {
        return line.into();
    }
    let place = |word: &str| word.parse::<f32>().map_or_else(|_| word.into(), |number| (number / grown).to_string());
    line.split(' ').map(place).collect::<Vec<_>>().join(" ")
}

/// What the window shows: each element after the one it stands in, `parent` by its place in the list.
fn tree(window: &Window, cx: &App) -> Value {
    let grown = grown(cx);
    let side = |side: gpui_kit::Pixels| f32::from(side) * grown;
    let rect = |bounds: gpui_kit::Bounds<gpui_kit::Pixels>| json!([side(bounds.origin.x), side(bounds.origin.y), side(bounds.size.width), side(bounds.size.height)]);
    let nodes: Vec<Value> = window
        .inspected()
        .iter()
        .map(|inspected| {
            let mut value = json!({ "parent": inspected.parent, "box": rect(inspected.bounds), "clip": rect(inspected.clip) });
            let mut put = |key: &str, field: Value| {
                if !field.is_null() && field != Value::Bool(false) {
                    value[key] = field;
                }
            };
            put("id", json!(inspected.id));
            if !inspected.data.is_empty() {
                put("data", inspected.data.iter().map(|(name, value)| (name.to_string(), json!(value))).collect::<serde_json::Map<_, _>>().into());
            }
            put("text", json!(inspected.text));
            if let Some((offset, most)) = inspected.scroll {
                put("scroll", json!([-side(offset.x), -side(offset.y), side(most.x), side(most.y)]));
            }
            put("focusable", json!(inspected.focus.is_some()));
            put("focused", json!(inspected.focused));
            if let Some(node) = &inspected.node {
                put("role", json!(format!("{:?}", node.role())));
                put("label", json!(node.label()));
                put("value", json!(node.value()));
                put("description", json!(node.description()));
                put("placeholder", json!(node.placeholder()));
                put("shortcut", json!(node.keyboard_shortcut()));
                put("disabled", json!(node.is_disabled()));
                put("hidden", json!(node.is_hidden()));
                put("modal", json!(node.is_modal()));
                put("busy", json!(node.is_busy()));
                put("readonly", json!(node.is_read_only()));
                put("required", json!(node.is_required()));
                // These are attributes the page had with `false` too.
                for (key, state) in [("selected", node.is_selected()), ("expanded", node.is_expanded())] {
                    if let Some(state) = state {
                        value[key] = state.into();
                    }
                }
                if let Some(toggled) = node.toggled() {
                    value["toggled"] = format!("{toggled:?}").to_lowercase().into();
                }
                if let Some(popup) = node.has_popup() {
                    value["popup"] = format!("{popup:?}").to_lowercase().into();
                }
                if let Some(live) = node.live() {
                    value["live"] = format!("{live:?}").to_lowercase().into();
                }
                if let Some(orientation) = node.orientation() {
                    value["orientation"] = format!("{orientation:?}").to_lowercase().into();
                }
                if let Some(current) = node.aria_current() {
                    value["current"] = format!("{current:?}").to_lowercase().into();
                }
                for (key, number) in [("now", node.numeric_value()), ("min", node.min_numeric_value()), ("max", node.max_numeric_value())] {
                    if let Some(number) = number {
                        value[key] = number.into();
                    }
                }
                if let Some(level) = node.level() {
                    value["level"] = level.into();
                }
                if let Some(place) = node.position_in_set() {
                    value["place"] = place.into();
                }
                if let Some(size) = node.size_of_set() {
                    value["of"] = size.into();
                }
                if let Some(rows) = node.row_count() {
                    value["rows"] = rows.into();
                }
            }
            value
        })
        .collect();
    let size = window.viewport_size();
    let look = cx.try_global::<look::Look>();
    let theme = if look.is_some_and(|look| look.dark) { "dark" } else { "light" };
    let (marks, variables) = look.map(|_| crate::ui::appearance::told(cx)).unwrap_or_default();
    // The app under test is never the active one: its focus is in the window it has over its others.
    #[cfg(not(target_os = "linux"))]
    let first = || cx.window_stack().is_some_and(|stack| stack.first() == Some(&window.window_handle()));
    #[cfg(target_os = "linux")]
    let first = || front::is(window);
    let active = window.is_window_active() || cx.active_window().is_none() && first();
    json!({ "size": [side(size.width), side(size.height)], "title": window.window_title(), "active": active, "scale": window.scale_factor() / grown, "theme": theme, "look": { "attributes": marks, "variables": variables }, "nodes": nodes })
}

/// An argument of a command by the name the page gave it; one left out is `null`.
fn arg<T: DeserializeOwned>(args: &Value, name: &str) -> Result<T, String> {
    serde_json::from_value(args[name].clone()).map_err(|error| format!("{name}: {error}"))
}

fn answer<T: Serialize>(value: T) -> Result<Value, String> {
    serde_json::to_value(value).map_err(|error| error.to_string())
}

/// What came through each channel a test opened, under the name the test gave it.
static HEARD: std::sync::Mutex<std::collections::BTreeMap<String, Vec<Value>>> = std::sync::Mutex::new(std::collections::BTreeMap::new());

fn heard<T: Serialize + Send + 'static>(args: &Value) -> Channel<T> {
    let name = args["channel"].as_str().unwrap_or_default().to_string();
    Channel::new(move |event| {
        HEARD.lock().unwrap().entry(name.clone()).or_default().extend(serde_json::to_value(event));
        true
    })
}

static EVENTS: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Keeps the name of an event of the host, not what it carries.
pub fn served(event: &ade_host::shell::Event) {
    let mut events = EVENTS.lock().unwrap();
    if events.len() == 400 {
        events.remove(0);
    }
    events.push(format!("{} {}", event.name, event.window.as_deref().unwrap_or("*")));
}

/// Puts a file on the clipboard as Finder copies it: the engine only reads such an entry.
#[cfg(target_os = "macos")]
fn copy_file(path: &str) {
    use objc2::runtime::ProtocolObject;
    use objc2_app_kit::NSPasteboard;
    use objc2_foundation::{NSArray, NSString, NSURL};
    let clipboard = NSPasteboard::generalPasteboard();
    clipboard.clearContents();
    clipboard.writeObjects(&NSArray::from_retained_slice(&[ProtocolObject::from_retained(NSURL::fileURLWithPath(&NSString::from_str(path)))]));
}

#[cfg(target_os = "linux")]
fn copy_file(path: &str) {
    crate::clipboard::copy_file(path);
}

#[cfg(windows)]
fn copy_file(path: &str) {
    if let Err(error) = copy_drop(path) {
        eprintln!("ade: the file {path} was not copied: {error}");
    }
}

/// `CF_HDROP` as Explorer writes it: a `DROPFILES` of wide names and a list of one.
#[cfg(windows)]
fn copy_drop(path: &str) -> windows::core::Result<()> {
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData};
    use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
    use windows::Win32::System::Ole::CF_HDROP;
    const HEAD: [u32; 5] = [20, 0, 0, 0, 1];
    let mut data: Vec<u8> = HEAD.iter().flat_map(|word| word.to_le_bytes()).collect();
    data.extend(path.encode_utf16().chain([0, 0]).flat_map(u16::to_le_bytes));
    // SAFETY: the block is as large as what is copied into it, and the clipboard owns it once it takes it.
    unsafe {
        let block = GlobalAlloc(GMEM_MOVEABLE, data.len())?;
        std::ptr::copy_nonoverlapping(data.as_ptr(), GlobalLock(block).cast(), data.len());
        let _ = GlobalUnlock(block);
        OpenClipboard(None)?;
        let set = EmptyClipboard().and_then(|()| SetClipboardData(CF_HDROP.0.into(), Some(HANDLE(block.0))));
        CloseClipboard()?;
        set.map(drop)
    }
}
