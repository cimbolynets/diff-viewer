import AppKit
import QuartzCore

/// Top bar background with a bottom border.
@MainActor
final class BarView: NSView {
    override var isFlipped: Bool { true }
    override var isOpaque: Bool { true }

    override func draw(_ dirtyRect: NSRect) {
        guard let ctx = NSGraphicsContext.current?.cgContext else { return }
        ctx.setFillColor(cg(Core.theme.bg_bar))
        ctx.fill(bounds)
        ctx.setFillColor(cg(Core.theme.border))
        ctx.fill(CGRect(x: 0, y: bounds.maxY - 1, width: bounds.width, height: 1))
    }
}

@MainActor
final class SplitView: NSSplitView {
    override var dividerColor: NSColor { ns(Core.theme.border) }
}

@MainActor
final class FlippedView: NSView {
    override var isFlipped: Bool { true }
}

@MainActor
final class AppController: NSObject, NSApplicationDelegate, NSSearchFieldDelegate {
    var window: NSWindow!
    let searchField = NSSearchField()
    let statusLabel = NSTextField(labelWithString: "")
    var pane: DiffPane!
    let tree = TreePanel()
    var displayLink: CADisplayLink?
    var workObserver: CFRunLoopObserver?

    func applicationDidFinishLaunching(_ notification: Notification) {
        let t = Core.theme
        NSApp.appearance = NSAppearance(named: .darkAqua)
        buildMenu()

        let size = NSSize(width: CGFloat(t.window_width), height: CGFloat(t.window_height))
        window = NSWindow(contentRect: NSRect(origin: .zero, size: size),
                          styleMask: [.titled, .closable, .miniaturizable, .resizable],
                          backing: .buffered, defer: false)
        window.title = "Diff viewer (AppKit spike)"
        window.backgroundColor = ns(t.bg_window)
        window.isReleasedWhenClosed = false

        let root = FlippedView(frame: NSRect(origin: .zero, size: size))
        let barH = CGFloat(t.top_bar_height)

        let bar = BarView(frame: NSRect(x: 0, y: 0, width: size.width, height: barH))
        bar.autoresizingMask = [.width, .maxYMargin]
        searchField.placeholderString = "Search diff"
        searchField.font = NSFont.monospacedSystemFont(ofSize: 12, weight: .regular)
        searchField.delegate = self
        searchField.sizeToFit()
        let fh = searchField.frame.height
        searchField.frame = NSRect(x: 12, y: ((barH - fh) / 2).rounded(), width: 280, height: fh)
        bar.addSubview(searchField)
        statusLabel.font = NSFont.systemFont(ofSize: 12)
        statusLabel.textColor = ns(t.fg_dim)
        statusLabel.sizeToFit()
        let lh = statusLabel.frame.height
        statusLabel.frame = NSRect(x: 12 + 280 + 12, y: ((barH - lh) / 2).rounded(), width: 400, height: lh)
        bar.addSubview(statusLabel)
        root.addSubview(bar)

        let split = SplitView(frame: NSRect(x: 0, y: barH, width: size.width, height: size.height - barH))
        split.autoresizingMask = [.width, .height]
        split.isVertical = true
        split.dividerStyle = .thin
        pane = DiffPane(frame: NSRect(x: 0, y: 0, width: size.width - CGFloat(t.side_panel_width), height: split.frame.height))
        split.addArrangedSubview(tree.scrollView)
        split.addArrangedSubview(pane)
        split.setHoldingPriority(NSLayoutConstraint.Priority(260), forSubviewAt: 0)
        split.setHoldingPriority(NSLayoutConstraint.Priority(250), forSubviewAt: 1)
        root.addSubview(split)
        split.adjustSubviews()
        split.setPosition(CGFloat(t.side_panel_width), ofDividerAt: 0)

        tree.onSelectFile = { [weak self] file in
            guard let self else { return }
            self.pane.scroll(toY: CGFloat(dv_file_row(Core.app, file)) * Core.rowHeight)
        }

        window.contentView = root
        window.center()
        window.makeKeyAndOrderFront(nil)
        window.makeFirstResponder(searchField)
        updateStatus()

        // Bring the window to the front: hidden or occluded windows stop rendering.
        window.orderFrontRegardless()
        NSApp.activate(ignoringOtherApps: true)

        if dv_is_bench(Core.app) {
            startBench()
        }
    }

    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool { true }

    // MARK: Search

    func controlTextDidChange(_ obj: Notification) {
        var q = searchField.stringValue
        let changed = q.withUTF8 { dv_set_query(Core.app, $0.baseAddress, $0.count) }
        if changed { queryChanged() }
    }

    func queryChanged() {
        updateStatus()
        pane.diffView.needsDisplay = true
    }

    func updateStatus() {
        if searchField.stringValue.isEmpty {
            statusLabel.stringValue = "\(dv_row_count(Core.app)) rows"
        } else {
            statusLabel.stringValue = "\(dv_match_count(Core.app)) matches"
        }
    }

    @objc func focusSearch(_ sender: Any?) {
        window.makeFirstResponder(searchField)
    }

    // MARK: Benchmark

    func startBench() {
        // Activation is only granted while no other app claims it; keep the window above
        // normal windows so it is never occluded (occluded windows stop rendering).
        window.level = .floating
        // Display-synced frames; the Rust harness decides scroll position and query.
        let link = pane.diffView.displayLink(target: self, selector: #selector(tick(_:)))
        link.add(to: .main, forMode: .common)
        displayLink = link
        // After AppKit's display cycle and Core Animation's commit (order 2000000) in the
        // same run loop pass: the frame is laid out and painted.
        let obs = CFRunLoopObserverCreateWithHandler(nil, CFRunLoopActivity.beforeWaiting.rawValue, true, 2_100_000) { _, _ in
            MainActor.assumeIsolated { dv_bench_frame_end(Core.app) }
        }
        CFRunLoopAddObserver(CFRunLoopGetMain(), obs, .commonModes)
        workObserver = obs
    }

    @objc func tick(_ link: CADisplayLink) {
        var f = DvFrame()
        guard dv_bench_frame(Core.app, &f) else { return }
        if f.done {
            exit(0)
        }
        pane.scroll(toY: CGFloat(f.top_row) * Core.rowHeight)
        if dv_set_query(Core.app, f.query, f.query_len) {
            searchField.stringValue = string(f.query, f.query_len)
            queryChanged()
        }
    }

    // MARK: Menu

    func buildMenu() {
        let main = NSMenu()
        let appItem = NSMenuItem()
        main.addItem(appItem)
        let appMenu = NSMenu()
        appMenu.addItem(withTitle: "Quit", action: #selector(NSApplication.terminate(_:)), keyEquivalent: "q")
        appItem.submenu = appMenu

        let editItem = NSMenuItem()
        main.addItem(editItem)
        let edit = NSMenu(title: "Edit")
        edit.addItem(withTitle: "Undo", action: Selector(("undo:")), keyEquivalent: "z")
        edit.addItem(withTitle: "Redo", action: Selector(("redo:")), keyEquivalent: "Z")
        edit.addItem(.separator())
        edit.addItem(withTitle: "Cut", action: #selector(NSText.cut(_:)), keyEquivalent: "x")
        edit.addItem(withTitle: "Copy", action: #selector(NSText.copy(_:)), keyEquivalent: "c")
        edit.addItem(withTitle: "Paste", action: #selector(NSText.paste(_:)), keyEquivalent: "v")
        edit.addItem(withTitle: "Select All", action: #selector(NSText.selectAll(_:)), keyEquivalent: "a")
        edit.addItem(.separator())
        let find = NSMenuItem(title: "Find", action: #selector(focusSearch(_:)), keyEquivalent: "f")
        find.target = self
        edit.addItem(find)
        editItem.submenu = edit
        NSApp.mainMenu = main
    }
}
