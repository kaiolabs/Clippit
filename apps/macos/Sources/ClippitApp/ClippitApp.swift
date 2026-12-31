import AppKit
import ApplicationServices
import ClippitDesktop
import ClippitIPC
import SwiftUI

private final class HistoryPanel: NSPanel {
    override var canBecomeKey: Bool { true }
    override var canBecomeMain: Bool { false }
}

@MainActor
final class AppDelegate: NSObject, NSApplicationDelegate, NSMenuDelegate, NSWindowDelegate {
    private let model = HistoryModel()
    private let launcher = LauncherModel()
    private let ai = AIModel()
    private let ocr = OCRModel()
    private var workspace: NSWindow?
    private var statusItem: NSStatusItem?
    private var panel: HistoryPanel?
    private var preferences: NSWindow?
    private var shortcut: GlobalHotKey?
    private var appLock: ApplicationLock?
    private var timer: Timer?
    private var observers: [(NotificationCenter, NSObjectProtocol)] = []
    private var previousApp: NSRunningApplication?
    private var usingSelection = false
    private var terminating = false
    private let captureMenu = NSMenuItem(title: "Ativar captura", action: #selector(toggleCapture), keyEquivalent: "")

    func applicationDidFinishLaunching(_ notification: Notification) {
        NSApp.setActivationPolicy(.accessory)
        do {
            appLock = try ApplicationLock(socketPath: model.service.client.socketPath)
        } catch {
            let alert = NSAlert()
            alert.messageText = "Clippit não iniciou"
            alert.informativeText = error.localizedDescription
            alert.runModal()
            NSApp.terminate(nil)
            return
        }
        makeMenu()
        model.onSuspend = { [weak self] in
            self?.hidePanel()
            self?.workspace?.orderOut(nil)
            self?.ai.cancel()
            self?.ocr.cancel()
            self?.launcher.stop()
        }
        observeSession()
        do {
            shortcut = try GlobalHotKey { [weak self] in self?.togglePanel() }
            try shortcut?.register(model.shortcut)
        } catch {
            model.shortcutIssue = "Atalho indisponível. Escolha outro em Configurações."
        }
        timer = Timer.scheduledTimer(withTimeInterval: 0.25, repeats: true) { [weak self] _ in
            Task { @MainActor in await self?.model.poll() }
        }
        Task { await model.connect() }
        openWorkspace()
    }

    private func makeMenu() {
        let item = NSStatusBar.system.statusItem(withLength: NSStatusItem.variableLength)
        item.button?.image = NSImage(systemSymbolName: "doc.on.clipboard", accessibilityDescription: "Clippit")
        item.button?.toolTip = "Clippit — aplicativos, texto e histórico"
        let menu = NSMenu()
        menu.autoenablesItems = false
        menu.delegate = self
        let main = NSMenuItem(title: "Abrir Clippit", action: #selector(openWorkspace), keyEquivalent: "")
        main.target = self
        menu.addItem(main)
        let history = NSMenuItem(title: "Abrir histórico", action: #selector(openHistory), keyEquivalent: "")
        history.target = self
        menu.addItem(history)
        captureMenu.target = self
        menu.addItem(captureMenu)
        menu.addItem(.separator())
        for (title, action) in [
            ("Configurações…", #selector(openPreferences)),
            ("Reconectar serviço", #selector(reconnect)),
            ("Sair do Clippit", #selector(quit)),
        ] {
            let entry = NSMenuItem(title: title, action: action, keyEquivalent: "")
            entry.target = self
            menu.addItem(entry)
        }
        item.menu = menu
        statusItem = item
    }

    func menuWillOpen(_ menu: NSMenu) {
        captureMenu.title = model.captureEnabled ? "Pausar captura" : "Ativar captura"
        captureMenu.isEnabled = model.ready
    }

    @objc private func openHistory() { showPanel() }
    func applicationShouldHandleReopen(_ sender: NSApplication, hasVisibleWindows flag: Bool) -> Bool {
        openWorkspace()
        return true
    }
    @objc private func toggleCapture() { model.setCaptureEnabled(!model.captureEnabled) }
    @objc private func reconnect() { Task { await model.connect() } }
    @objc private func quit() { NSApp.terminate(nil) }

    @objc private func openWorkspace() {
        guard model.allowed else { return }
        if workspace == nil {
            let window = NSWindow(
                contentRect: NSRect(x: 0, y: 0, width: 880, height: 680),
                styleMask: [.titled, .closable, .miniaturizable, .resizable],
                backing: .buffered, defer: false
            )
            window.title = "Clippit"
            window.isReleasedWhenClosed = false
            window.contentView = NSHostingView(rootView: WorkspaceView(
                launcher: launcher, ai: ai, ocr: ocr, openHistory: { [weak self] in self?.showPanel() }
            ))
            window.center()
            workspace = window
        }
        launcher.reload()
        launcher.searchFiles()
        NSApp.activate(ignoringOtherApps: true)
        workspace?.makeKeyAndOrderFront(nil)
    }

    private func togglePanel() {
        if panel?.isVisible == true { hidePanel() } else { showPanel() }
    }

    private func showPanel() {
        guard model.allowed else { return }
        let frontmost = NSWorkspace.shared.frontmostApplication
        if frontmost?.processIdentifier != ProcessInfo.processInfo.processIdentifier {
            previousApp = frontmost
        }
        if panel == nil {
            let window = HistoryPanel(
                contentRect: NSRect(x: 0, y: 0, width: 640, height: 520),
                styleMask: [.titled, .closable, .fullSizeContentView], backing: .buffered, defer: false
            )
            window.title = "Histórico do Clippit"
            window.titleVisibility = .hidden
            window.titlebarAppearsTransparent = true
            window.isReleasedWhenClosed = false
            window.level = .floating
            window.hidesOnDeactivate = true
            window.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary]
            window.delegate = self
            window.contentView = NSHostingView(rootView: HistoryView(
                model: model,
                useSelection: { [weak self] paste in Task { await self?.useSelection(paste: paste) } },
                dismiss: { [weak self] in self?.hidePanel() }
            ))
            panel = window
        }
        panel?.center()
        NSApp.activate(ignoringOtherApps: true)
        panel?.makeKeyAndOrderFront(nil)
        model.panelOpen = true
        model.openSequence &+= 1
        model.refresh()
    }

    private func hidePanel() {
        panel?.orderOut(nil)
        model.panelOpen = false
    }

    func windowWillClose(_ notification: Notification) {
        if (notification.object as? NSWindow) === panel { model.panelOpen = false }
    }

    func applicationDidResignActive(_ notification: Notification) { hidePanel() }

    @objc private func openPreferences() {
        hidePanel()
        if preferences == nil {
            let window = NSWindow(
                contentRect: NSRect(x: 0, y: 0, width: 480, height: 480),
                styleMask: [.titled, .closable], backing: .buffered, defer: false
            )
            window.title = "Clippit — Configurações"
            window.isReleasedWhenClosed = false
            window.contentView = NSHostingView(rootView: PreferencesView(
                model: model,
                setShortcut: { [weak self] value in
                    guard let self, value != model.shortcut else { return }
                    do {
                        if shortcut == nil {
                            shortcut = try GlobalHotKey { [weak self] in self?.togglePanel() }
                        }
                        guard let shortcut else { throw ServiceError.startupFailed }
                        try shortcut.register(value)
                        model.saveShortcut(value)
                        model.shortcutIssue = nil
                    } catch { model.shortcutIssue = "Atalho já reservado por outro aplicativo. Escolha outro." }
                },
                requestAccessibility: {
                    // Valor da constante C, que o SDK expõe como global mutável incompatível com Swift 6.
                    let options = ["AXTrustedCheckOptionPrompt": true]
                    _ = AXIsProcessTrustedWithOptions(options as CFDictionary)
                }
            ))
            preferences = window
        }
        preferences?.center()
        NSApp.activate(ignoringOtherApps: true)
        preferences?.makeKeyAndOrderFront(nil)
    }

    private func useSelection(paste: Bool) async {
        guard !usingSelection, !model.loading, model.ready, model.allowed, panel?.isVisible == true,
              let id = model.selectedID, let monitor = model.monitor else { return }
        usingSelection = true
        defer { usingSelection = false }
        let target = previousApp
        let generation = model.sessionGeneration
        do {
            let entry = try await model.service.client.entry(id: id)
            guard model.allowed, generation == model.sessionGeneration,
                  panel?.isVisible == true, model.selectedID == id else { return }
            try monitor.copy(entry)
            hidePanel()
            if let target, !target.isTerminated {
                target.activate()
                if paste {
                    guard AXIsProcessTrusted() else {
                        model.message = "Copiado. Cole com ⌘V ou permita colagem em Configurações."
                        return
                    }
                    for _ in 0..<20 {
                        if NSWorkspace.shared.frontmostApplication?.processIdentifier == target.processIdentifier { break }
                        try await Task.sleep(for: .milliseconds(25))
                    }
                    guard model.allowed, generation == model.sessionGeneration,
                          NSWorkspace.shared.frontmostApplication?.processIdentifier == target.processIdentifier,
                          let down = CGEvent(keyboardEventSource: nil, virtualKey: 9, keyDown: true),
                          let up = CGEvent(keyboardEventSource: nil, virtualKey: 9, keyDown: false)
                    else { model.message = "Copiado; cole com ⌘V no aplicativo desejado."; return }
                    down.flags = .maskCommand
                    up.flags = .maskCommand
                    down.post(tap: .cghidEventTap)
                    up.post(tap: .cghidEventTap)
                }
            } else if paste {
                model.message = "Copiado; cole com ⌘V no aplicativo desejado."
            }
        } catch { model.message = error.localizedDescription }
    }

    private func observe(
        _ center: NotificationCenter, _ name: Notification.Name, action: @escaping @MainActor () -> Void
    ) {
        let token = center.addObserver(forName: name, object: nil, queue: .main) { _ in
            Task { @MainActor in action() }
        }
        observers.append((center, token))
    }

    private func observeSession() {
        let workspace = NSWorkspace.shared.notificationCenter
        observe(workspace, NSWorkspace.sessionDidResignActiveNotification) { [weak self] in
            self?.model.sessionActive = false; self?.model.updateSession()
        }
        observe(workspace, NSWorkspace.sessionDidBecomeActiveNotification) { [weak self] in
            self?.model.sessionActive = true; self?.model.updateSession()
        }
        observe(workspace, NSWorkspace.willSleepNotification) { [weak self] in
            self?.model.awake = false; self?.model.updateSession()
        }
        observe(workspace, NSWorkspace.didWakeNotification) { [weak self] in
            self?.model.awake = true; self?.model.updateSession()
        }
        observe(workspace, NSWorkspace.didActivateApplicationNotification) { [weak self] in
            self?.model.monitor?.discardPending()
        }
        let distributed = DistributedNotificationCenter.default()
        observe(distributed, Notification.Name("com.apple.screenIsLocked")) { [weak self] in
            self?.model.locked = true; self?.model.updateSession()
        }
        observe(distributed, Notification.Name("com.apple.screenIsUnlocked")) { [weak self] in
            self?.model.locked = false; self?.model.updateSession()
        }
    }

    func applicationShouldTerminate(_ sender: NSApplication) -> NSApplication.TerminateReply {
        guard !terminating else { return .terminateLater }
        terminating = true
        timer?.invalidate()
        ai.cancel()
        ocr.cancel()
        launcher.stop()
        shortcut?.stop()
        for (center, observer) in observers { center.removeObserver(observer) }
        Task {
            await model.stop()
            NSApp.reply(toApplicationShouldTerminate: true)
        }
        return .terminateLater
    }
}

@main
struct ClippitApp {
    @MainActor static func main() {
        let application = NSApplication.shared
        let delegate = AppDelegate()
        application.delegate = delegate
        withExtendedLifetime(delegate) { application.run() }
    }
}
