import AppKit
import ApplicationServices
import Darwin

let exe = URL(fileURLWithPath: CommandLine.arguments[1]).resolvingSymlinksInPath().path
let display = CGDirectDisplayID(CommandLine.arguments[2])!
let screen = CGDisplayBounds(display)
// updates.e2e.ts runs a copy of the app from the run's own temporary folder.
let copies = URL(fileURLWithPath: CommandLine.arguments[3]).resolvingSymlinksInPath().path + "/"
var recorded = Set<String>()
guard display != kCGNullDirectDisplay, CGDisplayIsOnline(display) != 0, CGDisplayIsActive(display) != 0 else {
    FileHandle.standardError.write(Data("Test display \(display) is offline or inactive in macOS.\n".utf8))
    exit(2)
}
guard AXIsProcessTrusted() else {
    FileHandle.standardError.write(Data("Window placement needs macOS Accessibility permission.\n".utf8))
    exit(2)
}
if CommandLine.arguments.last == "--check" { exit(0) }
while true {
    autoreleasepool {
        let own = NSWorkspace.shared.runningApplications.filter {
            guard let path = $0.executableURL?.resolvingSymlinksInPath().path else { return false }
            return path == exe || path.hasPrefix(copies)
        }.map(\.processIdentifier)
        for pid in own {
            let app = AXUIElementCreateApplication(pid)
            var value: CFTypeRef?
            guard AXUIElementCopyAttributeValue(app, kAXWindowsAttribute as CFString, &value) == .success,
                  let windows = value as? [AXUIElement] else { continue }
            for window in windows {
                var pos: CFTypeRef?, size: CFTypeRef?
                guard AXUIElementCopyAttributeValue(window, kAXPositionAttribute as CFString, &pos) == .success,
                      AXUIElementCopyAttributeValue(window, kAXSizeAttribute as CFString, &size) == .success else { continue }
                var point = CGPoint.zero, extent = CGSize.zero
                guard AXValueGetValue(pos as! AXValue, .cgPoint, &point), AXValueGetValue(size as! AXValue, .cgSize, &extent) else { continue }
                let rect = CGRect(origin: point, size: extent)
                if !screen.contains(rect) {
                    var next = CGPoint(x: screen.minX + 64, y: screen.minY + 64)
                    guard let place = AXValueCreate(.cgPoint, &next) else { continue }
                    _ = AXUIElementSetAttributeValue(window, kAXPositionAttribute as CFString, place)
                } else {
                    let key = "\(pid) \(Int(point.x)),\(Int(point.y)) \(Int(extent.width))x\(Int(extent.height))"
                    if recorded.insert(key).inserted { print("display \(display) pid \(key)"); fflush(stdout) }
                }
            }
        }
    }
    RunLoop.current.run(until: Date(timeIntervalSinceNow: 0.10))
}
