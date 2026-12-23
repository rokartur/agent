//! The application menu, after T3 Code's `apps/desktop/src/window/DesktopApplicationMenu.ts` at 3f4e5a2: the same
//! menus, items, order and accelerators, with "T3 Code" read as the app's own name.
//!
//! Two things differ, both because of `muda`: it has no hidden items, so T3 Code's hidden duplicates (the extra zoom
//! accelerators, "Close Developer Tools") cannot be copied as such. The zoom keys are the page's (`keys.ts`), and
//! "Close Developer Tools" is a visible item of builds that have developer tools.

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, DynRuntime};

/// The menu types of the app's runtime, which `tauri::Builder::default` erases.
pub type Menu = tauri::menu::Menu<DynRuntime>;
type MenuItem = tauri::menu::MenuItem<DynRuntime>;
type MenuItemKind = tauri::menu::MenuItemKind<DynRuntime>;
type PredefinedMenuItem = tauri::menu::PredefinedMenuItem<DynRuntime>;
type Submenu = tauri::menu::Submenu<DynRuntime>;

/// Menu ids of this module's items start with this, so another module's menu events are left alone.
const ID_PREFIX: &str = "desktop:";

/// What a menu item of ours does. The page asks for the same things by name (`desktop_menu_action`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "kebab-case")]
pub enum Action {
    Settings,
    CheckForUpdates,
    CloseDevTools,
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
    /// Asks the page to save what it holds, then reloads; reloads anyway when the page does not answer.
    Reload,
    ForceReload,
    /// The page takes the reload from here: it saves what it holds first, and stays when that fails.
    ReloadHeld,
    /// The page saved what it holds: reload at once.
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
    pub const ALL: [Action; 26] = [
        Action::Settings,
        Action::CheckForUpdates,
        Action::CloseDevTools,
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

    /// The name the page uses, which is also how serde writes the action.
    pub fn name(self) -> &'static str {
        match self {
            Action::Settings => "settings",
            Action::CheckForUpdates => "check-for-updates",
            Action::CloseDevTools => "close-dev-tools",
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

    fn menu_id(self) -> String {
        format!("{ID_PREFIX}{}", self.name())
    }

    /// The action behind a clicked menu item, if the item is one of this menu's.
    pub fn from_menu_id(id: &str) -> Option<Action> {
        let name = id.strip_prefix(ID_PREFIX)?;
        Action::ALL.into_iter().find(|action| action.name() == name)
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

    /// The platform a name stands for; the test harness shows the page another one than the app runs on.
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
    Native {
        role: Native,
        text: String,
    },
    Action {
        action: Action,
        text: &'static str,
        accelerator: Option<&'static str>,
    },
    /// A row that only says something.
    Label(String),
    Submenu {
        text: &'static str,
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
    /// A development run loads the frontend of its own dev server, so "bundled" would be the wrong word.
    pub development: bool,
}

fn action(action: Action, text: &'static str, accelerator: Option<&'static str>) -> Item {
    Item::Action { action, text, accelerator }
}

fn native(role: Native, text: impl Into<String>) -> Item {
    Item::Native { role, text: text.into() }
}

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
    if shown.devtools {
        file.push(action(Action::CloseDevTools, "Close Developer Tools", Some("CmdOrCtrl+W")));
    }
    // Cmd/Ctrl+W belongs to the page's tab close; it must never close the window.
    file.push(match platform {
        Platform::Macos => action(Action::CloseWindow, "Close Window", None),
        Platform::Windows => action(Action::Quit, "Exit", None),
        Platform::Linux => action(Action::Quit, "Quit", None),
    });
    menus.push(Top { text: "File".into(), items: file });

    // The OS's own editing items reach Chromium through the responder chain on macOS. Elsewhere `muda` has none
    // that reach a web view, so the same commands go to the focused frame; their keys are Chromium's own, shown here.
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
        edit.extend([native(Native::Delete, "Delete"), Item::Separator, native(Native::SelectAll, "Select All"), Item::Separator, Item::Submenu { text: "Speech", items: speech }]);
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
        // A lone `&` would mark the next letter as the row's access key.
        view.push(Item::Label(source.replace('&', "&&")));
        if !active {
            view.push(Item::Label("Saved frontend unavailable".into()));
        }
        view.push(action(Action::RestoreFrontend, if shown.development { "Restore Default Frontend" } else { "Restore Bundled Frontend" }, None));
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

/// The template as lines, one per row: `View › Zoom In [CmdOrCtrl+=]`.
#[cfg(test)]
pub fn outline(menus: &[Top]) -> Vec<String> {
    fn rows(path: &str, items: &[Item], lines: &mut Vec<String>) {
        for item in items {
            match item {
                Item::Separator => lines.push(format!("{path} › ---")),
                Item::Native { text, .. } => lines.push(format!("{path} › {text}")),
                Item::Action { text, accelerator: Some(accelerator), .. } => lines.push(format!("{path} › {text} [{accelerator}]")),
                Item::Action { text, accelerator: None, .. } => lines.push(format!("{path} › {text}")),
                Item::Label(text) => lines.push(format!("{path} › ({text})")),
                Item::Submenu { text, items } => {
                    lines.push(format!("{path} › {text}"));
                    rows(&format!("{path} › {text}"), items, lines);
                }
            }
        }
    }
    let mut lines = Vec::new();
    for menu in menus {
        lines.push(menu.text.clone());
        rows(&menu.text, &menu.items, &mut lines);
    }
    lines
}

fn predefined(app: &AppHandle, role: Native, text: &str) -> tauri::Result<PredefinedMenuItem> {
    let text = Some(text);
    match role {
        Native::About => PredefinedMenuItem::about(app, text, None),
        Native::Services => PredefinedMenuItem::services(app, text),
        Native::Hide => PredefinedMenuItem::hide(app, text),
        Native::HideOthers => PredefinedMenuItem::hide_others(app, text),
        Native::ShowAll => PredefinedMenuItem::show_all(app, text),
        Native::Quit => PredefinedMenuItem::quit(app, text),
        Native::Undo => PredefinedMenuItem::undo(app, text),
        Native::Redo => PredefinedMenuItem::redo(app, text),
        Native::Cut => PredefinedMenuItem::cut(app, text),
        Native::Copy => PredefinedMenuItem::copy(app, text),
        Native::Paste => PredefinedMenuItem::paste(app, text),
        Native::Delete => PredefinedMenuItem::delete(app, text),
        Native::SelectAll => PredefinedMenuItem::select_all(app, text),
        Native::StartSpeaking => PredefinedMenuItem::start_speaking(app, text),
        Native::StopSpeaking => PredefinedMenuItem::stop_speaking(app, text),
        Native::Minimize => PredefinedMenuItem::minimize(app, text),
        Native::Zoom => PredefinedMenuItem::zoom(app, text),
        Native::BringAllToFront => PredefinedMenuItem::bring_all_to_front(app, text),
    }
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

fn append(app: &AppHandle, parent: &Submenu, item: &Item, labels: &Labels) -> tauri::Result<()> {
    match item {
        Item::Separator => parent.append(&PredefinedMenuItem::separator(app)?),
        // The predefined macOS item owns Cmd+Q, bypassing the renderer's shortcut preference.
        Item::Native { role: Native::Quit, text } => parent.append(&MenuItem::with_id(app, Action::Quit.menu_id(), labels.native(Native::Quit, text), true, None::<&str>)?),
        Item::Native { role, text } => parent.append(&predefined(app, *role, &labels.native(*role, text))?),
        Item::Action { action, text, accelerator } => parent.append(&MenuItem::with_id(app, action.menu_id(), labels.get(text), true, *accelerator)?),
        Item::Label(text) => {
            let label = if text == "Saved frontend unavailable" { labels.get(text) } else { text };
            parent.append(&MenuItem::new(app, label, false, None::<&str>)?)
        }
        Item::Submenu { text, items } => {
            let submenu = Submenu::new(app, labels.get(text), true)?;
            for item in items {
                append(app, &submenu, item, labels)?;
            }
            parent.append(&submenu)
        }
    }
}

/// Builds the native menu for `menus`.
pub fn build(app: &AppHandle, menus: &[Top], locale: &str, name: &str) -> tauri::Result<Menu> {
    let labels = &Labels { locale, app: name };
    let menu = Menu::new(app)?;
    for top in menus {
        let submenu = Submenu::new(app, labels.get(&top.text), true)?;
        for item in &top.items {
            append(app, &submenu, item, labels)?;
        }
        menu.append(&submenu)?;
        // macOS lists the open windows in the one and puts its search field in the other.
        #[cfg(target_os = "macos")]
        match top.text.as_str() {
            "Window" => submenu.set_as_windows_menu_for_nsapp()?,
            "Help" => submenu.set_as_help_menu_for_nsapp()?,
            _ => {}
        }
    }
    Ok(menu)
}

/// The rows of a built menu, read back from it: what the app holds, not what it meant to build.
pub fn rows(menu: &Menu) -> Vec<String> {
    fn read(path: &str, items: Vec<MenuItemKind>, lines: &mut Vec<String>) {
        for item in items {
            match item {
                MenuItemKind::Submenu(submenu) => {
                    let path = match (path, submenu.text().unwrap_or_default()) {
                        ("", text) => text,
                        (path, text) => format!("{path} › {text}"),
                    };
                    lines.push(path.clone());
                    read(&path, submenu.items().unwrap_or_default(), lines);
                }
                MenuItemKind::MenuItem(item) => {
                    let disabled = if item.is_enabled().unwrap_or(true) { "" } else { " (disabled)" };
                    lines.push(format!("{path} › {}{disabled}", item.text().unwrap_or_default()));
                }
                MenuItemKind::Predefined(item) => {
                    let text = item.text().unwrap_or_default();
                    lines.push(format!("{path} › {}", if text.is_empty() { "---" } else { &text }));
                }
                MenuItemKind::Check(_) | MenuItemKind::Icon(_) => {}
            }
        }
    }
    let mut lines = Vec::new();
    read("", menu.items().unwrap_or_default(), &mut lines);
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(devtools: bool) -> Shown<'static> {
        Shown { app: "Agent", frontend: None, devtools, development: false }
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
            let natives = template(platform, &shown(true)).iter().flat_map(|menu| &menu.items).filter(|item| matches!(item, Item::Native { .. })).count();
            assert_eq!(natives, 0, "{platform:?}");
        }
    }

    #[test]
    fn developer_tools_items_exist_only_where_the_build_has_them() {
        let (with, without) = (outline(&template(Platform::Macos, &shown(true))), outline(&template(Platform::Macos, &shown(false))));
        let added: Vec<_> = with.iter().filter(|line| !without.contains(line)).collect();
        assert_eq!(added, ["File › Close Developer Tools [CmdOrCtrl+W]", "View › Toggle Developer Tools [Alt+Command+I]"]);
        assert!(outline(&template(Platform::Linux, &shown(true))).contains(&"View › Toggle Developer Tools [Ctrl+Shift+I]".to_string()));
        // Nothing but that hidden-in-T3 item carries the tab-close key, so no menu item closes a window by key.
        for platform in [Platform::Macos, Platform::Windows, Platform::Linux] {
            let closing: Vec<_> = outline(&template(platform, &shown(true))).into_iter().filter(|line| line.ends_with("+W]")).collect();
            assert_eq!(closing, ["File › Close Developer Tools [CmdOrCtrl+W]"], "{platform:?}");
        }
    }

    #[test]
    fn the_view_menu_shows_the_saved_frontend() {
        let view = |frontend, development| {
            let menus = template(Platform::Macos, &Shown { app: "Agent", frontend, devtools: false, development });
            let lines = outline(&menus);
            let from = lines.iter().position(|line| line == "View › Use Custom Frontend…").unwrap();
            lines[from..from + 5].to_vec()
        };
        assert_eq!(view(None, false)[1], "View › ---");
        assert_eq!(view(Some(("http://127.0.0.1:5173", true)), false)[..4], ["View › Use Custom Frontend…", "View › (http://127.0.0.1:5173)", "View › Restore Bundled Frontend", "View › ---"]);
        assert_eq!(
            view(Some(("/work/R&D/dist", false)), false),
            ["View › Use Custom Frontend…", "View › (/work/R&&D/dist)", "View › (Saved frontend unavailable)", "View › Restore Bundled Frontend", "View › ---"]
        );
        assert_eq!(view(Some(("/work/dist", true)), true)[2], "View › Restore Default Frontend");
    }

    #[test]
    fn every_action_has_one_name_and_every_menu_id_leads_back_to_its_action() {
        for action in Action::ALL {
            assert_eq!(serde_json::to_value(action).unwrap(), action.name(), "the page and the menu use one name");
            assert_eq!(serde_json::from_value::<Action>(action.name().into()).unwrap(), action);
            assert_eq!(Action::from_menu_id(&action.menu_id()), Some(action));
        }
        let names: std::collections::HashSet<_> = Action::ALL.iter().map(|action| action.name()).collect();
        assert_eq!(names.len(), Action::ALL.len());
        assert_eq!(Action::from_menu_id("reload"), None, "another module's menu id is not ours");
        assert_eq!(Action::from_menu_id("desktop:nothing"), None);
        assert_eq!(
            [Platform::named("macos"), Platform::named("windows"), Platform::named("linux"), Platform::named("plan9")],
            [Some(Platform::Macos), Some(Platform::Windows), Some(Platform::Linux), None]
        );
    }

    /// `muda` refuses an accelerator it cannot read, and the whole menu with it. Its grammar: modifiers joined by `+`,
    /// then one key (`muda/src/accelerator/mod.rs`).
    #[test]
    fn every_accelerator_is_one_muda_reads() {
        const MODIFIERS: [&str; 6] = ["CMDORCTRL", "CTRL", "COMMAND", "ALT", "SHIFT", "OPTION"];
        const KEYS: [&str; 16] = [",", "=", "-", "0", "A", "C", "F", "I", "R", "V", "W", "X", "Y", "Z", "F11", "+"];
        let mut seen = 0;
        for platform in [Platform::Macos, Platform::Windows, Platform::Linux] {
            for line in outline(&template(platform, &Shown { app: "Agent", frontend: Some(("x", false)), devtools: true, development: true })) {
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
