import CoreGraphics
import Foundation

// Prints "<window id>\t<name>" for on-screen windows owned by the given process.
let owner = CommandLine.arguments.count > 1 ? CommandLine.arguments[1] : "tray-link-desktop"
let windows = CGWindowListCopyWindowInfo(
    [.optionOnScreenOnly, .excludeDesktopElements], kCGNullWindowID
) as? [[String: Any]] ?? []
for window in windows {
    guard let name = window[kCGWindowOwnerName as String] as? String, name == owner,
        let number = window[kCGWindowNumber as String] as? Int,
        let bounds = window[kCGWindowBounds as String] as? [String: Any],
        let height = bounds["Height"] as? Double, height > 40
    else { continue }
    print("\(number)\t\(window[kCGWindowName as String] as? String ?? "")")
}
