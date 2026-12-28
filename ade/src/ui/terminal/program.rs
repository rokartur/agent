//! A terminal's program: its PTY in the host and the state `libghostty-vt` keeps of its screen. It outlives the view,
//! so a tab that moves to another pane or window goes on with the same shell (`terminal-view.tsx`, `terminal-history.ts`).

use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;
use std::time::Duration;

use ade_host::shell::Channel;
use ade_host::term;
use gpui_kit::{App, AppContext as _, ClipboardItem, Context, Entity, Global, SharedString, Task, Window};
use libghostty_vt::Terminal as Vt;
use libghostty_vt::effect::{self, ClipboardWrite, Replied};
use libghostty_vt::point::{Coordinate, Point};
use libghostty_vt::screen::Screen;
use libghostty_vt::terminal::{CompressionMode, CompressionResult};

use super::appearance::Colors;
use crate::i18n::tr;
use crate::ui::dock::layout::terminal_owner;
use crate::{host, ui};

/// The lines of scrollback a terminal keeps.
const HISTORY_LINES: usize = 5_000;
/// A terminal nobody has looked at for this long packs its scrollback.
const HIDDEN: Duration = Duration::from_secs(10 * 60);
/// Every terminal's PTY belongs to this window, whichever one shows it, and goes on until its tab closes.
const OWNER: &str = "main";

/// Opens the address a program printed, in the window that shows it.
type OpenWeb = Rc<dyn Fn(String, &mut App)>;

/// Runs in the window that shows the terminal once its program is there.
pub type Started = Box<dyn FnOnce(&mut Window, &mut App)>;

/// What a new terminal runs instead of a shell: a project's script.
pub struct Prepared {
    pub cwd: String,
    pub command: Vec<String>,
    /// The script, when it ends with a settle.
    pub stop_on_settle: Option<String>,
    pub started: Option<Started>,
}

struct Launch {
    /// None is the home folder.
    cwd: Option<String>,
    command: Vec<String>,
    started: Option<Started>,
}

/// A settle script's terminal: the script runs in the host, and only what went wrong is shown.
#[derive(Default)]
struct Settling {
    cwd: String,
    failure: Option<Vec<String>>,
}

#[derive(Default)]
struct Programs {
    open: BTreeMap<String, Entity<Program>>,
    /// Taken by the terminal's first start, so that moving a tab or a restart never runs a repository's command again.
    prepared: HashMap<String, Launch>,
    settling: HashMap<String, Settling>,
    /// The terminals that are no tabs.
    own: HashSet<String>,
    /// The scripts that end with a settle, by the terminal they run in.
    stops: BTreeMap<String, String>,
    /// The open tabs the host was last told of.
    remembered: Option<Vec<String>>,
    next: u32,
}

impl Global for Programs {}

/// What a new terminal starts with.
#[derive(Clone, Default)]
pub struct Start {
    pub cwd: Option<String>,
    /// Shows the agent of this session in its own interface instead of a shell.
    pub agent: Option<String>,
    /// Its output may stay on this computer's disk for the next start of the app.
    pub keeps: bool,
}

pub struct Program {
    pub id: String,
    pub vt: Vt<'static>,
    pub cwd: Option<String>,
    /// The folder the shell says it is in (OSC 7): a hint from a running program, never used to open or start anything.
    pub directory: Option<String>,
    /// The last title the program set.
    pub title: String,
    /// How the program ended, None while it runs.
    pub exited: Option<SharedString>,
    pub working: bool,
    pub agent: Option<String>,
    /// Nothing typed reaches a program: a settle script's terminal has none.
    pub silent: bool,
    /// The window the terminal shows in.
    pub window: Option<String>,
    /// Counts replacements of `vt` contents a view cannot follow by its dirty rows.
    pub generation: u64,
    pub open_web: Option<OpenWeb>,
    /// How many views show it.
    pub views: usize,
    keeps: bool,
    /// The number of the PTY in the host, 0 before the first.
    pty: u32,
    /// Typed before the host has opened the PTY.
    early: Option<String>,
    size: (u16, u16),
    colors: Option<Colors>,
    resting: Option<Task<()>>,
    _output: Vec<Task<()>>,
}

/// What a program asks of its terminal while its output is parsed.
#[derive(Default)]
struct Answers {
    /// Old output is drawn without acting on it: no answer, nothing copied.
    replaying: bool,
    reply: Vec<u8>,
    copied: Option<String>,
}

impl effect::OnPtyWrite for Answers {
    fn on_pty_write(&mut self, _: &Vt<'_>, data: &[u8]) {
        if !self.replaying {
            self.reply.extend_from_slice(data);
        }
    }
}

/// OSC 52: a program copies text. No program may read the clipboard, so a read gets no answer.
impl effect::OnClipboardWrite for Answers {
    fn on_clipboard_write<'t>(&mut self, _: &'t Vt<'_>, write: ClipboardWrite<'t>) -> Replied {
        if !self.replaying
            && let Some(content) = write.contents().find(|content| content.mime.is_empty() || content.mime.starts_with(b"text/plain"))
        {
            self.copied = Some(String::from_utf8_lossy(content.data).into_owned());
        }
        write.reply(Ok(())).finish()
    }
}

/// vim and other full-screen programs ask who the terminal is before they draw.
impl effect::OnDeviceAttributes for Answers {
    fn on_device_attributes(&mut self, _: &Vt<'_>) -> Option<effect::DeviceAttributes> {
        use effect::{ConformanceLevel, DeviceAttributeFeature as Feature, DeviceType, PrimaryDeviceAttributes, SecondaryDeviceAttributes};
        Some(effect::DeviceAttributes {
            primary: PrimaryDeviceAttributes::new(ConformanceLevel::VT220, &[Feature::COLUMNS_132, Feature::SELECTIVE_ERASE, Feature::ANSI_COLOR]),
            secondary: SecondaryDeviceAttributes { device_type: DeviceType::VT220, firmware_version: 1, rom_cartridge: 0 },
            tertiary: Default::default(),
        })
    }
}

impl effect::OnXtversion for Answers {
    fn on_xtversion<'t>(&mut self, _: &'t Vt<'_>) -> Option<&'t [u8]> {
        Some(b"ade")
    }
}

fn screen(cols: u16, rows: u16) -> Vt<'static> {
    let mut vt = Vt::new(cols, rows).expect("a terminal state");
    // libghostty drops whole pages of up to a few hundred lines, so one page more keeps at least the limit. Its limit in
    // bytes would come first otherwise.
    let _ = vt.set_scrollback_max_lines(Some(HISTORY_LINES + 512)).and_then(|vt| vt.set_scrollback_max_bytes(Some(usize::MAX))).and_then(|vt| vt.set_terminfo_name(b"xterm-256color".as_slice()));
    let effects = vt.register_effects(Answers::default());
    let _ = effects
        .and_then(|effects| effects.with_on_pty_write())
        .and_then(|effects| effects.with_on_clipboard_write())
        .and_then(|effects| effects.with_on_device_attributes())
        .and_then(|effects| effects.with_on_xtversion());
    vt
}

/// The program of terminal `id`, made on its first show; `resize` starts it.
pub fn open(id: &str, start: Start, cx: &mut App) -> Entity<Program> {
    if let Some(open) = cx.default_global::<Programs>().open.get(id) {
        return open.clone();
    }
    let settling = is_settle(id) || cx.global::<Programs>().settling.contains_key(id);
    let name = id.to_string();
    let program = cx.new(|_| Program {
        id: name,
        vt: screen(80, 24),
        cwd: start.cwd,
        directory: None,
        title: String::new(),
        exited: None,
        working: false,
        keeps: start.keeps && start.agent.is_none(),
        agent: start.agent,
        silent: settling,
        window: None,
        generation: 0,
        open_web: None,
        views: 0,
        pty: 0,
        early: None,
        size: (0, 0),
        colors: None,
        resting: None,
        _output: Vec::new(),
    });
    cx.global_mut::<Programs>().open.insert(id.into(), program.clone());
    if settling {
        program.update(cx, Program::settle);
    }
    program
}

pub fn find(id: &str, cx: &App) -> Option<Entity<Program>> {
    cx.try_global::<Programs>()?.open.get(id).cloned()
}

/// The terminal of a settle script, whose id says so.
fn is_settle(id: &str) -> bool {
    id.rsplit_once("-settle").is_some_and(|(_, own)| own.len() == 32 && own.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f')))
}

/// Terminal `id` runs a command when it first shows.
pub fn prepare(id: String, prepared: Prepared, cx: &mut App) {
    let programs = cx.default_global::<Programs>();
    let Prepared { cwd, command, stop_on_settle, started } = prepared;
    if let Some(script) = stop_on_settle {
        programs.stops.insert(id.clone(), script);
    }
    programs.prepared.insert(id, Launch { cwd: Some(cwd), command, started });
}

/// Terminal `id` runs a command of the app itself. It is no tab, so `keep` leaves it alone and its view closes it.
pub fn prepare_own(id: String, command: Vec<String>, cx: &mut App) {
    let programs = cx.default_global::<Programs>();
    programs.own.insert(id.clone());
    programs.prepared.insert(id, Launch { cwd: None, command, started: None });
}

#[cfg(all(test, unix))]
pub fn own(cx: &App) -> Vec<String> {
    cx.try_global::<Programs>().map(|programs| programs.own.iter().cloned().collect()).unwrap_or_default()
}

/// `terminal` is a settle script's in `cwd`.
pub fn prepare_settle(terminal: &str, cwd: String, cx: &mut App) {
    cx.default_global::<Programs>().settling.insert(terminal.into(), Settling { cwd, failure: None });
}

/// The settle scripts of `terminal` failed; `lines` say how.
pub fn settle_failed(terminal: &str, lines: Vec<String>, cx: &mut App) {
    let programs = cx.default_global::<Programs>();
    let Some(job) = programs.settling.get_mut(terminal) else { return };
    job.failure = Some(lines.clone());
    if let Some(program) = programs.open.get(terminal).cloned() {
        program.update(cx, |program, cx| program.fail(&lines, cx));
    }
}

/// The terminals of `owners` that run one of `scripts`.
pub fn running_scripts(owners: &HashSet<String>, scripts: &HashSet<String>, cx: &mut App) -> Vec<String> {
    let owned = |terminal: &str| terminal_owner(terminal).is_some_and(|owner| owners.contains(owner));
    cx.default_global::<Programs>().stops.iter().filter(|(terminal, script)| owned(terminal) && scripts.contains(*script)).map(|(terminal, _)| terminal.clone()).collect()
}

/// Ends the idle shells of `owners` and answers their terminals. An agent's view, a terminal in another window, one a
/// script runs in and one whose program works all stay.
pub fn settle_idle(owners: HashSet<String>, cx: &mut App) -> Task<Vec<String>> {
    let programs = cx.default_global::<Programs>();
    let stops: HashSet<&String> = programs.stops.keys().collect();
    let owned = programs.open.iter().filter(|(id, _)| terminal_owner(id).is_some_and(|owner| owners.contains(owner)) && !stops.contains(id));
    let owned: Vec<(String, Entity<Program>)> = owned.map(|(id, program)| (id.clone(), program.clone())).collect();
    let candidates: Vec<(String, u32, bool)> = owned
        .iter()
        .filter_map(|(id, program)| {
            let program = program.read(cx);
            let ours = program.agent.is_none() && !program.working && program.pty != 0 && program.window.as_deref().is_none_or(|window| window == OWNER);
            ours.then(|| (id.clone(), program.pty, program.exited.is_some()))
        })
        .collect();
    let running: Vec<u32> = candidates.iter().filter(|(_, _, ended)| !ended).map(|(_, pty, _)| *pty).collect();
    let closing = host::call(
        move |app| async move {
            if running.is_empty() {
                return Vec::new();
            }
            term::term_settle(app.caller(OWNER), app.state(), running).await.unwrap_or_default()
        },
        cx,
    );
    cx.spawn(async move |cx| {
        let closed = closing.await;
        cx.update(|cx| {
            let same = |id: &str, pty: u32| find(id, cx).is_some_and(|program| program.read(cx).pty == pty);
            candidates.into_iter().filter(|(id, pty, ended)| (*ended || closed.contains(pty)) && same(id, *pty)).map(|(id, _, _)| id).collect()
        })
    })
}

/// Ends the program of every terminal but `kept`, and deletes their output on disk: their tabs were closed.
pub fn keep(kept: &HashSet<String>, cx: &mut App) {
    let programs = cx.default_global::<Programs>();
    // A tab can close before its terminal showed, and took its command.
    programs.stops.retain(|id, _| kept.contains(id));
    programs.settling.retain(|id, _| kept.contains(id));
    let own = programs.own.clone();
    programs.prepared.retain(|id, _| kept.contains(id) || own.contains(id));
    let gone: Vec<String> = programs.open.keys().filter(|id| !kept.contains(*id) && !own.contains(*id)).cloned().collect();
    for id in gone {
        // An agent's view ends with the conversation that shows it.
        if find(&id, cx).is_some_and(|program| program.read(cx).agent.is_none()) {
            close(&id, cx);
        }
    }
    let programs = cx.default_global::<Programs>();
    let mut tabs: Vec<String> = kept.iter().chain(programs.open.keys().filter(|id| !own.contains(*id))).cloned().collect();
    tabs.sort();
    tabs.dedup();
    if programs.remembered.as_ref() == Some(&tabs) {
        return;
    }
    programs.remembered = Some(tabs.clone());
    host::call(move |app| async move { term::term_forget(app.caller(OWNER), tabs).await }, cx).detach();
}

/// Ends the program of `id`, whose last view is gone.
pub fn close(id: &str, cx: &mut App) {
    let programs = cx.default_global::<Programs>();
    programs.own.remove(id);
    programs.prepared.remove(id);
    let Some(program) = programs.open.remove(id) else { return };
    program.update(cx, |program, cx| program.hang_up(cx));
}

/// Before the screen gets narrower, the line the cursor is in loses what no longer fits, and does not go on in new rows
/// as the others do: the shell counts its rows as they were when it draws its prompt anew, and would leave the first of
/// them behind. xterm.js leaves that line to the program too.
fn cut_prompt(vt: &mut Vt<'static>, cols: u16) {
    if !vt.active_screen().is_ok_and(|screen| screen == Screen::Primary) {
        return;
    }
    let (Ok(x), Ok(y)) = (vt.cursor_x(), vt.cursor_y()) else { return };
    let goes_on = |y: u16| vt.grid_ref(Point::Active(Coordinate { x: 0, y: y.into() })).and_then(|cell| cell.row()?.is_wrap_continuation()).unwrap_or(false);
    let mut first = y;
    while first > 0 && goes_on(first) {
        first -= 1;
    }
    let cuts: String = (first..=y).map(|row| format!("\x1b[{};{}H\x1b[K", row + 1, cols + 1)).collect();
    vt.vt_write(format!("{cuts}\x1b[{};{}H", y + 1, x.min(cols.saturating_sub(1)) + 1).as_bytes());
}

impl Program {
    /// The terminal has this many cells now. The first size starts its program.
    pub fn resize(&mut self, cols: u16, rows: u16, cell: (u32, u32), cx: &mut Context<Program>) {
        if self.size == (cols, rows) {
            return;
        }
        let first = self.size == (0, 0);
        let narrower = cols < self.size.0;
        self.size = (cols, rows);
        if narrower {
            cut_prompt(&mut self.vt, cols);
        }
        let _ = self.vt.resize(cols, rows, cell.0, cell.1);
        if first && !self.silent {
            let launch = cx.global_mut::<Programs>().prepared.remove(&self.id);
            let (command, started) = match launch {
                Some(Launch { cwd, command, started }) => {
                    self.cwd = cwd;
                    (command, started)
                }
                None => (Vec::new(), None),
            };
            self.spawn(command, started, cx);
        } else if self.pty != 0 && self.early.is_none() {
            self.tell_size(cx);
        }
        cx.notify();
    }

    fn tell_size(&self, cx: &App) {
        let app = host::app(cx);
        let _ = term::term_resize(app.caller(OWNER), app.state(), self.pty, self.size.0, self.size.1);
    }

    /// A new shell in the same place. The screen clears, the scrollback stays.
    pub fn restart(&mut self, cx: &mut Context<Program>) {
        self.spawn(Vec::new(), None, cx);
    }

    fn spawn(&mut self, command: Vec<String>, started: Option<Started>, cx: &mut Context<Program>) {
        if command.is_empty() {
            cx.global_mut::<Programs>().stops.remove(&self.id);
        }
        // The first program of a tab gets what an earlier run of the app kept of it, before its own output.
        let mut restore = self.keeps && self.pty == 0;
        self.hang_up(cx);
        let programs = cx.global_mut::<Programs>();
        programs.next += 1;
        self.pty = programs.next;
        (self.directory, self.exited, self.working, self.early) = (None, None, false, Some(String::new()));
        self.vt.vt_write(b"\x1b[H\x1b[2J");
        let (output, outputs) = Channel::pair();
        let (ended, ends) = Channel::pair();
        let (activity, works) = Channel::pair();
        let (browser, links) = Channel::pair();
        let (lost, losses) = Channel::pair();
        let history = self.keeps.then(|| term::History::new(self.id.clone(), restore, lost));
        let (pty, (cols, rows), cwd, agent) = (self.pty, self.size, self.cwd.clone(), self.agent.clone());
        let opening = host::blocking(move |app| term::term_open(app.caller(OWNER), app.state(), pty, command, cwd, cols, rows, output, ended, activity, browser, agent, history), cx);
        self._output = vec![
            cx.spawn(async move |this, cx| match opening.await {
                Ok(()) => {
                    let window = this.update(cx, |program, cx| {
                        program.opened(cx);
                        program.window.clone()
                    });
                    if let (Some(started), Ok(window)) = (started, window) {
                        cx.update(|cx| host::window(window.as_deref().unwrap_or(OWNER), cx).map(|handle| handle.update(cx, |_, window, cx| started(window, cx))));
                    }
                }
                Err(error) => {
                    let _ = this.update(cx, |program, cx| program.end(error.into(), cx));
                }
            }),
            cx.spawn(async move |this, cx| {
                while let Ok(mut bytes) = outputs.recv().await {
                    // What has gathered while a frame was drawn is parsed in one go.
                    while !restore && let Ok(more) = outputs.try_recv() {
                        bytes.extend(more);
                    }
                    let old = std::mem::take(&mut restore);
                    if this.update(cx, |program, cx| program.output(&bytes, old, cx)).is_err() {
                        return;
                    }
                }
                // The output ends before the program says how, so nothing of it comes after this.
                if let Ok(how) = ends.recv().await {
                    let _ = this.update(cx, |program, cx| program.end(how.into(), cx));
                }
            }),
            cx.spawn(async move |this, cx| {
                if losses.recv().await.is_ok() {
                    let _ = this.update(cx, |program, cx| warn(program.window.clone().as_deref(), "Could not restore the terminal history. The shell is still connected.", cx));
                }
            }),
            cx.spawn(async move |this, cx| {
                while let Ok(working) = works.recv().await {
                    let told = this.update(cx, |program, cx| {
                        if program.exited.is_none() && program.working != working {
                            program.working = working;
                            cx.notify();
                        }
                    });
                    if told.is_err() {
                        return;
                    }
                }
            }),
            cx.spawn(async move |this, cx| {
                while let Ok(url) = links.recv().await {
                    let running = this.read_with(cx, |program, _| program.exited.is_none());
                    match running {
                        Ok(true) => cx.update(|cx| this.upgrade().inspect(|program| follow(program, url, cx))),
                        Ok(false) => None,
                        Err(_) => return,
                    };
                }
            }),
        ];
        cx.notify();
    }

    fn opened(&mut self, cx: &mut Context<Program>) {
        let early = self.early.take().unwrap_or_default();
        self.tell_size(cx);
        self.write(&early, cx);
    }

    fn hang_up(&mut self, cx: &App) {
        if self.pty != 0 {
            let app = host::app(cx);
            term::term_close(app.caller(OWNER), app.state(), self.pty);
        }
    }

    /// Bytes of the program, or with `old` what an earlier run of the app kept of its tab.
    fn output(&mut self, bytes: &[u8], old: bool, cx: &mut Context<Program>) {
        if bytes.is_empty() {
            return;
        }
        self.answers(|answers| answers.replaying = old);
        self.vt.vt_write(bytes);
        let (reply, copied) = self.answers(|answers| {
            answers.replaying = false;
            (std::mem::take(&mut answers.reply), answers.copied.take())
        });
        if !reply.is_empty() {
            self.write(&String::from_utf8_lossy(&reply), cx);
        }
        // An agent's interface shows here a second time; its copies are the agent's own.
        if let Some(text) = copied.filter(|_| self.agent.is_none()) {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
        self.title = String::from_utf8_lossy(self.vt.title().unwrap_or_default()).into_owned();
        if !old && let Some(directory) = directory(&String::from_utf8_lossy(self.vt.pwd().unwrap_or_default())) {
            self.directory = Some(directory);
        }
        cx.notify();
    }

    fn answers<T: Default>(&mut self, take: impl FnOnce(&mut Answers) -> T) -> T {
        self.vt.effect_handler_mut::<Answers>().map(take).unwrap_or_default()
    }

    fn end(&mut self, how: SharedString, cx: &mut Context<Program>) {
        (self.working, self.exited, self.early) = (false, Some(how), None);
        cx.notify();
    }

    /// Types into the program.
    pub fn write(&mut self, text: &str, cx: &App) {
        if text.is_empty() || self.silent {
            return;
        }
        if let Some(early) = &mut self.early {
            early.push_str(text);
        } else if self.pty != 0 {
            let app = host::app(cx);
            let _ = term::term_write(app.caller(OWNER), app.state(), self.pty, text.into());
        }
    }

    pub fn paint(&mut self, colors: &Colors) {
        if self.colors.as_ref() == Some(colors) {
            return;
        }
        self.colors = Some(*colors);
        self.generation += 1;
        let _ = self
            .vt
            .set_default_fg_color(Some(colors.foreground))
            .and_then(|vt| vt.set_default_bg_color(Some(colors.background)))
            .and_then(|vt| vt.set_default_cursor_color(Some(colors.cursor)))
            .and_then(|vt| vt.set_default_color_palette(Some(colors.to_palette())));
    }

    /// Nobody looks at it from now on, or somebody does again.
    pub fn rest(&mut self, hidden: bool, cx: &mut Context<Program>) {
        self.resting = hidden.then(|| {
            cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(HIDDEN).await;
                    // In steps, so that a long scrollback never holds up a frame.
                    while let Ok(Ok(CompressionResult::Pending)) = this.update(cx, |program, _| program.vt.compress(CompressionMode::Incremental)) {
                        cx.background_executor().timer(Duration::from_millis(16)).await;
                    }
                }
            })
        });
    }

    fn settle(&mut self, cx: &mut Context<Program>) {
        let job = cx.global::<Programs>().settling.get(&self.id);
        let (cwd, failure) = (job.map(|job| job.cwd.clone()), job.and_then(|job| job.failure.clone()));
        self.title = tr("Project actions", cx).into();
        self.vt.vt_write(format!("{}\r\n", tr("Running project actions…", cx)).as_bytes());
        match (cwd, failure) {
            (None, _) => self.exited = Some(tr("Project action output expired", cx)),
            (Some(cwd), failure) => {
                self.cwd = Some(cwd);
                if let Some(lines) = failure {
                    self.fail(&lines, cx);
                }
            }
        }
    }

    /// The lines of a script nobody vouches for are shown as text: what could steer the terminal becomes a space.
    fn fail(&mut self, lines: &[String], cx: &mut Context<Program>) {
        for line in lines {
            let line: String = line.chars().map(|c| if steers(c) { ' ' } else { c }).collect();
            self.vt.vt_write(format!("{line}\r\n").as_bytes());
        }
        let how = tr("Project action failed", cx);
        self.end(how, cx);
    }

    /// Whether an exit of its program can be followed by a new shell.
    pub fn restarts(&self) -> bool {
        self.pty != 0
    }
}

/// Opens what a program printed or asked to open: a page where the user has links open, anything else in the system.
pub fn follow(program: &Entity<Program>, url: String, cx: &mut App) {
    let (web, cwd) = program.read_with(cx, |program, _| (program.open_web.clone(), program.cwd.clone().unwrap_or_default()));
    let inside = (url.starts_with("http://") || url.starts_with("https://")) && ui::browser::prefs::get(cx).links_inside;
    if let Some(web) = web.filter(|_| inside) {
        return web(url, cx);
    }
    let opening = host::call(move |_| ade_host::thread::open_terminal_link(cwd, url), cx);
    let window = program.read(cx).window.clone();
    cx.spawn(async move |cx| {
        if opening.await.is_err() {
            cx.update(|cx| warn(window.as_deref(), "Could not open this terminal link.", cx));
        }
    })
    .detach();
}

/// A warning in the window that shows the terminal.
fn warn(window: Option<&str>, text: &'static str, cx: &mut App) {
    let Some(handle) = host::window(window.unwrap_or(OWNER), cx) else { return };
    let _ = handle.update(cx, |_, window, cx| ui::kit::toast_stack::show(ui::kit::toast_stack::Toast::warning(tr(text, cx)), window, cx));
}

/// A control character, or one that turns the direction of the text around it.
fn steers(c: char) -> bool {
    c.is_control() || matches!(c, '\u{61c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

/// The folder an OSC 7 address names.
fn directory(address: &str) -> Option<String> {
    let rest = address.strip_prefix("file://")?;
    let path = &rest[rest.find('/')?..];
    let path = path.split(['?', '#']).next()?;
    // A percent sign without its two digits is no address.
    if path.split('%').skip(1).any(|code| !code.get(..2).is_some_and(|code| code.bytes().all(|byte| byte.is_ascii_hexdigit()))) {
        return None;
    }
    let path = percent_encoding::percent_decode_str(path).decode_utf8().ok()?;
    (path.len() <= 4096 && !path.chars().any(steers)).then(|| path.into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_narrower_screen_cuts_the_prompt_and_wraps_what_is_above_it() {
        let mut vt = Vt::new(40, 6).unwrap();
        vt.vt_write(b"a line of thirty characters...\r\nuser@host ~/work/app (main)> ");
        assert_eq!((vt.cursor_x().unwrap(), vt.cursor_y().unwrap()), (29, 1));
        cut_prompt(&mut vt, 20);
        vt.resize(20, 6, 8, 16).unwrap();
        let goes_on = |y: u32| vt.grid_ref(Point::Active(Coordinate { x: 0, y })).unwrap().row().unwrap().is_wrap_continuation().unwrap();
        assert_eq!((vt.cursor_x().unwrap(), vt.cursor_y().unwrap()), (19, 2));
        assert_eq!([0, 1, 2, 3].map(goes_on), [false, true, false, false]);
    }

    #[test]
    fn the_folder_a_shell_reports_is_a_plain_path_or_nothing() {
        assert_eq!(directory("file://host/tmp/a%20b").as_deref(), Some("/tmp/a b"));
        assert_eq!(directory("file:///tmp").as_deref(), Some("/tmp"));
        for bad in ["", "/tmp", "http://host/tmp", "file://host/a%0ab", "file://host/a%E2%80%AEb", "file://host/%ff", "file://host/%ZZ", "file://host/a%2"] {
            assert_eq!(directory(bad), None, "{bad}");
        }
        assert_eq!(directory(&format!("file:///{}", "a".repeat(4096))), None);
    }

    #[test]
    fn a_settle_terminal_is_known_by_its_id() {
        assert!(is_settle(&format!("s1-settle{}", "0a".repeat(16))));
        for other in ["s1-settle", "s1-settle12", &format!("s1-settle{}", "0G".repeat(16)), "s1-abc"] {
            assert!(!is_settle(other), "{other}");
        }
    }
}
