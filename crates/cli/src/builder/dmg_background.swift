// Draws the background of a macOS setup disk image: a calm warm page with the title, what to do, and
// the app's icon left room for in the middle. Run as
// `swift dmg_background.swift OUT.png TITLE START NEXT BLOCKED` (BLOCKED may be empty); the picture
// is 560 by 380 points at twice the resolution, so it stays sharp on a Retina screen. Needs nothing
// but the Swift that comes with Xcode's command line tools.
import AppKit

let arguments = CommandLine.arguments
guard arguments.count >= 6 else { exit(2) }
let output = arguments[1], title = arguments[2], start = arguments[3], next = arguments[4], blocked = arguments[5]
let width = 560, height = 380, scale = 2

guard let rep = NSBitmapImageRep(
    bitmapDataPlanes: nil, pixelsWide: width * scale, pixelsHigh: height * scale,
    bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true, isPlanar: false,
    colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0) else { exit(1) }
rep.size = NSSize(width: width, height: height)

NSGraphicsContext.saveGraphicsState()
NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: rep)

let page = NSRect(x: 0, y: 0, width: width, height: height)
let top = NSColor(srgbRed: 0.949, green: 0.945, blue: 0.929, alpha: 1)
let bottom = NSColor(srgbRed: 0.929, green: 0.925, blue: 0.906, alpha: 1)
NSGradient(starting: top, ending: bottom)?.draw(in: page, angle: -90)

func serif(_ size: CGFloat, _ weight: NSFont.Weight) -> NSFont {
    let base = NSFont.systemFont(ofSize: size, weight: weight)
    if let design = base.fontDescriptor.withDesign(.serif), let font = NSFont(descriptor: design, size: size) { return font }
    return base
}

// `top` is measured from the picture's top edge, like the icon's position in the window.
func centered(_ text: String, font: NSFont, color: NSColor, top: CGFloat, lines: Int = 1) {
    let style = NSMutableParagraphStyle()
    style.alignment = .center
    style.lineBreakMode = lines == 1 ? .byTruncatingTail : .byWordWrapping
    let attributes: [NSAttributedString.Key: Any] = [.font: font, .foregroundColor: color, .paragraphStyle: style]
    let box = NSRect(x: 32, y: 0, width: CGFloat(width) - 64, height: font.pointSize * 1.4 * CGFloat(lines))
    let placed = box.offsetBy(dx: 0, dy: CGFloat(height) - top - box.height)
    NSAttributedString(string: text, attributes: attributes)
        .draw(with: placed, options: [.usesLineFragmentOrigin, .truncatesLastVisibleLine])
}

let ink = NSColor(srgbRed: 0.09, green: 0.09, blue: 0.08, alpha: 1)
let soft = NSColor(srgbRed: 0.36, green: 0.35, blue: 0.33, alpha: 1)
centered(title, font: serif(30, .semibold), color: ink, top: 28)
centered(start, font: NSFont.systemFont(ofSize: 15, weight: .regular), color: soft, top: 72)
centered(next, font: NSFont.systemFont(ofSize: 14, weight: .regular), color: soft, top: 290, lines: 2)
if !blocked.isEmpty {
    centered(blocked, font: NSFont.systemFont(ofSize: 11, weight: .regular), color: soft, top: 336, lines: 2)
}

NSGraphicsContext.restoreGraphicsState()
guard let data = rep.representation(using: .png, properties: [:]) else { exit(1) }
do { try data.write(to: URL(fileURLWithPath: output)) } catch { exit(1) }
