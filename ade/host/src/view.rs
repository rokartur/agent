//! A web page over the window: the system's web view, which only the window's side can make and hold. The host asks for
//! one with a `Spec`, drives it with `View`, and hears what the page does on the spec's listener. What Chromium's
//! DevTools protocol calls a method is the shared language of both sides (`View::call`): WebView2 speaks it itself,
//! and the window answers the same methods for WebKit.

use std::sync::Arc;

use serde_json::Value;

use crate::shell::{AppHandle, Error, Request, Result, Url};

/// Where a page sits in its window, in logical pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// What the main frame did.
#[derive(Clone, Debug, PartialEq)]
pub enum Frame {
    NavigationStarted {
        url: Url,
    },
    DocumentCommitted {
        url: Url,
    },
    /// The document changed its own address.
    AddressChanged {
        url: Url,
    },
    NavigationFailed {
        url: Url,
    },
    LoadingStateChanged {
        is_loading: bool,
    },
    RendererTerminated,
}

/// What a page told the window's side.
#[derive(Clone, Debug, PartialEq)]
pub enum Heard {
    Frame(Frame),
    Title(String),
    /// The page asked for a new window; it gets none.
    Popup(Url),
    /// `Spec::allows` refused the address.
    Blocked(Url),
    /// The page offered a file; it is not kept.
    Download(Url),
    /// An event of the protocol.
    Protocol {
        method: String,
        params: Value,
    },
}

pub type Listener = Arc<dyn Fn(Heard) + Send + Sync>;

/// A page to make.
pub struct Spec {
    pub label: String,
    /// The window it is over.
    pub window: String,
    pub url: Url,
    pub bounds: Rect,
    pub hidden: bool,
    /// The folder of the profile it keeps its cookies and storage in; None keeps nothing past the page.
    pub profile: Option<std::path::PathBuf>,
    /// Asked before each main-frame navigation, redirects included.
    pub allows: Arc<dyn Fn(&Url) -> bool + Send + Sync>,
    /// Called on the main thread, so it only passes on what it hears.
    pub heard: Listener,
}

/// A cookie to put in a page's profile. No `Debug`, so that its value cannot end up in a log.
pub struct Cookie {
    pub url: String,
    /// Without a leading dot.
    pub host: String,
    /// With its leading dot; none for a cookie of its host alone, which naming the host would widen.
    pub domain: Option<String>,
    pub name: String,
    pub value: String,
    pub path: String,
    pub secure: bool,
    pub http_only: bool,
    pub same_site: SameSite,
    /// In seconds since 1970; none for a cookie of the session.
    pub expires: Option<i64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SameSite {
    Unspecified,
    None,
    Lax,
    Strict,
}

type Answer<T> = async_channel::Sender<std::result::Result<T, String>>;

/// What the host asks of a page.
pub enum Act {
    Navigate(Url),
    Back,
    Forward,
    Reload,
    Zoom(f64),
    Bounds(Rect),
    Visible(bool),
    /// Gives the page the keyboard.
    Focus,
    DevTools,
    Close,
    /// Keeps the page's own dialogs from showing: it waits, and says so with `Page.javascriptDialogOpening`.
    QuietDialogs,
    /// Answers with what the page's sound then is.
    Mute(bool, Answer<bool>),
    /// Puts the cookies in the page's profile, and answers with the host of each one that was refused.
    Cookies(Vec<Cookie>, Answer<Vec<String>>),
    Call {
        method: String,
        params: Value,
        answer: Answer<Value>,
    },
}

/// A page by its label.
#[derive(Clone)]
pub struct View {
    app: AppHandle,
    label: String,
}

const CLOSED: &str = "This tab has closed.";

impl View {
    /// Makes a page and waits until it is there.
    pub async fn open(app: &AppHandle, spec: Spec) -> std::result::Result<View, String> {
        let label = spec.label.clone();
        let (answer, made) = async_channel::bounded(1);
        app.request(Request::Page(Box::new(spec), answer)).map_err(|error| error.to_string())?;
        made.recv().await.map_err(|_| "The window closed before the page opened.".to_string())??;
        app.view_opened(&label);
        Ok(View { app: app.clone(), label })
    }

    pub(crate) fn of(app: &AppHandle, label: &str) -> View {
        View { app: app.clone(), label: label.into() }
    }

    pub fn label(&self) -> &str {
        &self.label
    }

    pub fn app_handle(&self) -> &AppHandle {
        &self.app
    }

    pub fn act(&self, act: Act) -> Result<()> {
        if self.app.view(&self.label).is_none() {
            return Err(Error::new(CLOSED));
        }
        self.app.request(Request::View(self.label.clone(), act))
    }

    async fn asked<T>(&self, act: impl FnOnce(Answer<T>) -> Act) -> std::result::Result<T, String> {
        let (reply, answer) = async_channel::bounded(1);
        self.act(act(reply)).map_err(|error| error.to_string())?;
        // The window's side drops the reply of a page that is gone, which closes the channel.
        answer.recv().await.map_err(|_| CLOSED.to_string())?
    }

    /// One call of the DevTools protocol, however long the page takes; `browser::cdp` sets the limits.
    pub async fn call(&self, method: &str, params: Value) -> std::result::Result<Value, String> {
        self.asked(|answer| Act::Call { method: method.into(), params, answer }).await
    }

    pub async fn mute(&self, muted: bool) -> std::result::Result<bool, String> {
        self.asked(|answer| Act::Mute(muted, answer)).await
    }

    pub async fn store_cookies(&self, cookies: Vec<Cookie>) -> std::result::Result<Vec<String>, String> {
        self.asked(|answer| Act::Cookies(cookies, answer)).await
    }

    pub fn navigate(&self, url: Url) -> Result<()> {
        self.act(Act::Navigate(url))
    }

    pub fn set_bounds(&self, bounds: Rect) -> Result<()> {
        self.act(Act::Bounds(bounds))
    }

    pub fn show(&self) -> Result<()> {
        self.act(Act::Visible(true))
    }

    pub fn hide(&self) -> Result<()> {
        self.act(Act::Visible(false))
    }

    pub fn set_zoom(&self, scale: f64) -> Result<()> {
        self.act(Act::Zoom(scale))
    }

    pub fn set_focus(&self) -> Result<()> {
        self.act(Act::Focus)
    }

    pub fn close(&self) -> Result<()> {
        let closed = self.act(Act::Close);
        self.app.view_closed(&self.label);
        closed
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::shell::{self, task};

    #[test]
    fn a_page_answers_until_it_is_closed() {
        let (app, requests) = shell::app();
        let window = std::thread::spawn(move || {
            let mut calls = Vec::new();
            while let Ok(request) = requests.recv_blocking() {
                match request {
                    Request::Page(spec, made) => {
                        (spec.heard)(Heard::Title("Hello".into()));
                        made.try_send(Ok(())).unwrap();
                    }
                    Request::View(label, Act::Call { method, params, answer }) => {
                        calls.push((label, method.clone()));
                        // One that is never answered: the page went away.
                        if method != "Page.gone" {
                            answer.try_send(Ok(params)).unwrap();
                        }
                    }
                    Request::View(_, Act::Close) => break,
                    _ => {}
                }
            }
            calls
        });
        let (told, heard) = async_channel::unbounded();
        let spec = Spec {
            label: "one".into(),
            window: "main".into(),
            url: Url::parse("https://example.com").unwrap(),
            bounds: Rect::default(),
            hidden: false,
            profile: None,
            allows: Arc::new(|_| true),
            heard: Arc::new(move |event| drop(told.try_send(event))),
        };
        assert!(app.view("one").is_none());
        let view = task::block_on(View::open(&app, spec)).unwrap();
        assert_eq!(heard.try_recv().unwrap(), Heard::Title("Hello".into()));
        assert_eq!(task::block_on(view.call("Page.enable", json!({"a": 1}))).unwrap(), json!({"a": 1}));
        assert_eq!(task::block_on(view.call("Page.gone", json!({}))).unwrap_err(), CLOSED);
        view.close().unwrap();
        assert!(app.view("one").is_none() && view.navigate(Url::parse("https://example.com").unwrap()).is_err());
        assert_eq!(window.join().unwrap(), [("one".to_string(), "Page.enable".to_string()), ("one".into(), "Page.gone".into())]);
    }
}
