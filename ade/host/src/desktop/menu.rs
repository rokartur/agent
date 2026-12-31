//! The application menu, after T3 Code's `apps/desktop/src/window/DesktopApplicationMenu.ts` at 3f4e5a2: the same
//! menus, items, order and accelerators, with "T3 Code" read as the app's own name.
//!
//! Its hidden duplicates (the extra zoom accelerators, "Close Developer Tools") are the window's own keys. The developer
//! tools are the system web view's inspector, in builds that have it.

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
