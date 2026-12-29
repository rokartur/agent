//! The programs a file or the session's folder opens in (`external-editor.tsx`): T3 Code's list, in its order. The host
//! finds the program and starts it.

use ade_host::file_preview::{EditorsInfo, OpenTarget, RevealKind};
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Global, Render, Role, SharedString, Subscription, Task, Window, div, px};

use crate::i18n::tr;
use crate::look::{fade, look, radius, text};
use crate::query::{self, Held};
use crate::ui::icons::{brand, icon};
use crate::ui::kit::dropdown_menu::{self, dropdown_menu};
use crate::ui::kit::menu::Item;
use crate::ui::kit::tooltip::{Keys, Tooltip};
use crate::ui::kit::{focus_ring, focus_visible};
use crate::ui::nav::OpenFile;

pub const EDITORS: [(&str, &str); 22] = [
    ("cursor", "Cursor"),
    ("trae", "Trae"),
    ("kiro", "Kiro"),
    ("vscode", "VS Code"),
    ("vscode-insiders", "VS Code Insiders"),
    ("vscodium", "VSCodium"),
    ("zed", "Zed"),
    ("antigravity", "Antigravity"),
    ("idea", "IntelliJ IDEA"),
    ("aqua", "Aqua"),
    ("clion", "CLion"),
    ("datagrip", "DataGrip"),
    ("dataspell", "DataSpell"),
    ("goland", "GoLand"),
    ("phpstorm", "PhpStorm"),
    ("pycharm", "PyCharm"),
    ("rider", "Rider"),
    ("rubymine", "RubyMine"),
    ("rustrover", "RustRover"),
    ("webstorm", "WebStorm"),
    (FILE_MANAGER, "File Manager"),
    ("devin", "Devin"),
];

pub const FILE_MANAGER: &str = "file-manager";
/// Those without a link that opens a file over SSH.
const LOCAL_ONLY: [&str; 5] = ["trae", "kiro", "antigravity", FILE_MANAGER, "devin"];
const PREFERRED: &str = "ade.preferredEditor";

fn manager_name(platform: &str) -> &'static str {
    match platform {
        "macos" => "Finder",
        "windows" => "File Explorer",
        _ => "Files",
    }
}

pub fn label(id: &str, platform: &str) -> &'static str {
    if id == FILE_MANAGER { manager_name(platform) } else { EDITORS.iter().find(|(own, _)| *own == id).map_or("Editor", |(_, label)| label) }
}

pub fn reveal_label(kind: RevealKind) -> &'static str {
    match kind {
        RevealKind::Finder => "Reveal in Finder",
        RevealKind::FileExplorer => "Reveal in File Explorer",
        RevealKind::Files => "Reveal in Files",
    }
}

/// Those that can open a folder of another computer.
fn remote(info: &EditorsInfo) -> EditorsInfo {
    let editors = info.editors.iter().filter(|id| !LOCAL_ONLY.contains(&id.as_str())).cloned().collect();
    EditorsInfo { editors, reveal: None, platform: info.platform.clone() }
}

/// The installed ones, each with its name.
pub fn options(info: &EditorsInfo) -> Vec<(&'static str, &'static str)> {
    EDITORS.iter().filter(|(id, _)| info.editors.iter().any(|own| own == id)).map(|(id, _)| (*id, label(id, &info.platform))).collect()
}

/// The one chosen last while it is installed, else the first.
fn preferred(info: &EditorsInfo, saved: Option<&str>) -> Option<&'static str> {
    let options = options(info);
    options.iter().find(|(id, _)| Some(*id) == saved).or(options.first()).map(|(id, _)| *id)
}

pub fn favorite(info: &EditorsInfo, cx: &App) -> Option<&'static str> {
    preferred(info, crate::storage::get(PREFERRED, cx).as_deref())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    Open,
    Reveal,
    Editor(&'static str),
}

/// What a file's menu offers of these, with their names. The file's own app does not open a program: that would run it.
pub fn actions(info: &EditorsInfo, executable: bool) -> Vec<(Action, &'static str, bool)> {
    let manager = info.editors.iter().any(|id| id == FILE_MANAGER);
    let own = manager.then_some((Action::Open, "Open", executable));
    let reveal = info.reveal.filter(|_| manager).map(|kind| (Action::Reveal, reveal_label(kind), false));
    let editors = options(info).into_iter().filter(|(id, _)| *id != FILE_MANAGER).map(|(id, label)| (Action::Editor(id), label, false));
    own.into_iter().chain(reveal).chain(editors).collect()
}

/// What to say when `editor` did not open: the host writes `code: message`.
pub fn failure(error: &str, editor: &str, platform: &str) -> String {
    let label = label(editor, platform);
    let known = error.split_once(": ").filter(|(code, _)| code.bytes().all(|byte| byte.is_ascii_lowercase() || byte == b'-'));
    let (code, message) = known.unwrap_or(("spawn-failed", error));
    let reason = match code {
        "command-not-found" => return format!("Could not open in {label}: {label} is not installed."),
        "unsupported-target" => "cannot open a path containing line breaks or double quotes.",
        "reveal-target-missing" => "No file or folder exists there.",
        "refused-executable" => "Opening this would run a program. Reveal it or open it in an editor instead.",
        _ => message,
    };
    format!("Could not open in {label}: {reason}")
}

/// Which editors this computer has; found once.
struct Found(Held<EditorsInfo>);

impl Global for Found {}

/// The query of them, which `of` reads. The first call starts the search.
pub fn installed(cx: &mut App) -> Held<EditorsInfo> {
    if !cx.has_global::<Found>() {
        let held = query::query("external-editors", |app| async move { ade_host::file_preview::external_editors(app.state(), false).await }, cx).fresh_for(query::ALWAYS, cx);
        cx.set_global(Found(held));
    }
    cx.global::<Found>().0.clone()
}

/// Those that can open files of the session's computer; None until they are found.
pub fn of(on_remote: bool, cx: &mut App) -> Option<EditorsInfo> {
    let info = installed(cx).data(cx)?.clone();
    Some(if on_remote { remote(&info) } else { (*info).clone() })
}

/// Opens `file` in the session's folder, or the folder for an empty path.
pub fn open(session: &str, file: &OpenFile, editor: &str, reveal: bool, cx: &mut App) -> Task<Result<(), String>> {
    let target = OpenTarget { path: file.path.clone(), editor: editor.into(), line: file.line, column: file.column, reveal };
    let session = session.to_string();
    crate::host::call(move |app| async move { ade_host::file_preview::open_in_editor(app.clone(), app.state(), app.state(), session, target).await }, cx)
}

pub fn run(session: &str, action: &Action, path: &str, cx: &mut App) -> Task<Result<(), String>> {
    let file = OpenFile { path: path.into(), ..OpenFile::default() };
    match action {
        Action::Open => open(session, &file, FILE_MANAGER, false, cx),
        Action::Reveal => open(session, &file, FILE_MANAGER, true, cx),
        Action::Editor(editor) => open(session, &file, editor, false, cx),
    }
}

/// Opens in the favorite; false when none is installed.
pub fn open_favorite(session: &str, file: Option<&OpenFile>, on_remote: bool, cx: &mut App) -> Task<Result<bool, String>> {
    let (session, file) = (session.to_string(), file.cloned().unwrap_or_default());
    let found = crate::host::call(|app| async move { ade_host::file_preview::external_editors(app.state(), false).await }, cx);
    cx.spawn(async move |cx| {
        let info = found.await?;
        let info = if on_remote { remote(&info) } else { info };
        let opening = cx.update(|cx| favorite(&info, cx).map(|editor| open(&session, &file, editor, false, cx)));
        match opening {
            Some(opening) => opening.await.map(|()| true),
            None => Ok(false),
        }
    })
}

/// Its mark in a row of a menu or a button.
pub fn glyph(id: &str, size: f32) -> gpui_kit::AnyElement {
    // Only Cursor's own mark is in Agent.
    if id == "cursor" { brand("cursor", size).into_any_element() } else { icon(if id == FILE_MANAGER { "folder-open" } else { "external-link" }, size).into_any_element() }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// A row of the thread's details: "Open in VS Code" and a chevron that chooses.
    Panel,
    /// The same as two small icons in a file's toolbar.
    Toolbar,
}

/// "Open in" with the editor chosen last, and the others behind a chevron (`OpenInPicker`).
pub struct OpenIn {
    pub session: String,
    /// The session's folder for an empty path.
    pub file: OpenFile,
    pub on_remote: bool,
    /// The file would run when its own app opened it.
    pub executable: bool,
    /// Without its outline, as in the row of the machine in a thread's details.
    pub bare: bool,
    mode: Mode,
    problem: Option<SharedString>,
    choosing: bool,
    _editors: Subscription,
}

impl OpenIn {
    pub fn new(session: String, on_remote: bool, mode: Mode, cx: &mut Context<OpenIn>) -> OpenIn {
        let editors = installed(cx);
        OpenIn { session, file: OpenFile::default(), on_remote, executable: false, bare: false, mode, problem: None, choosing: false, _editors: query::watch(&editors, cx) }
    }

    fn open(&mut self, editor: &'static str, cx: &mut Context<OpenIn>) {
        self.problem = None;
        crate::storage::set(PREFERRED, editor, cx);
        let opening = open(&self.session, &self.file, editor, false, cx);
        let platform = of(self.on_remote, cx).map(|info| info.platform).unwrap_or_default();
        cx.notify();
        cx.spawn(async move |this, cx| {
            if let Err(error) = opening.await {
                let _ = this.update(cx, |this, cx| {
                    this.problem = Some(failure(&error, editor, &platform).into());
                    cx.notify();
                });
            }
        })
        .detach();
    }
}

impl Render for OpenIn {
    fn render(&mut self, window: &mut Window, cx: &mut Context<OpenIn>) -> impl IntoElement {
        let info = of(self.on_remote, cx);
        let choices = info.as_ref().map(options).unwrap_or_default();
        let primary = info.as_ref().and_then(|info| favorite(info, cx)).and_then(|id| choices.iter().find(|(own, _)| *own == id).copied());
        let failed = installed(cx).error(cx).is_some();
        let (panel, executable) = (self.mode == Mode::Panel, self.executable);
        let blocked = move |id: &str| id == FILE_MANAGER && executable;
        let tip: SharedString = primary.map_or_else(|| tr(if panel { "Open in editor" } else { "Open" }, cx), |(_, label)| format!("Open in {label}").into());
        let disabled = primary.is_none_or(|(id, _)| blocked(id));
        let focus = window.use_keyed_state("open-focus", cx, |_, cx| cx.focus_handle()).read(cx).clone();
        let ring = focus_visible(&focus, window).then(|| focus_ring(radius::LG, 0., 1., cx));
        let this = cx.weak_entity();
        let look = look(cx);
        let over = if look.dark { gpui_kit::white().opacity(0.08) } else { gpui_kit::black().opacity(0.035) };
        let (secondary, line, choosing) = (look.text_secondary, fade(look.border, 0.65), self.choosing);
        let height = if panel { 32. } else { 24. };

        let name = if panel { tip.clone() } else { tr("Open in preferred editor", cx) };
        let main = text(div().id("open"), 500, 13., 19.5)
            .role(Role::Button)
            .aria_label(name)
            .track_focus(&focus.tab_stop(!disabled))
            .relative()
            .flex()
            .flex_1()
            .min_w_0()
            .h(px(height))
            .items_center()
            .gap(px(10.))
            .rounded_l(radius::LG)
            .when(panel, |button| button.px(px(10.)).hover(move |style| style.bg(over)))
            .when(!panel, |button| button.justify_center())
            .text_color(fade(look.foreground, 0.8))
            .when(disabled, |button| button.opacity(0.5))
            .when(!disabled, |button| button.on_click(cx.listener(move |this, _, _, cx| this.open(primary.expect("enabled with one").0, cx))))
            .child(div().flex_none().text_color(secondary).child(glyph(primary.map_or("", |(id, _)| id), 16.)))
            .when(panel, |button| button.child(div().min_w_0().truncate().child(tip.clone())))
            .children(ring);
        let main = Tooltip::text(tip.clone()).keys(Keys::Command("ade::OpenFavoriteEditor".into())).through().on(main.data("title", tip));

        let changed = this.clone();
        let menu = dropdown_menu("choose")
            .open(choosing)
            .on_change(move |open, _, cx| {
                let _ = changed.update(cx, |this, cx| {
                    this.choosing = open;
                    cx.notify();
                });
            })
            .trigger(move |trigger| {
                div().when(panel, |cell| cell.hover(move |style| style.bg(over))).rounded_r(radius::LG).child(
                    dropdown_menu::Button::new("chevron", "Choose editor", trigger)
                        .w(px(if panel { 32. } else { 24. }))
                        .h(px(height))
                        .min_h_0()
                        .justify_center()
                        .rounded_none()
                        .border_0()
                        .bg(gpui_kit::transparent_black())
                        .p_0()
                        .child(div().text_color(secondary).child(icon("chevron-down", 16.))),
                )
            })
            .content(move |items, _, cx| {
                if choices.is_empty() {
                    return items.item(Item::new(tr(if failed { "Could not look for editors" } else { "No installed editors found" }, cx)).disabled(true));
                }
                items.items(choices.iter().map(|(id, label)| {
                    let (this, id) = (this.clone(), *id);
                    Item::new(*label).leading(glyph(id, 16.)).disabled(blocked(id)).on_select(move |_, cx| {
                        let _ = this.update(cx, |this, cx| this.open(id, cx));
                    })
                }))
            });

        let group = div()
            .id("open-in")
            .group("open-in")
            .role(Role::Group)
            .aria_label(tr("Open in editor", cx))
            .flex()
            .items_center()
            .rounded(radius::LG)
            .when(panel, |group| group.w_full().hover(move |style| style.bg(over)))
            .when(!panel, |group| group.h(px(24.)).w(px(50.)).border_1().border_color(if self.bare { gpui_kit::transparent_black() } else { look.border }))
            .when(choosing, |group| group.bg(over))
            .child(main)
            .child(div().flex_none().w(px(1.)).h(px(16.)).when(choosing, |divider| divider.bg(line)).group_hover("open-in", move |divider| divider.bg(line)))
            .child(menu);
        let problem = self
            .problem
            .clone()
            .map(|problem| text(div().id("open-problem"), 400, 12., 16.).role(Role::Alert).aria_label(problem.clone()).px(px(10.)).pt(px(4.)).text_color(look.danger).child(problem));
        div().min_w_0().child(group).children(problem)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(editors: &[&str], reveal: Option<RevealKind>, platform: &str) -> EditorsInfo {
        EditorsInfo { editors: editors.iter().map(|id| id.to_string()).collect(), reveal, platform: platform.into() }
    }

    #[test]
    fn another_computers_files_open_only_in_editors_with_a_link_over_ssh() {
        let all: Vec<&str> = EDITORS.iter().map(|(id, _)| *id).collect();
        let found = remote(&info(&all, Some(RevealKind::Finder), "macos"));
        assert_eq!((found.editors.len(), found.reveal), (17, None));
        assert!(actions(&found, false).iter().all(|(action, ..)| matches!(action, Action::Editor(_))));
    }

    #[test]
    fn installed_editors_keep_one_order_and_the_file_manager_its_systems_name() {
        let found = info(&["zed", "vscode", FILE_MANAGER], Some(RevealKind::Finder), "macos");
        assert_eq!(options(&found), [("vscode", "VS Code"), ("zed", "Zed"), (FILE_MANAGER, "Finder")]);
        assert_eq!([preferred(&found, None), preferred(&found, Some("zed")), preferred(&found, Some("devin"))], [Some("vscode"), Some("zed"), Some("vscode")]);
        assert_eq!(preferred(&info(&[], None, "linux"), Some("zed")), None);
    }

    #[test]
    fn a_files_menu_opens_reveals_and_names_the_editors() {
        let found = actions(&info(&["vscode", FILE_MANAGER, "zed"], Some(RevealKind::Finder), "macos"), true);
        assert_eq!(found, [(Action::Open, "Open", true), (Action::Reveal, "Reveal in Finder", false), (Action::Editor("vscode"), "VS Code", false), (Action::Editor("zed"), "Zed", false)]);
        assert!(actions(&info(&[], None, "linux"), false).is_empty());
    }

    #[test]
    fn a_failure_names_the_editor_and_the_reason() {
        assert_eq!(failure("command-not-found: code", "vscode", "macos"), "Could not open in VS Code: VS Code is not installed.");
        assert_eq!(failure("reveal-target-missing: x", FILE_MANAGER, "macos"), "Could not open in Finder: No file or folder exists there.");
        assert_eq!(failure("plain failure", "zed", "macos"), "Could not open in Zed: plain failure");
    }
}
