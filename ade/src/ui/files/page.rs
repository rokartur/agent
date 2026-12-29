//! What of a preview the system's own web view shows: a page of HTML that can do nothing (`file-html.tsx`), and the
//! players of sound and video.

use std::borrow::Cow;
use std::rc::Rc;
use std::sync::Arc;

use ade_host::file_preview::{PreviewStat, preview_stat};
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Entity, EventEmitter, FocusHandle, Focusable, Role, SharedString, Subscription, Task, Window, div, px};
use gpui_webview::WebView;
use wry::http::{Request, Response};

use super::inert::inert;
use super::kind::{FULL_MAX, Kind, kind, mime};
use super::markdown::decode;
use super::view::{Load, Preview, Source, failure, load, waiting};
use crate::i18n::tr;
use crate::look::{look, text};
use crate::ui::tabs::TabContent;

const SCHEME: &str = "adepreview";

/// A web view that is made when it first shows, and hidden while no frame draws it: a native view stays on the screen
/// by itself.
pub struct Page {
    /// What the end to end tests call it: the file it shows.
    #[cfg(feature = "driver")]
    name: SharedString,
    builder: Option<Box<dyn FnOnce() -> wry::WebViewBuilder<'static>>>,
    view: Option<Result<Entity<WebView>, SharedString>>,
    _messages: Task<()>,
}

/// The web views of the previews, by the file they show, for the end to end tests.
#[cfg(feature = "driver")]
#[derive(Default)]
pub struct Pages(Vec<(SharedString, gpui_kit::WeakEntity<WebView>)>);

#[cfg(feature = "driver")]
impl gpui_kit::Global for Pages {}

#[cfg(feature = "driver")]
impl Pages {
    /// The names of the views there are.
    pub fn names(cx: &mut App) -> Vec<SharedString> {
        let pages = &mut cx.default_global::<Pages>().0;
        pages.retain(|(_, view)| view.upgrade().is_some());
        pages.iter().map(|(name, _)| name.clone()).collect()
    }

    /// Runs `script` in the last view of `name`; its value comes as JSON.
    pub fn run(name: &str, script: &str, cx: &mut App) -> Option<async_channel::Receiver<String>> {
        let pages = &cx.default_global::<Pages>().0;
        let view = pages.iter().rev().filter(|(own, _)| own == name).find_map(|(_, view)| view.upgrade())?;
        let (said, result) = async_channel::bounded(1);
        view.read(cx).raw().evaluate_script_with_callback(script, move |value| drop(said.try_send(value))).ok()?;
        Some(result)
    }
}

/// What a page posted.
pub struct Said(pub String);

impl EventEmitter<Said> for Page {}

impl Page {
    fn new(_name: &str, build: impl FnOnce(async_channel::Sender<String>) -> wry::WebViewBuilder<'static> + 'static, cx: &mut Context<Page>) -> Page {
        let (send, messages) = async_channel::unbounded();
        let listening = cx.spawn(async move |this, cx| {
            while let Ok(message) = messages.recv().await {
                if this.update(cx, |_, cx| cx.emit(Said(message))).is_err() {
                    break;
                }
            }
        });
        Page {
            #[cfg(feature = "driver")]
            name: _name.to_string().into(),
            builder: Some(Box::new(move || build(send))),
            view: None,
            _messages: listening,
        }
    }

    /// Shows a page made by `inert`, without scripts, storage or a way to any address.
    pub fn html(name: &str, html: String, cx: &mut Context<Page>) -> Page {
        Page::new(
            name,
            |_| {
                wry::WebViewBuilder::new()
                    .with_javascript_disabled()
                    .with_incognito(true)
                    .with_devtools(false)
                    .with_background_color((255, 255, 255, 255))
                    // Its own content comes as `about:blank`, on Windows as a `data:` address; nothing after it may load.
                    .with_navigation_handler(|url| url.starts_with("about:") || url.starts_with("data:text/html"))
                    .with_new_window_req_handler(|_, _| wry::NewWindowResponse::Deny)
                    .with_html(html)
            },
            cx,
        )
    }

    /// A page of ours with the files `media`, `/0` and on by their place.
    fn player(name: &str, html: String, media: Vec<(&'static str, Arc<Vec<u8>>)>, cx: &mut Context<Page>) -> Page {
        Page::new(
            name,
            move |said| {
                let own = if cfg!(target_os = "windows") { format!("http://{SCHEME}.localhost/") } else { format!("{SCHEME}://localhost/") };
                let start = own.clone();
                wry::WebViewBuilder::new()
                    .with_incognito(true)
                    .with_devtools(false)
                    .with_transparent(true)
                    .with_navigation_handler(move |url| url.starts_with(&own))
                    .with_new_window_req_handler(|_, _| wry::NewWindowResponse::Deny)
                    .with_ipc_handler(move |request: Request<String>| drop(said.try_send(request.into_body())))
                    .with_custom_protocol(SCHEME.into(), move |_, request| serve(&html, &media, &request))
                    .with_url(start)
            },
            cx,
        )
    }

    fn run(&self, script: &str, cx: &App) {
        if let Some(Ok(view)) = &self.view {
            let _ = view.read(cx).raw().evaluate_script(script);
        }
    }
}

/// What a player's page plays: `url` gives the address of a file, and `done` is true once it may be asked for, after which
/// `play` is called if `on` says that someone waits. The player of WebKitGTK opens no address of a scheme the app made,
/// so on Linux the page reads the files itself first.
const ADDRESSES: &str = if cfg!(target_os = "linux") {
    r#"const got=[],url=f=>got[f];let done=false;
const read=n=>Promise.all([...Array(n).keys()].map(f=>fetch("/"+f).then(r=>r.blob()).then(b=>{got[f]=URL.createObjectURL(b)}))).then(()=>{done=true});"#
} else {
    r#"const url=f=>"/"+f,done=true;"#
};

/// Answers the player's page and its files, a part of one when it asks for a part.
fn serve(html: &str, media: &[(&'static str, Arc<Vec<u8>>)], request: &Request<Vec<u8>>) -> Response<Cow<'static, [u8]>> {
    let path = request.uri().path().trim_start_matches('/');
    if path.is_empty() {
        return Response::builder().header("Content-Type", "text/html; charset=utf-8").body(Cow::Owned(html.as_bytes().to_vec())).unwrap_or_default();
    }
    let Some((kind, bytes)) = path.parse::<usize>().ok().and_then(|index| media.get(index)) else {
        return Response::builder().status(404).body(Cow::Borrowed(&[][..])).unwrap_or_default();
    };
    let head = Response::builder().header("Content-Type", *kind).header("Accept-Ranges", "bytes");
    let part = request.headers().get("range").and_then(|range| part(range.to_str().ok()?, bytes.len()));
    match part {
        Some((from, to)) => head.status(206).header("Content-Range", format!("bytes {from}-{}/{}", to - 1, bytes.len())).body(Cow::Owned(bytes[from..to].to_vec())),
        None => head.body(Cow::Owned(bytes.to_vec())),
    }
    .unwrap_or_default()
}

/// The bytes a `Range` header asks for: from, and up to.
fn part(range: &str, size: usize) -> Option<(usize, usize)> {
    let (from, to) = range.strip_prefix("bytes=")?.split(',').next()?.trim().split_once('-')?;
    let (from, to) = match (from.parse::<usize>(), to.parse::<usize>()) {
        (Ok(from), Ok(to)) => (from, (to + 1).min(size)),
        (Ok(from), Err(_)) => (from, size),
        (Err(_), Ok(last)) => (size.saturating_sub(last), size),
        _ => return None,
    };
    (from < to).then_some((from, to))
}

/// Lives as long as frames in a row draw the page.
struct Drawn;

impl Render for Page {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Page>) -> impl IntoElement {
        if let Some(builder) = self.builder.take() {
            let made = WebView::build(builder(), window, cx);
            self.view = Some(made.map(|view| crate::pages::part(view, cx)).map_err(|error| SharedString::from(format!("Cannot open a web view: {error}"))));
            #[cfg(feature = "driver")]
            if let Some(Ok(view)) = &self.view {
                #[cfg(target_os = "linux")]
                crate::pages::answers(view.read(cx).raw());
                cx.default_global::<Pages>().0.push((self.name.clone(), view.downgrade()));
            }
        }
        match &self.view {
            Some(Ok(view)) => {
                let shown = view.clone();
                window.use_keyed_state("drawn", cx, move |_, cx| {
                    let _ = shown.update(cx, |view, _| view.set_visible(true));
                    cx.on_release(move |_, cx| {
                        let _ = shown.update(cx, |view, _| view.set_visible(false));
                    })
                    .detach();
                    Drawn
                });
                crate::pages::step_aside(view, window, cx);
                view.clone().into_any_element()
            }
            Some(Err(error)) => failure(error.clone(), cx),
            None => div().into_any_element(),
        }
    }
}

/// What a player tells whoever shows it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Heard {
    Plays,
    Rests,
    Failed,
    /// The wheel over the video, which has nothing to scroll itself: pixels, down is positive.
    Rolled(f32),
}

impl EventEmitter<Heard> for Player {}

/// What a page of `Player` posted: the size of its video, or what goes on.
fn heard(message: &str) -> Option<Heard> {
    match message.split_once(' ') {
        Some(("wheel", by)) => by.parse().ok().filter(|by: &f32| by.is_finite()).map(Heard::Rolled),
        None if message == "play" => Some(Heard::Plays),
        None if message == "pause" => Some(Heard::Rests),
        None if message == "failed" => Some(Heard::Failed),
        _ => None,
    }
}

/// A sound or a video with the system's controls.
pub struct Player {
    video: bool,
    page: Entity<Page>,
    pub failed: bool,
    /// How large a video is, once it says so.
    size: Option<(f32, f32)>,
    _said: Subscription,
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('"', "&quot;")
}

impl Player {
    /// `label` is its name, `mime` its type.
    pub fn new(label: &str, mime: &'static str, bytes: Arc<Vec<u8>>, video: bool, cx: &mut Context<Player>) -> Player {
        Player::build(label, mime, bytes, video, "", "", cx)
    }

    /// A video in a row of a thread (`VideoPreview` of `media-view.tsx`): it plays at once, on black with round corners.
    pub fn inline(label: &str, mime: &'static str, bytes: Arc<Vec<u8>>, cx: &mut Context<Player>) -> Player {
        let style = "video{width:100%;height:100%;border-radius:6px;background:#000}";
        Player::build(label, mime, bytes, true, style, r#"addEventListener("wheel",e=>say("wheel "+e.deltaY),{passive:true});m.autoplay=true;"#, cx)
    }

    fn build(label: &str, mime: &'static str, bytes: Arc<Vec<u8>>, video: bool, style: &str, script: &str, cx: &mut Context<Player>) -> Player {
        let kind = if video { "video" } else { "audio" };
        let scheme = if look(cx).dark { "dark" } else { "light" };
        let (source, read) = if cfg!(target_os = "linux") { ("", r#"read(1).then(()=>{m.src=url(0)}).catch(()=>say("failed"));"#) } else { (r#" src="/0""#, "") };
        let html = format!(
            r#"<!doctype html><meta charset="utf-8"><style>:root{{color-scheme:{scheme}}}html,body{{height:100%;margin:0;background:transparent;overflow:hidden}}body{{display:grid;place-items:center}}audio{{width:100%}}video{{max-width:100%;max-height:100%}}{style}</style><{kind} controls preload="metadata"{source} aria-label="{}"></{kind}><script>{ADDRESSES}const m=document.querySelector("{kind}"),say=t=>window.ipc.postMessage(t);m.onerror=()=>say("failed");m.onplay=()=>say("play");m.onpause=()=>say("pause");m.onloadedmetadata=()=>say("size "+(m.videoWidth||0)+" "+(m.videoHeight||0));{script}{read}</script>"#,
            escape(label)
        );
        let page = cx.new(|cx| Page::player(label, html, vec![(mime, bytes)], cx));
        let said = cx.subscribe(&page, |player: &mut Player, _, Said(message), cx| {
            if let Some(heard) = heard(message) {
                player.failed |= heard == Heard::Failed;
                cx.emit(heard);
                if heard != Heard::Failed {
                    return;
                }
            } else if let Some((width, height)) = message.strip_prefix("size ").and_then(|size| size.split_once(' ')) {
                player.size = width.parse().ok().zip(height.parse().ok()).filter(|(width, height)| *width > 0. && *height > 0.);
            }
            cx.notify();
        });
        Player { video, page, failed: false, size: None, _said: said }
    }

    pub fn pause(&self, cx: &App) {
        self.page.read(cx).run("m.pause()", cx);
    }

    /// How large it is in a document `width` px wide and `height` px high.
    pub fn room(&self, width: f32, height: f32) -> (f32, f32) {
        if !self.video {
            return (300f32.min(width), 54.);
        }
        let (wide, high) = self.size.unwrap_or((300., 150.));
        let scale = (width / wide).min(height / high).min(1.);
        (wide * scale, high * scale)
    }
}

impl Render for Player {
    fn render(&mut self, _: &mut Window, _: &mut Context<Player>) -> impl IntoElement {
        div().size_full().child(self.page.clone())
    }
}

/// Reads a chapter of a book aloud: pieces of its recordings one after the other.
pub struct Narration {
    page: Entity<Page>,
    pub playing: bool,
    pub failed: bool,
    /// The piece that is read.
    pub cue: Option<usize>,
    _said: Subscription,
}

impl Narration {
    /// `cues` are the place of the recording among `media`, and the times a piece begins and ends.
    pub fn new(media: Vec<(&'static str, Arc<Vec<u8>>)>, cues: &[(usize, f64, Option<f64>)], cx: &mut Context<Narration>) -> Narration {
        let read = if cfg!(target_os = "linux") { format!(r#"read({}).then(()=>{{if(on)play()}}).catch(()=>stop("failed"));"#, media.len()) } else { String::new() };
        let html = format!(
            r#"<!doctype html><meta charset="utf-8"><audio preload="none"></audio><script>{ADDRESSES}
const cues={},m=document.querySelector("audio"),say=t=>window.ipc.postMessage(t);let at=0,from=-1,timer=0,on=false;
function stop(why){{on=false;clearInterval(timer);m.pause();at=0;from=-1;say(why)}}
function next(){{if(!on)return;if(at+1===cues.length)return stop("end");at++;play()}}
function play(){{const [file,start,end]=cues[at];on=true;clearInterval(timer);if(!done)return;
if(m.getAttribute("src")!==url(file))m.src=url(file);if(from!==at)m.currentTime=start;from=at;say("cue "+at);
m.play().catch(()=>on&&stop("failed"));timer=setInterval(()=>{{if(end!==null&&m.currentTime>=end)next()}},50)}}
function pause(){{on=false;clearInterval(timer);m.pause()}}
m.onended=next;m.onerror=()=>stop("failed");say("ready");{read}
</script>"#,
            serde_json::json!(cues)
        );
        let page = cx.new(|cx| Page::player("Read aloud", html, media, cx));
        let said = cx.subscribe(&page, |this: &mut Narration, _, Said(message), cx| {
            match message.split_once(' ') {
                Some(("cue", cue)) => this.cue = cue.parse().ok(),
                _ if message == "ready" => {}
                _ => (this.playing, this.failed, this.cue) = (false, message == "failed", None),
            }
            cx.notify();
        });
        Narration { page, playing: false, failed: false, cue: None, _said: said }
    }

    pub fn toggle(&mut self, cx: &mut Context<Narration>) {
        self.failed = false;
        self.playing = !self.playing;
        self.page.read(cx).run(if self.playing { "play()" } else { "pause()" }, cx);
        cx.notify();
    }
}

impl Render for Narration {
    /// The page has nothing to see, but a web view that stands nowhere plays nothing.
    fn render(&mut self, _: &mut Window, _: &mut Context<Narration>) -> impl IntoElement {
        div().size(px(1.)).child(self.page.clone())
    }
}

/// A video or a sound in the Files tab (`MediaViewer`).
pub struct MediaView {
    file: Source,
    player: Load<Entity<Player>>,
    _loading: Task<()>,
}

impl MediaView {
    pub fn new(file: Source, cx: &mut Context<MediaView>) -> MediaView {
        let mut view = MediaView { file, player: Load::new(cx), _loading: Task::ready(()) };
        view.start(cx);
        view
    }

    fn video(&self) -> bool {
        kind(self.file.path()) == Kind::Video
    }

    fn start(&mut self, cx: &mut Context<MediaView>) {
        let place = |view: &mut MediaView, read: Load<Vec<u8>>, cx: &mut Context<MediaView>| {
            view.player = match read {
                Load::Ready(bytes) => {
                    let (name, video) = (view.file.path().to_string(), view.video());
                    let player = cx.new(|cx| Player::new(&name, mime(&name), Arc::new(bytes), video, cx));
                    cx.observe(&player, |_, _, cx| cx.notify()).detach();
                    Load::Ready(player)
                }
                Load::Failed(error) => Load::Failed(error),
                Load::Wait(line) => Load::Wait(line),
            };
        };
        self._loading = load(&self.file, FULL_MAX, Ok, place, cx);
    }
}

impl Preview for MediaView {
    fn reload(&mut self, stat: Rc<PreviewStat>, _: &mut Window, cx: &mut Context<MediaView>) {
        self.file.stat = stat;
        self.start(cx);
    }
}

impl Render for MediaView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<MediaView>) -> impl IntoElement {
        let video = self.video();
        let content = match self.player.show(cx) {
            Err(note) => note,
            Ok(player) if player.read(cx).failed => {
                let line = if video {
                    "This video format cannot be played here. Reveal it or open it in another app."
                } else {
                    "This audio format cannot be played here. Reveal it or open it in another app."
                };
                failure(tr(line, cx), cx)
            }
            Ok(player) if video => div().flex_1().min_h_0().p(px(16.)).child(player.clone()).into_any_element(),
            Ok(player) => div()
                .flex()
                .flex_1()
                .min_h_0()
                .items_center()
                .justify_center()
                .p(px(16.))
                .child(
                    div()
                        .flex()
                        .w_full()
                        .max_w(px(576.))
                        .flex_col()
                        .items_center()
                        .gap(px(12.))
                        .child(text(div(), 400, 14., 20.).max_w_full().truncate().text_color(look(cx).text_secondary).child(self.file.name().to_string()))
                        .child(div().w_full().h(px(54.)).child(player.clone())),
                )
                .into_any_element(),
        };
        div().id("media").key_context("Preview").track_focus(&self.file.focus).flex().flex_col().size_full().child(content)
    }
}

/// A page of HTML from the workspace (`HtmlViewer`).
pub struct HtmlView {
    file: Source,
    page: Load<Entity<Page>>,
    _loading: Task<()>,
}

impl HtmlView {
    pub fn new(file: Source, cx: &mut Context<HtmlView>) -> HtmlView {
        let mut view = HtmlView { file, page: Load::new(cx), _loading: Task::ready(()) };
        view.start(cx);
        view
    }

    fn start(&mut self, cx: &mut Context<HtmlView>) {
        let place = |view: &mut HtmlView, read: Load<String>, cx: &mut Context<HtmlView>| {
            view.page = match read {
                Load::Ready(html) => {
                    let name = view.file.path().to_string();
                    Load::Ready(cx.new(|cx| Page::html(&name, html, cx)))
                }
                Load::Failed(error) => Load::Failed(error),
                Load::Wait(line) => Load::Wait(line),
            };
        };
        self._loading = load(&self.file, FULL_MAX, |bytes| Ok(inert(&decode(&bytes))), place, cx);
    }
}

impl Preview for HtmlView {
    fn reload(&mut self, stat: Rc<PreviewStat>, _: &mut Window, cx: &mut Context<HtmlView>) {
        self.file.stat = stat;
        self.start(cx);
    }
}

impl Render for HtmlView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<HtmlView>) -> impl IntoElement {
        let content = match self.page.show(cx) {
            Err(note) => note,
            Ok(page) => div().flex_1().min_h_0().w_full().bg(gpui_kit::white()).child(page.clone()).into_any_element(),
        };
        div().id("html").key_context("Preview").role(Role::Document).aria_label(self.file.path().to_string()).track_focus(&self.file.focus).flex().flex_col().size_full().child(content)
    }
}

/// A page of HTML from the session's folder in a tab of its own, without access to the app (`WorkspaceHtmlDocument`).
pub struct Document {
    session: String,
    path: String,
    /// The view, or why there is none.
    view: Load<Entity<HtmlView>>,
    seen: Option<(u64, Option<f64>)>,
    focus: FocusHandle,
    _reading: Task<()>,
    _watch: super::watch::Watch,
}

impl Document {
    pub fn new(session: String, path: String, window: &mut Window, cx: &mut Context<Document>) -> Document {
        let watch = super::watch::Watch::new(&session, window, cx, |document: &mut Document, window, cx| document.read(window, cx));
        let mut document = Document { session, path, view: Load::new(cx), seen: None, focus: cx.focus_handle(), _reading: Task::ready(()), _watch: watch };
        document.read(window, cx);
        document
    }

    fn read(&mut self, window: &mut Window, cx: &mut Context<Document>) {
        const WRONG: &str = "Choose an HTML file in this project.";
        if kind(&self.path) != Kind::Html {
            self.view = Load::Failed(tr(WRONG, cx));
            return;
        }
        let (id, path) = (self.session.clone(), self.path.clone());
        let reading = crate::host::call(move |app| async move { preview_stat(app.state(), id, path).await }, cx);
        self._reading = cx.spawn_in(window, async move |this, cx| {
            let read = reading.await;
            let _ = this.update_in(cx, |document, window, cx| {
                match read {
                    Ok(stat) if stat.directory || stat.binary => document.view = Load::Failed(tr(WRONG, cx)),
                    Ok(stat) => document.show(stat, window, cx),
                    Err(error) => (document.view, document.seen) = (Load::Failed(error.into()), None),
                }
                cx.notify();
            });
        });
    }

    fn show(&mut self, stat: PreviewStat, window: &mut Window, cx: &mut Context<Document>) {
        let mark = (stat.size, stat.modified_ms);
        if self.seen.replace(mark) == Some(mark) {
            return;
        }
        let stat = Rc::new(stat);
        if let Load::Ready(view) = &self.view {
            return view.update(cx, |view, cx| view.reload(stat, window, cx));
        }
        let file = Source { session: self.session.clone(), stat, open: Rc::new(|_, _, _| ()), focus: self.focus.clone() };
        self.view = Load::Ready(cx.new(|cx| HtmlView::new(file, cx)));
    }
}

impl Focusable for Document {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl TabContent for Document {}

impl Render for Document {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Document>) -> impl IntoElement {
        let content = match &self.view {
            Load::Wait(line) => waiting(line.clone(), cx),
            Load::Failed(error) => failure(error.clone(), cx),
            Load::Ready(view) => div().size_full().child(view.clone()).into_any_element(),
        };
        let ready = matches!(self.view, Load::Ready(_));
        div().id("document").data("testid", "document").size_full().when(!ready, |frame| frame.track_focus(&self.focus)).child(content)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_player_says_what_goes_on() {
        assert_eq!(["play", "pause", "failed", "wheel -12.5"].map(heard), [Some(Heard::Plays), Some(Heard::Rests), Some(Heard::Failed), Some(Heard::Rolled(-12.5))]);
        assert_eq!(["size 32 18", "wheel NaN", "wheel", "stop"].map(heard), [None; 4]);
    }

    #[test]
    fn a_player_reads_its_file_in_parts() {
        assert_eq!(part("bytes=0-1", 10), Some((0, 2)));
        assert_eq!(part("bytes=4-", 10), Some((4, 10)));
        assert_eq!(part("bytes=-3", 10), Some((7, 10)));
        assert_eq!(part("bytes=8-99", 10), Some((8, 10)));
        assert_eq!([part("bytes=12-", 10), part("bytes=5-2", 10), part("lines=1-2", 10)], [None; 3]);
        let media = [("audio/wav", Arc::new(b"0123456789".to_vec()))];
        let ask = |path: &str, range: Option<&str>| {
            let mut request = Request::builder().uri(format!("{SCHEME}://localhost/{path}"));
            if let Some(range) = range {
                request = request.header("Range", range);
            }
            let answer = serve("<p>", &media, &request.body(Vec::new()).unwrap());
            (answer.status().as_u16(), answer.into_body().into_owned())
        };
        assert_eq!(ask("", None), (200, b"<p>".to_vec()));
        assert_eq!(ask("0", None), (200, b"0123456789".to_vec()));
        assert_eq!(ask("0", Some("bytes=2-4")), (206, b"234".to_vec()));
        assert_eq!(ask("1", None).0, 404);
    }
}
