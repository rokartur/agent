//! The seam between the host and the window over it. The host never draws and never waits for the window: it keeps its
//! state by type, tells the window what changed (`emit`) and asks it for what only a window can do (`Request`), and
//! the window says which windows it has open (`AppHandle::opened`, `AppHandle::closed`).

use std::any::{Any, TypeId};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt;
use std::ops::Deref;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, RwLock};

use serde::Serialize;
use serde_json::Value;
pub use url::Url;

/// The app's name as the system shows it.
pub const PRODUCT: &str = "Agent";
/// The bundle identifier: what macOS trusts an update by and Windows files a notification under.
pub const IDENTIFIER: &str = if cfg!(target_os = "macos") { "com.rokartur.agent" } else { "com.rokartur.ade" };

#[derive(Debug)]
pub struct Error(String);

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

impl Error {
    pub(crate) fn new(text: impl Into<String>) -> Self {
        Error(text.into())
    }
}

pub type Result<T> = std::result::Result<T, Error>;

fn gone() -> Error {
    Error("the window is gone".into())
}

/// Something the host told the window.
#[derive(Clone, Debug)]
pub struct Event {
    /// The window it is for; None for all of them.
    pub window: Option<String>,
    pub name: String,
    pub payload: Value,
}

/// What only the window's side can do.
pub enum Request {
    /// Runs on the main thread.
    Run(Box<dyn FnOnce() + Send>),
    Event(Event),
    Window(String, WindowAct),
    /// The unread count on the app's icon; None clears it.
    Badge(Option<u32>),
    /// Posts a system notification; a click on it goes to `notice::clicked` with `key`.
    Notify {
        key: String,
        title: String,
        body: String,
    },
    /// Builds the application menu anew: its language or what it lists changed.
    Menu,
    /// The system's folder or file chooser over the window; None for a cancel.
    Pick {
        window: String,
        folder: bool,
        start: Option<PathBuf>,
        answer: async_channel::Sender<std::result::Result<Option<PathBuf>, String>>,
    },
    /// Makes a web page over a window, and answers once it is there.
    Page(Box<crate::view::Spec>, async_channel::Sender<std::result::Result<(), String>>),
    View(String, crate::view::Act),
    /// Deletes what the system keeps of a page profile, by its folder, where that is not in the folder itself.
    ForgetProfile(PathBuf),
    Exit(i32),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum WindowAct {
    /// Out of the Dock or the taskbar, on screen and in front.
    Raise,
    /// The interface takes the keyboard back from a web page over it.
    Focus,
    Hide,
    Close,
    Minimize,
    Fullscreen(bool),
    /// The size of the whole interface, 1 is the actual one.
    Zoom(f64),
    /// Draws the window anew from what is saved.
    Reload,
    Edit(Edit),
    /// The application menu, at this point of the window: off macOS there is no menu bar.
    Menu(f64, f64),
}

/// An editing command for whatever has the keyboard. `PasteAndMatchStyle` is the paste behind "Paste as Text".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edit {
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    PasteAndMatchStyle,
    Delete,
    SelectAll,
}

/// What the window's side last said of one of its windows.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WindowState {
    pub focused: bool,
    pub fullscreen: bool,
}

type Listener = Arc<dyn Fn(&Event) + Send + Sync>;

struct Inner {
    states: RwLock<HashMap<TypeId, &'static (dyn Any + Send + Sync)>>,
    windows: Mutex<BTreeMap<String, WindowState>>,
    views: Mutex<HashSet<String>>,
    listeners: Mutex<HashMap<EventId, (String, Listener)>>,
    next_listener: AtomicU32,
    requests: async_channel::Sender<Request>,
}

pub type EventId = u32;

#[derive(Clone)]
pub struct AppHandle(Arc<Inner>);

/// The host's handle and what it asks of the window. A test may drop the receiver: requests then go nowhere.
pub fn app() -> (AppHandle, async_channel::Receiver<Request>) {
    let (requests, received) = async_channel::unbounded();
    let inner = Inner { states: RwLock::default(), windows: Mutex::default(), views: Mutex::default(), listeners: Mutex::default(), next_listener: AtomicU32::new(1), requests };
    (AppHandle(Arc::new(inner)), received)
}

/// A piece of the host's state, kept for as long as the process runs.
pub struct State<'a, T: Send + Sync + 'static>(&'a T);

impl<T: Send + Sync + 'static> Clone for State<'_, T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T: Send + Sync + 'static> Copy for State<'_, T> {}

impl<'a, T: Send + Sync + 'static> State<'a, T> {
    pub fn inner(&self) -> &'a T {
        self.0
    }
}

impl<T: Send + Sync + 'static> Deref for State<'_, T> {
    type Target = T;

    fn deref(&self) -> &T {
        self.0
    }
}

impl AppHandle {
    /// Keeps `value` as the state of its type, until the process ends. False when there already is one.
    pub fn manage<T: Send + Sync + 'static>(&self, value: T) -> bool {
        let mut states = self.0.states.write().unwrap();
        if states.contains_key(&TypeId::of::<T>()) {
            return false;
        }
        // One value per type and process: a reference that never ends keeps `State` free of locks and counts.
        states.insert(TypeId::of::<T>(), Box::leak(Box::new(value)));
        true
    }

    pub fn try_state<T: Send + Sync + 'static>(&self) -> Option<State<'static, T>> {
        let kept = *self.0.states.read().unwrap().get(&TypeId::of::<T>())?;
        kept.downcast_ref().map(State)
    }

    /// Panics when nothing of this type is managed, which only a missing line in `start` can cause.
    pub fn state<T: Send + Sync + 'static>(&self) -> State<'static, T> {
        self.try_state().unwrap_or_else(|| panic!("no state of type {}", std::any::type_name::<T>()))
    }

    pub fn request(&self, request: Request) -> Result<()> {
        self.0.requests.try_send(request).map_err(|_| gone())
    }

    pub fn run_on_main_thread(&self, run: impl FnOnce() + Send + 'static) -> Result<()> {
        self.request(Request::Run(Box::new(run)))
    }

    fn send(&self, window: Option<&str>, name: &str, payload: impl Serialize) -> Result<()> {
        let payload = serde_json::to_value(payload).map_err(|error| Error(error.to_string()))?;
        let event = Event { window: window.map(String::from), name: name.into(), payload };
        // Not under the lock: a listener may emit or stop listening.
        let hearing: Vec<_> = self.0.listeners.lock().unwrap().values().filter(|(heard, _)| heard == name).map(|(_, listener)| listener.clone()).collect();
        hearing.iter().for_each(|listener| listener(&event));
        self.request(Request::Event(event))
    }

    pub fn emit(&self, name: &str, payload: impl Serialize) -> Result<()> {
        self.send(None, name, payload)
    }

    pub fn emit_to(&self, window: impl AsRef<str>, name: &str, payload: impl Serialize) -> Result<()> {
        self.send(Some(window.as_ref()), name, payload)
    }

    /// Hears every event of this name, on the thread that emits it.
    pub fn listen(&self, name: &str, listener: impl Fn(&Event) + Send + Sync + 'static) -> EventId {
        let id = self.0.next_listener.fetch_add(1, Ordering::Relaxed);
        self.0.listeners.lock().unwrap().insert(id, (name.into(), Arc::new(listener)));
        id
    }

    pub fn unlisten(&self, id: EventId) {
        self.0.listeners.lock().unwrap().remove(&id);
    }

    /// The window's side opened window `label`, or its state changed.
    pub fn opened(&self, label: &str, state: WindowState) {
        self.0.windows.lock().unwrap().insert(label.into(), state);
    }

    /// Window `label` closed.
    pub fn closed(&self, label: &str) {
        self.0.windows.lock().unwrap().remove(label);
    }

    pub fn windows(&self) -> Vec<Window> {
        self.0.windows.lock().unwrap().keys().map(|label| Window { app: self.clone(), label: label.clone() }).collect()
    }

    pub fn window(&self, label: &str) -> Option<Window> {
        self.0.windows.lock().unwrap().contains_key(label).then(|| Window { app: self.clone(), label: label.into() })
    }

    /// The web page of this label, while it is open.
    pub fn view(&self, label: &str) -> Option<crate::view::View> {
        self.0.views.lock().unwrap().contains(label).then(|| crate::view::View::of(self, label))
    }

    pub(crate) fn view_opened(&self, label: &str) {
        self.0.views.lock().unwrap().insert(label.into());
    }

    /// Web page `label` is gone: closed, or its window with it.
    pub fn view_closed(&self, label: &str) {
        self.0.views.lock().unwrap().remove(label);
    }

    /// The caller of a command that a window makes for itself.
    pub fn caller(&self, label: &str) -> Window {
        Window { app: self.clone(), label: label.into() }
    }

    pub fn exit(&self, code: i32) {
        if self.request(Request::Exit(code)).is_err() {
            std::process::exit(code);
        }
    }

    pub fn downloads(&self) -> Option<PathBuf> {
        dirs::download_dir().or_else(|| dirs::home_dir().map(|home| home.join("Downloads")))
    }
}

/// One of the app's windows by its label: `main`, or `pop-<n>` for a tab in a window of its own.
#[derive(Clone)]
pub struct Window {
    app: AppHandle,
    label: String,
}

impl Window {
    pub fn label(&self) -> &str {
        &self.label
    }

    pub fn app_handle(&self) -> &AppHandle {
        &self.app
    }

    pub fn act(&self, act: WindowAct) -> Result<()> {
        self.status()?;
        self.app.request(Request::Window(self.label.clone(), act))
    }

    /// The host's state of type `T`.
    pub fn state<T: Send + Sync + 'static>(&self) -> State<'static, T> {
        self.app.state()
    }

    pub fn status(&self) -> Result<WindowState> {
        self.app.0.windows.lock().unwrap().get(&self.label).copied().ok_or_else(gone)
    }

    pub fn emit(&self, name: &str, payload: impl Serialize) -> Result<()> {
        self.app.emit(name, payload)
    }
}

/// The bytes a command takes, with what the sender says of them.
#[derive(Clone, Debug, Default)]
pub struct Upload {
    pub bytes: Vec<u8>,
    notes: BTreeMap<String, String>,
}

impl Upload {
    pub fn new(bytes: Vec<u8>) -> Self {
        Self { bytes, notes: BTreeMap::new() }
    }

    pub fn with(mut self, note: &str, value: impl Into<String>) -> Self {
        self.notes.insert(note.into(), value.into());
        self
    }

    pub fn note(&self, note: &str) -> Option<&str> {
        self.notes.get(note).map(String::as_str)
    }
}

/// Values a command keeps sending to whoever called it.
pub struct Channel<T>(Arc<dyn Fn(T) -> bool + Send + Sync>);

impl<T> Clone for Channel<T> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<T: Send + 'static> Channel<T> {
    /// `send` says whether anyone still takes the values.
    pub fn new(send: impl Fn(T) -> bool + Send + Sync + 'static) -> Self {
        Self(Arc::new(send))
    }

    pub fn pair() -> (Self, async_channel::Receiver<T>) {
        let (sender, receiver) = async_channel::unbounded();
        (Self::new(move |value| sender.try_send(value).is_ok()), receiver)
    }

    pub fn send(&self, value: T) -> Result<()> {
        if (self.0)(value) { Ok(()) } else { Err(gone()) }
    }
}

/// Threads for the host's own work, apart from the window's: the window blocks on neither.
pub mod task {
    use std::future::Future;
    use std::pin::Pin;
    use std::sync::{Arc, LazyLock};
    use std::task::{Context, Poll, Wake, Waker};

    pub type Mutex<T> = async_lock::Mutex<T>;

    /// The task panicked.
    #[derive(Debug)]
    pub struct Failed;

    impl std::fmt::Display for Failed {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("the work stopped before it was done")
        }
    }

    impl std::error::Error for Failed {}

    /// A running task. Dropping it lets the task run on.
    pub struct Handle<T>(Pin<Box<dyn Future<Output = Result<T, Failed>> + Send>>);

    impl<T: Send + 'static> Handle<T> {
        fn new(result: async_channel::Receiver<T>) -> Self {
            Self(Box::pin(async move { result.recv().await.map_err(|_| Failed) }))
        }
    }

    impl<T> Future for Handle<T> {
        type Output = Result<T, Failed>;

        fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
            self.0.as_mut().poll(cx)
        }
    }

    pub fn spawn<T: Send + 'static>(work: impl Future<Output = T> + Send + 'static) -> Handle<T> {
        let (sender, result) = async_channel::bounded(1);
        executor()
            .spawn(async move {
                let _ = sender.try_send(work.await);
            })
            .detach();
        Handle::new(result)
    }

    /// `smol::spawn` has one thread for everything, and a command that runs Git holds its thread until Git ends.
    fn executor() -> &'static smol::Executor<'static> {
        static EXECUTOR: LazyLock<&smol::Executor> = LazyLock::new(|| {
            let executor: &'static smol::Executor = Box::leak(Box::default());
            for _ in 0..std::thread::available_parallelism().map_or(4, |cores| cores.get()) {
                let run = move || smol::future::block_on(executor.run(smol::future::pending::<()>()));
                let work = move || {
                    loop {
                        // A task that panics takes only itself down.
                        let _ = std::panic::catch_unwind(run);
                    }
                };
                std::thread::Builder::new().name("host".into()).spawn(work).expect("a thread for the host");
            }
            executor
        });
        *EXECUTOR
    }

    pub fn spawn_blocking<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Handle<T> {
        let (sender, result) = async_channel::bounded(1);
        smol::unblock(move || {
            let _ = sender.try_send(work());
        })
        .detach();
        Handle::new(result)
    }

    /// Runs `work` to its end on this thread, without running any other task meanwhile: a caller may hold a lock.
    pub fn block_on<T>(work: impl Future<Output = T>) -> T {
        struct Unpark(std::thread::Thread);
        impl Wake for Unpark {
            fn wake(self: Arc<Self>) {
                self.0.unpark();
            }
        }
        let waker = Waker::from(Arc::new(Unpark(std::thread::current())));
        let mut context = Context::from_waker(&waker);
        let mut work = std::pin::pin!(work);
        loop {
            if let Poll::Ready(value) = work.as_mut().poll(&mut context) {
                return value;
            }
            std::thread::park();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn state_events_and_windows_reach_who_asked() {
        let (app, requests) = app();
        assert!(app.manage(7u8) && !app.manage(8u8));
        assert_eq!(*app.state::<u8>(), 7);
        assert!(app.try_state::<u16>().is_none());

        let heard = Arc::new(Mutex::new(Vec::new()));
        let (log, handle) = (heard.clone(), app.clone());
        let id = app.listen("changed", move |event| {
            log.lock().unwrap().push(event.payload.clone());
            // A listener may emit: the lock is not held.
            let _ = handle.emit("other", ());
        });
        app.emit("changed", 1).unwrap();
        app.unlisten(id);
        app.emit_to("main", "changed", 2).unwrap();
        assert_eq!(*heard.lock().unwrap(), [Value::from(1)]);
        let events: Vec<_> = std::iter::from_fn(|| requests.try_recv().ok()).filter_map(|request| if let Request::Event(event) = request { Some((event.window, event.name)) } else { None }).collect();
        assert_eq!(events, [(None, "other".to_string()), (None, "changed".into()), (Some("main".into()), "changed".into())]);

        assert!(app.window("main").is_none());
        app.opened("main", WindowState { focused: true, fullscreen: false });
        assert!(app.window("main").unwrap().status().unwrap().focused);
        app.window("main").unwrap().act(WindowAct::Raise).unwrap();
        assert!(matches!(requests.try_recv(), Ok(Request::Window(label, WindowAct::Raise)) if label == "main"));
        let main = app.window("main").unwrap();
        app.closed("main");
        assert!(main.act(WindowAct::Raise).is_err());
    }

    #[test]
    fn work_ends_with_its_value_or_says_it_failed() {
        assert_eq!(task::block_on(task::spawn_blocking(|| 5)).unwrap(), 5);
        assert_eq!(task::block_on(task::spawn(async { task::spawn_blocking(|| 6).await.unwrap() })).unwrap(), 6);
        assert!(task::block_on(task::spawn_blocking(|| panic!("expected"))).is_err());
        assert!(task::block_on(task::spawn(async { panic!("expected") })).is_err());
    }

    #[test]
    fn a_task_that_holds_its_thread_leaves_the_others_running() {
        let (free, held) = std::sync::mpsc::channel();
        let holds = task::spawn(async move { held.recv_timeout(std::time::Duration::from_secs(5)) });
        drop(task::spawn(async move { free.send(()) }));
        assert_eq!(task::block_on(holds).unwrap(), Ok(()));
    }
}
