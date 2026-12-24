// The window another app would have when it is captured, and a watch on what the app under test puts over it
// (window-snapshot.e2e.ts). It opens one plain window without taking the focus and asks the window server for the
// list of windows, which needs no permission and reads no pixel.
//
//   snapshot-flash <pid of the app under test>
//
// prints JSON lines: the window, then for each flash the panel as first seen, then the milliseconds it stayed.
import AppKit

guard CommandLine.arguments.count == 2, let app = Int(CommandLine.arguments[1]) else { exit(64) }

func say(_ line: [String: Any]) {
    let data = try! JSONSerialization.data(withJSONObject: line)
    FileHandle.standardOutput.write(data + Data("\n".utf8))
}

func front() -> Int { Int(NSWorkspace.shared.frontmostApplication?.processIdentifier ?? 0) }

func bounds(_ window: [String: Any]) -> [Double] {
    let rect = window[kCGWindowBounds as String] as? [String: Double] ?? [:]
    return ["X", "Y", "Width", "Height"].map { rect[$0] ?? 0 }
}

NSApplication.shared.setActivationPolicy(.accessory)
// The main display: on a virtual one the window server names the desktop under a point, not the window there.
let screen = NSScreen.screens.first!.visibleFrame
let frame = NSRect(x: screen.midX - 210, y: screen.midY - 130, width: 420, height: 260)
let target = NSWindow(contentRect: frame, styleMask: [.titled], backing: .buffered, defer: false)
target.title = "Flash target"
target.level = .init(rawValue: NSWindow.Level.floating.rawValue - 1)  // Above the app under test, below its flash.
target.orderFrontRegardless()

var since: UInt64?
var started = false
let timer = Timer(timeInterval: 0.004, repeats: true) { _ in
    let windows = CGWindowListCopyWindowInfo([.optionOnScreenOnly], kCGNullWindowID) as? [[String: Any]] ?? []
    if !started {
        guard let own = windows.first(where: { $0[kCGWindowNumber as String] as? Int == target.windowNumber }) else { return }
        started = true
        say(["window": target.windowNumber, "bounds": bounds(own), "front": front()])
    }
    let flash = windows.first {
        $0[kCGWindowOwnerPID as String] as? Int == app && $0[kCGWindowLayer as String] as? Int == NSWindow.Level.floating.rawValue
    }
    let now = DispatchTime.now().uptimeNanoseconds
    if let flash, since == nil {
        since = now
        // The window a click in the middle of the flash would reach.
        let hit = NSWindow.windowNumber(at: NSPoint(x: frame.midX, y: frame.midY), belowWindowWithWindowNumber: 0)
        say(["flash": ["alpha": flash[kCGWindowAlpha as String] as? Double ?? 0, "bounds": bounds(flash), "hit": hit, "front": front()]])
    } else if flash == nil, let start = since {
        since = nil
        say(["gone": Double(now - start) / 1e6])
    }
}
RunLoop.main.add(timer, forMode: .common)
NSApplication.shared.run()
