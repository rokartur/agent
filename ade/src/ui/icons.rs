//! UI icons come from Iconly Pro, whose license forbids redistributing the files: they live in the private
//! rokartur/icons repo, checked out as the `assets/iconly` submodule, and sit under the kit's Lucide paths so kit
//! components draw them too. A build without the submodule draws the kit's Lucide icons.
//! Agent and model provider marks under `brands/` come from lobehub/lobe-icons 1.107 (MIT, `assets/brands/LICENSE`);
//! `brands/agent.svg` is this project's own mark from `site/favicon.svg`.

use std::borrow::Cow;

use gpui_kit::component::IconNamed;
use gpui_kit::{AssetSource, Result, SharedString};

pub struct Icons;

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
        iconly!("archive-restore", "Light/Arrow Actions/Unarchive.svg"),
        iconly!("archive", "Light/Arrow Actions/Archive.svg"),
        iconly!("arrow-down", "Light/Arrow/Arrow Down MD.svg"),
        iconly!("arrow-left", "Light/Arrow/Arrow left MD.svg"),
        iconly!("arrow-right", "Light/Arrow/Arrow right MD.svg"),
        iconly!("arrow-up", "Light/Arrow/Arrow Up MD.svg"),
        iconly!("asterisk", "Light/Math/Star 1.svg"),
        iconly!("ban", "Light/Symbols/Forbidden sign.svg"),
        iconly!("battery-charging", "Light/Mobile/Charge battery.svg"),
        iconly!("battery-full", "Light/Mobile/Full battery.svg"),
        iconly!("battery-low", "Light/Mobile/Low battery.svg"),
        iconly!("battery-medium", "Light/Mobile/Medium battery.svg"),
        iconly!("battery-warning", "Light/Mobile/Battery warning.svg"),
        iconly!("battery", "Light/Devices/Battery.svg"),
        iconly!("bell", "Light/Essential/Notification.svg"),
        iconly!("book-open", "Light/School & Learning/Book.svg"),
        iconly!("bookmark", "Light/Essential/Bookmark.svg"),
        iconly!("bot", "Light/Development/Bot.svg"),
        iconly!("building-2", "Light/Building/Building.svg"),
        iconly!("calendar", "Light/Essential/Calendar.svg"),
        iconly!("camera", "Light/Essential/Camera.svg"),
        iconly!("case-sensitive", "Light/Editor/Title case.svg"),
        iconly!("chart-pie", "Light/Chart & Analytics/pie chart.svg"),
        iconly!("check", "Light/Alert/Checkmark.svg"),
        iconly!("chevron-down", "Light/Arrow/Chevron Down.svg"),
        iconly!("chevron-left", "Light/Arrow/Chevron Left.svg"),
        iconly!("chevron-right", "Light/Arrow/Chevron Right.svg"),
        iconly!("chevron-up", "Light/Arrow/Chevron Up.svg"),
        iconly!("chevrons-up-down", "Light/Arrow/chevron expand verical.svg"),
        iconly!("circle-alert", "Light/Essential/Danger.svg"),
        iconly!("circle-check", "Light/Alert/Check circle.svg"),
        iconly!("circle-user", "Light/User/user circle.svg"),
        iconly!("circle-x", "Light/Alert/remove circle.svg"),
        iconly!("clipboard-paste", "Light/Documentation/Clipboard.svg"),
        iconly!("clock", "Light/Essential/Time Circle.svg"),
        iconly!("close", "Light/Alert/Close remove.svg"),
        iconly!("copy", "Light/Documentation/Copy 1.svg"),
        iconly!("cpu", "Light/Computer & TV/cpu processor.svg"),
        iconly!("dash", "Light/Math/Minus 4.svg"),
        iconly!("delete", "Light/Essential/Delete.svg"),
        iconly!("ellipsis-vertical", "Light/Essential/More Circle.svg", TURNED_RIGHT),
        iconly!("ellipsis", "Light/Essential/More Circle.svg"),
        iconly!("external-link", "Light/Arrow Actions/External link.svg"),
        iconly!("eye-off", "Light/Essential/Hide.svg"),
        iconly!("eye", "Light/Security/Eye.svg"),
        iconly!("file-text", "Light/Essential/Document.svg"),
        iconly!("file", "Light/Essential/Paper.svg"),
        iconly!("folder-closed", "Light/Essential/Folder.svg"),
        iconly!("folder-open", "Light/Files/Folder File Open.svg"),
        iconly!("folder-plus", "Light/Files/Folder File Add Plus.svg"),
        iconly!("folder", "Light/Essential/Folder.svg"),
        iconly!("frame", "Light/Cryptocurrency/Frame.svg"),
        iconly!("funnel", "Light/Essential/Filter.svg"),
        iconly!("gallery-vertical-end", "Light/Grids & Layout/Gallery view.svg"),
        iconly!("git-branch", "Light/Development/Git branch.svg"),
        iconly!("git-commit-horizontal", "Light/Development/Commit git.svg"),
        iconly!("git-merge", "Light/Development/Git merge.svg"),
        iconly!("git-pull-request", "Light/Development/Git Pull request.svg"),
        iconly!("github", "Light/Brands/Github.svg"),
        iconly!("globe", "Light/Location/Globe.svg"),
        iconly!("hard-drive", "Light/Server/Server.svg"),
        iconly!("heart-off", "Light/Health/Heart close.svg"),
        iconly!("heart", "Light/Essential/Heart.svg"),
        iconly!("inbox", "Light/Message/Inbox.svg"),
        iconly!("info", "Light/Alert/info circle.svg"),
        iconly!("inspector", "Light/Search/Search scan 1.svg"),
        iconly!("layers", "Light/Design/Layers.svg"),
        iconly!("layout-dashboard", "Light/Essential/Category.svg"),
        iconly!("loader-circle", "Light/Loading/Loading circle-1.svg"),
        iconly!("loader", "Light/Development/Loading.svg"),
        iconly!("map", "Light/Location/Map.svg"),
        iconly!("maximize", "Light/Arrow/arrows diagonal maximize.svg"),
        iconly!("memory-stick", "Light/Computer & TV/cpu processor 2.svg"),
        iconly!("menu", "Light/Editor/Hamburger menu.svg"),
        iconly!("message-circle", "Light/Essential/Chat.svg"),
        iconly!("mic", "Light/Audio/Microphone.svg"),
        iconly!("minimize", "Light/Arrow/Shrink.svg"),
        iconly!("minus", "Light/Math/Minus 4.svg"),
        iconly!("mode-accept-edits", "Light/AI/Magic wand.svg"),
        iconly!("mode-auto", "Light/Essential/Shield Done.svg"),
        iconly!("mode-full-access", "Light/Security/Lock open.svg"),
        iconly!("mode-plan", "Light/Documentation/Clipboard tasks.svg"),
        iconly!("mode-supervised", "Light/Hand Gesture/Palm.svg"),
        iconly!("moon", "Light/Weather/Moon.svg"),
        iconly!("network", "Light/Web/Network.svg"),
        iconly!("palette", "Light/Design/Color palette.svg"),
        iconly!("panel-bottom-open", "Light/Arrow Actions/Menu open right.svg", TURNED_LEFT),
        iconly!("panel-bottom", "Light/Arrow Actions/Menu close left 56002.svg", TURNED_LEFT),
        iconly!("panel-left-close", "Light/Arrow Actions/Menu close left 56000.svg"),
        iconly!("panel-left-open", "Light/Arrow Actions/Menu open right.svg"),
        iconly!("panel-left", "Light/Arrow Actions/Menu close left 56002.svg"),
        iconly!("panel-right-close", "Light/Arrow Actions/Menu close left 56000.svg", MIRRORED),
        iconly!("panel-right-open", "Light/Arrow Actions/Menu open right.svg", MIRRORED),
        iconly!("panel-right", "Light/Arrow Actions/Menu close left 56002.svg", MIRRORED),
        iconly!("paperclip", "Light/Documentation/Attach.svg"),
        iconly!("pencil", "Light/Essential/Edit.svg"),
        iconly!("pause", "Light/Audio/Pause.svg"),
        iconly!("pin", "Light/Location/Pin.svg"),
        iconly!("play", "Light/Essential/Play.svg"),
        iconly!("plus", "Light/Math/Plus 4.svg"),
        iconly!("redo-2", "Light/Arrow/redo.svg"),
        iconly!("redo", "Light/Arrow/redo.svg"),
        iconly!("refresh-cw", "Light/Arrow/Refresh.svg"),
        iconly!("replace", "Light/Essential/Swap.svg"),
        iconly!("resize-corner", "Light/Photo/Resize.svg"),
        iconly!("rotate-cw", "Light/Arrow/Right Rotation.svg"),
        iconly!("scan", "Light/Essential/Scan.svg"),
        iconly!("search", "Light/Essential/Search.svg"),
        iconly!("send", "Light/Essential/Send.svg"),
        iconly!("settings-2", "Light/Essential/Filter.svg"),
        iconly!("settings", "Light/Essential/Setting.svg"),
        iconly!("sort-ascending", "Light/Editor/Sort up.svg"),
        iconly!("sort-descending", "Light/Editor/Sort down.svg"),
        iconly!("square-terminal", "Light/Development/Terminal.svg"),
        iconly!("square", "Light/Shape/Square.svg"),
        iconly!("star-fill", "Bold/Essential/Star.svg"),
        iconly!("star-off", "Light/Essential/Star.svg"),
        iconly!("star", "Light/Essential/Star.svg"),
        iconly!("sun", "Light/Weather/Sun.svg"),
        iconly!("thumbs-down", "Light/Hand Gesture/thumb dislike.svg"),
        iconly!("thumbs-up", "Light/Hand Gesture/thumb like.svg"),
        iconly!("triangle-alert", "Light/Essential/Danger 2.svg"),
        iconly!("undo-2", "Light/Arrow/undo.svg"),
        iconly!("undo", "Light/Arrow/undo.svg"),
        iconly!("user", "Light/User/user.svg"),
        iconly!("users", "Light/User/users.svg"),
        iconly!("volume-2", "Light/Essential/Volume Up.svg"),
        iconly!("wand-sparkles", "Light/AI/Magic wand.svg"),
        iconly!("window-close", "Light/Alert/Close remove.svg"),
        iconly!("window-maximize", "Light/Shape/Square.svg"),
        iconly!("window-minimize", "Light/Math/Minus 4.svg"),
        iconly!("window-restore", "Light/Documentation/Copy 2.svg"),
        iconly!("zap", "Light/Photo/Flash.svg"),
        iconly!("zoom-in", "Light/Search/zoom in.svg"),
        iconly!("zoom-out", "Light/Search/zoom out.svg"),
    ];
}

impl AssetSource for Icons {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if let Some((_, svg)) = BRANDS.iter().find(|(brand, _)| *brand == path) {
            return Ok(Some(Cow::Borrowed(*svg)));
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

/// Icons the kit's `IconName` lacks, under their Lucide names so a build without Iconly draws Lucide's.
#[derive(Clone, Copy, Debug)]
pub enum AppIcon {
    Archive,
    ArchiveRestore,
    Bookmark,
    Camera,
    ClipboardPaste,
    Clock,
    FolderPlus,
    Funnel,
    GitBranch,
    GitCommit,
    GitMerge,
    GitPullRequest,
    Layers,
    MessageCircle,
    Paperclip,
    Pencil,
    Pin,
    Scan,
    Send,
    Users,
    Volume,
    WandSparkles,
    Zap,
    ZoomIn,
    ZoomOut,
}

impl AppIcon {
    #[cfg(test)]
    const ALL: [AppIcon; 25] = [
        AppIcon::Archive,
        AppIcon::ArchiveRestore,
        AppIcon::Bookmark,
        AppIcon::Camera,
        AppIcon::ClipboardPaste,
        AppIcon::Clock,
        AppIcon::FolderPlus,
        AppIcon::Funnel,
        AppIcon::GitBranch,
        AppIcon::GitCommit,
        AppIcon::GitMerge,
        AppIcon::GitPullRequest,
        AppIcon::Layers,
        AppIcon::MessageCircle,
        AppIcon::Paperclip,
        AppIcon::Pencil,
        AppIcon::Pin,
        AppIcon::Scan,
        AppIcon::Send,
        AppIcon::Users,
        AppIcon::Volume,
        AppIcon::WandSparkles,
        AppIcon::Zap,
        AppIcon::ZoomIn,
        AppIcon::ZoomOut,
    ];
}

impl IconNamed for AppIcon {
    fn path(self) -> SharedString {
        let name = match self {
            AppIcon::Archive => "icons/archive.svg",
            AppIcon::ArchiveRestore => "icons/archive-restore.svg",
            AppIcon::Bookmark => "icons/bookmark.svg",
            AppIcon::Camera => "icons/camera.svg",
            AppIcon::ClipboardPaste => "icons/clipboard-paste.svg",
            AppIcon::Clock => "icons/clock.svg",
            AppIcon::FolderPlus => "icons/folder-plus.svg",
            AppIcon::Funnel => "icons/funnel.svg",
            AppIcon::GitBranch => "icons/git-branch.svg",
            AppIcon::GitCommit => "icons/git-commit-horizontal.svg",
            AppIcon::GitMerge => "icons/git-merge.svg",
            AppIcon::GitPullRequest => "icons/git-pull-request.svg",
            AppIcon::Layers => "icons/layers.svg",
            AppIcon::MessageCircle => "icons/message-circle.svg",
            AppIcon::Paperclip => "icons/paperclip.svg",
            AppIcon::Pencil => "icons/pencil.svg",
            AppIcon::Pin => "icons/pin.svg",
            AppIcon::Scan => "icons/scan.svg",
            AppIcon::Send => "icons/send.svg",
            AppIcon::Users => "icons/users.svg",
            AppIcon::Volume => "icons/volume-2.svg",
            AppIcon::WandSparkles => "icons/wand-sparkles.svg",
            AppIcon::Zap => "icons/zap.svg",
            AppIcon::ZoomIn => "icons/zoom-in.svg",
            AppIcon::ZoomOut => "icons/zoom-out.svg",
        };
        name.into()
    }
}

#[cfg(iconly)]
fn lucide(path: &str) -> Result<Option<Cow<'static, [u8]>>> {
    gpui_kit::assets::Assets.load(path)
}

// The composer's mode icons are not kit icons, so a build without Iconly draws these Lucide icons for them.
#[cfg(not(iconly))]
fn lucide(path: &str) -> Result<Option<Cow<'static, [u8]>>> {
    let twin = match path {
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
    fn draws_every_app_icon() {
        for icon in super::AppIcon::ALL {
            let path = gpui_kit::component::IconNamed::path(icon);
            assert!(super::Icons.load(&path).unwrap().is_some(), "{path} draws nothing");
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
