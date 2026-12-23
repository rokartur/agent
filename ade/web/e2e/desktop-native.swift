// Drives one app, by its process id, the way a person at the Mac does: a key that goes through AppKit, so the
// application menu's accelerators and the page's own keys meet as they do for a person, or a click on an item of its
// menu bar. `desktop-native.e2e.ts` compiles and runs this on macOS, where the menu is in the menu bar. Everything
// goes to that process alone (`CGEvent.postToPid`, the app's own accessibility tree), never to the session's keyboard
// or pointer, so no other app on the machine is touched.
//
//   desktop-native <pid> activate                               brings the app to the front, so it has a key window
//   desktop-native <pid> key <code> [cmd] [shift] [alt] [ctrl]   presses a key
//   desktop-native <pid> menu                                   prints the menu bar as JSON
//   desktop-native <pid> press <menu> <item> [<item>]           clicks an item of the menu bar
//   desktop-native <pid> panels                                 prints the open file panels as JSON
//   desktop-native <pid> panel-press <button>                   clicks a button of the only open file panel
//   desktop-native <pid> panel-name <text>                      fills the field that names a new folder
import AppKit

func fail(_ code: Int32, _ message: String) -> Never {
    FileHandle.standardError.write(Data((message + "\n").utf8))
    exit(code)
}

let arguments = CommandLine.arguments
guard arguments.count >= 3, let pid = pid_t(arguments[1]) else {
    fail(64, "usage: desktop-native <pid> activate | key <code> [cmd] [shift] [alt] [ctrl] | menu | press <menu> <item> [<item>]")
}
guard AXIsProcessTrusted() else { fail(2, "Driving another app needs the macOS Accessibility permission.") }
guard let app = NSRunningApplication(processIdentifier: pid) else { fail(3, "No app runs as process \(pid).") }
let application = AXUIElementCreateApplication(pid)

func value(_ element: AXUIElement, _ name: String) -> CFTypeRef? {
    var value: CFTypeRef?
    return AXUIElementCopyAttributeValue(element, name as CFString, &value) == .success ? value : nil
}

func children(_ element: AXUIElement) -> [AXUIElement] {
    value(element, kAXChildrenAttribute) as? [AXUIElement] ?? []
}

func title(_ element: AXUIElement) -> String {
    value(element, kAXTitleAttribute) as? String ?? ""
}

/// The menus of the menu bar, by title. The first one is the system's own Apple menu.
func menus() -> [AXUIElement] {
    guard let bar = value(application, kAXMenuBarAttribute), CFGetTypeID(bar) == AXUIElementGetTypeID() else {
        fail(6, "The app has no menu bar.")
    }
    return Array(children(bar as! AXUIElement).dropFirst())
}

/// The rows under a menu bar title or under an item with a submenu.
func rows(_ element: AXUIElement) -> [AXUIElement] {
    children(element).first.map(children) ?? []
}

struct Row: Encodable {
    let title: String
    let enabled: Bool
    /// The key beside the row, as `Ctrl+Alt+Shift+Cmd+K`.
    let key: String?
    let rows: [Row]?
}

func row(_ element: AXUIElement) -> Row {
    var key: String?
    if let character = value(element, kAXMenuItemCmdCharAttribute) as? String, !character.isEmpty {
        // Bits of the accessibility API: 1 Shift, 2 Option, 4 Control, 8 no Command.
        let modifiers = value(element, kAXMenuItemCmdModifiersAttribute) as? Int ?? 0
        let names = [(4, "Ctrl"), (2, "Alt"), (1, "Shift")].filter { modifiers & $0.0 != 0 }.map(\.1)
        key = (names + (modifiers & 8 == 0 ? ["Cmd"] : []) + [character]).joined(separator: "+")
    }
    let below = rows(element)
    return Row(
        title: title(element),
        enabled: value(element, kAXEnabledAttribute) as? Bool ?? true,
        key: key,
        rows: below.isEmpty ? nil : below.map(row)
    )
}

/// The elements under `element` that `match` accepts. A file list can be endless, so it is not entered.
func below(_ element: AXUIElement, where match: (AXUIElement) -> Bool) -> [AXUIElement] {
    let role = value(element, kAXRoleAttribute) as? String
    if role == kAXOutlineRole || role == kAXBrowserRole || role == kAXTableRole { return [] }
    return children(element).flatMap { (match($0) ? [$0] : []) + below($0, where: match) }
}

func text(_ element: AXUIElement, _ name: String) -> String { value(element, name) as? String ?? "" }

/// AppKit's open panels, on their own or as the sheet of a window.
func panels() -> [AXUIElement] {
    let windows = value(application, kAXWindowsAttribute) as? [AXUIElement] ?? []
    let isPanel = { (element: AXUIElement) in text(element, kAXIdentifierAttribute) == "open-panel" }
    return windows.filter(isPanel) + windows.flatMap { children($0).filter(isPanel) }
}

func onlyPanel() -> AXUIElement {
    let open = panels()
    guard open.count == 1 else { fail(9, "Expected one open file panel, found \(open.count).") }
    return open[0]
}

func buttons(_ panel: AXUIElement) -> [AXUIElement] {
    below(panel) { value($0, kAXRoleAttribute) as? String == kAXButtonRole && !title($0).isEmpty }
}

switch arguments[2] {
case "panels":
    let states = panels().map { panel -> [String: Any] in
        let folder = below(panel) { value($0, kAXRoleAttribute) as? String == kAXPopUpButtonRole }.map { text($0, kAXValueAttribute) }
        return ["buttons": buttons(panel).map(title), "folder": folder.first { !$0.isEmpty } ?? ""]
    }
    FileHandle.standardOutput.write(try! JSONSerialization.data(withJSONObject: states))
case "panel-press":
    guard arguments.count == 4 else { fail(64, "panel-press needs a button") }
    // The sheet that names a new folder lies over the panel, so its buttons come last.
    guard let button = buttons(onlyPanel()).last(where: { title($0) == arguments[3] }) else { fail(6, "The file panel has no \(arguments[3]) button.") }
    let pressed = AXUIElementPerformAction(button, kAXPressAction as CFString)
    if pressed != .success { fail(7, "The button did not take the click (\(pressed.rawValue)).") }
case "panel-name":
    guard arguments.count == 4 else { fail(64, "panel-name needs a text") }
    let sheets = below(onlyPanel()) { value($0, kAXRoleAttribute) as? String == kAXSheetRole }
    guard let field = sheets.flatMap({ below($0) { value($0, kAXRoleAttribute) as? String == kAXTextFieldRole } }).first,
          AXUIElementSetAttributeValue(field, kAXValueAttribute as CFString, arguments[3] as CFString) == .success
    else { fail(8, "The file panel asks for no folder name.") }
case "minimize-focused":
    // CDP cannot minimize an AppKit window. Only operate on the test process.
    guard let windows = value(application, kAXWindowsAttribute) as? [AXUIElement], windows.count == 2,
          let focused = value(application, kAXFocusedWindowAttribute), CFGetTypeID(focused) == AXUIElementGetTypeID(),
          AXUIElementSetAttributeValue(focused as! AXUIElement, kAXMinimizedAttribute as CFString, kCFBooleanTrue) == .success
    else { fail(8, "Expected two application windows and one focused window.") }
case "windows":
    let windows = value(application, kAXWindowsAttribute) as? [AXUIElement] ?? []
    let states = windows.map { window -> [String: Any] in
        var size = CGSize.zero
        if let raw = value(window, kAXSizeAttribute), CFGetTypeID(raw) == AXValueGetTypeID() {
            AXValueGetValue(raw as! AXValue, .cgSize, &size)
        }
        return ["minimized": value(window, kAXMinimizedAttribute) as? Bool ?? false,
                "fullscreen": value(window, "AXFullScreen") as? Bool ?? false,
                "width": size.width, "height": size.height]
    }
    FileHandle.standardOutput.write(try! JSONSerialization.data(withJSONObject: states))
case "activate":
    // macOS 14 lets an app come forward only when the frontmost one yields; the accessibility attribute has no such rule.
    let frontmost = AXUIElementSetAttributeValue(application, kAXFrontmostAttribute as CFString, kCFBooleanTrue)
    exit(frontmost == .success || app.activate(options: []) ? 0 : 4)
case "key":
    guard arguments.count >= 4, let code = CGKeyCode(arguments[3]) else { fail(64, "key needs a virtual key code") }
    var flags: CGEventFlags = []
    for name in arguments.dropFirst(4) {
        switch name {
        case "cmd": flags.insert(.maskCommand)
        case "shift": flags.insert(.maskShift)
        case "alt": flags.insert(.maskAlternate)
        case "ctrl": flags.insert(.maskControl)
        default: fail(64, "unknown modifier \(name)")
        }
    }
    let source = CGEventSource(stateID: .combinedSessionState)
    for down in [true, false] {
        guard let event = CGEvent(keyboardEventSource: source, virtualKey: code, keyDown: down) else { fail(5, "The key event was not made.") }
        event.flags = flags
        event.postToPid(pid)
        usleep(30_000)
    }
case "menu":
    let bar = menus().map { Row(title: title($0), enabled: true, key: nil, rows: rows($0).map(row)) }
    FileHandle.standardOutput.write(try! JSONEncoder().encode(bar))
case "press":
    guard arguments.count >= 5 else { fail(64, "press needs a menu and an item") }
    var found = menus().first { title($0) == arguments[3] }
    for name in arguments.dropFirst(4) {
        found = found.flatMap { rows($0).first { title($0) == name } }
    }
    guard let item = found else { fail(6, "The menu bar has no \(arguments.dropFirst(3).joined(separator: " › ")).") }
    let pressed = AXUIElementPerformAction(item, kAXPressAction as CFString)
    if pressed != .success { fail(7, "The item did not take the click (\(pressed.rawValue)).") }
default:
    fail(64, "unknown command \(arguments[2])")
}
