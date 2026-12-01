// Draws the install window's background for nu-shell's disk image.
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

let orange = rgb(0xD97757)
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

/// A four-pointed sparkle, like the one in Claude's logo.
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
    NSGradient(starting: rgb(0x1B1E26), ending: rgb(0x0E1014))!
        .draw(in: NSRect(x: 0, y: 0, width: W, height: H), angle: 270)
    rgb(0xFFFFFF, 0.045).setFill()
    for x in stride(from: CGFloat(18), to: W, by: 22) {
        for y in stride(from: CGFloat(18), to: H, by: 22) {
            NSBezierPath(ovalIn: NSRect(x: x - 1, y: Y(y) - 1, width: 2, height: 2)).fill()
        }
    }

    // A ghosted prompt chevron behind everything.
    text(">_", at: CGPoint(x: W / 2, y: 232), size: 300, weight: .ultraLight,
         color: rgb(0xFFFFFF, 0.035), mono: true, centered: true)

    // Wordmark, top left.
    text(">", at: CGPoint(x: 30, y: 34), size: 24, weight: .bold, color: orange, mono: true)
    text("nu-shell", at: CGPoint(x: 52, y: 34), size: 19, weight: .semibold, color: ink)

    // Headline.
    text("Drag nu-shell into Applications", at: CGPoint(x: W / 2, y: 82), size: 22,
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
    orange.setStroke()
    arrow.stroke()
    let head = NSBezierPath()
    let tipX = appsX - 80, tipY = Y(iconY)
    head.move(to: CGPoint(x: tipX - 14, y: tipY + 11))
    head.line(to: CGPoint(x: tipX + 2, y: tipY))
    head.line(to: CGPoint(x: tipX - 14, y: tipY - 11))
    head.lineWidth = 3
    head.lineCapStyle = .round
    head.lineJoinStyle = .round
    orange.setStroke()
    head.stroke()

    sparkle(cx: 300, cy: 150, r: 9, color: orange)
    sparkle(cx: 352, cy: 262, r: 6, color: rgb(0xD97757, 0.6))
    sparkle(cx: 226, cy: 268, r: 5, color: rgb(0xD97757, 0.5))

    // Alpha notice, bottom centre.
    let pill = NSRect(x: W / 2 - 170, y: Y(352) - 15, width: 340, height: 30)
    let pillPath = NSBezierPath(roundedRect: pill, xRadius: 15, yRadius: 15)
    rgb(0xD97757, 0.12).setFill()
    pillPath.fill()
    orange.setStroke()
    pillPath.lineWidth = 1
    pillPath.stroke()
    text("ALPHA  ·  expect rough edges  ·  feedback welcome", at: CGPoint(x: W / 2, y: 352),
         size: 12, weight: .medium, color: ink, centered: true)

    // First-launch note, under the pill.
    text("First open: see \u{201C}Install\u{201D} in the README for the one Gatekeeper step.",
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
