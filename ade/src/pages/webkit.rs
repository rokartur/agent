//! The DevTools protocol for WebKit, which speaks none of it: the methods the host calls (`ade_host::view`), answered
//! with scripts in worlds of their own and with what the platform's web view can do (`Native`: `mac.rs`, `linux.rs`).

use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::ops::Deref;
use std::path::PathBuf;
use std::rc::{Rc, Weak};
use std::time::Duration;

use ade_host::shell::Url;
use ade_host::view::{Cookie, Heard, Listener};
use base64::Engine as _;
use gpui_kit::AsyncApp;
use serde_json::{Value, json};

pub type Answer<T> = Box<dyn FnOnce(Result<T, Failed>)>;
type Reply = async_channel::Sender<Result<Value, String>>;

/// Why a script gave nothing.
#[derive(Debug)]
pub enum Failed {
    /// It could not be compiled, or threw past its own `try`.
    Script(String),
    Other(String),
}

impl Failed {
    fn text(self) -> String {
        match self {
            Failed::Script(text) | Failed::Other(text) => text,
        }
    }
}

/// The world `pick.js` and `drag.js` live in, which neither the page nor the host's scripts see.
const OWN: &str = "ade-window";
/// What tells the window from a world: `__adeTell` in `OWN`, `__adeConsole` in the page's.
const TELL: &str = "__adeTell";
const CONSOLE: &str = "__adeConsole";
/// The number the host knows the open file chooser by; no element has it.
const CHOOSER: i64 = -1;
/// How long a file input has to ask for the files it was told to take.
const TAKES: Duration = Duration::from_secs(3);

const WORLD_SCRIPT: &str = include_str!("world.js");
const PICK_SCRIPT: &str = include_str!("pick.js");
const DRAG_SCRIPT: &str = include_str!("drag.js");
const CONSOLE_SCRIPT: &str = include_str!("console.js");

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    None,
    Left,
    Middle,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press {
    Down,
    Up,
    Move,
}

/// A pointer event in the web view's own points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pointer {
    pub kind: Press,
    pub x: f64,
    pub y: f64,
    pub button: Button,
    /// The button held, for a move.
    pub held: Button,
    pub clicks: i64,
}

/// A key event as the protocol describes it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct KeyPress {
    pub up: bool,
    pub key: String,
    /// The Windows virtual key code.
    pub code: u32,
    pub alt: bool,
    pub control: bool,
    pub meta: bool,
    pub shift: bool,
    pub text: String,
    /// Editing commands that go with it, `selectAll`.
    pub commands: Vec<String>,
}

/// The part of the page a picture shows, in the view's points, and how much smaller it is made.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Clip {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub scale: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Alert,
    Confirm,
    Prompt,
    BeforeUnload,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Kind::Alert => "alert",
            Kind::Confirm => "confirm",
            Kind::Prompt => "prompt",
            Kind::BeforeUnload => "beforeunload",
        }
    }
}

pub type DialogAnswer = Box<dyn FnOnce(bool, Option<String>)>;
pub type FilesAnswer = Box<dyn FnOnce(Option<Vec<PathBuf>>)>;

/// What the platform's web view does itself. Worlds are named, the page's own is "".
pub trait Native {
    fn load(&self, url: &Url);
    fn back(&self);
    fn forward(&self);
    fn reload(&self);
    /// A press of a mouse's thumb button at a point of the page, for the end to end tests.
    #[cfg(all(feature = "driver", target_os = "macos"))]
    fn thumb(&self, back: bool, x: f64, y: f64);
    /// Ends the page's process, for the end to end tests.
    #[cfg(all(feature = "driver", target_os = "macos"))]
    fn crash(&self);
    /// Its process, whether the inspector shows and the zoom the view gives it, for the end to end tests.
    #[cfg(all(feature = "driver", target_os = "macos"))]
    fn facts(&self) -> (i32, bool, f64);
    /// Turns the page's sound off or on, and says what it then is.
    fn mute(&self, muted: bool) -> Result<bool, String>;
    /// Shows the inspector.
    fn inspect(&self);
    /// Puts the cookies in the page's profile and answers with the hosts of those that are not there afterwards.
    fn store_cookies(&self, cookies: Vec<Cookie>, answer: async_channel::Sender<Result<Vec<String>, String>>);
    /// Runs the body of an async function in the main frame; it returns a string.
    fn run(&self, world: &str, body: &str, answer: Answer<String>);
    /// Runs statements in the page's world and answers with the last one's value.
    fn evaluate(&self, source: &str, answer: Answer<Value>);
    /// Runs in every document from now on, before the page's own scripts.
    fn script(&self, world: &str, source: &str, main_frame: bool);
    /// Has `webkit.messageHandlers[name]` in the world call `Webkit::told`.
    fn listen(&self, world: &str, name: &'static str);
    /// How many pages there are behind the current one, and ahead of it.
    fn history(&self) -> (usize, usize);
    fn reload_fresh(&self);
    fn stop(&self);
    /// The page as a PNG.
    fn picture(&self, clip: Option<Clip>, answer: Answer<Vec<u8>>);
    fn pointer(&self, pointer: Pointer);
    /// Whether the page hears a pointer that only moves: macOS keeps it from a window that is not in front.
    fn hovers(&self) -> bool {
        true
    }
    fn key(&self, key: &KeyPress);
    /// Writes into the focused field, as an input method does.
    fn insert(&self, text: &str);
    fn clear_cookies(&self, answer: Answer<()>);
    fn clear_cache(&self, answer: Answer<()>);
    /// Whether the view tells of each request the page makes, from now on.
    fn follow_requests(&self);
    /// Shows the dialog to the user.
    fn dialog(&self, kind: Kind, message: &str, default: &str, answer: DialogAnswer);
    /// Shows the system's file chooser.
    fn files(&self, multiple: bool, directories: bool, answer: FilesAnswer);
}

/// What the page's place in the window is told: `Emulation`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Metrics {
    pub width: f64,
    pub height: f64,
    pub scale: f64,
}

/// What of a call belongs to whoever holds the web view.
pub enum Outside {
    Metrics(Option<Metrics>),
    /// Some(true) dark, Some(false) light, None the app's.
    Scheme(Option<bool>),
}

struct Pending {
    files: Vec<PathBuf>,
    reply: Reply,
}

/// Who waits for a script's result.
type Waiting = Cell<Option<Box<dyn FnOnce(Result<Value, Failed>)>>>;

/// How long a script of the document before may still answer once the next one is there.
const LATE: Duration = Duration::from_millis(300);

#[derive(Default)]
struct State {
    /// The scripts that run. WebKit does not always say that one went with its document.
    running: Vec<Weak<Waiting>>,
    /// Counts the documents of the main frame: what a number stood for in the last one is gone.
    generation: u64,
    /// The worlds the host knows by number, each in one document.
    contexts: Vec<(String, u64)>,
    bound: HashSet<(String, String)>,
    quiet: bool,
    heeds_console: bool,
    heeds_requests: bool,
    intercepts_files: bool,
    dialog: Option<DialogAnswer>,
    chooser: Option<(bool, FilesAnswer)>,
    prepared: Option<Pending>,
}

pub struct Webkit {
    native: Box<dyn Native>,
    heard: Listener,
    outside: Box<dyn Fn(Outside)>,
    state: RefCell<State>,
    /// The page's zoom without the part that makes an emulated size fit.
    pub zoom: Cell<f64>,
    /// How much smaller than laid out an emulated size is drawn.
    pub fit: Cell<f64>,
    /// The same with the size of the interface.
    pub drawn: Cell<f64>,
    cx: AsyncApp,
    this: Weak<Webkit>,
}

fn parsed(text: &str) -> Result<Value, String> {
    serde_json::from_str(text).map_err(|_| "The page answered in a way Agent cannot read.".into())
}

const GONE: &str = "Cannot find context with specified id";

impl Deref for Webkit {
    type Target = dyn Native;

    fn deref(&self) -> &Self::Target {
        &*self.native
    }
}

impl Webkit {
    pub fn new(heard: Listener, cx: AsyncApp, outside: impl Fn(Outside) + 'static, native: impl FnOnce(Weak<Webkit>) -> Box<dyn Native>) -> Rc<Webkit> {
        let engine = Rc::new_cyclic(|this: &Weak<Webkit>| Webkit {
            native: native(this.clone()),
            heard,
            outside: Box::new(outside),
            state: RefCell::default(),
            zoom: Cell::new(1.),
            fit: Cell::new(1.),
            drawn: Cell::new(1.),
            cx,
            this: this.clone(),
        });
        engine.listen(OWN, TELL);
        for source in [PICK_SCRIPT, DRAG_SCRIPT] {
            engine.native.script(OWN, source, true);
        }
        engine
    }

    pub fn hear(&self, heard: Heard) {
        (self.heard)(heard);
    }

    pub fn protocol(&self, method: &str, params: Value) {
        self.hear(Heard::Protocol { method: method.into(), params });
    }

    /// Waits away from the caller, and goes on with what came.
    pub fn later<T: 'static>(&self, wait: impl Future<Output = T> + 'static, then: impl FnOnce(T) + 'static) {
        self.cx.spawn(async move |_| then(wait.await)).detach();
    }

    /// The main frame has another document now.
    pub fn committed(&self, url: &str) {
        self.let_go();
        let left = {
            let mut state = self.state.borrow_mut();
            state.generation += 1;
            std::mem::take(&mut state.running)
        };
        if left.iter().any(|one| one.strong_count() > 0) {
            self.cx
                .spawn(async move |cx| {
                    cx.background_executor().timer(LATE).await;
                    for answer in left.iter().filter_map(|one| one.upgrade()?.take()) {
                        answer(Err(Failed::Other("The page changed meanwhile.".into())));
                    }
                })
                .detach();
        }
        self.protocol("Page.frameNavigated", json!({ "frame": { "id": "main", "url": url } }));
    }

    /// Answers whatever waits for one: the page went away, or the view closes.
    pub fn let_go(&self) {
        let (dialog, chooser, prepared) = {
            let mut state = self.state.borrow_mut();
            (state.dialog.take(), state.chooser.take(), state.prepared.take())
        };
        if let Some(answer) = dialog {
            answer(false, None);
            self.protocol("Page.javascriptDialogClosed", json!({ "result": false }));
        }
        if let Some((_, answer)) = chooser {
            answer(None);
        }
        if let Some(pending) = prepared {
            let _ = pending.reply.try_send(Err("The page changed meanwhile.".into()));
        }
    }

    pub fn quiet_dialogs(&self) {
        self.state.borrow_mut().quiet = true;
    }

    /// Whether the page's dialogs wait for an answer of the host instead of showing.
    #[cfg(target_os = "linux")]
    pub fn is_quiet(&self) -> bool {
        self.state.borrow().quiet
    }

    /// A dialog of the page, which waits until `answer` is called.
    pub fn asked(&self, kind: Kind, message: &str, default: &str, answer: DialogAnswer) {
        if !self.state.borrow().quiet {
            return self.native.dialog(kind, message, default, answer);
        }
        let before = self.state.borrow_mut().dialog.replace(answer);
        if let Some(before) = before {
            before(false, None);
        }
        self.protocol("Page.javascriptDialogOpening", json!({ "type": kind.name(), "message": message, "defaultPrompt": default }));
    }

    /// The page asks for files.
    pub fn chooses(&self, multiple: bool, directories: bool, answer: FilesAnswer) {
        let prepared = self.state.borrow_mut().prepared.take();
        if let Some(Pending { files, reply }) = prepared {
            let too_many = files.len() > 1 && !multiple;
            answer((!too_many).then_some(files));
            let _ = reply.try_send(if too_many { Err("This file picker takes one file.".into()) } else { Ok(json!({})) });
            return;
        }
        if !self.state.borrow().intercepts_files {
            return self.native.files(multiple, directories, answer);
        }
        let before = self.state.borrow_mut().chooser.replace((multiple, answer));
        if let Some((_, before)) = before {
            before(None);
        }
        let mode = if multiple { "selectMultiple" } else { "selectSingle" };
        self.protocol("Page.fileChooserOpened", json!({ "frameId": "main", "mode": mode, "backendNodeId": CHOOSER }));
    }

    /// A script of a world told something through `name`.
    pub fn told(&self, world: &str, name: &str, text: &str) {
        match (world, name) {
            (OWN, TELL) => {
                let Ok(said) = parsed(text) else { return };
                if let Some(number) = said["picked"].as_i64() {
                    self.protocol("Overlay.inspectNodeRequested", json!({ "backendNodeId": number }));
                } else if said["drag"].is_object() {
                    self.protocol("Input.dragIntercepted", json!({ "data": said["drag"] }));
                }
            }
            ("", CONSOLE) => {
                let Ok(said) = parsed(text) else { return };
                if said["console"].is_object() {
                    self.protocol("Runtime.consoleAPICalled", said["console"].clone());
                } else if said["exception"].is_object() {
                    self.protocol("Runtime.exceptionThrown", json!({ "exceptionDetails": said["exception"] }));
                }
            }
            _ => self.protocol("Runtime.bindingCalled", json!({ "name": name, "payload": text })),
        }
    }

    fn listen(&self, world: &str, name: &'static str) {
        self.native.listen(world, name);
        self.native.script(world, &teller(name), false);
    }

    fn context(&self, world: &str) -> i64 {
        let mut state = self.state.borrow_mut();
        let wanted = (world.to_string(), state.generation);
        // The worlds of documents that are gone are dropped from the front, their numbers stay taken.
        if let Some(at) = state.contexts.iter().position(|context| *context == wanted) {
            return at as i64 + 1;
        }
        state.contexts.push(wanted);
        state.contexts.len() as i64
    }

    /// The world context `id` stands for, while its document is there.
    fn world(&self, id: i64) -> Result<String, String> {
        let state = self.state.borrow();
        let context = usize::try_from(id - 1).ok().and_then(|at| state.contexts.get(at));
        context.filter(|(_, generation)| *generation == state.generation).map(|(world, _)| world.clone()).ok_or_else(|| GONE.into())
    }

    /// The world and the number object `id` has there.
    fn object(&self, id: &str) -> Result<(i64, String, i64), String> {
        let (context, number) = id.split_once(':').and_then(|(context, number)| Some((context.parse().ok()?, number.parse().ok()?))).ok_or("Invalid remote object id")?;
        Ok((context, self.world(context)?, number))
    }

    /// Runs a body that returns what `world.js` writes, and gives its result with the numbers made into object ids.
    fn answered(&self, context: i64, world: &str, body: String, answer: impl FnOnce(Result<Value, Failed>) + 'static) {
        let waiting: Rc<Waiting> = Rc::new(Cell::new(Some(Box::new(answer))));
        {
            let mut state = self.state.borrow_mut();
            state.running.retain(|one| one.strong_count() > 0);
            state.running.push(Rc::downgrade(&waiting));
        }
        let read = move |result: Result<String, Failed>| {
            let Some(answer) = waiting.take() else { return };
            answer(result.and_then(|text| parsed(&text).map_err(Failed::Other)).map(|mut value| {
                if let Some(result) = value.get_mut("result").and_then(Value::as_object_mut)
                    && let Some(number) = result.remove("number")
                {
                    result.insert("objectId".into(), format!("{context}:{number}").into());
                }
                value
            }));
        };
        self.native.run(world, &body, Box::new(read));
    }

    pub fn call(&self, method: &str, params: &Value, reply: Reply) {
        let done = |result: Result<Value, String>| drop(reply.try_send(result));
        let empty = || Ok(json!({}));
        match method {
            "Page.enable" | "DOM.enable" | "Overlay.enable" => done(empty()),
            "Page.getFrameTree" => done(Ok(json!({ "frameTree": { "frame": { "id": "main" } } }))),
            "Page.createIsolatedWorld" => {
                let world = params["worldName"].as_str().unwrap_or_default();
                done(Ok(json!({ "executionContextId": self.context(world) })));
            }
            "Page.addScriptToEvaluateOnNewDocument" => {
                let (world, source) = (params["worldName"].as_str().unwrap_or_default(), params["source"].as_str().unwrap_or_default());
                self.native.script(world, source, false);
                if params["runImmediately"] == true {
                    self.native.run(world, source, Box::new(|_| {}));
                }
                done(Ok(json!({ "identifier": "1" })));
            }
            "Page.reload" => {
                self.native.reload_fresh();
                done(empty());
            }
            "Page.stopLoading" => {
                self.native.stop();
                done(empty());
            }
            "Page.getNavigationHistory" => {
                let (behind, ahead) = self.native.history();
                let entries: Vec<Value> = (0..=behind + ahead).map(|id| json!({ "id": id })).collect();
                done(Ok(json!({ "currentIndex": behind, "entries": entries })));
            }
            "Page.captureScreenshot" => {
                let clip = params.get("clip").map(|clip| {
                    let side = |name: &str| clip[name].as_f64().unwrap_or_default() * self.zoom.get() * self.drawn.get();
                    Clip { x: side("x"), y: side("y"), width: side("width"), height: side("height"), scale: clip["scale"].as_f64().unwrap_or(1.) }
                });
                let answer = move |png: Result<Vec<u8>, Failed>| {
                    let _ = reply.try_send(png.map(|png| json!({ "data": base64::engine::general_purpose::STANDARD.encode(png) })).map_err(Failed::text));
                };
                self.native.picture(clip, Box::new(answer));
            }
            "Page.handleJavaScriptDialog" => {
                let Some(answer) = self.state.borrow_mut().dialog.take() else { return done(Err("No dialog is showing".into())) };
                let accept = params["accept"] == true;
                answer(accept, accept.then(|| params["promptText"].as_str().unwrap_or_default().to_string()));
                self.protocol("Page.javascriptDialogClosed", json!({ "result": accept }));
                done(empty());
            }
            "Page.setInterceptFileChooserDialog" => {
                let enabled = params["enabled"] == true;
                self.state.borrow_mut().intercepts_files = enabled;
                // The user has the tab now: the chooser that waited for the agent is theirs.
                let waiting = if enabled { None } else { self.state.borrow_mut().chooser.take() };
                if let Some((multiple, answer)) = waiting {
                    self.native.files(multiple, false, answer);
                }
                done(empty());
            }
            "Runtime.enable" => {
                if !std::mem::replace(&mut self.state.borrow_mut().heeds_console, true) {
                    self.native.listen("", CONSOLE);
                    self.native.script("", CONSOLE_SCRIPT, false);
                    self.native.run("", CONSOLE_SCRIPT, Box::new(|_| {}));
                }
                done(empty());
            }
            "Network.enable" | "Log.enable" => {
                if !std::mem::replace(&mut self.state.borrow_mut().heeds_requests, true) {
                    self.native.follow_requests();
                }
                done(empty());
            }
            "Runtime.addBinding" => {
                let (name, world) = (params["name"].as_str().unwrap_or_default(), params["executionContextName"].as_str().unwrap_or_default());
                // The one name the host binds; a handler keeps its name for the life of the view.
                if self.state.borrow_mut().bound.insert((world.into(), name.into())) {
                    let name: &'static str = Box::leak(name.to_string().into_boxed_str());
                    self.listen(world, name);
                }
                self.native.run(world, &teller(name), Box::new(move |result| drop(reply.try_send(result.map(|_| json!({})).map_err(Failed::text)))));
            }
            // The binding is a function of the world alone, which goes with its document.
            "Runtime.removeBinding" => done(empty()),
            "Runtime.evaluate" => self.evaluate(params, reply),
            "Runtime.callFunctionOn" => self.call_function(params, reply),
            "Runtime.releaseObjectGroup" => {
                let body =
                    format!("for (const [number, {{ group }}] of globalThis.__adeKept?.all ?? []) if (group === {}) globalThis.__adeKept.all.delete(number); return \"\";", params["objectGroup"]);
                self.native.run(OWN, &body, Box::new(move |_| drop(reply.try_send(Ok(json!({}))))));
            }
            "DOM.resolveNode" => {
                let node = params["backendNodeId"].as_i64().unwrap_or_default();
                done(Ok(json!({ "object": { "type": "object", "subtype": "node", "objectId": format!("{}:{node}", self.context(OWN)) } })));
            }
            "DOM.setFileInputFiles" => self.set_files(params, reply),
            "Overlay.setInspectMode" => {
                let colors = if params["mode"] == "none" { Value::Null } else { params["highlightConfig"].clone() };
                self.native.run(
                    OWN,
                    &format!("{PICK_SCRIPT}\nglobalThis.__adePick({colors}); return \"\";"),
                    Box::new(move |result| drop(reply.try_send(result.map(|_| json!({})).map_err(Failed::text)))),
                );
            }
            "Emulation.setEmulatedMedia" => {
                let scheme = params["features"].as_array().into_iter().flatten().find(|feature| feature["name"] == "prefers-color-scheme");
                (self.outside)(Outside::Scheme(match scheme.and_then(|scheme| scheme["value"].as_str()) {
                    Some("dark") => Some(true),
                    Some("light") => Some(false),
                    _ => None,
                }));
                done(empty());
            }
            "Emulation.setDeviceMetricsOverride" => {
                let side = |name: &str| params[name].as_f64().unwrap_or(1.).max(1.);
                let scale = params["scale"].as_f64().filter(|scale| *scale > 0.).unwrap_or(1.);
                (self.outside)(Outside::Metrics(Some(Metrics { width: side("width"), height: side("height"), scale })));
                done(empty());
            }
            "Emulation.clearDeviceMetricsOverride" => {
                (self.outside)(Outside::Metrics(None));
                done(empty());
            }
            "Network.clearBrowserCookies" => self.native.clear_cookies(Box::new(move |result| drop(reply.try_send(result.map(|()| json!({})).map_err(Failed::text))))),
            "Network.clearBrowserCache" => self.native.clear_cache(Box::new(move |result| drop(reply.try_send(result.map(|()| json!({})).map_err(Failed::text))))),
            "Input.dispatchMouseEvent" => {
                self.mouse(params);
                self.settle(reply);
            }
            "Input.dispatchKeyEvent" => {
                self.native.key(&key_press(params));
                self.settle(reply);
            }
            "Input.insertText" => {
                self.native.insert(params["text"].as_str().unwrap_or_default());
                self.settle(reply);
            }
            "Input.setInterceptDrags" => {
                let body = format!("{DRAG_SCRIPT}\nglobalThis.__adeDrag({}); return \"\";", params["enabled"] == true);
                self.native.run(OWN, &body, Box::new(move |result| drop(reply.try_send(result.map(|_| json!({})).map_err(Failed::text)))));
            }
            "Input.dispatchDragEvent" => {
                // In the page's own pixels: the events are made by a script there.
                let body = format!("globalThis.__adeDragged({}, {}, {}, {}); return \"\";", params["type"], params["x"], params["y"], params["data"]);
                self.native.run(OWN, &body, Box::new(move |result| drop(reply.try_send(result.map(|_| json!({})).map_err(Failed::text)))));
            }
            _ => done(Err(format!("'{method}' wasn't found"))),
        }
    }

    /// Answers once the page has taken what was sent to it before: a script runs after the input already on its way.
    fn settle(&self, reply: Reply) {
        self.native.run(OWN, "return \"\";", Box::new(move |_| drop(reply.try_send(Ok(json!({}))))));
    }

    fn mouse(&self, params: &Value) {
        let button = |name: &str| match name {
            "left" => Button::Left,
            "middle" => Button::Middle,
            "right" => Button::Right,
            _ => Button::None,
        };
        let kind = match params["type"].as_str() {
            Some("mousePressed") => Press::Down,
            Some("mouseReleased") => Press::Up,
            _ => Press::Move,
        };
        let held = match params["buttons"].as_i64().unwrap_or_default() {
            held if held & 1 != 0 => Button::Left,
            held if held & 2 != 0 => Button::Right,
            held if held & 4 != 0 => Button::Middle,
            _ => Button::None,
        };
        // A script counts in the page's own pixels; the host counted in how much smaller an emulated size is drawn.
        let within = |side: &str| params[side].as_f64().unwrap_or_default() / self.fit.get();
        let place = |side: &str| within(side) * self.zoom.get() * self.drawn.get();
        let pointer = Pointer { kind, x: place("x"), y: place("y"), button: button(params["button"].as_str().unwrap_or_default()), held, clicks: params["clickCount"].as_i64().unwrap_or_default() };
        // A press takes the pointer along as well: what it was over before hears that it left.
        if (kind == Press::Down || (kind == Press::Move && held == Button::None)) && !self.native.hovers() {
            let body = format!("{DRAG_SCRIPT}\nglobalThis.__adeHover({}, {}); return \"\";", within("x"), within("y"));
            self.native.run(OWN, &body, Box::new(|_| {}));
            if kind == Press::Move {
                return;
            }
        }
        if pointer.button != Button::Middle {
            return self.native.pointer(pointer);
        }
        // No event the app can make says it is the middle button: a script of the page's world presses it.
        if kind == Press::Up {
            let body = format!(
                "const target = document.elementFromPoint({x}, {y}); if (!target) return \"\";
                const event = (type, buttons) => new MouseEvent(type, {{ bubbles: true, cancelable: true, composed: true, view: window, detail: 1, clientX: {x}, clientY: {y}, button: 1, buttons }});
                target.dispatchEvent(event(\"mousedown\", 4)); target.dispatchEvent(event(\"mouseup\", 0));
                const link = target.closest(\"a[href]\");
                if (target.dispatchEvent(event(\"auxclick\", 0)) && link) window.open(link.href); return \"\";",
                x = within("x"),
                y = within("y")
            );
            self.native.run("", &body, Box::new(|_| {}));
        }
    }

    fn evaluate(&self, params: &Value, reply: Reply) {
        let source = params["expression"].as_str().unwrap_or_default().to_string();
        let world = match params["contextId"].as_i64().map(|context| self.world(context)).transpose() {
            Ok(world) => world.unwrap_or_default(),
            Err(error) => return drop(reply.try_send(Err(error))),
        };
        let (by_value, awaited) = (params["returnByValue"] == true, if params["awaitPromise"] == true { "await " } else { "" });
        let wrapped = move |expression: &str| {
            format!(
                "const __ade = (() => {{ {WORLD_SCRIPT}\nreturn {{ answer, thrown }}; }})();
                try {{ return __ade.answer({awaited}({expression}\n), {by_value}); }}
                catch (error) {{ return error instanceof EvalError ? JSON.stringify({{ refused: true }}) : __ade.thrown(error); }}"
            )
        };
        let context = self.context(&world);
        // As an expression first; statements go through `eval`, and past a page that forbids that, to the view itself.
        let again = (self.this.clone(), world.clone(), source.clone());
        self.answered(context, &world, wrapped(&source), move |result| {
            let (this, world, source) = again;
            let Some(this) = this.upgrade() else { return };
            if !matches!(result, Err(Failed::Script(_))) {
                return drop(reply.try_send(result.map_err(Failed::text)));
            }
            let body = wrapped(&format!("(0, eval)({})", Value::from(source.clone())));
            let weak = this.this.clone();
            this.answered(context, &world, body, move |result| {
                let Some(this) = weak.upgrade() else { return };
                match result {
                    Ok(value) if value["refused"] == true => this.native.evaluate(
                        &source,
                        Box::new(move |result| {
                            let _ = reply.try_send(match result {
                                Ok(value) => Ok(json!({ "result": { "type": "object", "value": value } })),
                                Err(Failed::Script(text)) => Ok(json!({ "exceptionDetails": { "text": "Uncaught", "exception": { "description": text } } })),
                                Err(Failed::Other(text)) => Err(text),
                            });
                        }),
                    ),
                    result => drop(reply.try_send(result.map_err(Failed::text))),
                }
            });
        });
    }

    fn call_function(&self, params: &Value, reply: Reply) {
        let declaration = params["functionDeclaration"].as_str().unwrap_or_default();
        let given: Vec<Value> = params["arguments"].as_array().into_iter().flatten().map(|argument| argument["value"].clone()).collect();
        let on = match params["objectId"].as_str() {
            Some(id) => self.object(id).map(|(context, world, number)| (context, world, Some(number))),
            None => {
                let context = params["executionContextId"].as_i64().unwrap_or_default();
                self.world(context).map(|world| (context, world, None))
            }
        };
        let (context, world, number) = match on {
            Ok(on) => on,
            Err(error) => return drop(reply.try_send(Err(error))),
        };
        if number == Some(CHOOSER) {
            // The one thing the host does to an open chooser: it goes away without files.
            let open = self.state.borrow_mut().chooser.take();
            if let Some((_, answer)) = open {
                answer(None);
            }
            return drop(reply.try_send(Ok(json!({ "result": { "type": "undefined" } }))));
        }
        let this = number.map_or("undefined".into(), |number| format!("__ade.kept.all.get({number}).value"));
        let (awaited, by_value) = (if params["awaitPromise"] == true { "await " } else { "" }, params["returnByValue"] == true);
        let body = format!(
            "const __ade = (() => {{ {WORLD_SCRIPT}\nreturn {{ answer, thrown, kept }}; }})();
            try {{ return __ade.answer({awaited}({declaration}\n).apply({this}, {}), {by_value}); }} catch (error) {{ return __ade.thrown(error); }}",
            Value::from(given)
        );
        self.answered(context, &world, body, move |result| drop(reply.try_send(result.map_err(Failed::text))));
    }

    fn set_files(&self, params: &Value, reply: Reply) {
        let files: Vec<PathBuf> = params["files"].as_array().into_iter().flatten().filter_map(Value::as_str).map(PathBuf::from).collect();
        if params["backendNodeId"].as_i64() == Some(CHOOSER) {
            let Some((_, answer)) = self.state.borrow_mut().chooser.take() else { return drop(reply.try_send(Err("No file picker is open.".into()))) };
            answer(Some(files));
            return drop(reply.try_send(Ok(json!({}))));
        }
        let (_, world, number) = match self.object(params["objectId"].as_str().unwrap_or_default()) {
            Ok(object) => object,
            Err(error) => return drop(reply.try_send(Err(error))),
        };
        let input = format!("const input = globalThis.__adeKept?.all.get({number})?.value; if (!input) throw new Error(\"gone\");");
        if files.is_empty() {
            let body = format!("{input} input.value = \"\"; for (const type of [\"input\", \"change\"]) input.dispatchEvent(new Event(type, {{ bubbles: true }})); return \"\";");
            return self.native.run(&world, &body, Box::new(move |result| drop(reply.try_send(result.map(|_| json!({})).map_err(Failed::text)))));
        }
        // The input asks for files as if the user had clicked it, and gets these.
        let before = self.state.borrow_mut().prepared.replace(Pending { files, reply });
        if let Some(before) = before {
            let _ = before.reply.try_send(Err("Other files were chosen meanwhile.".into()));
        }
        self.native.run(&world, &format!("{input} input.click(); return \"\";"), Box::new(|_| {}));
        let this = self.this.clone();
        self.cx
            .spawn(async move |cx| {
                cx.background_executor().timer(TAKES).await;
                let late = this.upgrade().and_then(|this| this.state.borrow_mut().prepared.take());
                if let Some(late) = late {
                    let _ = late.reply.try_send(Err("The page did not take the files.".into()));
                }
            })
            .detach();
    }
}

/// Makes `name` a function of a world that passes a text on to the window.
fn teller(name: &str) -> String {
    let name = Value::from(name);
    format!("if (globalThis.webkit?.messageHandlers?.[{name}]) globalThis[{name}] = (text) => webkit.messageHandlers[{name}].postMessage(String(text));")
}

fn key_press(params: &Value) -> KeyPress {
    let held = params["modifiers"].as_u64().unwrap_or_default();
    KeyPress {
        up: params["type"] == "keyUp",
        key: params["key"].as_str().unwrap_or_default().into(),
        code: params["windowsVirtualKeyCode"].as_u64().unwrap_or_default() as u32,
        alt: held & 1 != 0,
        control: held & 2 != 0,
        meta: held & 4 != 0,
        shift: held & 8 != 0,
        text: params["text"].as_str().unwrap_or_default().into(),
        commands: params["commands"].as_array().into_iter().flatten().filter_map(Value::as_str).map(String::from).collect(),
    }
}
