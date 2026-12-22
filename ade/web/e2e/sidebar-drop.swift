// Drag file URLs through AppKit into the packaged test window. The mouse events
// go only to this helper. Do not move the system cursor or click another application.
// swiftc sidebar-drop.swift -o <ADE_TEST_NATIVE_DROP>
import AppKit

let args = CommandLine.arguments
guard args.count >= 5, let pid = pid_t(args[1]), let x = Double(args[2]), let y = Double(args[3]),
  let app = NSRunningApplication(processIdentifier: pid),
  app.executableURL?.lastPathComponent == "ade-tauri",
  let windows = CGWindowListCopyWindowInfo(
    [.optionOnScreenOnly, .excludeDesktopElements], kCGNullWindowID) as? [[String: Any]],
  let window = windows.first(where: {
    ($0["kCGWindowOwnerPID"] as? Int32) == pid && ($0["kCGWindowLayer"] as? Int) == 0
  }),
  let bounds = window["kCGWindowBounds"] as? NSDictionary,
  let frame = CGRect(dictionaryRepresentation: bounds)
else { fatalError("Missing test application window") }

let end = CGPoint(x: frame.minX + x, y: frame.minY + y)
let start = CGPoint(x: end.x + 120, y: end.y)
guard frame.contains(start) && frame.contains(end) else {
  fatalError("Drop outside the test window")
}

class Source: NSView, NSDraggingSource {
  override func mouseDown(with event: NSEvent) {
    let items = args.dropFirst(4).enumerated().map { index, path -> NSDraggingItem in
      let item = NSDraggingItem(pasteboardWriter: NSURL(fileURLWithPath: path))
      item.setDraggingFrame(
        NSRect(x: 4 + index * 12, y: 4, width: 12, height: 12),
        contents: NSWorkspace.shared.icon(forFile: path))
      return item
    }
    beginDraggingSession(with: items, event: event, source: self)
  }
  func draggingSession(
    _ session: NSDraggingSession, sourceOperationMaskFor context: NSDraggingContext
  ) -> NSDragOperation { .copy }
  func draggingSession(
    _ session: NSDraggingSession, endedAt point: NSPoint, operation: NSDragOperation
  ) {
    exit(operation.isEmpty ? 3 : 0)
  }
}
let application = NSApplication.shared
application.setActivationPolicy(.accessory)
let source = NSWindow(
  contentRect: NSRect(
    x: start.x - 20, y: NSScreen.screens[0].frame.maxY - start.y - 20, width: 40, height: 40),
  styleMask: .borderless, backing: .buffered, defer: false)
source.contentView = Source(frame: NSRect(x: 0, y: 0, width: 40, height: 40))
source.level = .floating
source.orderFrontRegardless()
for i in 0...12 {
  DispatchQueue.main.asyncAfter(deadline: .now() + 0.4 + Double(i) * 0.07) {
    let point = CGPoint(x: start.x - Double(min(i, 10)) * 12, y: start.y)
    if i == 0 {
      let down = NSEvent.mouseEvent(
        with: .leftMouseDown, location: NSPoint(x: 20, y: 20), modifierFlags: [],
        timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: source.windowNumber,
        context: nil, eventNumber: 1, clickCount: 1, pressure: 1)!
      source.contentView!.mouseDown(with: down)
    } else {
      let event = CGEvent(
        mouseEventSource: nil, mouseType: i == 12 ? .leftMouseUp : .leftMouseDragged,
        mouseCursorPosition: point, mouseButton: .left)!
      event.postToPid(getpid())
    }
  }
}
DispatchQueue.main.asyncAfter(deadline: .now() + 5) {
  FileHandle.standardError.write(Data("No drag".utf8))
  exit(2)
}
application.run()
