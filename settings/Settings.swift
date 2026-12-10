// The settings window. It only edits config.json; the background process applies it.
import AppKit
import SwiftUI

// MARK: - Model (same JSON the Rust agent reads; the keys are storage names, not labels)

struct Remap: Codable, Equatable {
    var button: Int
    var kind: String
    var effect: String
}

struct Profile: Codable, Equatable, Identifiable {
    var app: String
    var name: String
    var scroll_on = true
    var buttons_on = true
    var reverse_direction = false
    var id: String { app }
}

struct Config: Codable, Equatable {
    var enabled = true
    var language = "auto"
    var menu_bar_icon = true
    var open_at_login = true
    var buttons_on = true
    var scroll_on = true
    var check_for_updates = true
    var lock_pointer_during_drag = false
    var smoothness = 20.0
    var speed_level = 40.0
    var system_speed = false
    var reverse_direction = false
    var precise = false
    var mod_horizontal = 0
    var mod_swift = 1
    var mod_precise = 2
    var mod_zoom = 3
    var custom_pointer = false
    var tracking_speed = 1.0
    var no_acceleration = false
    var remaps = Config.preset(full: true)
    var profiles: [Profile] = []

    static func preset(full: Bool) -> [Remap] {
        let rows: [(Int, String, String)] = full
            ? [(4, "click", "Back"), (4, "drag", "Spaces & Mission Control"), (4, "scroll", "Desktop & Apps"),
               (5, "click", "Forward"), (5, "drag", "Scroll & Navigate"), (5, "scroll", "Zoom In or Out")]
            : [(3, "click", "Mission Control"), (3, "double", "Apps"), (3, "hold", "Show Desktop"),
               (3, "drag", "Spaces & Mission Control")]
        return rows.map { Remap(button: $0.0, kind: $0.1, effect: $0.2) }
    }

    // Keys missing from the file keep their default.
    static func decode(_ data: Data) -> Config? {
        guard let base = try? JSONEncoder().encode(Config()),
              var merged = try? JSONSerialization.jsonObject(with: base) as? [String: Any],
              let file = try? JSONSerialization.jsonObject(with: data) as? [String: Any] else { return nil }
        merged.merge(file) { _, new in new }
        guard let joined = try? JSONSerialization.data(withJSONObject: merged) else { return nil }
        return try? JSONDecoder().decode(Config.self, from: joined)
    }
}

enum Page: String, CaseIterable, Identifiable {
    case home = "Home", wheel = "Wheel", gestures = "Gestures", cursor = "Cursor", apps = "Per App", about = "About"
    var id: String { rawValue }
    var icon: String {
        switch self {
        case .home: return "house"
        case .wheel: return "arrow.up.arrow.down.circle"
        case .gestures: return "hand.draw"
        case .cursor: return "cursorarrow.motionlines"
        case .apps: return "square.stack"
        case .about: return "info.circle"
        }
    }
}

@MainActor
final class Store: ObservableObject {
    static let url = FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent(".config/open-mac-mouse/config.json")

    @Published var cfg = Config() { didSet { if cfg != oldValue { save() } } }
    @Published var trusted = Store.agentWorking()
    @Published var newer: String?
    @Published var updating = false
    @Published var updateFailed = false
    // Window state lives here: the @State macro needs full Xcode, the command line tools lack it.
    @Published var page = Page.home
    @Published var button = 4
    private var timer: Timer?

    init() {
        if let data = try? Data(contentsOf: Store.url) {
            if let loaded = Config.decode(data) {
                _cfg = Published(initialValue: loaded)
            } else {
                // Never overwrite a file we could not read without keeping a copy.
                try? data.write(to: Store.url.appendingPathExtension("bak"))
            }
        }
        timer = Timer.scheduledTimer(withTimeInterval: 1, repeats: true) { [weak self] _ in
            // Publish only real changes: a redraw every second makes the pickers jump.
            MainActor.assumeIsolated {
                let now = Store.agentWorking()
                if self?.trusted != now { self?.trusted = now }
            }
        }
        if cfg.check_for_updates { Task { await checkForUpdate() } }
    }

    // This window's own permission says nothing: an agent from another copy may be the one without it.
    static func agentWorking() -> Bool {
        let file = url.deletingLastPathComponent().appendingPathComponent("agent.status")
        guard let text = try? String(contentsOf: file, encoding: .utf8), let pid = Int32(text) else { return false }
        return kill(pid, 0) == 0
    }

    private func save() {
        do {
            try FileManager.default.createDirectory(at: Store.url.deletingLastPathComponent(), withIntermediateDirectories: true)
            let encoder = JSONEncoder()
            encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
            try encoder.encode(cfg).write(to: Store.url, options: .atomic)
        } catch {
            NSLog("could not save settings: \(error)")
        }
    }

    private func checkForUpdate() async {
        let api = URL(string: "https://api.github.com/repos/buenotty/open-mac-mouse/releases/latest")!
        guard let (data, _) = try? await URLSession.shared.data(from: api),
              let json = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
              let tag = json["tag_name"] as? String else { return }
        let version = tag.hasPrefix("v") ? String(tag.dropFirst()) : tag
        // Shown only if it looks like a version; the link opened is fixed.
        guard version.allSatisfy({ $0.isNumber || $0 == "." }) else { return }
        if version.compare(appVersion, options: .numeric) == .orderedDescending { newer = version }
    }

    func update(to version: String) async {
        updating = true
        do {
            try await Updater.install(version: version)
        } catch {
            NSLog("update failed: \(error)")
            updateFailed = true
            updating = false
        }
    }

    var portuguese: Bool {
        switch cfg.language {
        case "pt": return true
        case "en": return false
        default: return Locale.preferredLanguages.first?.hasPrefix("pt") ?? false
        }
    }

    func t(_ english: String) -> String { portuguese ? (portugueseText[english] ?? english) : english }

    /// The action for one gesture of one button; "" means none.
    func effect(_ button: Int, _ kind: String) -> Binding<String> {
        Binding(
            get: { self.cfg.remaps.first { $0.button == button && $0.kind == kind }?.effect ?? "" },
            set: { value in
                var list = self.cfg.remaps
                let at = list.firstIndex { $0.button == button && $0.kind == kind }
                if value.isEmpty {
                    if let at { list.remove(at: at) }
                } else if let at {
                    list[at].effect = value
                } else {
                    list.append(Remap(button: button, kind: kind, effect: value))
                }
                self.cfg.remaps = list
            })
    }
}

// MARK: - Update in place

/// Installs the latest release over this app. Only for a build signed with a certificate: the new app
/// must carry the same signature as this one, which also keeps the Accessibility permission.
enum Updater {
    private static var requirement: SecRequirement? {
        var code: SecStaticCode?
        var info: CFDictionary?
        var requirement: SecRequirement?
        guard SecStaticCodeCreateWithPath(Bundle.main.bundleURL as CFURL, [], &code) == errSecSuccess, let code,
              SecCodeCopySigningInformation(code, SecCSFlags(rawValue: kSecCSSigningInformation), &info) == errSecSuccess,
              (info as? [String: Any])?[kSecCodeInfoCertificates as String] != nil,
              SecCodeCopyDesignatedRequirement(code, [], &requirement) == errSecSuccess else { return nil }
        return requirement
    }

    static var possible: Bool {
        let path = Bundle.main.bundlePath
        return !path.hasPrefix("/Volumes/") && !path.contains("/AppTranslocation/") && requirement != nil
    }

    private static func run(_ tool: String, _ args: [String]) throws {
        let process = try Process.run(URL(fileURLWithPath: tool), arguments: args)
        process.waitUntilExit()
        if process.terminationStatus != 0 { throw CocoaError(.executableLoad) }
    }

    static func install(version: String) async throws {
        let url = URL(string: "https://github.com/buenotty/open-mac-mouse/releases/download/v\(version)/OpenMacMouse-\(version)-arm64.dmg")!
        let (dmg, response) = try await URLSession.shared.download(from: url)
        guard (response as? HTTPURLResponse)?.statusCode == 200 else { throw URLError(.badServerResponse) }
        let files = FileManager.default
        let work = try files.url(for: .itemReplacementDirectory, in: .userDomainMask,
                                 appropriateFor: Bundle.main.bundleURL, create: true)
        defer { try? files.removeItem(at: work) }
        let mount = work.appendingPathComponent("volume")
        try run("/usr/bin/hdiutil", ["attach", "-nobrowse", "-readonly", "-mountpoint", mount.path, dmg.path])
        defer { try? run("/usr/bin/hdiutil", ["detach", mount.path]) }
        let new = work.appendingPathComponent("Open Mac Mouse.app")
        try files.copyItem(at: mount.appendingPathComponent("Open Mac Mouse.app"), to: new)
        // The copy is what gets checked and installed, so nothing can change in between.
        var code: SecStaticCode?
        guard let requirement, SecStaticCodeCreateWithPath(new as CFURL, [], &code) == errSecSuccess, let code,
              SecStaticCodeCheckValidity(code, SecCSFlags(rawValue: kSecCSStrictValidate | kSecCSCheckNestedCode), requirement) == errSecSuccess
        else { throw CocoaError(.executableNotLoadable) }
        _ = try files.replaceItemAt(Bundle.main.bundleURL, withItemAt: new)
    }
}

let appVersion = Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "dev"

// What each stored action is called on screen.
let actionNames: [String: String] = [
    "Application Windows": "This App's Windows", "Show Desktop": "Peek at Desktop", "Apps": "App Launcher",
    "Move Left a Space": "Previous Desktop", "Move Right a Space": "Next Desktop", "Look Up": "Define Word",
    "Primary Click": "Left Click", "Secondary Click": "Right Click", "Spaces & Mission Control": "Desktop Navigator",
    "Scroll & Navigate": "Grab & Pan", "Desktop & Apps": "Launcher / Desktop", "Zoom In or Out": "Magnify",
    "Move Between Spaces": "Flip Desktops",
]

// MARK: - Look

/// Plain window background: the glass cards carry the look, not the backdrop.
struct Backdrop: View {
    var body: some View {
        Color(nsColor: .windowBackgroundColor)
            .ignoresSafeArea()
            .accessibilityHidden(true)
    }
}

struct Glass: ViewModifier {
    var radius: CGFloat = 22
    func body(content: Content) -> some View {
        if #available(macOS 26.0, *) {
            content.glassEffect(.regular, in: .rect(cornerRadius: radius))
        } else {
            content.background(.ultraThinMaterial, in: RoundedRectangle(cornerRadius: radius))
        }
    }
}

struct Card<Content: View>: View {
    var title: String?
    @ViewBuilder var content: Content

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            if let title { Text(title).font(.headline) }
            content
        }
        .padding(18)
        .frame(maxWidth: .infinity, alignment: .leading)
        .modifier(Glass())
    }
}

struct Row: View {
    let title: String
    var note: String?
    @Binding var on: Bool

    var body: some View {
        HStack(spacing: 12) {
            VStack(alignment: .leading, spacing: 2) {
                Text(title)
                if let note { Text(note).font(.caption).foregroundStyle(.secondary) }
            }
            Spacer()
            Toggle(title, isOn: $on).toggleStyle(.switch).labelsHidden()
        }
    }
}

// MARK: - Pages

struct Home: View {
    @EnvironmentObject var s: Store

    var body: some View {
        Card {
            HStack(spacing: 18) {
                Image(nsImage: NSApp.applicationIconImage).resizable().frame(width: 76, height: 76).accessibilityHidden(true)
                VStack(alignment: .leading, spacing: 4) {
                    Text("Open Mac Mouse").font(.title.bold())
                    Label(s.t(!s.trusted ? "Needs permission" : s.cfg.enabled ? "Running" : "Paused"), systemImage: "circle.fill")
                        .foregroundStyle(!s.trusted ? .orange : s.cfg.enabled ? .green : .secondary)
                }
                Spacer()
                // Shown as off until macOS allows it, without overwriting the saved choice.
                Toggle(s.t("Power"), isOn: s.trusted ? $s.cfg.enabled : .constant(false))
                    .toggleStyle(.switch).controlSize(.large).labelsHidden().disabled(!s.trusted)
            }
            if s.trusted {
                Text(s.t("Close this window whenever you like; it keeps working.")).font(.callout).foregroundStyle(.secondary)
            }
        }
        if !s.trusted { Permission() }
        // Run from the disk image: it dies on eject and the login item is never written.
        if Bundle.main.bundlePath.hasPrefix("/Volumes/") || Bundle.main.bundlePath.contains("/AppTranslocation/") {
            Card(title: s.t("Move it to Applications")) {
                Text(s.t("It is running from the disk image, so it stops when the disk is ejected and cannot start with the Mac. Quit it, drag it to Applications and open it from there."))
            }
        }
        if let v = s.newer {
            Card {
                HStack {
                    Label("\(s.t("New version:")) \(v)", systemImage: "arrow.down.circle.fill")
                    Spacer()
                    if s.updating {
                        ProgressView().controlSize(.small)
                    } else if Updater.possible && !s.updateFailed {
                        // The agent sees the new file and restarts itself and this window.
                        Button(s.t("Update now")) { Task { await s.update(to: v) } }.buttonStyle(.borderedProminent)
                    } else {
                        Link(s.t("Download"), destination: URL(string: "https://github.com/buenotty/open-mac-mouse/releases/latest")!)
                    }
                }
            }
        }
        Card {
            Row(title: s.t("Fluid wheel"), note: s.t("Gliding scroll for any mouse wheel"), on: $s.cfg.scroll_on)
            Divider()
            Row(title: s.t("Button gestures"), note: s.t("Give the middle and side buttons a job"), on: $s.cfg.buttons_on)
        }
        Card {
            Row(title: s.t("Start with the Mac"), on: $s.cfg.open_at_login)
            Divider()
            Row(title: s.t("Menu bar icon"), note: s.t("Hidden? Open the app again to get this window."), on: $s.cfg.menu_bar_icon)
            Divider()
            Row(title: s.t("Look for updates"), note: s.t("Asks GitHub when this window opens"), on: $s.cfg.check_for_updates)
            Divider()
            HStack {
                Text(s.t("Language"))
                Spacer()
                Picker(s.t("Language"), selection: $s.cfg.language) {
                    Text(s.t("Automatic")).tag("auto")
                    Text("English").tag("en")
                    Text("Português").tag("pt")
                }
                .labelsHidden().fixedSize()
            }
        }
    }
}

struct Permission: View {
    @EnvironmentObject var s: Store

    var body: some View {
        Card(title: s.t("One permission to go")) {
            Text(s.t("macOS needs your OK before an app can change the mouse. Turn Open Mac Mouse on under Privacy & Security > Accessibility."))
            Text(s.t("Stuck after an update? Remove it from that list and add it again.")).font(.caption).foregroundStyle(.secondary)
            HStack {
                Button(s.t("Request access")) {
                    _ = AXIsProcessTrustedWithOptions(["AXTrustedCheckOptionPrompt": true] as CFDictionary)
                }
                .buttonStyle(.borderedProminent)
                Button(s.t("Open System Settings")) {
                    NSWorkspace.shared.open(URL(string: "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility")!)
                }
            }
        }
    }
}

/// How one wheel tick glides, with the same formula as the engine.
struct GlideCurve: View {
    let glide: Double

    var body: some View {
        Canvas { context, size in
            // Same drag model as the engine (src/engine.rs: drag, add_distance, glide_step) for one 120 px tick.
            let points: [(Double, Double)] = [(1, 90), (33, 60), (66, 40), (100, 18)]
            let g = min(max(glide, 1), 100)
            let i = points.lastIndex { $0.0 <= g } ?? 0
            let (a, b) = (points[i], points[min(i + 1, points.count - 1)])
            let c = b.0 == a.0 ? a.1 : a.1 + (b.1 - a.1) * (g - a.0) / (b.0 - a.0)
            let (e, q, distance) = (0.7, 1.3 / 0.3, 120.0)
            let xs = pow(30.0, 1 - e)
            let total = { (x: Double) in (pow(x, q) - pow(xs, q)) / ((2 - e) * c) }
            var x = pow(distance * (2 - e) * c + pow(xs, q), 1 / q)
            var line = Path()
            line.move(to: CGPoint(x: 0, y: size.height))
            for step in 0...120 {
                let time = Double(step) / 120 * 0.8 // seconds shown
                let done = glide < 1 ? 1 : 1 - max(total(x), 0) / distance
                line.addLine(to: CGPoint(x: size.width * time / 0.8, y: size.height - (size.height - 4) * done))
                x = max(x - (1 - e) * c * (0.8 / 120), xs)
            }
            context.stroke(line, with: .color(.accentColor), style: StrokeStyle(lineWidth: 3, lineCap: .round))
        }
        .frame(height: 70)
        .accessibilityHidden(true)
    }
}

struct Level: View {
    let title: String
    let readout: String
    @Binding var value: Double
    var range: ClosedRange<Double> = 0...100

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            HStack {
                Text(title)
                Spacer()
                Text(readout).monospacedDigit().foregroundStyle(.secondary)
            }
            Slider(value: $value, in: range) { Text(title) }.labelsHidden()
        }
    }
}

struct Wheel: View {
    @EnvironmentObject var s: Store
    let keys = ["⇧ Shift", "⌃ Control", "⌥ Option", "⌘ Command"]

    func shortcut(_ title: String, _ value: Binding<Int>) -> some View {
        HStack {
            Text(title)
            Spacer()
            Picker(title, selection: value) {
                ForEach(0..<4, id: \.self) { Text(keys[$0]).tag($0) }
            }
            .labelsHidden().fixedSize()
        }
    }

    var body: some View {
        Card(title: s.t("Motion")) {
            GlideCurve(glide: s.cfg.smoothness)
            Level(title: s.t("Glide"), readout: s.cfg.smoothness < 1 ? s.t("Off") : "\(Int(s.cfg.smoothness))", value: $s.cfg.smoothness)
            Level(title: s.t("Reach"), readout: "\(Int(s.cfg.speed_level))", value: $s.cfg.speed_level).disabled(s.cfg.system_speed)
            Row(title: s.t("Follow the macOS reach"), on: $s.cfg.system_speed)
        }
        Card {
            Row(title: s.t("Flip wheel direction"), note: s.t("Mouse only; your trackpad stays as it is"), on: $s.cfg.reverse_direction)
            Divider()
            Row(title: s.t("Fine steps"), note: s.t("Short, exact movement on every notch"), on: $s.cfg.precise)
        }
        Card(title: s.t("Key + wheel")) {
            shortcut(s.t("Sideways"), $s.cfg.mod_horizontal)
            shortcut(s.t("Turbo"), $s.cfg.mod_swift)
            shortcut(s.t("Fine steps"), $s.cfg.mod_precise)
            shortcut(s.t("Magnify"), $s.cfg.mod_zoom)
        }
    }
}

struct Gestures: View {
    @EnvironmentObject var s: Store
    static let taps = ["Back", "Forward", "Mission Control", "Application Windows", "Show Desktop", "Apps",
                       "Move Left a Space", "Move Right a Space", "Look Up", "Primary Click", "Secondary Click", "Middle Click"]
    let gestures: [(kind: String, title: String, icon: String, effects: [String])] = [
        ("click", "Tap", "cursorarrow.click", Gestures.taps),
        ("double", "Double tap", "cursorarrow.click.2", Gestures.taps),
        ("hold", "Long press", "timer", Gestures.taps),
        ("drag", "Press + move", "arrow.up.and.down.and.arrow.left.and.right", ["Spaces & Mission Control", "Scroll & Navigate"]),
        ("scroll", "Press + wheel", "digitalcrown.arrow.clockwise", ["Desktop & Apps", "Zoom In or Out", "Move Between Spaces"]),
    ]

    var body: some View {
        Picker(s.t("Button"), selection: $s.button) {
            Text(s.t("Wheel button")).tag(3)
            ForEach(4...8, id: \.self) { Text("\(s.t("Side")) \($0)").tag($0) }
        }
        .pickerStyle(.segmented).labelsHidden()
        .frame(maxWidth: .infinity)
        Card {
            ForEach(gestures, id: \.kind) { gesture in
                HStack {
                    Label(s.t(gesture.title), systemImage: gesture.icon)
                    Spacer()
                    Picker(s.t(gesture.title), selection: s.effect(s.button, gesture.kind)) {
                        Text(s.t("Nothing")).tag("")
                        ForEach(gesture.effects, id: \.self) { Text(s.t(actionNames[$0] ?? $0)).tag($0) }
                    }
                    .labelsHidden().frame(width: 230, alignment: .trailing)
                }
                if gesture.kind != "scroll" { Divider() }
            }
        }
        Card {
            Row(title: s.t("Freeze cursor while moving"), on: $s.cfg.lock_pointer_during_drag)
            Divider()
            HStack {
                Text(s.t("Start from a preset"))
                Spacer()
                Button(s.t("Simple mouse")) { s.cfg.remaps = Config.preset(full: false) }
                Button(s.t("Side-button mouse")) { s.cfg.remaps = Config.preset(full: true) }
            }
        }
    }
}

struct Cursor: View {
    @EnvironmentObject var s: Store

    var body: some View {
        Card {
            Row(title: s.t("Custom cursor speed"), note: s.t("Off: macOS decides"), on: $s.cfg.custom_pointer)
            Divider()
            Group {
                Row(title: s.t("Raw movement"), note: s.t("No acceleration"), on: $s.cfg.no_acceleration)
                Level(title: s.t("Cursor speed"), readout: String(format: "%.2f", s.cfg.tracking_speed),
                      value: $s.cfg.tracking_speed, range: 0...3)
                    .disabled(s.cfg.no_acceleration)
            }
            .disabled(!s.cfg.custom_pointer)
        }
        Text(s.t("Mice only. Quitting gives macOS its own value back.")).font(.caption).foregroundStyle(.secondary)
    }
}

struct PerApp: View {
    @EnvironmentObject var s: Store

    var running: [NSRunningApplication] {
        NSWorkspace.shared.runningApplications
            .filter { app in
                app.activationPolicy == .regular && app.bundleIdentifier != Bundle.main.bundleIdentifier
                    && !s.cfg.profiles.contains { $0.app == app.bundleIdentifier }
            }
            .sorted { ($0.localizedName ?? "").localizedCaseInsensitiveCompare($1.localizedName ?? "") == .orderedAscending }
    }

    var body: some View {
        HStack {
            Text(s.t("Rules that apply while an app is in front."))
            Spacer()
            Menu(s.t("New rule")) {
                ForEach(running, id: \.processIdentifier) { app in
                    Button(app.localizedName ?? "?") {
                        if let id = app.bundleIdentifier {
                            s.cfg.profiles.append(Profile(app: id, name: app.localizedName ?? id, reverse_direction: s.cfg.reverse_direction))
                        }
                    }
                }
            }
            .fixedSize()
        }
        if s.cfg.profiles.isEmpty {
            Card { Label(s.t("No rules yet."), systemImage: "square.dashed") }
        }
        ForEach($s.cfg.profiles) { $profile in
            Card {
                HStack {
                    Text(profile.name).font(.headline).help(profile.app)
                    Spacer()
                    Button(role: .destructive) {
                        let id = profile.app
                        s.cfg.profiles.removeAll { $0.app == id }
                    } label: { Image(systemName: "trash") }
                    .accessibilityLabel(s.t("Remove"))
                }
                Row(title: s.t("Fluid wheel"), on: $profile.scroll_on)
                Row(title: s.t("Flip wheel direction"), on: $profile.reverse_direction)
                Row(title: s.t("Button gestures"), on: $profile.buttons_on)
            }
        }
    }
}

struct About: View {
    @EnvironmentObject var s: Store

    var body: some View {
        Card {
            VStack(spacing: 10) {
                Image(nsImage: NSApp.applicationIconImage).resizable().frame(width: 120, height: 120).accessibilityHidden(true)
                Text("Open Mac Mouse").font(.title.bold())
                Text("\(s.t("Version")) \(appVersion)").foregroundStyle(.secondary)
                Text(s.t("Free and open source."))
                Link("github.com/buenotty/open-mac-mouse", destination: URL(string: "https://github.com/buenotty/open-mac-mouse")!)
            }
            .frame(maxWidth: .infinity)
        }
    }
}

// MARK: - Window

struct Root: View {
    @EnvironmentObject var s: Store
    @Namespace private var tabSpace
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @Environment(\.colorScheme) private var scheme

    // A floating tab bar along the top. The highlight slides to the chosen tab, like a segmented control.
    var tabs: some View {
        HStack(spacing: 2) {
            ForEach(Page.allCases) { p in
                let on = s.page == p
                Button {
                    withAnimation(reduceMotion ? nil : .spring(response: 0.36, dampingFraction: 0.82)) { s.page = p }
                } label: {
                    Label(s.t(p.rawValue), systemImage: p.icon)
                        .labelStyle(.titleAndIcon)
                        .fontWeight(on ? .semibold : .regular)
                        .padding(.horizontal, 13).padding(.vertical, 7)
                        .foregroundStyle(on ? Color.primary : Color.secondary)
                        .background {
                            if on {
                                Capsule()
                                    .fill(Color.white.opacity(scheme == .dark ? 0.16 : 0.95))
                                    .shadow(color: .black.opacity(0.12), radius: 3, y: 1)
                                    .matchedGeometryEffect(id: "selected", in: tabSpace)
                            }
                        }
                        .contentShape(Capsule())
                }
                .buttonStyle(.plain)
                .accessibilityAddTraits(on ? .isSelected : [])
            }
        }
        .padding(4)
        .modifier(Glass(radius: 24))
    }

    var body: some View {
        ZStack {
            Backdrop()
            VStack(spacing: 0) {
                tabs.padding(.top, 8)
                ScrollView {
                    VStack(alignment: .leading, spacing: 16) {
                        switch s.page {
                        case .home: Home()
                        case .wheel: Wheel()
                        case .gestures: Gestures()
                        case .cursor: Cursor()
                        case .apps: PerApp()
                        case .about: About()
                        }
                    }
                    .id(s.page)
                    .transition(.opacity.combined(with: .offset(y: reduceMotion ? 0 : 6)))
                    .padding(24)
                    .frame(maxWidth: 680)
                    .frame(maxWidth: .infinity)
                }
                .scrollBounceBehavior(.basedOnSize)
            }
        }
        .frame(minWidth: 720, minHeight: 560)
    }
}

final class Delegate: NSObject, NSApplicationDelegate {
    func applicationDidFinishLaunching(_ notification: Notification) {
        // The bundle is a menu bar app (LSUIElement); the window process still needs a Dock presence.
        NSApp.setActivationPolicy(.regular)
        NSApp.activate()
    }

    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool { true }
}

@main
struct SettingsApp: App {
    @NSApplicationDelegateAdaptor(Delegate.self) private var delegate
    @StateObject private var store = Store()

    var body: some Scene {
        Window("Open Mac Mouse", id: "settings") {
            Root().environmentObject(store)
        }
        .windowStyle(.hiddenTitleBar)
        .defaultSize(width: 760, height: 640)
    }
}

let portugueseText: [String: String] = [
    "Home": "Início", "Wheel": "Roda", "Gestures": "Gestos", "Cursor": "Cursor", "Per App": "Por app", "About": "Sobre",
    "Needs permission": "Falta permissão", "Running": "Funcionando", "Paused": "Pausado", "Power": "Ligar",
    "Close this window whenever you like; it keeps working.": "Pode fechar a janela; continua funcionando.",
    "New version:": "Nova versão:", "Download": "Baixar", "Update now": "Atualizar agora",
    "Fluid wheel": "Roda fluida", "Gliding scroll for any mouse wheel": "Rolagem que desliza em qualquer mouse",
    "Button gestures": "Gestos dos botões", "Give the middle and side buttons a job": "Dê função ao botão do meio e aos laterais",
    "Start with the Mac": "Iniciar com o Mac", "Menu bar icon": "Ícone na barra de menus",
    "Hidden? Open the app again to get this window.": "Escondido? Abra o app de novo para ver esta janela.",
    "Look for updates": "Buscar atualizações", "Asks GitHub when this window opens": "Consulta o GitHub ao abrir a janela",
    "Language": "Idioma", "Automatic": "Automático",
    "One permission to go": "Falta uma permissão",
    "Move it to Applications": "Mova para Aplicativos",
    "It is running from the disk image, so it stops when the disk is ejected and cannot start with the Mac. Quit it, drag it to Applications and open it from there.": "Ele está rodando de dentro do DMG: para quando o disco é ejetado e não inicia com o Mac. Encerre, arraste para Aplicativos e abra de lá.",
    "macOS needs your OK before an app can change the mouse. Turn Open Mac Mouse on under Privacy & Security > Accessibility.":
        "O macOS precisa da sua autorização para um app alterar o mouse. Ligue o Open Mac Mouse em Privacidade e Segurança > Acessibilidade.",
    "Stuck after an update? Remove it from that list and add it again.": "Travou depois de atualizar? Remova da lista e adicione de novo.",
    "Request access": "Pedir acesso", "Open System Settings": "Abrir Ajustes do Sistema",
    "Motion": "Movimento", "Glide": "Deslize", "Reach": "Alcance", "Off": "Desligado", "Follow the macOS reach": "Usar o alcance do macOS",
    "Flip wheel direction": "Inverter a roda", "Mouse only; your trackpad stays as it is": "Só no mouse; o trackpad fica como está",
    "Fine steps": "Passo fino", "Short, exact movement on every notch": "Movimento curto e exato a cada clique da roda",
    "Key + wheel": "Tecla + roda", "Sideways": "De lado", "Turbo": "Turbo", "Magnify": "Lupa",
    "Button": "Botão", "Wheel button": "Botão da roda", "Side": "Lateral", "Nothing": "Nada",
    "Tap": "Toque", "Double tap": "Toque duplo", "Long press": "Pressão longa", "Press + move": "Pressionar + mover", "Press + wheel": "Pressionar + roda",
    "Back": "Voltar", "Forward": "Avançar", "Mission Control": "Mission Control", "This App's Windows": "Janelas deste app",
    "Peek at Desktop": "Espiar a Mesa", "App Launcher": "Lançador de apps", "Previous Desktop": "Mesa anterior", "Next Desktop": "Próxima mesa",
    "Define Word": "Definir palavra", "Left Click": "Clique esquerdo", "Right Click": "Clique direito", "Middle Click": "Clique do meio",
    "Desktop Navigator": "Navegador de mesas", "Grab & Pan": "Arrastar a tela", "Launcher / Desktop": "Lançador / Mesa", "Flip Desktops": "Alternar mesas",
    "Freeze cursor while moving": "Congelar o cursor ao mover", "Start from a preset": "Começar de um modelo",
    "Simple mouse": "Mouse simples", "Side-button mouse": "Mouse com laterais",
    "Custom cursor speed": "Velocidade própria do cursor", "Off: macOS decides": "Desligado: o macOS decide",
    "Raw movement": "Movimento puro", "No acceleration": "Sem aceleração", "Cursor speed": "Velocidade do cursor",
    "Mice only. Quitting gives macOS its own value back.": "Só em mouses. Ao encerrar, o macOS volta ao valor dele.",
    "Rules that apply while an app is in front.": "Regras que valem enquanto um app está na frente.",
    "New rule": "Nova regra", "No rules yet.": "Nenhuma regra ainda.", "Remove": "Remover",
    "Version": "Versão", "Free and open source.": "Gratuito e de código aberto.",
]
