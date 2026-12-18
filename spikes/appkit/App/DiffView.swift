import AppKit
import CoreText

/// Paints diff rows with Core Text: one CTLine per visible code line, explicit rect fills
/// for row, gutter and run backgrounds, and unshaped glyphs for line numbers.
@MainActor
enum RowPainter {
    static let codeX = CGFloat(Core.theme.gutter_width * 2 + Core.theme.sign_width)
    static let labelX = CGFloat(Core.theme.gutter_width * 2 + 8)
    static let codeAttrs: CFDictionary = [
        kCTFontAttributeName: Fonts.mono,
        kCTForegroundColorAttributeName: cg(Core.theme.fg_text),
        kCTParagraphStyleAttributeName: Fonts.codeParagraph,
    ] as CFDictionary
    static var signLines: [String: CTLine] = [:]

    // Note: no `static var row = DvRow()` here. Swift 6.4 emits statically initialized
    // globals of imported C structs as packed LLVM structs without the C padding (72
    // instead of 80 bytes), so Rust writing a whole DvRow into one clobbers the next global.
    static func draw(row i: Int, in rect: CGRect, _ ctx: CGContext) {
        var row = DvRow()
        guard dv_row(Core.app, UInt32(i), &row) else { return }
        switch row.kind {
        case .fileHeader: drawFileHeader(row.file, rect, ctx)
        case .hunkHeader: drawHunk(row, rect, ctx)
        case .card: drawCard(row, rect, ctx)
        case .line: drawLine(row, rect, ctx)
        }
    }

    static func drawFileHeader(_ file: UInt32, _ rect: CGRect, _ ctx: CGContext) {
        let t = Core.theme
        var f = DvFile()
        guard dv_file(Core.app, file, &f) else { return }
        ctx.setFillColor(cg(t.bg_file_header))
        ctx.fill(rect)
        var x = rect.minX + 12
        let status = Text.line(String(UnicodeScalar(f.status)), Fonts.monoStatus, f.status_color)
        Text.draw(status, x, Text.baseline(rect.minY, rect.height, Fonts.monoStatus), ctx)
        x += 12 + 8
        let countsX = Text.drawCounts(UInt64(f.additions), UInt64(f.deletions), right: rect.maxX - 12,
                                      top: rect.minY, height: rect.height, ctx)
        let path = UnsafeBufferPointer(start: f.path, count: f.path_len)
        let dir = String(decoding: path[..<f.dir_len], as: UTF8.self)
        let name = String(decoding: path[f.dir_len...], as: UTF8.self)
        let l = Text.line(dir, Fonts.ui, t.fg_dim, name, Fonts.uiSemibold, t.fg_text)
        ctx.saveGState()
        ctx.clip(to: CGRect(x: x, y: rect.minY, width: max(0, countsX - 8 - x), height: rect.height))
        Text.draw(l, x, Text.baseline(rect.minY, rect.height, Fonts.ui), ctx)
        ctx.restoreGState()
    }

    static func drawHunk(_ row: DvRow, _ rect: CGRect, _ ctx: CGContext) {
        let t = Core.theme
        ctx.setFillColor(cg(t.bg_hunk_header))
        ctx.fill(rect)
        let l = Text.line(string(row.text, row.text_len), Fonts.mono, t.fg_hunk)
        Text.draw(l, rect.minX + labelX, Text.baseline(rect.minY, rect.height, Fonts.mono), ctx)
    }

    static func drawCard(_ row: DvRow, _ rect: CGRect, _ ctx: CGContext) {
        let l = Text.line(string(row.text, row.text_len), Fonts.uiItalic, Core.theme.fg_dim)
        Text.draw(l, rect.minX + labelX, Text.baseline(rect.minY, rect.height, Fonts.uiItalic), ctx)
    }

    static func drawLine(_ row: DvRow, _ rect: CGRect, _ ctx: CGContext) {
        let t = Core.theme
        let gutter = CGFloat(t.gutter_width)
        if row.has_row_bg {
            ctx.setFillColor(cg(row.row_bg))
            ctx.fill(rect)
        }
        if row.has_gutter_bg {
            ctx.setFillColor(cg(row.gutter_bg))
            ctx.fill(CGRect(x: rect.minX, y: rect.minY, width: gutter * 2, height: rect.height))
        }
        let baseline = Text.baseline(rect.minY, rect.height, Fonts.mono)
        ctx.setFillColor(cg(t.fg_line_no))
        drawNumber(row.old_no, right: rect.minX + gutter - 8, baseline: baseline, ctx)
        drawNumber(row.new_no, right: rect.minX + gutter * 2 - 8, baseline: baseline, ctx)

        let sign = string(row.sign, row.sign_len)
        let signLine = signLines[sign] ?? {
            let l = Text.line(sign, Fonts.mono, t.fg_line_no)
            signLines[sign] = l
            return l
        }()
        let signW = CGFloat(t.sign_width)
        Text.draw(signLine, rect.minX + gutter * 2 + ((signW - Text.width(signLine)) / 2).rounded(), baseline, ctx)

        guard row.text_len > 0 else { return }
        let str = CFStringCreateWithBytesNoCopy(nil, row.text, row.text_len, CFStringBuiltInEncodings.UTF8.rawValue,
                                                false, kCFAllocatorNull)!
        let attr = CFAttributedStringCreateMutable(nil, 0)!
        CFAttributedStringReplaceString(attr, CFRange(location: 0, length: 0), str)
        CFAttributedStringBeginEditing(attr)
        CFAttributedStringSetAttributes(attr, CFRange(location: 0, length: CFAttributedStringGetLength(attr)), codeAttrs, true)
        let runs = UnsafeBufferPointer(start: row.runs, count: row.run_count)
        for r in runs where r.fg != t.fg_text {
            CFAttributedStringSetAttribute(attr, CFRange(location: Int(r.start16), length: Int(r.end16 - r.start16)),
                                           kCTForegroundColorAttributeName, cg(r.fg))
        }
        CFAttributedStringEndEditing(attr)
        let line = CTLineCreateWithAttributedString(attr)
        let x = rect.minX + codeX
        for r in runs where r.has_bg {
            let a = CTLineGetOffsetForStringIndex(line, Int(r.start16), nil)
            let b = CTLineGetOffsetForStringIndex(line, Int(r.end16), nil)
            ctx.setFillColor(cg(r.bg))
            ctx.fill(CGRect(x: x + a, y: rect.minY, width: b - a, height: rect.height))
        }
        Text.draw(line, x, baseline, ctx)
    }

    /// Right-aligned decimal number from pre-resolved digit glyphs (no shaping); 0 = empty.
    static func drawNumber(_ n: UInt32, right: CGFloat, baseline: CGFloat, _ ctx: CGContext) {
        guard n > 0 else { return }
        withUnsafeTemporaryAllocation(of: CGGlyph.self, capacity: 10) { g in
            withUnsafeTemporaryAllocation(of: CGPoint.self, capacity: 10) { p in
                var v = n, count = 0
                while v > 0 {
                    count += 1
                    g[10 - count] = Fonts.digits[Int(v % 10)]
                    v /= 10
                }
                let adv = Fonts.monoAdvance
                for k in 0..<count {
                    p[k] = CGPoint(x: right - CGFloat(count - k) * adv, y: 0)
                }
                // Glyph positions are in text space: the baseline goes into the text position.
                ctx.textPosition = CGPoint(x: 0, y: baseline)
                CTFontDrawGlyphs(Fonts.mono, g.baseAddress! + (10 - count), p.baseAddress!, count, ctx)
            }
        }
    }
}

/// The diff: a tall document view in an NSScrollView that draws only the rows
/// intersecting the dirty rect. AppKit keeps already-drawn content while scrolling and
/// asks only for newly exposed areas.
@MainActor
final class DiffView: NSView {
    var rowCount = 0

    override var isFlipped: Bool { true }
    override var isOpaque: Bool { true }
    override class var isCompatibleWithResponsiveScrolling: Bool { true }

    override func draw(_ dirtyRect: NSRect) {
        guard let ctx = NSGraphicsContext.current?.cgContext else { return }
        ctx.setFillColor(cg(Core.theme.bg_window))
        ctx.fill(dirtyRect)
        ctx.textMatrix = Text.flip
        let h = Core.rowHeight
        let first = max(0, Int((dirtyRect.minY / h).rounded(.down)))
        let end = min(rowCount, Int((dirtyRect.maxY / h).rounded(.up)))
        guard first < end else { return }
        let w = bounds.width
        for i in first..<end {
            RowPainter.draw(row: i, in: CGRect(x: 0, y: CGFloat(i) * h, width: w, height: h), ctx)
        }
    }
}

/// The file header of the file at the top of the viewport, pinned over the diff.
@MainActor
final class StickyHeaderView: NSView {
    var file: UInt32 = 0 {
        didSet { if file != oldValue { needsDisplay = true } }
    }
    weak var scrollView: NSScrollView?

    override var isFlipped: Bool { true }
    override var isOpaque: Bool { true }

    override func draw(_ dirtyRect: NSRect) {
        guard let ctx = NSGraphicsContext.current?.cgContext else { return }
        ctx.textMatrix = Text.flip
        RowPainter.drawFileHeader(file, bounds, ctx)
    }

    // The header covers the top of the scroll view: let wheel/trackpad scrolling through.
    override func scrollWheel(with event: NSEvent) {
        scrollView?.scrollWheel(with: event)
    }
}

/// Scroll view with the diff plus the sticky header overlay.
@MainActor
final class DiffPane: NSView {
    let scrollView = NSScrollView()
    let diffView = DiffView()
    let header = StickyHeaderView()

    override var isFlipped: Bool { true }

    override init(frame: NSRect) {
        super.init(frame: frame)
        let rows = Int(dv_row_count(Core.app))
        diffView.rowCount = rows
        scrollView.frame = bounds
        scrollView.autoresizingMask = [.width, .height]
        scrollView.hasVerticalScroller = true
        scrollView.hasHorizontalScroller = false
        scrollView.drawsBackground = true
        scrollView.backgroundColor = ns(Core.theme.bg_window)
        scrollView.borderType = .noBorder
        diffView.frame = NSRect(x: 0, y: 0, width: scrollView.contentSize.width, height: CGFloat(rows) * Core.rowHeight)
        diffView.autoresizingMask = [.width]
        scrollView.documentView = diffView
        scrollView.contentView.postsBoundsChangedNotifications = true
        scrollView.contentView.postsFrameChangedNotifications = true
        NotificationCenter.default.addObserver(self, selector: #selector(boundsChanged(_:)),
                                               name: NSView.boundsDidChangeNotification, object: scrollView.contentView)
        // The clip view narrows when a legacy (always visible) scroller appears.
        NotificationCenter.default.addObserver(self, selector: #selector(clipFrameChanged(_:)),
                                               name: NSView.frameDidChangeNotification, object: scrollView.contentView)
        addSubview(scrollView)
        header.scrollView = scrollView
        addSubview(header)
        header.file = dv_file_at_row(Core.app, 0)
    }

    required init?(coder: NSCoder) { fatalError() }

    override func layout() {
        super.layout()
        scrollView.frame = bounds
        clipFrameChanged(nil)
    }

    @objc func clipFrameChanged(_ n: Notification?) {
        let w = scrollView.contentView.frame.width
        diffView.frame.size.width = w
        header.frame = NSRect(x: 0, y: 0, width: w, height: Core.rowHeight)
    }

    var topRow: Int {
        max(0, Int(scrollView.contentView.bounds.minY / Core.rowHeight))
    }

    @objc func boundsChanged(_ n: Notification) {
        let rows = diffView.rowCount
        guard rows > 0 else { return }
        header.file = dv_file_at_row(Core.app, UInt32(min(topRow, rows - 1)))
    }

    /// Scrolls so that `y` (document coordinates) is at the top, clamped to the document.
    func scroll(toY y: CGFloat) {
        let clip = scrollView.contentView
        let maxY = max(0, diffView.frame.height - clip.bounds.height)
        clip.scroll(to: NSPoint(x: 0, y: min(max(0, y), maxY)))
        scrollView.reflectScrolledClipView(clip)
    }
}
