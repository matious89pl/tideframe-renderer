import AppKit

private struct Failure: LocalizedError {
    let errorDescription: String?
    init(_ message: String) { errorDescription = message }
}

// Drain both streams concurrently, keeping diagnostics out of the demo JSON.
private func run(_ executable: URL, _ arguments: [String]) async throws -> Data {
    try await Task.detached {
        let process = Process()
        let output = Pipe(), errors = Pipe()
        process.executableURL = executable
        process.arguments = arguments
        process.standardInput = FileHandle.nullDevice
        process.standardOutput = output
        process.standardError = errors
        try process.run()
        let diagnostics = Task.detached { errors.fileHandleForReading.readDataToEndOfFile() }
        let data = output.fileHandleForReading.readDataToEndOfFile()
        process.waitUntilExit()
        let message = String(decoding: await diagnostics.value, as: UTF8.self)
            .trimmingCharacters(in: .whitespacesAndNewlines)
        guard process.terminationStatus == 0 else {
            throw Failure(message.isEmpty ? "The command exited with status \(process.terminationStatus)." : message)
        }
        return data
    }.value
}

@MainActor
private final class Installer: NSObject, NSApplicationDelegate {
    private let window = NSWindow(contentRect: .zero, styleMask: [.titled, .closable], backing: .buffered, defer: false)
    private let heading = NSTextField(labelWithString: "Make your first clip")
    private let detail = NSTextField(wrappingLabelWithString:
        "Install the renderer in ~/.local/bin.\nSave a four-second video, preview and editable scene in ~/Movies/Tideframe.")
    private let field = NSStackView()
    private let title = NSTextField(string: "Hello Motion")
    private let cancel = NSButton(title: "Cancel", target: nil, action: #selector(NSApplication.terminate(_:)))
    private let install = NSButton(title: "Install Only", target: nil, action: #selector(start(_:)))
    private let demo = NSButton(title: "Install & Make Clip", target: nil, action: #selector(start(_:)))
    private let spinner = NSProgressIndicator()
    private var selection: URL?
    private var busy = false

    func applicationDidFinishLaunching(_ notification: Notification) {
        let menu = NSMenu()
        let app = NSMenu()
        menu.addItem(withTitle: "", action: nil, keyEquivalent: "").submenu = app
        app.addItem(withTitle: "Quit Install Tideframe", action: #selector(NSApplication.terminate(_:)), keyEquivalent: "q")
        let edit = NSMenu(title: "Edit")
        menu.addItem(withTitle: "Edit", action: nil, keyEquivalent: "").submenu = edit
        edit.addItem(withTitle: "Cut", action: #selector(NSText.cut(_:)), keyEquivalent: "x")
        edit.addItem(withTitle: "Copy", action: #selector(NSText.copy(_:)), keyEquivalent: "c")
        edit.addItem(withTitle: "Paste", action: #selector(NSText.paste(_:)), keyEquivalent: "v")
        edit.addItem(withTitle: "Select All", action: #selector(NSText.selectAll(_:)), keyEquivalent: "a")
        NSApp.mainMenu = menu

        let icon = NSImageView(image: NSApp.applicationIconImage)
        icon.imageScaling = .scaleProportionallyUpOrDown
        heading.font = .boldSystemFont(ofSize: 19)
        detail.preferredMaxLayoutWidth = 350
        detail.isSelectable = true
        let intro = NSStackView(views: [heading, detail])
        intro.orientation = .vertical
        intro.alignment = .leading
        let header = NSStackView(views: [icon, intro])
        header.spacing = 16

        let label = NSTextField(labelWithString: "Clip title")
        label.alignment = .right
        title.setAccessibilityLabel(label.stringValue)
        title.placeholderString = "Hello Motion"
        title.lineBreakMode = .byTruncatingTail
        title.setContentHuggingPriority(.defaultLow, for: .horizontal)
        title.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        field.addArrangedSubview(label)
        field.addArrangedSubview(title)
        field.distribution = .fill
        field.spacing = 16
        spinner.style = .spinning
        spinner.controlSize = .small
        spinner.isDisplayedWhenStopped = false
        cancel.keyEquivalent = "\u{1b}"
        cancel.target = NSApp
        install.target = self
        demo.target = self
        demo.keyEquivalent = "\r"
        let buttons = NSStackView(views: [spinner, NSView(), cancel, install, demo])
        buttons.distribution = .fill
        let stack = NSStackView(views: [header, field, buttons])
        stack.orientation = .vertical
        stack.alignment = .leading
        stack.spacing = 20
        stack.edgeInsets = NSEdgeInsets(top: 20, left: 24, bottom: 20, right: 24)
        NSLayoutConstraint.activate([
            icon.widthAnchor.constraint(equalToConstant: 72),
            icon.heightAnchor.constraint(equalToConstant: 72),
            label.widthAnchor.constraint(equalTo: icon.widthAnchor),
            detail.widthAnchor.constraint(equalToConstant: 350),
            field.widthAnchor.constraint(equalTo: header.widthAnchor),
            buttons.widthAnchor.constraint(equalTo: header.widthAnchor)
        ])
        window.title = "Install Tideframe"
        window.isReleasedWhenClosed = false
        window.setContentSize(stack.fittingSize)
        window.contentView = stack
        window.center()
        window.makeKeyAndOrderFront(nil)
        if #available(macOS 14, *) { NSApp.activate() } else { NSApp.activate(ignoringOtherApps: true) }
    }

    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool { true }
    func applicationShouldTerminate(_ sender: NSApplication) -> NSApplication.TerminateReply {
        busy ? .terminateCancel : .terminateNow
    }

    private func setBusy(_ value: Bool) {
        busy = value
        [cancel, install, demo].forEach { $0.isEnabled = !value }
        title.isEnabled = !value
        window.standardWindowButton(.closeButton)?.isEnabled = !value
        if value { spinner.startAnimation(nil) } else { spinner.stopAnimation(nil) }
    }

    @objc private func start(_ sender: NSButton) {
        guard !busy else { return }
        if let selection {
            NSWorkspace.shared.activateFileViewerSelecting([selection])
            return
        }
        let makeClip = sender === demo
        let text = title.stringValue.trimmingCharacters(in: .whitespacesAndNewlines)
        let clipTitle = text.isEmpty ? "Hello Motion" : text
        if makeClip && (clipTitle.unicodeScalars.count > 24 || clipTitle.contains("*") ||
            clipTitle.rangeOfCharacter(from: .controlCharacters) != nil) {
            showError("Check the clip title", "Use 1 to 24 printable characters on one line without *.")
            return
        }

        setBusy(true)
        heading.stringValue = "Installing Tideframe…"
        Task {
            defer { setBusy(false) }
            do {
                guard let script = Bundle.main.url(forResource: "install-cli", withExtension: "sh"),
                      let home = ProcessInfo.processInfo.environment["HOME"], home.hasPrefix("/") else {
                    throw Failure("Could not locate the installer or your home folder.")
                }
                let cli = URL(fileURLWithPath: home).appendingPathComponent(".local/bin/tideframe")
                _ = try await run(URL(fileURLWithPath: "/bin/bash"), [script.path])
                selection = cli
                if makeClip {
                    heading.stringValue = "Making your clip…"
                    let data = try await run(cli, ["demo", "--", clipTitle])
                    struct Result: Decodable { let video: String }
                    let video = try JSONDecoder().decode(Result.self, from: data).video
                    guard video.hasPrefix("/"), FileManager.default.fileExists(atPath: video) else {
                        throw Failure("Could not locate the exported video.")
                    }
                    selection = URL(fileURLWithPath: video)
                }
            } catch {
                let reason = selection == nil ? "Couldn’t install Tideframe" : "Tideframe installed, but the clip failed"
                selection = nil
                showError(reason, error.localizedDescription)
            }
            guard let selection else {
                heading.stringValue = "Make your first clip"
                return
            }
            if selection.pathExtension == "mp4" {
                heading.stringValue = "Your clip is ready"
                let folder = selection.deletingLastPathComponent().lastPathComponent
                detail.stringValue = "Your MP4, preview and editable scene are in\n~/Movies/Tideframe/\(folder)."
            } else {
                heading.stringValue = "Tideframe is installed"
                detail.stringValue = "Make a clip by running this in Terminal\n~/.local/bin/tideframe demo"
            }
            field.isHidden = true
            install.isHidden = true
            cancel.title = "Done"
            demo.title = "Show in Finder"
            if let content = window.contentView { window.setContentSize(content.fittingSize) }
        }
    }

    private func showError(_ reason: String, _ message: String) {
        let alert = NSAlert()
        alert.alertStyle = .warning
        alert.messageText = reason
        alert.informativeText = message
        alert.beginSheetModal(for: window)
    }
}

MainActor.assumeIsolated {
    let app = NSApplication.shared
    app.setActivationPolicy(.regular)
    let installer = Installer()
    app.delegate = installer
    withExtendedLifetime(installer) { app.run() }
}
