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
                let children = node["children"] as? [Payload] ?? []
                Group {
                    if let favorites = children.first, favorites.string("kind") == "favoriteList" {
                        FavoritesView(surface: surface, definition: favorites)
                    } else {
                        SurfaceView(surface: surface, page: node)
                    }
                }
                .id(page.id)
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .navigationTitle(page.title)
            }
        }
        .navigationSplitViewStyle(.balanced)
        .sheet(item: Binding(get: { surface.editor }, set: { new in
            if new == nil, let editor = surface.editor {
                editor.perform(editor.definition["close"])
            } else {
                surface.editor = new
            }
        })) { editor in
            SettingsEditorView(editor: editor)
        }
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

private struct SettingsEditorView: View {
    @ObservedObject var editor: Surface

    var body: some View {
        VStack(spacing: 0) {
            Text(editor.title)
                .font(.title3.weight(.semibold))
                .accessibilityAddTraits(.isHeader)
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.horizontal, 24)
                .padding(.top, 20)
            SurfaceView(surface: editor, showsNotice: false)
            Divider()
            if !editor.message.isEmpty {
                Label(editor.message, systemImage: "exclamationmark.circle")
                    .foregroundStyle(editor.failed ? Color.red : Color.secondary)
                    .textSelection(.enabled)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(.horizontal, 24)
                    .padding(.top, 12)
            }
            HStack(spacing: 8) {
                Spacer()
                if let cancel = editor.definition["cancel"] as? Payload {
                    Button(cancel.string("label")) { editor.perform(cancel["action"]) }
                        .keyboardShortcut(.cancelAction)
                }
                if let primary = editor.definition["primary"] as? Payload {
                    Button(primary.string("label")) { editor.perform(primary["action"]) }
                        .keyboardShortcut(.defaultAction)
                        .disabled(primary.bool("disabled"))
                }
            }
            .padding(16)
        }
        .frame(width: editor.id == "backup" ? 600 : 510,
               height: editor.id == "tool" ? 500 : (editor.id == "backup" ? 530 : 320))
    }
}

private struct FavoritesView: View {
    @ObservedObject var surface: Surface
    let definition: Payload

    private var items: [Payload] { definition["items"] as? [Payload] ?? [] }
    private var ids: [String] { items.map { $0.string("id") } }

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            if items.count > 1 {
                Text(definition.string("hint"))
                    .foregroundStyle(.secondary)
                    .padding(.horizontal, 24)
            }
            if items.isEmpty {
                Text(definition.string("empty"))
                    .foregroundStyle(.secondary)
                    .padding(.horizontal, 24)
                Spacer()
            } else {
                List {
                    ForEach(ids, id: \.self) { id in
                        if let index = ids.firstIndex(of: id) {
                            let item = items[index]
                            HStack {
                                if items.count > 1 {
                                    Image(systemName: "line.3.horizontal")
                                        .foregroundStyle(.tertiary)
                                        .accessibilityHidden(true)
                                }
                                VStack(alignment: .leading, spacing: 3) {
                                    Text(item.string("name")).fontWeight(.medium)
                                    Text(item.string("path"))
                                        .font(.callout)
                                        .foregroundStyle(.secondary)
                                        .lineLimit(1)
                                        .truncationMode(.middle)
                                }
                                .help(item.string("path"))
                                Spacer()
                                Button { send("favoriteRemove", ["id": id]) } label: {
                                    Image(systemName: "star.fill")
                                }
                                .buttonStyle(.borderless)
                                .help(definition.string("remove"))
                                .accessibilityLabel(definition.string("remove"))
                            }
                            .padding(.vertical, 4)
                            .contextMenu {
                                Button(definition.string("up")) { move(id, -1) }.disabled(index == 0)
                                Button(definition.string("down")) { move(id, 1) }.disabled(index == items.count - 1)
                            }
                            .accessibilityAction(named: Text(definition.string("up"))) { move(id, -1) }
                            .accessibilityAction(named: Text(definition.string("down"))) { move(id, 1) }
                        }
                    }
                    .onMove { from, to in
                        var ordered = ids
                        ordered.move(fromOffsets: from, toOffset: to)
                        if ordered != ids { send("favoriteReorder", ordered) }
                    }
                }
                .listStyle(.inset)
                .accessibilityLabel(definition.string("label"))
            }
            if !surface.message.isEmpty {
                Text(surface.message)
                    .foregroundStyle(surface.failed ? Color.red : Color.secondary)
                    .padding(.horizontal, 24)
            }
            if definition.bool("changed") {
                HStack(spacing: 8) {
                    Spacer()
                    Button(definition.string("discard")) { send("discardFavorites") }
                    Button(definition.string("save")) { send("saveFavorites") }
                        .keyboardShortcut(.defaultAction)
                }
                .padding(.horizontal, 24)
            }
        }
        .padding(.vertical, 12)
    }

    private func move(_ id: String, _ offset: Int) { send("favoriteMove", ["id": id, "offset": offset] as Payload) }
    private func send(_ scope: String, _ payload: Any = NSNull()) {
        surface.perform(["scope": scope, "payload": payload] as Payload)
    }
}

struct SurfaceView: View {
    @ObservedObject var surface: Surface
    var page: Payload? = nil
    var showsNotice = true

    var body: some View {
        Form {
            if let page {
                let children = page["children"] as? [Payload] ?? []
                if children.contains(where: { $0.string("kind") == "section" }) {
                    controls(children)
                } else {
                    Section { controls(children) }
                }
            } else {
                controls(surface.nodes)
            }
            if showsNotice && !surface.message.isEmpty { notice }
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
        case "labeledField":
            return AnyView(VStack(alignment: .leading, spacing: 5) {
                Text(title).fontWeight(.medium)
                TextField("", text: binding(key, node: node))
                    .labelsHidden()
                    .textFieldStyle(.roundedBorder)
                    .frame(maxWidth: .infinity)
                    .accessibilityLabel(title)
                let hint = node.string("detail").isEmpty ? node.string("example") : node.string("detail")
                if !hint.isEmpty {
                    Text(hint).font(.callout).foregroundStyle(.secondary)
                }
            }.padding(.vertical, 3))
        case "disclosure":
            return AnyView(DisclosureGroup(title) { controls(items) })
        case "settingRow":
            return AnyView(LabeledContent {
                HStack(spacing: 8) {
                    controls(items)
                    if let menu = node["menu"] as? Payload {
                        Menu {
                            control(menu)
                        } label: { Image(systemName: "ellipsis.circle") }
                        .menuIndicator(.hidden)
                        .accessibilityLabel(node.string("menuLabel"))
                    }
                }
            } label: {
                HStack(spacing: 8) {
                    if !node.string("color").isEmpty {
                        Circle().fill(color(node.string("color"))).frame(width: 10, height: 10)
                    }
                    VStack(alignment: .leading, spacing: 3) {
                        Text(title)
                        if !node.string("detail").isEmpty {
                            Text(node.string("detail")).font(.callout).foregroundStyle(.secondary)
                        }
                    }
                }
            })
        case "swatches":
            return AnyView(VStack(alignment: .leading, spacing: 12) {
                HStack(spacing: 8) {
                    ForEach(node["presets"] as? [String] ?? [], id: \.self) { hex in
                        let selected = hex.caseInsensitiveCompare(currentColor(key, node: node)) == .orderedSame
                        Button {
                            surface.set(key, to: hex)
                        } label: {
                            Circle()
                                .fill(color(hex))
                                .frame(width: 25, height: 25)
                                .padding(3)
                                .overlay(Circle().strokeBorder(selected ? Color.accentColor : .clear, lineWidth: 2))
                        }
                        .buttonStyle(.plain)
                        .accessibilityLabel(hex)
                        .accessibilityAddTraits(selected ? .isSelected : [])
                    }
                }
                .accessibilityLabel(node.string("groupLabel"))
                ColorPicker(title, selection: colorBinding(key, node: node), supportsOpacity: false)
            }.padding(.vertical, 6))
        case "color":
            return AnyView(ColorPicker(title, selection: colorBinding(key, node: node), supportsOpacity: false))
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

    private func currentColor(_ key: String, node: Payload) -> String {
        let current = surface.fields[key] as? String ?? ""
        let display = node.string("displayColor")
        return current == node.string("value") && !display.isEmpty ? display : current
    }

    private func colorBinding(_ key: String, node: Payload) -> Binding<Color> {
        Binding(get: { color(currentColor(key, node: node)) }, set: { new in
            guard let rgb = NSColor(new).usingColorSpace(.sRGB) else { return }
            surface.set(key, to: String(format: "#%02X%02X%02X",
                Int((rgb.redComponent * 255).rounded()), Int((rgb.greenComponent * 255).rounded()),
                Int((rgb.blueComponent * 255).rounded())))
        })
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
