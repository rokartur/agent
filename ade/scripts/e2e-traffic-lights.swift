// Playwright sees the webview only. Read the native buttons in the same logical
// points as the header at the default zoom, relative to the window's top edge.
import ApplicationServices
import Foundation

func attribute(_ element: AXUIElement, _ name: String) -> CFTypeRef? {
    var value: CFTypeRef?
    guard AXUIElementCopyAttributeValue(element, name as CFString, &value) == .success else { return nil }
    return value
}

func frame(_ element: AXUIElement) -> CGRect? {
    var point = CGPoint.zero
    var size = CGSize.zero
    guard let position = attribute(element, kAXPositionAttribute),
          let extent = attribute(element, kAXSizeAttribute),
          AXValueGetValue(position as! AXValue, .cgPoint, &point),
          AXValueGetValue(extent as! AXValue, .cgSize, &size) else { return nil }
    return CGRect(origin: point, size: size)
}

guard CommandLine.arguments.count == 2, let pid = Int32(CommandLine.arguments[1]), AXIsProcessTrusted() else {
    FileHandle.standardError.write(Data("Expected an ADE process ID and macOS Accessibility permission.\n".utf8))
    exit(2)
}
let app = AXUIElementCreateApplication(pid)
let keys = [kAXCloseButtonAttribute, kAXMinimizeButtonAttribute, kAXZoomButtonAttribute]
guard let windows = attribute(app, kAXWindowsAttribute) as? [AXUIElement],
      let window = windows.first, let bounds = frame(window) else { exit(1) }
let centers = keys.compactMap { key -> CGFloat? in
    guard let button = attribute(window, key), let rect = frame(button as! AXUIElement) else { return nil }
    return rect.midY - bounds.minY
}
print(String(decoding: try JSONEncoder().encode(centers), as: UTF8.self))
