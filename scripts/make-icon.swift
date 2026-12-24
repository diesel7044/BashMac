// Draws assets/AppIcon.icns. Run once when the drawing changes:
// swift scripts/make-icon.swift OUTPUT.iconset && iconutil -c icns -o assets/AppIcon.icns OUTPUT.iconset
import AppKit

let out = CommandLine.arguments[1]
try! FileManager.default.createDirectory(atPath: out, withIntermediateDirectories: true)
func draw(_ px: Int) -> Data {
    let rep = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: px, pixelsHigh: px, bitsPerSample: 8,
        samplesPerPixel: 4, hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)!
    NSGraphicsContext.saveGraphicsState()
    NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: rep)
    let t = NSAffineTransform()
    t.scale(by: CGFloat(px) / 1024)
    t.concat()
    let tile = NSBezierPath(roundedRect: NSRect(x: 100, y: 100, width: 824, height: 824), xRadius: 186, yRadius: 186)
    NSGradient(starting: NSColor(srgbRed: 0.16, green: 0.19, blue: 0.27, alpha: 1),
               ending: NSColor(srgbRed: 0.06, green: 0.07, blue: 0.11, alpha: 1))!.draw(in: tile, angle: -90)
    // The shield.
    let s = NSBezierPath()
    s.move(to: NSPoint(x: 512, y: 800))
    s.curve(to: NSPoint(x: 752, y: 712), controlPoint1: NSPoint(x: 590, y: 750), controlPoint2: NSPoint(x: 670, y: 720))
    s.curve(to: NSPoint(x: 512, y: 226), controlPoint1: NSPoint(x: 762, y: 470), controlPoint2: NSPoint(x: 690, y: 300))
    s.curve(to: NSPoint(x: 272, y: 712), controlPoint1: NSPoint(x: 334, y: 300), controlPoint2: NSPoint(x: 262, y: 470))
    s.curve(to: NSPoint(x: 512, y: 800), controlPoint1: NSPoint(x: 354, y: 720), controlPoint2: NSPoint(x: 434, y: 750))
    s.close()
    NSGradient(starting: NSColor(srgbRed: 0.35, green: 0.90, blue: 0.62, alpha: 1),
               ending: NSColor(srgbRed: 0.10, green: 0.62, blue: 0.52, alpha: 1))!.draw(in: s, angle: -90)
    // The prompt: > _
    NSColor(srgbRed: 0.05, green: 0.10, blue: 0.13, alpha: 1).setStroke()
    let p = NSBezierPath()
    p.lineWidth = 54
    p.lineCapStyle = .round
    p.lineJoinStyle = .round
    p.move(to: NSPoint(x: 404, y: 620))
    p.line(to: NSPoint(x: 500, y: 532))
    p.line(to: NSPoint(x: 404, y: 444))
    p.move(to: NSPoint(x: 540, y: 436))
    p.line(to: NSPoint(x: 632, y: 436))
    p.stroke()
    NSGraphicsContext.restoreGraphicsState()
    return rep.representation(using: .png, properties: [:])!
}
for n in [16, 32, 128, 256, 512] {
    try! draw(n).write(to: URL(fileURLWithPath: "\(out)/icon_\(n)x\(n).png"))
    try! draw(n * 2).write(to: URL(fileURLWithPath: "\(out)/icon_\(n)x\(n)@2x.png"))
}
