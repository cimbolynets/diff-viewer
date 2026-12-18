import AppKit
import CoreText

/// One file tree row, drawn directly (status letter, label, counts).
@MainActor
final class TreeCell: NSView {
    static let id = NSUserInterfaceItemIdentifier("tree")
    var row = DvTreeRow()
    var label = ""

    override var isFlipped: Bool { true }

    func configure(_ index: Int) {
        dv_tree_row(Core.app, UInt32(index), &row)
        label = string(row.label, row.label_len)
        needsDisplay = true
    }

    override func draw(_ dirtyRect: NSRect) {
        guard let ctx = NSGraphicsContext.current?.cgContext else { return }
        let t = Core.theme
        ctx.textMatrix = Text.flip
        let b = bounds
        var x = 8 + CGFloat(row.depth) * CGFloat(t.tree_indent)
        let countsX = Text.drawCounts(row.additions, row.deletions, right: b.maxX - 10, top: b.minY, height: b.height, ctx)
        let color: UInt32
        if row.is_dir {
            color = t.fg_dim
        } else {
            let s = Text.line(String(UnicodeScalar(row.status)), Fonts.monoTreeStatus, row.status_color)
            Text.draw(s, x, Text.baseline(b.minY, b.height, Fonts.monoTreeStatus), ctx)
            x += 10 + 6
            color = t.fg_text
        }
        ctx.saveGState()
        ctx.clip(to: CGRect(x: x, y: b.minY, width: max(0, countsX - 6 - x), height: b.height))
        Text.draw(Text.line(label, Fonts.ui, color), x, Text.baseline(b.minY, b.height, Fonts.ui), ctx)
        ctx.restoreGState()
    }
}

/// The side panel: a view-based NSTableView over the flattened tree (all folders open).
@MainActor
final class TreePanel: NSObject, NSTableViewDataSource, NSTableViewDelegate {
    let scrollView = NSScrollView()
    let table = NSTableView()
    var onSelectFile: ((UInt32) -> Void)?

    override init() {
        super.init()
        let col = NSTableColumn(identifier: TreeCell.id)
        col.resizingMask = .autoresizingMask
        table.addTableColumn(col)
        table.headerView = nil
        table.style = .plain
        table.rowHeight = Core.rowHeight
        table.intercellSpacing = .zero
        table.backgroundColor = ns(Core.theme.bg_panel)
        table.columnAutoresizingStyle = .uniformColumnAutoresizingStyle
        table.focusRingType = .none
        table.dataSource = self
        table.delegate = self
        table.target = self
        table.action = #selector(clicked(_:))
        scrollView.documentView = table
        scrollView.hasVerticalScroller = true
        scrollView.drawsBackground = true
        scrollView.backgroundColor = ns(Core.theme.bg_panel)
        scrollView.borderType = .noBorder
    }

    func numberOfRows(in tableView: NSTableView) -> Int {
        Int(dv_tree_count(Core.app))
    }

    func tableView(_ tableView: NSTableView, viewFor tableColumn: NSTableColumn?, row: Int) -> NSView? {
        let cell = tableView.makeView(withIdentifier: TreeCell.id, owner: nil) as? TreeCell ?? {
            let c = TreeCell()
            c.identifier = TreeCell.id
            return c
        }()
        cell.configure(row)
        return cell
    }

    @objc func clicked(_ sender: Any?) {
        let i = table.clickedRow
        guard i >= 0 else { return }
        var r = DvTreeRow()
        if dv_tree_row(Core.app, UInt32(i), &r), !r.is_dir {
            onSelectFile?(r.file)
        }
    }
}
