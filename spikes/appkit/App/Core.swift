import AppKit
import CoreText

/// The Rust core (see ffi/dv.h) and the shared theme.
@MainActor
enum Core {
    static var app: OpaquePointer!
    static let theme = dv_theme()
    static var rowHeight: CGFloat { CGFloat(theme.row_height) }
}

@MainActor private var cgColors: [UInt32: CGColor] = [:]

/// sRGB color for 0xRRGGBB, cached (the draw loop asks for the same few colors).
@MainActor
func cg(_ hex: UInt32) -> CGColor {
    if let c = cgColors[hex] { return c }
    let c = CGColor(srgbRed: CGFloat((hex >> 16) & 0xff) / 255, green: CGFloat((hex >> 8) & 0xff) / 255,
                    blue: CGFloat(hex & 0xff) / 255, alpha: 1)
    cgColors[hex] = c
    return c
}

func ns(_ hex: UInt32) -> NSColor {
    NSColor(srgbRed: CGFloat((hex >> 16) & 0xff) / 255, green: CGFloat((hex >> 8) & 0xff) / 255,
            blue: CGFloat(hex & 0xff) / 255, alpha: 1)
}

func string(_ p: UnsafePointer<UInt8>?, _ n: Int) -> String {
    guard let p, n > 0 else { return "" }
    return String(decoding: UnsafeBufferPointer(start: p, count: n), as: UTF8.self)
}

@MainActor
enum Fonts {
    static let mono = NSFont.monospacedSystemFont(ofSize: CGFloat(Core.theme.font_mono_size), weight: .regular) as CTFont
    static let monoSmall = NSFont.monospacedSystemFont(ofSize: 11, weight: .regular) as CTFont
    static let monoStatus = NSFont.monospacedSystemFont(ofSize: 11, weight: .bold) as CTFont
    static let monoTreeStatus = NSFont.monospacedSystemFont(ofSize: 10.5, weight: .bold) as CTFont
    static let ui = NSFont.systemFont(ofSize: CGFloat(Core.theme.font_ui_size)) as CTFont
    static let uiSemibold = NSFont.systemFont(ofSize: CGFloat(Core.theme.font_ui_size), weight: .semibold) as CTFont
    static let uiItalic = CTFontCreateCopyWithSymbolicTraits(ui, 0, nil, .traitItalic, .traitItalic) ?? ui

    /// Advance of one character in the code font (monospace).
    static let monoAdvance: CGFloat = {
        var ch: UniChar = 0x30
        var glyph: CGGlyph = 0
        CTFontGetGlyphsForCharacters(mono, &ch, &glyph, 1)
        var adv = CGSize.zero
        CTFontGetAdvancesForGlyphs(mono, .horizontal, &glyph, &adv, 1)
        return adv.width
    }()

    /// Glyphs of "0"..."9" in the code font, for drawing line numbers without shaping.
    static let digits: [CGGlyph] = {
        var chars: [UniChar] = Array(0x30...0x39)
        var glyphs = [CGGlyph](repeating: 0, count: 10)
        CTFontGetGlyphsForCharacters(mono, &chars, &glyphs, 10)
        return glyphs
    }()

    /// Tabs every 4 columns.
    static let codeParagraph: CTParagraphStyle = {
        var interval = 4 * monoAdvance
        var stops: CFArray = [] as CFArray
        return withUnsafeBytes(of: &interval) { ip in
            withUnsafeBytes(of: &stops) { sp in
                let settings = [
                    CTParagraphStyleSetting(spec: .defaultTabInterval, valueSize: MemoryLayout<CGFloat>.size, value: ip.baseAddress!),
                    CTParagraphStyleSetting(spec: .tabStops, valueSize: MemoryLayout<CFArray>.size, value: sp.baseAddress!),
                ]
                return CTParagraphStyleCreate(settings, settings.count)
            }
        }
    }()
}

/// Core Text helpers for a flipped CGContext (the text matrix must flip glyphs back).
@MainActor
enum Text {
    static let flip = CGAffineTransform(scaleX: 1, y: -1)

    static func line(_ s: String, _ font: CTFont, _ color: UInt32) -> CTLine {
        let attrs: [CFString: Any] = [kCTFontAttributeName: font, kCTForegroundColorAttributeName: cg(color)]
        return CTLineCreateWithAttributedString(CFAttributedStringCreate(nil, s as CFString, attrs as CFDictionary))
    }

    /// Two strings in one line (e.g. directory + file name).
    static func line(_ a: String, _ fa: CTFont, _ ca: UInt32, _ b: String, _ fb: CTFont, _ cb: UInt32) -> CTLine {
        let s = CFAttributedStringCreateMutable(nil, 0)!
        CFAttributedStringReplaceString(s, CFRange(location: 0, length: 0), (a + b) as CFString)
        let na = (a as NSString).length, nb = (b as NSString).length
        CFAttributedStringSetAttributes(s, CFRange(location: 0, length: na),
                                        [kCTFontAttributeName: fa, kCTForegroundColorAttributeName: cg(ca)] as CFDictionary, true)
        CFAttributedStringSetAttributes(s, CFRange(location: na, length: nb),
                                        [kCTFontAttributeName: fb, kCTForegroundColorAttributeName: cg(cb)] as CFDictionary, true)
        return CTLineCreateWithAttributedString(s)
    }

    static func width(_ l: CTLine) -> CGFloat {
        CGFloat(CTLineGetTypographicBounds(l, nil, nil, nil))
    }

    /// Baseline that centers `font` vertically in a row starting at `top`.
    static func baseline(_ top: CGFloat, _ height: CGFloat, _ font: CTFont) -> CGFloat {
        let a = CTFontGetAscent(font), d = CTFontGetDescent(font)
        return (top + (height - (a + d)) / 2 + a).rounded()
    }

    static func draw(_ l: CTLine, _ x: CGFloat, _ baseline: CGFloat, _ ctx: CGContext) {
        ctx.textPosition = CGPoint(x: x, y: baseline)
        CTLineDraw(l, ctx)
    }

    /// `+a −d` counts right-aligned at `right`; returns the left edge.
    static func drawCounts(_ add: UInt64, _ del: UInt64, right: CGFloat, top: CGFloat, height: CGFloat, _ ctx: CGContext) -> CGFloat {
        let t = Core.theme
        let a = line("+\(add)", Fonts.monoSmall, t.fg_add_count)
        let d = line("−\(del)", Fonts.monoSmall, t.fg_del_count)
        let wd = width(d), wa = width(a)
        let y = baseline(top, height, Fonts.monoSmall)
        draw(d, right - wd, y, ctx)
        draw(a, right - wd - 6 - wa, y, ctx)
        return right - wd - 6 - wa
    }
}
