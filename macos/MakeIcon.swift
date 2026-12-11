import AppKit

let directory = URL(fileURLWithPath: CommandLine.arguments[1], isDirectory: true)
for base in [16, 32, 128, 256, 512] {
    for multiplier in [1, 2] {
        let pixels = base * multiplier
        guard let bitmap = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: pixels, pixelsHigh: pixels,
                                            bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true, isPlanar: false,
                                            colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0),
              let context = NSGraphicsContext(bitmapImageRep: bitmap) else { fatalError("Icon context unavailable") }
        NSGraphicsContext.saveGraphicsState()
        NSGraphicsContext.current = context
        // Clear all pixels, including the transparent optical margin.
        let canvas = CGFloat(pixels)
        context.cgContext.clear(CGRect(x: 0, y: 0, width: canvas, height: canvas))
        // Scale the approved artwork as a unit for macOS Dock presentation.
        let artworkFraction: CGFloat = 0.84
        let scale = canvas * artworkFraction / 64
        let inset = (canvas - 64 * scale) / 2
        context.cgContext.translateBy(x: inset, y: inset)
        context.cgContext.scaleBy(x: scale, y: scale)
        // AppKit has a bottom-left origin. Match the SVG's top-left to
        // bottom-right gradient and clip it to the unchanged rounded tile.
        NSGraphicsContext.saveGraphicsState()
        let tile = NSBezierPath(roundedRect: CGRect(x: 0.5, y: 0.5, width: 63, height: 63), xRadius: 9.6, yRadius: 9.6)
        tile.addClip()
        let charcoal = NSColor(srgbRed: 52.0/255, green: 56.0/255, blue: 62.0/255, alpha: 1)
        let black = NSColor(srgbRed: 8.0/255, green: 9.0/255, blue: 11.0/255, alpha: 1)
        guard let gradient = NSGradient(starting: charcoal, ending: black) else { fatalError("Gradient unavailable") }
        gradient.draw(from: NSPoint(x: 0, y: 64), to: NSPoint(x: 64, y: 0), options: [.drawsBeforeStartingLocation, .drawsAfterEndingLocation])
        NSGraphicsContext.restoreGraphicsState()
        let scales: [CGFloat] = pixels <= 20 ? [1, 0.7, 0.4] : [1, 0.8, 0.6, 0.4]
        let width: CGFloat = pixels <= 20 ? 3.2 : pixels <= 32 ? 2 : pixels <= 64 ? 1.3 : 0.8
        for (index, factor) in scales.enumerated() {
            let half = 23.94 * factor
            let path = NSBezierPath(roundedRect: CGRect(x: 32-half, y: 32-half, width: 2*half, height: 2*half), xRadius: 0.43, yRadius: 0.43)
            path.lineWidth = width
            (index == scales.count-1 ? NSColor(red: 0, green: 220/255, blue: 233/255, alpha: 1) : NSColor(white: 238/255, alpha: 1)).setStroke()
            path.stroke()
        }
        NSGraphicsContext.restoreGraphicsState()
        let suffix = multiplier == 2 ? "@2x" : ""
        let url = directory.appendingPathComponent("icon_\(base)x\(base)\(suffix).png")
        guard let data = bitmap.representation(using: .png, properties: [:]) else { fatalError("Icon encoding failed") }
        try data.write(to: url)
    }
}
