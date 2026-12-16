import AppKit
import SwiftUI

typealias Payload = [String: Any]
typealias ActionCallback = @convention(c) (UnsafePointer<CChar>) -> Void

final class Surface: ObservableObject, Identifiable {
    @Published private(set) var definition: Payload
    @Published private(set) var fields: Payload = [:]
    @Published var message = ""
    @Published var failed = false
    @Published var editor: Surface?

    init(_ definition: Payload) {
        self.definition = definition
        replace(definition)
    }

    var id: String { definition.string("id") }
    var title: String { definition.string("title") }
    var nodes: [Payload] { definition["nodes"] as? [Payload] ?? [] }

    func replace(_ definition: Payload) {
        self.definition = definition
        var values: Payload = [:]
        func collect(_ children: [Payload]) {
            for node in children {
                let key = node.string("key")
                if !key.isEmpty {
                    values[key] = node["value"] ?? node["checked"] ?? ""
                }
                collect(node["children"] as? [Payload] ?? [])
            }
        }
        collect(nodes)
        fields = values
    }

    func set(_ key: String, to value: Any) {
        fields[key] = value
    }

    func perform(_ value: Any?) {
        guard let action = value as? Payload else { return }
        message = ""
        DesktopPresenter.shared.post(["surface": id, "action": action, "fields": fields])
    }
}

extension Dictionary where Key == String, Value == Any {
    func string(_ key: String) -> String { self[key] as? String ?? "" }
    func bool(_ key: String) -> Bool { self[key] as? Bool ?? false }
}

final class DesktopPresenter: NSObject, NSWindowDelegate {
    static let shared = DesktopPresenter()

    var actionCallback: ActionCallback?
    private var surfaces: [String: Surface] = [:]
    private var windows: [String: NSWindow] = [:]

    func post(_ payload: Payload) {
        guard let actionCallback, let data = try? JSONSerialization.data(withJSONObject: payload),
              let json = String(data: data, encoding: .utf8) else { return }
        json.withCString(actionCallback)
    }

    func receive(_ message: Payload) {
        var id = message.string("id")
        switch message.string("kind") {
        case "settingsEditor":
            guard let parent = surfaces["settings"], let definition = message["surface"] as? Payload else { return }
            if let editor = parent.editor, editor.id == definition.string("id") {
                editor.replace(definition)
            } else {
                parent.editor = Surface(definition)
            }
        case "close":
            if let parent = surfaces["settings"], parent.editor?.id == id {
                parent.editor = nil
                return
            }
            let window = windows.removeValue(forKey: id)
            surfaces.removeValue(forKey: id)
            window?.close()
        case "message":
            let surface = surfaces[id] ?? surfaces["settings"]?.editor
            if surface?.id == id {
                surface?.message = message.string("message")
                surface?.failed = message.bool("error")
            }
        case "field":
            let surface = surfaces[id] ?? surfaces["settings"]?.editor
            if surface?.id == id {
                surface?.set(message.string("key"), to: message.string("value"))
            }
        case "show", "update":
            guard let definition = message["surface"] as? Payload else { return }
            id = definition.string("id")
            let present = message.string("kind") != "update"
            if let surface = surfaces[id] {
                surface.replace(definition)
            } else if present {
                surfaces[id] = Surface(definition)
            }
            guard present, let surface = surfaces[id] else { return }
            surface.message = ""
            showWindow(surface)
        default:
            break
        }
    }

    private func activate() {
        if #available(macOS 14.0, *) { NSApp.activate() }
        else { NSApp.activate(ignoringOtherApps: true) }
    }

    private func showWindow(_ surface: Surface) {
        let window: NSWindow
        if let existing = windows[surface.id] {
            window = existing
        } else {
            let isSettings = surface.id == "settings"
            let width: CGFloat = isSettings ? 780 : 460
            let height: CGFloat = isSettings ? 570 : (surface.id == "backup" ? 530 : 420)
            window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: width, height: height),
                              styleMask: [.titled, .closable, .resizable, .miniaturizable],
                              backing: .buffered, defer: false)
            window.isReleasedWhenClosed = false
            window.collectionBehavior.insert(.moveToActiveSpace)
            window.contentMinSize = isSettings ? NSSize(width: 590, height: 360) : NSSize(width: 380, height: 240)
            if isSettings {
                window.styleMask.insert(.fullSizeContentView)
                window.toolbarStyle = .unified
                window.contentViewController = NSHostingController(rootView: SettingsView(surface: surface))
            } else {
                window.contentViewController = NSHostingController(rootView: SurfaceView(surface: surface))
            }
            window.delegate = self
            window.setContentSize(NSSize(width: width, height: height))
            window.center()
            windows[surface.id] = window
        }
        if surface.id != "settings" { window.title = surface.title }
        activate()
        window.orderFrontRegardless()
        window.makeKeyAndOrderFront(nil)
    }

    func windowWillClose(_ notification: Notification) {
        guard let window = notification.object as? NSWindow,
              let id = windows.first(where: { $0.value === window })?.key else { return }
        let surface = surfaces.removeValue(forKey: id)
        windows.removeValue(forKey: id)
        surface?.perform(surface?.definition["close"])
    }
}

@_cdecl("tray_link_swift_install")
func install(callback: @escaping ActionCallback) {
    DesktopPresenter.shared.actionCallback = callback
}

@_cdecl("tray_link_swift_receive")
func receive(message: UnsafePointer<CChar>) {
    let copy = String(cString: message)
    let update = {
        guard let data = copy.data(using: .utf8),
              let payload = (try? JSONSerialization.jsonObject(with: data)) as? Payload else { return }
        DesktopPresenter.shared.receive(payload)
    }
    if Thread.isMainThread { update() }
    else { DispatchQueue.main.async(execute: update) }
}
