// Draws the install window's background for Huckit's disk image.
//
//   swift scripts/make-dmg-background.swift OUT_DIR
//
// Writes OUT_DIR/background.png (660×400) and background@2x.png, then
// background.tiff, a single file with both, which the DMG build uses.
// Layout numbers match scripts/dmg-settings.py: the app icon sits at x=165
// and Applications at x=495, both at y=200, measured from the top.

import AppKit

let W: CGFloat = 660
let H: CGFloat = 400
let appX: CGFloat = 165
let appsX: CGFloat = 495
let iconY: CGFloat = 200

func rgb(_ hex: Int, _ alpha: CGFloat = 1) -> NSColor {
    NSColor(
        red: CGFloat((hex >> 16) & 0xff) / 255,
        green: CGFloat((hex >> 8) & 0xff) / 255,
        blue: CGFloat(hex & 0xff) / 255,
        alpha: alpha)
}

let lime = rgb(0xCEF932)
let ink = rgb(0xD8DBE2)
let muted = rgb(0x8A909C)

/// Converts a y measured from the top (how Finder lays out icons) to AppKit's
/// bottom-up coordinates.
func Y(_ top: CGFloat) -> CGFloat { H - top }

func text(_ s: String, at p: CGPoint, size: CGFloat, weight: NSFont.Weight = .regular,
          color: NSColor, mono: Bool = false, centered: Bool = false) {
    let font = mono
        ? NSFont.monospacedSystemFont(ofSize: size, weight: weight)
        : NSFont.systemFont(ofSize: size, weight: weight)
    let attrs: [NSAttributedString.Key: Any] = [.font: font, .foregroundColor: color]
    let str = NSAttributedString(string: s, attributes: attrs)
    var origin = CGPoint(x: p.x, y: Y(p.y) - str.size().height / 2)
    if centered { origin.x -= str.size().width / 2 }
    str.draw(at: origin)
}

/// A four-pointed sparkle, like the one in the Huckit logo.
func sparkle(cx: CGFloat, cy: CGFloat, r: CGFloat, color: NSColor) {
    let p = NSBezierPath()
    let c = CGPoint(x: cx, y: Y(cy))
    let k: CGFloat = r * 0.18
    p.move(to: CGPoint(x: c.x, y: c.y + r))
    p.curve(to: CGPoint(x: c.x + r, y: c.y), controlPoint1: CGPoint(x: c.x + k, y: c.y + k), controlPoint2: CGPoint(x: c.x + k, y: c.y))
    p.curve(to: CGPoint(x: c.x, y: c.y - r), controlPoint1: CGPoint(x: c.x + k, y: c.y), controlPoint2: CGPoint(x: c.x + k, y: c.y - k))
    p.curve(to: CGPoint(x: c.x - r, y: c.y), controlPoint1: CGPoint(x: c.x - k, y: c.y - k), controlPoint2: CGPoint(x: c.x - k, y: c.y))
    p.curve(to: CGPoint(x: c.x, y: c.y + r), controlPoint1: CGPoint(x: c.x - k, y: c.y), controlPoint2: CGPoint(x: c.x - k, y: c.y + k))
    color.setFill()
    p.fill()
}

/// The H from the Huckit logo (scripts/make-icon.py has the same outline),
/// `height` points tall with its top left corner's box at (x, top).
func hMark(x: CGFloat, top: CGFloat, height: CGFloat, color: NSColor, cut: NSColor) {
    let s = height / 278
    func P(_ px: CGFloat, _ py: CGFloat) -> CGPoint { CGPoint(x: x + (px - 25) * s, y: Y(top + (py - 32) * s)) }
    func poly(_ pts: [CGPoint]) -> NSBezierPath {
        let p = NSBezierPath()
        p.move(to: pts[0])
        for pt in pts.dropFirst() { p.line(to: pt) }
        p.close()
        return p
    }
    color.setFill()
    poly([P(78, 32), P(170, 32), P(122, 310), P(25, 310)]).fill()
    poly([P(312, 32), P(405, 32), P(357, 310), P(262, 310)]).fill()
    let gap = NSBezierPath()
    gap.move(to: P(322, 100))
    gap.line(to: P(305, 183))
    gap.lineWidth = 12 * s
    gap.lineCapStyle = .round
    cut.setStroke()
    gap.stroke()
    color.setFill()
    poly([P(140, 152), P(322, 100), P(305, 183), P(120, 235)]).fill()
}

func draw(scale: CGFloat, to url: URL) {
    let rep = NSBitmapImageRep(
        bitmapDataPlanes: nil,
        pixelsWide: Int(W * scale), pixelsHigh: Int(H * scale),
        bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true, isPlanar: false,
        colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)!
    rep.size = NSSize(width: W, height: H)
    let context = NSGraphicsContext(bitmapImageRep: rep)!
    NSGraphicsContext.saveGraphicsState()
    NSGraphicsContext.current = context

    // Background: a dark gradient, with a faint dot grid like a terminal's.
    NSGradient(starting: rgb(0x1C1D19), ending: rgb(0x0D0D0B))!
        .draw(in: NSRect(x: 0, y: 0, width: W, height: H), angle: 270)
    rgb(0xFFFFFF, 0.045).setFill()
    for x in stride(from: CGFloat(18), to: W, by: 22) {
        for y in stride(from: CGFloat(18), to: H, by: 22) {
            NSBezierPath(ovalIn: NSRect(x: x - 1, y: Y(y) - 1, width: 2, height: 2)).fill()
        }
    }

    // A ghosted H behind everything, drawn opaque into one faint layer so its
    // overlapping pieces don't stack up brighter.
    let cg = NSGraphicsContext.current!.cgContext
    cg.saveGState()
    cg.setAlpha(0.035)
    cg.beginTransparencyLayer(auxiliaryInfo: nil)
    hMark(x: W / 2 - 150, top: 150, height: 220, color: rgb(0xFFFFFF), cut: rgb(0xFFFFFF))
    cg.endTransparencyLayer()
    cg.restoreGState()

    // Wordmark, top left.
    hMark(x: 30, top: 26, height: 17, color: lime, cut: rgb(0x1C1D19))
    text("Huckit", at: CGPoint(x: 62, y: 34), size: 19, weight: .semibold, color: ink)

    // Headline.
    text("Drag Huckit into Applications", at: CGPoint(x: W / 2, y: 82), size: 22,
         weight: .semibold, color: ink, centered: true)
    text("A terminal for running many Claude Code sessions", at: CGPoint(x: W / 2, y: 110),
         size: 13, color: muted, centered: true)

    // The arrow from the app to Applications: dashed, arched, with a head.
    let arrow = NSBezierPath()
    arrow.move(to: CGPoint(x: appX + 80, y: Y(iconY)))
    arrow.curve(to: CGPoint(x: appsX - 84, y: Y(iconY)),
                controlPoint1: CGPoint(x: 265, y: Y(iconY - 52)),
                controlPoint2: CGPoint(x: 390, y: Y(iconY - 52)))
    arrow.lineWidth = 3
    arrow.lineCapStyle = .round
    arrow.setLineDash([2, 9], count: 2, phase: 0)
    lime.setStroke()
    arrow.stroke()
    let head = NSBezierPath()
    let tipX = appsX - 80, tipY = Y(iconY)
    head.move(to: CGPoint(x: tipX - 14, y: tipY + 11))
    head.line(to: CGPoint(x: tipX + 2, y: tipY))
    head.line(to: CGPoint(x: tipX - 14, y: tipY - 11))
    head.lineWidth = 3
    head.lineCapStyle = .round
    head.lineJoinStyle = .round
    lime.setStroke()
    head.stroke()

    sparkle(cx: 300, cy: 150, r: 9, color: lime)
    sparkle(cx: 352, cy: 262, r: 6, color: rgb(0xCEF932, 0.6))
    sparkle(cx: 226, cy: 268, r: 5, color: rgb(0xCEF932, 0.5))

    // Beta notice, bottom centre.
    let pill = NSRect(x: W / 2 - 170, y: Y(352) - 15, width: 340, height: 30)
    let pillPath = NSBezierPath(roundedRect: pill, xRadius: 15, yRadius: 15)
    rgb(0xCEF932, 0.12).setFill()
    pillPath.fill()
    lime.setStroke()
    pillPath.lineWidth = 1
    pillPath.stroke()
    text("BETA  ·  expect some rough edges  ·  feedback welcome", at: CGPoint(x: W / 2, y: 352),
         size: 12, weight: .medium, color: ink, centered: true)

    // First-launch note, under the pill.
    text("First open? Follow the install steps on the release page.",
         at: CGPoint(x: W / 2, y: 382), size: 10.5, color: muted, centered: true)

    NSGraphicsContext.restoreGraphicsState()
    let png = rep.representation(using: .png, properties: [:])!
    try! png.write(to: url)
}

let outDir = URL(fileURLWithPath: CommandLine.arguments.count > 1 ? CommandLine.arguments[1] : ".")
try! FileManager.default.createDirectory(at: outDir, withIntermediateDirectories: true)
let oneX = outDir.appendingPathComponent("background.png")
let twoX = outDir.appendingPathComponent("background@2x.png")
draw(scale: 1, to: oneX)
draw(scale: 2, to: twoX)
print("Wrote \(oneX.path) and \(twoX.path)")
