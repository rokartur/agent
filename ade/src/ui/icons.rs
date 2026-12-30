//! UI icons come from Iconly Pro, whose license forbids redistributing the files: they live in the private
//! rokartur/icons repo, checked out as the `assets/iconly` submodule, and sit under the kit's Lucide paths so kit
//! components draw them too. A build without the submodule draws the kit's Lucide icons.
//! Agent and model provider marks under `brands/` come from lobehub/lobe-icons 1.107 (MIT, `assets/brands/LICENSE`);
//! `brands/agent.svg` is this project's own mark from `site/favicon.svg`.

use std::borrow::Cow;

use super::appearance::icon_drawing;
use super::appearance::icons::Mood;
pub use gpui_kit::component::Icon;
use gpui_kit::{AssetSource, Result, SharedString, Styled as _, px};

pub struct Icons;

/// The drawings in Chromium's own date and time fields (BSD, `assets/chromium/LICENSE`).
const CHROMIUM: &[(&str, &[u8])] = &[
    ("chromium/calendar.svg", include_bytes!("../../assets/chromium/calendar.svg")),
    ("chromium/months.svg", include_bytes!("../../assets/chromium/months.svg")),
    ("chromium/next.svg", include_bytes!("../../assets/chromium/next.svg")),
    ("chromium/previous.svg", include_bytes!("../../assets/chromium/previous.svg")),
    ("chromium/time.svg", include_bytes!("../../assets/chromium/time.svg")),
];

const BRANDS: &[(&str, &[u8])] = &[
    ("brands/agent.svg", include_bytes!("../../assets/brands/agent.svg")),
    ("brands/claude.svg", include_bytes!("../../assets/brands/claude.svg")),
    ("brands/cursor.svg", include_bytes!("../../assets/brands/cursor.svg")),
    ("brands/deepseek.svg", include_bytes!("../../assets/brands/deepseek.svg")),
    ("brands/gemini.svg", include_bytes!("../../assets/brands/gemini.svg")),
    ("brands/geminicli.svg", include_bytes!("../../assets/brands/geminicli.svg")),
    ("brands/grok.svg", include_bytes!("../../assets/brands/grok.svg")),
    ("brands/kimi.svg", include_bytes!("../../assets/brands/kimi.svg")),
    ("brands/mistral.svg", include_bytes!("../../assets/brands/mistral.svg")),
    ("brands/openai.svg", include_bytes!("../../assets/brands/openai.svg")),
    ("brands/opencode.svg", include_bytes!("../../assets/brands/opencode.svg")),
    ("brands/qwen.svg", include_bytes!("../../assets/brands/qwen.svg")),
];

#[cfg(iconly)]
use iconly::ICONLY;
#[cfg(not(iconly))]
const ICONLY: &[(&str, &[u8], &str)] = &[];

#[cfg(iconly)]
mod iconly {
    const MIRRORED: &str = "matrix(-1 0 0 1 24 0)";
    const TURNED_LEFT: &str = "rotate(-90 12 12)";
    const TURNED_RIGHT: &str = "rotate(90 12 12)";

    macro_rules! iconly {
        ($kit:literal, $file:literal) => {
            iconly!($kit, $file, "")
        };
        ($kit:literal, $file:literal, $transform:expr) => {
            (concat!("icons/", $kit, ".svg"), include_bytes!(concat!("../../assets/iconly/", $file)).as_slice(), $transform)
        };
    }

    // Kit path, Iconly file, and the transform that turns an Iconly icon into its mirrored or turned twin.
    pub const ICONLY: &[(&str, &[u8], &str)] = &[
        iconly!("a-large-small", "Light/Editor/Type.svg"),
        iconly!("activity", "Outline/Essential/Activity.svg"),
        iconly!("archive", "Light/Arrow Actions/Archive.svg"),
        iconly!("archive-restore", "Light/Arrow Actions/Unarchive.svg"),
        iconly!("arrow-down", "Light/Arrow/Arrow Down MD.svg"),
        iconly!("arrow-left", "Light/Arrow/Arrow left MD.svg"),
        iconly!("arrow-right", "Light/Arrow/Arrow right MD.svg"),
        iconly!("arrow-up", "Light/Arrow/Arrow Up MD.svg"),
        iconly!("arrow-up-right", "Outline/Arrow/Arrow Up Right_MD.svg"),
        iconly!("asterisk", "Light/Math/Star 1.svg"),
        iconly!("ban", "Light/Symbols/Forbidden sign.svg"),
        iconly!("battery", "Light/Devices/Battery.svg"),
        iconly!("battery-charging", "Light/Mobile/Charge battery.svg"),
        iconly!("battery-full", "Light/Mobile/Full battery.svg"),
        iconly!("battery-low", "Light/Mobile/Low battery.svg"),
        iconly!("battery-medium", "Light/Mobile/Medium battery.svg"),
        iconly!("battery-warning", "Light/Mobile/Battery warning.svg"),
        iconly!("bell", "Light/Essential/Notification.svg"),
        iconly!("blocks", "Outline/Game/Puzzle Piece.svg"),
        iconly!("book-open", "Light/School & Learning/Book.svg"),
        iconly!("bookmark", "Light/Essential/Bookmark.svg"),
        iconly!("bot", "Light/Development/Bot.svg"),
        iconly!("brush-cleaning", "Outline/Design/Broom 66262.svg"),
        iconly!("building-2", "Light/Building/Building.svg"),
        iconly!("cable", "Outline/Electricity/Connecting Cable.svg"),
        iconly!("calendar", "Light/Essential/Calendar.svg"),
        iconly!("camera", "Light/Essential/Camera.svg"),
        iconly!("car", "Outline/Transport/Car 66820.svg"),
        iconly!("case-sensitive", "Light/Editor/Title case.svg"),
        iconly!("chart-pie", "Light/Chart & Analytics/pie chart.svg"),
        iconly!("check", "Light/Alert/Checkmark.svg"),
        iconly!("chevron-down", "Light/Arrow/Chevron Down.svg"),
        iconly!("chevron-left", "Light/Arrow/Chevron Left.svg"),
        iconly!("chevron-right", "Light/Arrow/Chevron Right.svg"),
        iconly!("chevron-up", "Light/Arrow/Chevron Up.svg"),
        iconly!("chevrons-down-up", "Outline/Arrow/chevron contract vertical 54442.svg"),
        iconly!("chevrons-up-down", "Light/Arrow/chevron expand verical.svg"),
        iconly!("circle", "Outline/Game/Circle.svg"),
        iconly!("circle-alert", "Light/Essential/Danger.svg"),
        iconly!("circle-check", "Light/Alert/Check circle.svg"),
        iconly!("circle-dot", "Outline/Audio/Record Circle.svg"),
        iconly!("circle-question-mark", "Outline/Alert/question mark circle.svg"),
        iconly!("circle-user", "Light/User/user circle.svg"),
        iconly!("circle-x", "Light/Alert/remove circle.svg"),
        iconly!("clapperboard", "Outline/Video & Movie/Movie.svg"),
        iconly!("clipboard-paste", "Light/Documentation/Clipboard.svg"),
        iconly!("clock", "Light/Essential/Time Circle.svg"),
        iconly!("close", "Light/Alert/Close remove.svg"),
        iconly!("cloud", "Outline/Weather/Cloud 62828.svg"),
        iconly!("code-xml", "Outline/Development/Code 64659.svg"),
        iconly!("columns-2", "Outline/Grids & Layout/Grid interface 65335.svg"),
        iconly!("command", "Outline/Development/Command 64667.svg"),
        iconly!("contrast", "Outline/Weather/Dark mode.svg"),
        iconly!("copy", "Light/Documentation/Copy 1.svg"),
        iconly!("corner-left-up", "Outline/Arrow/corner left up 54472.svg"),
        iconly!("cpu", "Light/Computer & TV/cpu processor.svg"),
        iconly!("dash", "Light/Math/Minus 4.svg"),
        iconly!("database", "Outline/Database/Database.svg"),
        iconly!("delete", "Light/Essential/Delete.svg"),
        iconly!("diff", "Outline/Development/Compare git diff.svg"),
        iconly!("download", "Outline/Essential/Download.svg"),
        iconly!("ellipsis", "Light/Essential/More Circle.svg"),
        iconly!("ellipsis-vertical", "Light/Essential/More Circle.svg", TURNED_RIGHT),
        iconly!("eraser", "Outline/Design/Eraser 66278.svg"),
        iconly!("external-link", "Light/Arrow Actions/External link.svg"),
        iconly!("eye", "Light/Security/Eye.svg"),
        iconly!("eye-off", "Light/Essential/Hide.svg"),
        iconly!("file", "Light/Essential/Paper.svg"),
        iconly!("file-diff", "Outline/Documentation/Document transfer.svg"),
        iconly!("files", "Outline/Documentation/Document copy.svg"),
        iconly!("file-code", "Outline/Development/Document code.svg"),
        iconly!("file-minus", "Outline/Documentation/Document remove 62309.svg"),
        iconly!("file-plus", "Outline/Documentation/Document add.svg"),
        iconly!("file-spreadsheet", "Outline/Documentation/Document menu.svg"),
        iconly!("file-symlink", "Outline/Documentation/Document transfer.svg"),
        iconly!("file-text", "Light/Essential/Document.svg"),
        iconly!("file-type", "Outline/Documentation/Document pdf.svg"),
        iconly!("flag", "Outline/Location/Flag 65658.svg"),
        iconly!("flame", "Outline/Weather/Fire 62867.svg"),
        iconly!("flask-conical", "Outline/Health/Chemistry flask 65417.svg"),
        iconly!("folder", "Light/Essential/Folder.svg"),
        iconly!("folder-closed", "Light/Essential/Folder.svg"),
        iconly!("folder-open", "Light/Files/Folder File Open.svg"),
        iconly!("folder-plus", "Light/Files/Folder File Add Plus.svg"),
        iconly!("frame", "Light/Cryptocurrency/Frame.svg"),
        iconly!("funnel", "Light/Essential/Filter.svg"),
        iconly!("gallery-vertical-end", "Light/Grids & Layout/Gallery view.svg"),
        iconly!("gauge", "Outline/Filter & Setting/Dashboard 1.svg"),
        iconly!("gift", "Light/E-commerce/Gift 56059.svg"),
        iconly!("git-branch", "Light/Development/Git branch.svg"),
        iconly!("git-commit-horizontal", "Light/Development/Commit git.svg"),
        iconly!("git-fork", "Outline/Development/Git fork 64689.svg"),
        iconly!("git-merge", "Light/Development/Git merge.svg"),
        iconly!("git-pull-request", "Light/Development/Git Pull request.svg"),
        iconly!("git-pull-request-draft", "Outline/Development/Git Pull 64680.svg"),
        iconly!("github", "Light/Brands/Github.svg"),
        iconly!("globe", "Light/Location/Globe.svg"),
        iconly!("graduation-cap", "Outline/School & Learning/Graduated 66396.svg"),
        iconly!("grip-vertical", "Outline/Editor/Menu 62432.svg"),
        iconly!("hard-drive", "Light/Server/Server.svg"),
        iconly!("heart", "Light/Essential/Heart.svg"),
        iconly!("heart-off", "Light/Health/Heart close.svg"),
        iconly!("house", "Outline/Essential/Home.svg"),
        iconly!("inbox", "Light/Message/Inbox.svg"),
        iconly!("info", "Light/Alert/info circle.svg"),
        iconly!("inspector", "Light/Search/Search scan 1.svg"),
        iconly!("key-round", "Outline/Security/Key 62614.svg"),
        iconly!("keyboard", "Outline/Computer & TV/keyboard 2.svg"),
        iconly!("laptop", "Outline/Computer & TV/mac laptop notebook.svg"),
        iconly!("layers", "Light/Design/Layers.svg"),
        iconly!("layout-dashboard", "Light/Essential/Category.svg"),
        iconly!("lightbulb", "Outline/Electricity/Lamp 64989.svg"),
        iconly!("link", "Outline/Editor/Link 62429.svg"),
        iconly!("link-2", "Outline/Editor/Link 62431.svg"),
        iconly!("link-2-off", "Outline/Editor/Link 62424.svg"),
        iconly!("list-tree", "Outline/Chart & Analytics/Binary tree.svg"),
        iconly!("loader", "Light/Development/Loading.svg"),
        iconly!("loader-circle", "Light/Loading/Loading circle-1.svg"),
        iconly!("lock", "Outline/Security/Lock 62632.svg"),
        iconly!("map", "Light/Location/Map.svg"),
        iconly!("map-pin", "Outline/Essential/Location.svg"),
        iconly!("maximize", "Light/Arrow/arrows diagonal maximize.svg"),
        iconly!("memory-stick", "Light/Computer & TV/cpu processor 2.svg"),
        iconly!("menu", "Light/Editor/Hamburger menu.svg"),
        iconly!("message-circle", "Light/Essential/Chat.svg"),
        iconly!("message-square-warning", "Outline/Message/annotation message 1 alert.svg"),
        iconly!("mic", "Light/Audio/Microphone.svg"),
        iconly!("minimize", "Light/Arrow/Shrink.svg"),
        iconly!("minus", "Light/Math/Minus 4.svg"),
        iconly!("mode-accept-edits", "Light/AI/Magic wand.svg"),
        iconly!("mode-auto", "Light/Essential/Shield Done.svg"),
        iconly!("mode-full-access", "Light/Security/Lock open.svg"),
        iconly!("mode-plan", "Light/Documentation/Clipboard tasks.svg"),
        iconly!("mode-supervised", "Light/Hand Gesture/Palm.svg"),
        iconly!("monitor", "Outline/Computer & TV/monitor 2.svg"),
        iconly!("monitor-smartphone", "Outline/Mobile/Pc.svg"),
        iconly!("moon", "Light/Weather/Moon.svg"),
        iconly!("move-vertical", "Outline/Arrow/arrows vertical expand 54395.svg"),
        iconly!("network", "Light/Web/Network.svg"),
        iconly!("octagon-alert", "Outline/Alert/Error Hexagonal.svg"),
        iconly!("orbit", "Outline/Space & Galaxy/Planet 66516.svg"),
        iconly!("package", "Outline/Delivery/Delivery Box 64612.svg"),
        iconly!("palette", "Light/Design/Color palette.svg"),
        iconly!("panel-bottom", "Light/Arrow Actions/Menu close left 56002.svg", TURNED_LEFT),
        iconly!("panel-bottom-open", "Light/Arrow Actions/Menu open right.svg", TURNED_LEFT),
        iconly!("panel-left", "Light/Arrow Actions/Menu close left 56002.svg"),
        iconly!("panel-left-close", "Light/Arrow Actions/Menu close left 56000.svg"),
        iconly!("panel-left-open", "Light/Arrow Actions/Menu open right.svg"),
        iconly!("panel-right", "Light/Arrow Actions/Menu close left 56002.svg", MIRRORED),
        iconly!("panel-right-close", "Light/Arrow Actions/Menu close left 56000.svg", MIRRORED),
        iconly!("panel-right-open", "Light/Arrow Actions/Menu open right.svg", MIRRORED),
        iconly!("panel-top", "Light/Arrow Actions/Menu close left 56002.svg", TURNED_RIGHT),
        iconly!("paperclip", "Light/Documentation/Attach.svg"),
        iconly!("pause", "Light/Audio/Pause.svg"),
        iconly!("pencil", "Light/Essential/Edit.svg"),
        iconly!("pin", "Light/Location/Pin.svg"),
        iconly!("plane", "Outline/Travel/plane up.svg"),
        iconly!("play", "Light/Essential/Play.svg"),
        iconly!("plug", "Outline/Electricity/Connecting Cable circle.svg"),
        iconly!("plus", "Light/Math/Plus 4.svg"),
        iconly!("presentation", "Outline/Chart & Analytics/presentation chart 61729.svg"),
        iconly!("redo", "Light/Arrow/redo.svg"),
        iconly!("redo-2", "Light/Arrow/redo.svg"),
        iconly!("refresh-cw", "Light/Arrow/Refresh.svg"),
        iconly!("replace", "Light/Essential/Swap.svg"),
        iconly!("resize-corner", "Light/Photo/Resize.svg"),
        iconly!("rocket", "Outline/Transport/Rocket 66863.svg"),
        iconly!("rotate-ccw", "Outline/Arrow/Refresh left.svg"),
        iconly!("rotate-cw", "Light/Arrow/Right Rotation.svg"),
        iconly!("rotate-cw-square", "Outline/Mobile/rotate phone 3.svg"),
        iconly!("rows-2", "Outline/Grids & Layout/Grid interface 65337.svg"),
        iconly!("scale", "Outline/Security/Scale 62664.svg"),
        iconly!("scan", "Light/Essential/Scan.svg"),
        iconly!("search", "Light/Essential/Search.svg"),
        iconly!("send", "Light/Essential/Send.svg"),
        iconly!("settings", "Light/Essential/Setting.svg"),
        iconly!("settings-2", "Light/Essential/Filter.svg"),
        iconly!("shopping-bag", "Outline/Shopping/Shopping bag 62785.svg"),
        iconly!("smartphone", "Outline/Mobile/Smart phone.svg"),
        iconly!("sort-ascending", "Light/Editor/Sort up.svg"),
        iconly!("sort-descending", "Light/Editor/Sort down.svg"),
        iconly!("square", "Light/Shape/Square.svg"),
        iconly!("square-terminal", "Light/Development/Terminal.svg"),
        iconly!("star", "Light/Essential/Star.svg"),
        iconly!("star-fill", "Bold/Essential/Star.svg"),
        iconly!("star-off", "Light/Essential/Star.svg"),
        iconly!("stethoscope", "Outline/Health/Stethoscope 65474.svg"),
        iconly!("store", "Outline/Building/Store 63565.svg"),
        iconly!("sun", "Light/Weather/Sun.svg"),
        iconly!("tag", "Light/E-commerce/Tag 56050.svg"),
        iconly!("target", "Outline/Security/Target 62704.svg"),
        iconly!("text-wrap", "Outline/Arrow/corner left down 54469.svg"),
        iconly!("thumbs-down", "Light/Hand Gesture/thumb dislike.svg"),
        iconly!("thumbs-up", "Light/Hand Gesture/thumb like.svg"),
        iconly!("triangle-alert", "Light/Essential/Danger 2.svg"),
        iconly!("undo", "Light/Arrow/undo.svg"),
        iconly!("undo-2", "Light/Arrow/undo.svg"),
        iconly!("user", "Light/User/user.svg"),
        iconly!("user-plus", "Outline/Essential/Add User.svg"),
        iconly!("users", "Light/User/users.svg"),
        iconly!("variable", "Outline/Development/Code 64663.svg"),
        iconly!("volume-2", "Light/Essential/Volume Up.svg"),
        iconly!("wand-sparkles", "Light/AI/Magic wand.svg"),
        iconly!("window-close", "Light/Alert/Close remove.svg"),
        iconly!("window-maximize", "Light/Shape/Square.svg"),
        iconly!("window-minimize", "Light/Math/Minus 4.svg"),
        iconly!("window-restore", "Light/Documentation/Copy 2.svg"),
        iconly!("wrench", "Outline/Filter & Setting/Wrench 61804.svg"),
        iconly!("zap", "Light/Photo/Flash.svg"),
        iconly!("zoom-in", "Light/Search/zoom in.svg"),
        iconly!("zoom-out", "Light/Search/zoom out.svg"),
    ];
}

impl AssetSource for Icons {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if let Some((_, svg)) = BRANDS.iter().chain(CHROMIUM).find(|(known, _)| *known == path) {
            return Ok(Some(Cow::Borrowed(*svg)));
        }
        // The eyes of a mood of the app icon.
        if let Some(mood) = path.strip_prefix("faces/").and_then(|path| path.strip_suffix(".svg")).and_then(Mood::named) {
            return Ok(Some(Cow::Owned(icon_drawing::face(mood).into_bytes())));
        }
        let Some((_, svg, transform)) = ICONLY.iter().find(|(icon, ..)| *icon == path) else {
            return lucide(path);
        };
        if transform.is_empty() {
            return Ok(Some(Cow::Borrowed(*svg)));
        }
        Ok(Some(Cow::Owned(transformed(svg, transform))))
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let ours = BRANDS.iter().map(|(asset, _)| *asset).chain(ICONLY.iter().map(|(icon, ..)| *icon));
        let mut paths: Vec<SharedString> = ours.filter(|asset| asset.starts_with(path)).map(SharedString::from).collect();
        for kit in gpui_kit::assets::Assets.list(path)? {
            if !paths.contains(&kit) {
                paths.push(kit);
            }
        }
        Ok(paths)
    }
}

/// The web interface's other names for a glyph.
const ALIASES: &[(&str, &str)] = &[
    ("alarm-clock", "clock"),
    ("app-window", "panel-top"),
    ("calendar-clock", "calendar"),
    ("chart-no-axes-column", "chart-pie"),
    ("database", "hard-drive"),
    ("film", "play"),
    ("folder-tree", "folder-open"),
    ("git-pull-request-arrow", "git-pull-request"),
    ("list-filter", "funnel"),
    ("maximize-2", "maximize"),
    ("message-square", "message-circle"),
    ("message-square-dashed", "message-circle"),
    ("message-square-text", "message-circle"),
    ("messages-square", "message-circle"),
    ("minimize-2", "minimize"),
    ("panels-top-left", "layout-dashboard"),
    ("rectangle-ellipsis", "ellipsis"),
    ("server", "hard-drive"),
    ("side-chat", "messages-square"),
    ("shield", "mode-auto"),
    ("shield-check", "mode-auto"),
    ("shield-off", "mode-full-access"),
    ("square-menu", "menu"),
    ("square-pen", "pencil"),
    ("x", "close"),
];

/// The icon of this Lucide name, `size` px, in the text's color: `icon("git-branch", 16.)`.
pub fn icon(name: &str, size: f32) -> Icon {
    let name = ALIASES.iter().find(|(alias, _)| *alias == name).map_or(name, |(_, glyph)| *glyph);
    let path = format!("icons/{name}.svg");
    debug_assert!(Icons.load(&path).is_ok_and(|icon| icon.is_some()), "no icon {name}");
    Icon::empty().path(path).flex_none().size(px(size))
}

/// The mark of an agent or model provider under `assets/brands`, in the text's color.
pub fn brand(name: &str, size: f32) -> Icon {
    Icon::empty().path(format!("brands/{name}.svg")).flex_none().size(px(size))
}

pub fn chromium(name: &str, size: f32) -> Icon {
    Icon::empty().path(format!("chromium/{name}.svg")).flex_none().size(px(size))
}

/// Whether an agent or provider has a mark of its own.
pub fn has_brand(name: &str) -> bool {
    BRANDS.iter().any(|(path, _)| path.strip_prefix("brands/").and_then(|path| path.strip_suffix(".svg")) == Some(name))
}

// Iconly has no quotation marks, two bubbles or pilcrow, and the kit's own set leaves both out.
#[cfg(iconly)]
gpui_kit::assets::icon_assets!(Others, [Quote, MessagesSquare, Pilcrow]);

#[cfg(iconly)]
fn lucide(path: &str) -> Result<Option<Cow<'static, [u8]>>> {
    match Others.load(path)? {
        Some(other) => Ok(Some(other)),
        None => gpui_kit::assets::Assets.load(path),
    }
}

// The composer's mode icons are not kit icons, so a build without Iconly draws these Lucide icons for them.
#[cfg(not(iconly))]
fn lucide(path: &str) -> Result<Option<Cow<'static, [u8]>>> {
    let twin = match path {
        "icons/dash.svg" => "icons/minus.svg",
        "icons/sort-ascending.svg" => "icons/arrow-up-narrow-wide.svg",
        "icons/sort-descending.svg" => "icons/arrow-down-wide-narrow.svg",
        "icons/mode-accept-edits.svg" => "icons/wand-sparkles.svg",
        "icons/mode-auto.svg" => "icons/shield-check.svg",
        "icons/mode-full-access.svg" => "icons/lock-open.svg",
        "icons/mode-plan.svg" => "icons/clipboard-list.svg",
        "icons/mode-supervised.svg" => "icons/hand.svg",
        _ => path,
    };
    gpui_kit::assets::AllAssets.load(twin)
}

fn transformed(svg: &[u8], transform: &str) -> Vec<u8> {
    let svg = std::str::from_utf8(svg).expect("Iconly SVGs are UTF-8");
    let open = svg.find("<svg").expect("an <svg> root");
    let body = open + svg[open..].find('>').expect("a closed <svg> tag") + 1;
    let close = svg.rfind("</svg>").expect("a </svg> end");
    format!("{}<g transform=\"{transform}\">{}</g>{}", &svg[..body], &svg[body..close], &svg[close..]).into_bytes()
}

#[cfg(test)]
mod tests {
    use gpui_kit::AssetSource as _;

    #[cfg(iconly)]
    #[test]
    fn replaces_every_kit_icon() {
        let kit = gpui_kit::assets::Assets.list("icons/").unwrap();
        assert!(kit.len() > 100);
        // Iconly has no whole-word icon, so the search panel's toggle keeps the kit's Lucide one.
        for path in kit.iter().filter(|path| *path != "icons/whole-word.svg") {
            assert!(super::ICONLY.iter().any(|(icon, ..)| path == *icon), "{path} has no Iconly icon");
        }
    }

    #[test]
    fn draws_every_kit_icon() {
        for path in gpui_kit::assets::Assets.list("icons/").unwrap() {
            assert!(super::Icons.load(&path).unwrap().is_some(), "{path} draws nothing");
        }
    }

    #[test]
    fn draws_every_other_name() {
        for (alias, name) in super::ALIASES {
            assert!(super::Icons.load(&format!("icons/{name}.svg")).unwrap().is_some(), "{alias} draws nothing");
        }
    }

    #[test]
    fn draws_every_mode_icon() {
        for mode in ["accept-edits", "auto", "full-access", "plan", "supervised"] {
            let path = format!("icons/mode-{mode}.svg");
            assert!(super::Icons.load(&path).unwrap().is_some(), "{path} draws nothing");
        }
    }

    #[test]
    fn wraps_the_drawing_in_the_transform() {
        let svg = super::transformed(b"<?xml version=\"1.0\"?>\n<svg viewBox=\"0 0 24 24\"><path d=\"M1 1\"/></svg>\n", "rotate(90 12 12)");
        let expected = "<?xml version=\"1.0\"?>\n<svg viewBox=\"0 0 24 24\"><g transform=\"rotate(90 12 12)\"><path d=\"M1 1\"/></g></svg>\n";
        assert_eq!(String::from_utf8(svg).unwrap(), expected);
    }
}
