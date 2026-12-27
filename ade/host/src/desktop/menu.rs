//! The application menu, after T3 Code's `apps/desktop/src/window/DesktopApplicationMenu.ts` at 3f4e5a2: the same
//! menus, items, order and accelerators, with "T3 Code" read as the app's own name.
//!
//! Its hidden duplicates (the extra zoom accelerators, "Close Developer Tools") are the window's own keys. The developer
//! tools are gpui's inspector, in builds that have it.

use serde::{Deserialize, Serialize};
/// What a menu item of ours does. The window asks for the same things by name (`desktop_menu_action`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "kebab-case")]
pub enum Action {
    Settings,
    CheckForUpdates,
    CloseWindow,
    Quit,
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    Delete,
    SelectAll,
    PasteAsText,
    /// Asks the window to save what it holds, then reloads; reloads anyway when the window does not answer.
    Reload,
    ForceReload,
    /// The window takes the reload from here: it saves what it holds first, and stays when that fails.
    ReloadHeld,
    /// The window saved what it holds: reload at once.
    ReloadNow,
    ForceReloadNow,
    ToggleDevTools,
    CustomFrontend,
    RestoreFrontend,
    ZoomReset,
    ZoomIn,
    ZoomOut,
    ToggleFullScreen,
    Minimize,
}

impl Action {
    pub const ALL: [Action; 25] = [
        Action::Settings,
        Action::CheckForUpdates,
        Action::CloseWindow,
        Action::Quit,
        Action::Undo,
        Action::Redo,
        Action::Cut,
        Action::Copy,
        Action::Paste,
        Action::Delete,
        Action::SelectAll,
        Action::PasteAsText,
        Action::Reload,
        Action::ForceReload,
        Action::ReloadHeld,
        Action::ReloadNow,
        Action::ForceReloadNow,
        Action::ToggleDevTools,
        Action::CustomFrontend,
        Action::RestoreFrontend,
        Action::ZoomReset,
        Action::ZoomIn,
        Action::ZoomOut,
        Action::ToggleFullScreen,
        Action::Minimize,
    ];

    /// The name the window uses, which is also how serde writes the action.
    pub fn name(self) -> &'static str {
        match self {
            Action::Settings => "settings",
            Action::CheckForUpdates => "check-for-updates",
            Action::CloseWindow => "close-window",
            Action::Quit => "quit",
            Action::Undo => "undo",
            Action::Redo => "redo",
            Action::Cut => "cut",
            Action::Copy => "copy",
            Action::Paste => "paste",
            Action::Delete => "delete",
            Action::SelectAll => "select-all",
            Action::PasteAsText => "paste-as-text",
            Action::Reload => "reload",
            Action::ForceReload => "force-reload",
            Action::ReloadHeld => "reload-held",
            Action::ReloadNow => "reload-now",
            Action::ForceReloadNow => "force-reload-now",
            Action::ToggleDevTools => "toggle-dev-tools",
            Action::CustomFrontend => "custom-frontend",
            Action::RestoreFrontend => "restore-frontend",
            Action::ZoomReset => "zoom-reset",
            Action::ZoomIn => "zoom-in",
            Action::ZoomOut => "zoom-out",
            Action::ToggleFullScreen => "toggle-full-screen",
            Action::Minimize => "minimize",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "lowercase")]
pub enum Platform {
    Macos,
    Windows,
    Linux,
}

impl Platform {
    pub fn current() -> Platform {
        if cfg!(target_os = "macos") {
            Platform::Macos
        } else if cfg!(windows) {
            Platform::Windows
        } else {
            Platform::Linux
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Platform::Macos => "macos",
            Platform::Windows => "windows",
            Platform::Linux => "linux",
        }
    }

    /// The platform a name stands for; the test harness shows the window another one than the app runs on.
    pub fn named(name: &str) -> Option<Platform> {
        [Platform::Macos, Platform::Windows, Platform::Linux].into_iter().find(|platform| platform.name() == name)
    }
}

/// An item the OS implements: it acts on whatever has the keyboard, and the OS enables it when it applies.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Native {
    About,
    Services,
    Hide,
    HideOthers,
    ShowAll,
    Quit,
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    Delete,
    SelectAll,
    StartSpeaking,
    StopSpeaking,
    Minimize,
    Zoom,
    BringAllToFront,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    Separator,
    /// A row that only says something.
    Label(String),
    Native {
        role: Native,
        text: String,
    },
    Action {
        action: Action,
        text: String,
        accelerator: Option<&'static str>,
    },
    Submenu {
        text: String,
        items: Vec<Item>,
    },
}

/// One menu of the menu bar.
#[derive(Clone, Debug, PartialEq)]
pub struct Top {
    pub text: String,
    pub items: Vec<Item>,
}

/// What the menu depends on besides the platform.
pub struct Shown<'a> {
    pub app: &'a str,
    /// The saved custom frontend's folder or address, and whether the window uses it now.
    pub frontend: Option<(&'a str, bool)>,
    /// Whether this build can open developer tools.
    pub devtools: bool,
}

fn action(action: Action, text: &str, accelerator: Option<&'static str>) -> Item {
    Item::Action { action, text: text.into(), accelerator }
}

fn native(role: Native, text: impl Into<String>) -> Item {
    Item::Native { role, text: text.into() }
}

const UNAVAILABLE: &str = "Saved frontend unavailable";

/// The menu bar for `platform`.
pub fn template(platform: Platform, shown: &Shown) -> Vec<Top> {
    let mac = platform == Platform::Macos;
    let mut menus = Vec::new();
    if mac {
        menus.push(Top {
            text: shown.app.to_string(),
            items: vec![
                native(Native::About, format!("About {}", shown.app)),
                action(Action::CheckForUpdates, "Check for Updates...", None),
                Item::Separator,
                action(Action::Settings, "Settings...", Some("CmdOrCtrl+,")),
                Item::Separator,
                native(Native::Services, "Services"),
                Item::Separator,
                native(Native::Hide, format!("Hide {}", shown.app)),
                native(Native::HideOthers, "Hide Others"),
                native(Native::ShowAll, "Show All"),
                Item::Separator,
                native(Native::Quit, format!("Quit {}", shown.app)),
            ],
        });
    }

    let mut file = Vec::new();
    if !mac {
        file.extend([action(Action::Settings, "Settings...", Some("CmdOrCtrl+,")), Item::Separator]);
    }
    // Cmd/Ctrl+W closes a tab of the window; it must never close the window itself.
    file.push(match platform {
        Platform::Macos => action(Action::CloseWindow, "Close Window", None),
        Platform::Windows => action(Action::Quit, "Exit", None),
        Platform::Linux => action(Action::Quit, "Quit", None),
    });
    menus.push(Top { text: "File".into(), items: file });

    // On macOS the OS's own editing items act on what has the focus, a web view included. Elsewhere there are none, so
    // the same commands are the app's own; their keys are the ones the fields and the pages know, shown here.
    let mut edit = if mac {
        vec![native(Native::Undo, "Undo"), native(Native::Redo, "Redo"), Item::Separator, native(Native::Cut, "Cut"), native(Native::Copy, "Copy"), native(Native::Paste, "Paste")]
    } else {
        let redo = if platform == Platform::Windows { "Ctrl+Y" } else { "Ctrl+Shift+Z" };
        vec![
            action(Action::Undo, "Undo", Some("Ctrl+Z")),
            action(Action::Redo, "Redo", Some(redo)),
            Item::Separator,
            action(Action::Cut, "Cut", Some("Ctrl+X")),
            action(Action::Copy, "Copy", Some("Ctrl+C")),
            action(Action::Paste, "Paste", Some("Ctrl+V")),
        ]
    };
    edit.push(action(Action::PasteAsText, "Paste as Text", Some("CmdOrCtrl+Shift+V")));
    if mac {
        let speech = vec![native(Native::StartSpeaking, "Start Speaking"), native(Native::StopSpeaking, "Stop Speaking")];
        edit.extend([native(Native::Delete, "Delete"), Item::Separator, native(Native::SelectAll, "Select All"), Item::Separator, Item::Submenu { text: "Speech".into(), items: speech }]);
    } else {
        edit.extend([action(Action::Delete, "Delete", None), Item::Separator, action(Action::SelectAll, "Select All", Some("Ctrl+A"))]);
    }
    menus.push(Top { text: "Edit".into(), items: edit });

    let mut view = vec![action(Action::Reload, "Reload", Some("CmdOrCtrl+R")), action(Action::ForceReload, "Force Reload", Some("Shift+CmdOrCtrl+R"))];
    if shown.devtools {
        view.push(action(Action::ToggleDevTools, "Toggle Developer Tools", Some(if mac { "Alt+Command+I" } else { "Ctrl+Shift+I" })));
    }
    view.push(action(Action::CustomFrontend, "Use Custom Frontend…", None));
    if let Some((source, active)) = shown.frontend {
        view.push(Item::Label(source.into()));
        if !active {
            view.push(Item::Label(UNAVAILABLE.into()));
        }
        view.push(action(Action::RestoreFrontend, "Restore Bundled Frontend", None));
    }
    view.extend([
        Item::Separator,
        action(Action::ZoomReset, "Actual Size", Some("CmdOrCtrl+0")),
        action(Action::ZoomIn, "Zoom In", Some("CmdOrCtrl+=")),
        action(Action::ZoomOut, "Zoom Out", Some("CmdOrCtrl+-")),
        Item::Separator,
        action(Action::ToggleFullScreen, "Toggle Full Screen", Some(if mac { "Ctrl+Command+F" } else { "F11" })),
    ]);
    menus.push(Top { text: "View".into(), items: view });

    let window = if mac {
        vec![native(Native::Minimize, "Minimize"), native(Native::Zoom, "Zoom"), Item::Separator, native(Native::BringAllToFront, "Bring All to Front")]
    } else {
        // A plain item: the OS's own would bring Ctrl+M with it.
        vec![action(Action::Minimize, "Minimize", None)]
    };
    menus.push(Top { text: "Window".into(), items: window });
    menus.push(Top { text: "Help".into(), items: vec![action(Action::CheckForUpdates, "Check for Updates...", None)] });
    menus
}

/// The template as lines, one per row: `View › Zoom In`.
pub fn texts(menus: &[Top]) -> Vec<String> {
    lines(menus, false)
}

/// The same with the keys, `View › Zoom In [CmdOrCtrl+=]`.
#[cfg(test)]
fn outline(menus: &[Top]) -> Vec<String> {
    lines(menus, true)
}

fn lines(menus: &[Top], keys: bool) -> Vec<String> {
    fn rows(path: &str, items: &[Item], keys: bool, lines: &mut Vec<String>) {
        for item in items {
            match item {
                Item::Separator => lines.push(format!("{path} › ---")),
                Item::Label(text) => lines.push(format!("{path} › {text} (disabled)")),
                Item::Native { text, .. } => lines.push(format!("{path} › {text}")),
                Item::Action { text, accelerator: Some(accelerator), .. } if keys => lines.push(format!("{path} › {text} [{accelerator}]")),
                Item::Action { text, .. } => lines.push(format!("{path} › {text}")),
                Item::Submenu { text, items } => {
                    lines.push(format!("{path} › {text}"));
                    rows(&format!("{path} › {text}"), items, keys, lines);
                }
            }
        }
    }
    let mut lines = Vec::new();
    for menu in menus {
        lines.push(menu.text.clone());
        rows(&menu.text, &menu.items, keys, &mut lines);
    }
    lines
}

// menu-locales.json adapts apps/desktop/src/i18n/translations from T3 Code at
// 3f4e5a218213c8885d9fe10f2c4478829385e5fc. Copyright (c) 2026 T3 Tools Inc.
// MIT license in web/public/licenses/t3-code-MIT.txt.
static CATALOGS: std::sync::LazyLock<serde_json::Value> = std::sync::LazyLock::new(|| serde_json::from_str(include_str!("menu-locales.json")).expect("valid menu catalogs"));

pub fn has_locale(locale: &str) -> bool {
    CATALOGS[locale].is_object()
}

/// `text` in `locale`, or as it is when the catalogs have no such text.
#[cfg(any(windows, test))]
pub fn translated(locale: &str, text: &str) -> String {
    Labels { locale, app: "" }.get(text).into()
}

struct Labels<'a> {
    locale: &'a str,
    app: &'a str,
}

impl Labels<'_> {
    fn get<'a>(&self, text: &'a str) -> &'a str {
        CATALOGS[self.locale][text].as_str().unwrap_or(text)
    }

    fn native(&self, role: Native, text: &str) -> String {
        let pattern = match role {
            Native::About => "About {app}",
            Native::Hide => "Hide {app}",
            Native::Quit => "Quit {app}",
            _ => text,
        };
        self.get(pattern).replace("{app}", self.app)
    }
}

/// `item` with its text in the labels' language.
fn labelled_item(item: Item, labels: &Labels) -> Item {
    match item {
        Item::Native { role, text } => Item::Native { role, text: labels.native(role, &text) },
        Item::Action { action, text, accelerator } => Item::Action { action, text: labels.get(&text).into(), accelerator },
        Item::Submenu { text, items } => Item::Submenu { text: labels.get(&text).into(), items: items.into_iter().map(|item| labelled_item(item, labels)).collect() },
        Item::Label(text) if text == UNAVAILABLE => Item::Label(labels.get(&text).into()),
        item => item,
    }
}

/// `menus` with every text in `locale`, as the window builds them.
pub fn labelled(menus: Vec<Top>, locale: &str, name: &str) -> Vec<Top> {
    let labels = &Labels { locale, app: name };
    menus.into_iter().map(|top| Top { text: labels.get(&top.text).into(), items: top.items.into_iter().map(|item| labelled_item(item, labels)).collect() }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(devtools: bool) -> Shown<'static> {
        Shown { app: "Agent", frontend: None, devtools }
    }

    #[test]
    fn menu_languages_keep_dynamic_names_and_fall_back_to_english() {
        for locale in ["de", "es", "fr", "ja", "ko", "pl", "pt-BR", "ru", "sv", "zh"] {
            assert!(has_locale(locale));
            let labels = Labels { locale, app: "Agent" };
            for role in [Native::About, Native::Hide, Native::Quit] {
                assert!(labels.native(role, "").contains("Agent"));
            }
            assert_ne!(labels.get("Settings..."), "Settings...");
            assert_ne!(translated(locale, "Open session"), "Open session", "the button of a Windows toast");
            assert_eq!(labels.get("Unknown future item"), "Unknown future item");
        }
        let labels = Labels { locale: "en", app: "Agent" };
        assert_eq!(labels.native(Native::Quit, "Quit Agent"), "Quit Agent");
        assert_eq!(labels.get("Close Window"), "Close Window");
        assert_eq!(translated("en", "Open session"), "Open session");
    }

    /// T3 Code's template for a packaged build, with its hidden items left out: `DesktopApplicationMenu.ts`.
    #[test]
    fn the_macos_menu_is_t3_codes() {
        let expected = [
            "Agent",
            "Agent › About Agent",
            "Agent › Check for Updates...",
            "Agent › ---",
            "Agent › Settings... [CmdOrCtrl+,]",
            "Agent › ---",
            "Agent › Services",
            "Agent › ---",
            "Agent › Hide Agent",
            "Agent › Hide Others",
            "Agent › Show All",
            "Agent › ---",
            "Agent › Quit Agent",
            "File",
            "File › Close Window",
            "Edit",
            "Edit › Undo",
            "Edit › Redo",
            "Edit › ---",
            "Edit › Cut",
            "Edit › Copy",
            "Edit › Paste",
            "Edit › Paste as Text [CmdOrCtrl+Shift+V]",
            "Edit › Delete",
            "Edit › ---",
            "Edit › Select All",
            "Edit › ---",
            "Edit › Speech",
            "Edit › Speech › Start Speaking",
            "Edit › Speech › Stop Speaking",
            "View",
            "View › Reload [CmdOrCtrl+R]",
            "View › Force Reload [Shift+CmdOrCtrl+R]",
            "View › Use Custom Frontend…",
            "View › ---",
            "View › Actual Size [CmdOrCtrl+0]",
            "View › Zoom In [CmdOrCtrl+=]",
            "View › Zoom Out [CmdOrCtrl+-]",
            "View › ---",
            "View › Toggle Full Screen [Ctrl+Command+F]",
            "Window",
            "Window › Minimize",
            "Window › Zoom",
            "Window › ---",
            "Window › Bring All to Front",
            "Help",
            "Help › Check for Updates...",
        ];
        assert_eq!(outline(&template(Platform::Macos, &shown(false))), expected);
    }

    #[test]
    fn windows_and_linux_have_no_app_menu_and_their_own_file_and_window_items() {
        let windows = outline(&template(Platform::Windows, &shown(false)));
        let expected = [
            "File",
            "File › Settings... [CmdOrCtrl+,]",
            "File › ---",
            "File › Exit",
            "Edit",
            "Edit › Undo [Ctrl+Z]",
            "Edit › Redo [Ctrl+Y]",
            "Edit › ---",
            "Edit › Cut [Ctrl+X]",
            "Edit › Copy [Ctrl+C]",
            "Edit › Paste [Ctrl+V]",
            "Edit › Paste as Text [CmdOrCtrl+Shift+V]",
            "Edit › Delete",
            "Edit › ---",
            "Edit › Select All [Ctrl+A]",
            "View",
            "View › Reload [CmdOrCtrl+R]",
            "View › Force Reload [Shift+CmdOrCtrl+R]",
            "View › Use Custom Frontend…",
            "View › ---",
            "View › Actual Size [CmdOrCtrl+0]",
            "View › Zoom In [CmdOrCtrl+=]",
            "View › Zoom Out [CmdOrCtrl+-]",
            "View › ---",
            "View › Toggle Full Screen [F11]",
            "Window",
            "Window › Minimize",
            "Help",
            "Help › Check for Updates...",
        ];
        assert_eq!(windows, expected);
        let linux = outline(&template(Platform::Linux, &shown(false)));
        let differing: Vec<_> = windows.iter().zip(&linux).filter(|(windows, linux)| windows != linux).collect();
        assert_eq!(differing, [(&"File › Exit".to_string(), &"File › Quit".to_string()), (&"Edit › Redo [Ctrl+Y]".to_string(), &"Edit › Redo [Ctrl+Shift+Z]".to_string())]);
        // Off macOS the window items are the app's own: the OS's would bring Ctrl+M, and none reaches a web view.
        for platform in [Platform::Windows, Platform::Linux] {
            let natives = template(platform, &shown(false)).iter().flat_map(|menu| &menu.items).filter(|item| matches!(item, Item::Native { .. })).count();
            assert_eq!(natives, 0, "{platform:?}");
        }
    }

    #[test]
    fn developer_tools_exist_only_where_the_build_has_them() {
        let (with, without) = (outline(&template(Platform::Macos, &shown(true))), outline(&template(Platform::Macos, &shown(false))));
        let added: Vec<_> = with.iter().filter(|line| !without.contains(line)).collect();
        assert_eq!(added, ["View › Toggle Developer Tools [Alt+Command+I]"]);
        assert!(outline(&template(Platform::Linux, &shown(true))).contains(&"View › Toggle Developer Tools [Ctrl+Shift+I]".to_string()));
        // No menu item closes a window by the key that closes a tab.
        for platform in [Platform::Macos, Platform::Windows, Platform::Linux] {
            assert!(!outline(&template(platform, &shown(true))).iter().any(|line| line.ends_with("+W]")), "{platform:?}");
        }
    }

    #[test]
    fn the_view_menu_shows_the_saved_frontend() {
        let view = |frontend| {
            let lines = outline(&template(Platform::Macos, &Shown { app: "Agent", frontend, devtools: false }));
            let from = lines.iter().position(|line| line == "View › Use Custom Frontend…").unwrap();
            lines[from..from + 5].to_vec()
        };
        assert_eq!(view(None)[1], "View › ---");
        assert_eq!(
            view(Some(("http://127.0.0.1:5173", true)))[..4],
            ["View › Use Custom Frontend…", "View › http://127.0.0.1:5173 (disabled)", "View › Restore Bundled Frontend", "View › ---"]
        );
        assert_eq!(
            view(Some(("/work/R&D/dist", false))),
            ["View › Use Custom Frontend…", "View › /work/R&D/dist (disabled)", "View › Saved frontend unavailable (disabled)", "View › Restore Bundled Frontend", "View › ---"]
        );
    }

    #[test]
    fn every_action_has_one_name() {
        for action in Action::ALL {
            assert_eq!(serde_json::to_value(action).unwrap(), action.name(), "the page and the menu use one name");
            assert_eq!(serde_json::from_value::<Action>(action.name().into()).unwrap(), action);
        }
        let names: std::collections::HashSet<_> = Action::ALL.iter().map(|action| action.name()).collect();
        assert_eq!(names.len(), Action::ALL.len());
        assert_eq!(
            [Platform::named("macos"), Platform::named("windows"), Platform::named("linux"), Platform::named("plan9")],
            [Some(Platform::Macos), Some(Platform::Windows), Some(Platform::Linux), None]
        );
    }

    /// The window turns each into a key of its own. The grammar: modifiers joined by `+`, then one key.
    #[test]
    fn every_accelerator_is_one_the_window_reads() {
        const MODIFIERS: [&str; 6] = ["CMDORCTRL", "CTRL", "COMMAND", "ALT", "SHIFT", "OPTION"];
        const KEYS: [&str; 16] = [",", "=", "-", "0", "A", "C", "F", "I", "R", "V", "W", "X", "Y", "Z", "F11", "+"];
        let mut seen = 0;
        for platform in [Platform::Macos, Platform::Windows, Platform::Linux] {
            for line in outline(&template(platform, &Shown { app: "Agent", frontend: Some(("x", false)), devtools: true })) {
                let Some(accelerator) = line.strip_suffix(']').and_then(|line| line.rsplit_once(" [")).map(|(_, accelerator)| accelerator) else { continue };
                let (modifiers, key) = accelerator.rsplit_once('+').unwrap_or(("", accelerator));
                assert!(KEYS.contains(&key.to_uppercase().as_str()), "{line}");
                assert!(modifiers.split('+').all(|modifier| modifier.is_empty() || MODIFIERS.contains(&modifier.to_uppercase().as_str())), "{line}");
                seen += 1;
            }
        }
        assert!(seen > 30);
    }
}
