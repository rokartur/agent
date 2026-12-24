// The other app of `snapshot-native.e2e.ts`: windows of made-up content that a SnapShot captures, and the keys a person
// would press. Compiled and run by that spec on macOS alone. The windows end with the spec's end of the pipe.
//
//   snapshot-window probe                    prints which permissions this process has, without asking for one
//   snapshot-window window                   opens windows as the JSON lines on its input say, and answers each line
//   snapshot-window front <pid>              brings an app to the front
//   snapshot-window frontmost                prints the process id of the app in front
//   snapshot-window chord <pid> <code> <code>
//                                            brings an app to the front and at once presses modifier keys together, for the
//                                            whole session as a keyboard does; prints which app was in front before the
//                                            first key and with both down
//   snapshot-window pixel <png> <x> <y>      prints the red, green and blue of a pixel
import AppKit

func fail(_ code: Int32, _ message: String) -> Never {
    FileHandle.standardError.write(Data((message + "\n").utf8))
    exit(code)
}

/// The app in front now: a process learns of a change only while its run loop runs.
func frontmost() -> pid_t {
    RunLoop.main.run(until: Date().addingTimeInterval(0.02))
    return NSWorkspace.shared.frontmostApplication?.processIdentifier ?? 0
}

func say(_ answer: [String: Any]) {
    FileHandle.standardOutput.write(try! JSONSerialization.data(withJSONObject: answer) + Data("\n".utf8))
}

/// A row that takes its time to answer, as an app under load does.
final class SlowRow: NSView {
    var delay: UInt32 = 30
    override func isAccessibilityElement() -> Bool { true }
    override func accessibilityRole() -> NSAccessibility.Role? { .staticText }
    override func accessibilityLabel() -> String? {
        usleep(delay * 1_000)
        return "Slow row"
    }
}

final class RedSquare: NSView {
    override func draw(_ dirty: NSRect) {
        NSColor(srgbRed: 1, green: 0, blue: 0, alpha: 1).setFill()
        bounds.fill()
    }
    override func isAccessibilityElement() -> Bool { true }
    override func accessibilityRole() -> NSAccessibility.Role? { .image }
    override func accessibilityLabel() -> String? { "Red square" }
}

/// Where the window server shows the window.
func place(_ id: CGWindowID) -> CGRect? {
    let info = (CGWindowListCopyWindowInfo(.optionIncludingWindow, id) as? [[String: Any]])?.first
    return (info?[kCGWindowBounds as String] as? NSDictionary).flatMap { CGRect(dictionaryRepresentation: $0) }
}

/// The size of the window once the window server shows it at rest: a new window may still move or grow into its place.
func settled(_ id: CGWindowID, _ width: CGFloat, _ height: CGFloat) -> [CGFloat] {
    var last: CGRect?
    for _ in 0..<60 {
        usleep(50_000)
        let bounds = place(id)
        if let bounds, bounds == last, bounds.size == CGSize(width: width, height: height) { break }
        last = bounds
    }
    return last.map { [$0.width, $0.height] } ?? []
}

@MainActor final class Windows {
    var open: [String: NSWindow] = [:]

    func make(_ line: [String: Any]) -> [String: Any] {
        let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 420, height: 300), styleMask: [.titled, .closable], backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        window.animationBehavior = .none
        window.title = line["title"] as? String ?? ""
        let screen = NSScreen.screens[0].visibleFrame
        // The visible part of the screen changes with the Dock, which shrinks when apps join it on a small screen.
        let over = (line["over"] as? String).flatMap { open[$0] }?.frame.origin
        window.setFrameOrigin(over ?? NSPoint(x: screen.minX + (line["x"] as? CGFloat ?? 40), y: screen.minY + 60))
        let content = window.contentView!

        let scroll = NSScrollView(frame: NSRect(x: 20, y: 160, width: 260, height: 120))
        let text = NSTextView(frame: scroll.bounds)
        text.string = line["text"] as? String ?? ""
        scroll.documentView = text
        content.addSubview(scroll)

        let square = RedSquare(frame: NSRect(x: 320, y: 200, width: 60, height: 60))
        content.addSubview(square)

        let button = NSButton(title: "Save fixture", target: nil, action: nil)
        button.frame = NSRect(x: 300, y: 20, width: 110, height: 30)
        button.isEnabled = false
        content.addSubview(button)

        let box = NSBox(frame: NSRect(x: 20, y: 20, width: 260, height: 120))
        box.title = "Options"
        let wrap = NSButton(checkboxWithTitle: "Wrap lines", target: nil, action: nil)
        wrap.frame = NSRect(x: 10, y: 50, width: 150, height: 20)
        wrap.state = .on
        let secret = NSSecureTextField(frame: NSRect(x: 10, y: 10, width: 150, height: 24))
        secret.stringValue = "hunter2"
        box.contentView!.addSubview(wrap)
        box.contentView!.addSubview(secret)
        content.addSubview(box)

        for row in 0..<(line["slow"] as? Int ?? 0) {
            let slow = SlowRow(frame: NSRect(x: 0, y: CGFloat(row), width: 10, height: 1))
            if let delay = line["delay"] as? Int { slow.delay = UInt32(delay) }
            content.addSubview(slow)
        }
        window.orderFrontRegardless()
        open[line["key"] as! String] = window
        // Where the square is, in points from the window's top left corner.
        let place = square.convert(square.bounds, to: nil)
        let frame = window.frame
        return ["id": window.windowNumber, "width": frame.width, "height": frame.height, "square": [place.minX, frame.height - place.maxY, place.width, place.height]]
    }

    func answer(_ line: [String: Any]) -> [String: Any] {
        let window = (line["key"] as? String).flatMap { open[$0] }
        switch line["op"] as? String {
        case "open": return make(line)
        case "place":
            let bounds = window.flatMap { place(CGWindowID($0.windowNumber)) }
            return ["place": bounds.map { [$0.minX, $0.minY, $0.width, $0.height] } ?? []]
        case "title": window?.title = line["title"] as? String ?? ""
        case "front": window?.makeKeyAndOrderFront(nil)
        case "close": window?.close()
        case "hang":
            // Answers first, then takes no question for a while.
            let seconds = line["seconds"] as? Double ?? 0
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.05) { Thread.sleep(forTimeInterval: seconds) }
        default: return ["error": "unknown"]
        }
        return ["ok": true]
    }
}

/// macOS 14 lets an app come forward only when the frontmost one yields; the accessibility attribute has no such rule.
func bring(_ pid: pid_t) {
    let front = AXUIElementSetAttributeValue(AXUIElementCreateApplication(pid), kAXFrontmostAttribute as CFString, kCFBooleanTrue)
    if front != .success { fail(4, "The app did not come to the front (\(front.rawValue)).") }
}

let arguments = CommandLine.arguments
switch arguments.dropFirst().first {
case "probe":
    say(["screen": CGPreflightScreenCaptureAccess(), "accessibility": AXIsProcessTrusted(), "keys": CGPreflightPostEventAccess()])
case "window":
    let app = NSApplication.shared
    app.setActivationPolicy(.regular)
    let windows = MainActor.assumeIsolated { Windows() }
    Thread.detachNewThread {
        while let line = readLine() {
            guard let asked = try? JSONSerialization.jsonObject(with: Data(line.utf8)) as? [String: Any] else { continue }
            var answer = DispatchQueue.main.sync { MainActor.assumeIsolated { windows.answer(asked) } }
            if let id = answer["id"] as? Int, let width = answer["width"] as? CGFloat, let height = answer["height"] as? CGFloat {
                answer["settled"] = settled(CGWindowID(id), width, height)
            }
            say(answer)
        }
        exit(0)
    }
    app.run()
case "front":
    guard arguments.count == 3, let pid = pid_t(arguments[2]) else { fail(64, "front needs a process id") }
    bring(pid)
case "frontmost":
    print(frontmost())
case "chord":
    // The side of a modifier is in the low bits of the flags (IOLLEvent.h), beside the mask both sides share.
    let keys: [CGKeyCode: UInt64] = [56: 0x20002, 60: 0x20004, 59: 0x40001, 62: 0x42000, 58: 0x80020, 61: 0x80040]
    let codes = arguments.dropFirst(3).compactMap { CGKeyCode($0) }
    guard arguments.count == 5, let pid = pid_t(arguments[2]), codes.count == 2, codes.allSatisfy({ keys[$0] != nil }) else { fail(64, "chord needs a process id and two modifier key codes") }
    let source = CGEventSource(stateID: .hidSystemState)
    var held: [CGKeyCode] = []
    func post(_ code: CGKeyCode, _ down: Bool) {
        held = down ? held + [code] : held.filter { $0 != code }
        guard let event = CGEvent(keyboardEventSource: source, virtualKey: code, keyDown: down) else { fail(5, "The key event was not made.") }
        event.type = .flagsChanged
        event.flags = CGEventFlags(rawValue: held.reduce(0x100) { $0 | keys[$1]! })
        event.post(tap: .cghidEventTap)
        usleep(60_000)
    }
    // No pause after the switch: the shortcut must know the new app as soon as its keys go there.
    bring(pid)
    var before = frontmost()
    for _ in 0..<25 where before != pid { before = frontmost() }
    for code in codes { post(code, true) }
    let after = frontmost()
    for code in codes.reversed() { post(code, false) }
    say(["before": Int(before), "after": Int(after)])
case "pixel":
    guard arguments.count == 5, let x = Int(arguments[3]), let y = Int(arguments[4]),
          let image = NSBitmapImageRep(data: (try? Data(contentsOf: URL(fileURLWithPath: arguments[2]))) ?? Data()),
          let color = image.colorAt(x: x, y: y)?.usingColorSpace(.sRGB)
    else { fail(64, "pixel needs a picture and a place in it") }
    say(["rgb": [color.redComponent, color.greenComponent, color.blueComponent].map { Int(($0 * 255).rounded()) }])
default:
    fail(64, "usage: snapshot-window probe | window | front <pid> | frontmost | chord <pid> <code> <code> | pixel <png> <x> <y>")
}
