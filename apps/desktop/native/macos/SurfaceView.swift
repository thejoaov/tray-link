import AppKit
import SwiftUI

struct SettingsView: View {
    @ObservedObject var surface: Surface
    @State private var selection: String? = "general"

    var body: some View {
        NavigationSplitView {
            List(selection: $selection) {
                ForEach(surface.nodes.map(Page.init), id: \.id) { page in
                    Label(page.title, systemImage: page.symbol).tag(page.id)
                }
            }
            .listStyle(.sidebar)
            .navigationSplitViewColumnWidth(min: 176, ideal: 206, max: 260)
        } detail: {
            if let node = surface.nodes.first(where: { $0.string("id") == selection }) ?? surface.nodes.first {
                let page = Page(node)
                VStack(alignment: .leading, spacing: 0) {
                    Text(page.title)
                        .font(.title2.weight(.semibold))
                        .accessibilityAddTraits(.isHeader)
                        .padding(.horizontal, 24)
                        .padding(.top, 20)
                    SurfaceView(surface: surface, page: node).id(page.id)
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
            }
        }
        .navigationSplitViewStyle(.balanced)
    }

    private struct Page {
        let id: String
        let title: String

        init(_ node: Payload) {
            id = node.string("id")
            title = node.string("label")
        }

        var symbol: String {
            switch id {
            case "general": "gearshape"
            case "tools": "wrench.and.screwdriver"
            case "favorites": "star"
            case "tags": "tag"
            case "cli": "terminal"
            case "updates": "arrow.triangle.2.circlepath"
            case "backup": "externaldrive"
            case "advanced": "slider.horizontal.3"
            default: "gearshape"
            }
        }
    }
}

struct SurfaceView: View {
    @ObservedObject var surface: Surface
    var page: Payload? = nil

    var body: some View {
        Form {
            if let page {
                Section { controls(page["children"] as? [Payload] ?? []) }
            } else {
                controls(surface.nodes)
            }
            if !surface.message.isEmpty { notice }
        }
        .formStyle(.grouped)
        .frame(minWidth: 380, minHeight: 240)
    }

    private var notice: some View {
        Label(surface.message, systemImage: surface.failed ? "exclamationmark.circle" : "info.circle")
            .foregroundStyle(surface.failed ? Color.red : Color.secondary)
            .textSelection(.enabled)
    }

    @ViewBuilder
    private func controls(_ nodes: [Payload]) -> some View {
        ForEach(Array(nodes.enumerated()), id: \.offset) { _, node in control(node) }
    }

    private func control(_ node: Payload) -> AnyView {
        let title = node.string("label")
        let key = node.string("key")
        let items = node["children"] as? [Payload] ?? []
        let disabled = node.bool("disabled")
        switch node.string("kind") {
        case "section":
            return AnyView(Section(title) { controls(items) })
        case "row":
            return AnyView(HStack(spacing: 8) { controls(items); Spacer(minLength: 0) })
        case "field":
            return AnyView(TextField(title, text: binding(key, node: node)))
        case "color":
            return AnyView(ColorPicker(title, selection: Binding(
                get: { color(surface.fields[key] as? String ?? "") },
                set: { new in
                    guard let rgb = NSColor(new).usingColorSpace(.sRGB) else { return }
                    surface.set(key, to: String(format: "#%02X%02X%02X",
                        Int((rgb.redComponent * 255).rounded()), Int((rgb.greenComponent * 255).rounded()),
                        Int((rgb.blueComponent * 255).rounded())))
                }
            ), supportsOpacity: false))
        case "picker":
            let options = node["options"] as? [Payload] ?? []
            return AnyView(Picker(title, selection: binding(key, node: node)) {
                ForEach(Array(options.enumerated()), id: \.offset) { _, option in
                    Text(option.string("label")).tag(option.string("value"))
                }
            }.disabled(disabled))
        case "toggle":
            return AnyView(Toggle(title, isOn: Binding(
                get: { surface.fields[key] as? Bool ?? false },
                set: { new in surface.set(key, to: new); surface.perform(node["action"]) }
            )).toggleStyle(.switch).disabled(disabled))
        case "menu":
            return AnyView(Menu {
                controls(items)
            } label: {
                label(node)
            }.help(title).accessibilityLabel(title).menuIndicator(.hidden))
        case "button":
            return AnyView(Button { surface.perform(node["action"]) } label: { label(node) }
                .help(title).accessibilityLabel(title).disabled(disabled))
        default:
            return AnyView(Text(title).foregroundStyle(color(node.string("color"))))
        }
    }

    private func binding(_ key: String, node: Payload) -> Binding<String> {
        Binding(get: { surface.fields[key] as? String ?? "" }, set: { new in
            guard new != surface.fields[key] as? String else { return }
            surface.set(key, to: new)
            surface.perform(node["action"])
        })
    }

    @ViewBuilder
    private func label(_ node: Payload) -> some View {
        let name = node.string("label")
        let icon = node.string("icon")
        if let base64 = node.string("artwork").split(separator: ",", maxSplits: 1).last,
           let data = Data(base64Encoded: String(base64)), let artwork = NSImage(data: data) {
            Image(nsImage: artwork).resizable().scaledToFit().frame(width: 14, height: 14)
        } else if !icon.isEmpty {
            let symbols = ["editor": "chevron.left.forwardslash.chevron.right", "group": "rectangle.3.group",
                           "sort": "arrow.up.arrow.down"]
            Image(systemName: symbols[icon] ?? icon)
        } else if node.bool("selected") {
            Label(name, systemImage: "checkmark")
        } else {
            Text(name)
        }
    }

    private func color(_ hex: String) -> Color {
        guard hex.count == 7, hex.first == "#", let rgb = UInt32(hex.dropFirst(), radix: 16) else {
            return .primary
        }
        return Color(red: Double((rgb >> 16) & 255) / 255, green: Double((rgb >> 8) & 255) / 255,
                     blue: Double(rgb & 255) / 255)
    }
}
