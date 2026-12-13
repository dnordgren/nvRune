#!/usr/bin/env swift
// Generates a 1024x1024 macOS app icon PNG for nvRune using CoreGraphics.

import AppKit
import Foundation

guard CommandLine.arguments.count >= 2 else {
    fputs("Usage: generate-icon.swift <output.png>\n", stderr)
    exit(1)
}

let outputPath = CommandLine.arguments[1]
let size = 1024
let rect = CGRect(x: 0, y: 0, width: size, height: size)

guard let rep = NSBitmapImageRep(
    bitmapDataPlanes: nil,
    pixelsWide: size,
    pixelsHigh: size,
    bitsPerSample: 8,
    samplesPerPixel: 4,
    hasAlpha: true,
    isPlanar: false,
    colorSpaceName: .deviceRGB,
    bytesPerRow: 0,
    bitsPerPixel: 0
) else {
    fputs("Failed to create bitmap\n", stderr)
    exit(1)
}

NSGraphicsContext.saveGraphicsState()
guard let ctx = NSGraphicsContext(bitmapImageRep: rep) else {
    fputs("Failed to create graphics context\n", stderr)
    exit(1)
}
NSGraphicsContext.current = ctx
let cg = ctx.cgContext
cg.setAllowsAntialiasing(true)
cg.setShouldAntialias(true)

// macOS icon safe inset (~100pt on 1024pt canvas) with continuous rounded rect.
let iconRect = rect.insetBy(dx: 92, dy: 92)
let radius: CGFloat = 190
let bgPath = NSBezierPath(roundedRect: iconRect, xRadius: radius, yRadius: radius)

// Soft drop shadow
cg.saveGState()
let shadow = NSShadow()
shadow.shadowColor = NSColor(calibratedRed: 0, green: 0, blue: 0, alpha: 0.32)
shadow.shadowOffset = NSSize(width: 0, height: -18)
shadow.shadowBlurRadius = 32
shadow.set()
NSColor(calibratedRed: 0.11, green: 0.13, blue: 0.18, alpha: 1.0).setFill()
bgPath.fill()
cg.restoreGState()

// Gradient fill clipped to squircle
cg.saveGState()
bgPath.addClip()
let colors = [
    NSColor(calibratedRed: 0.14, green: 0.17, blue: 0.25, alpha: 1.0).cgColor,
    NSColor(calibratedRed: 0.08, green: 0.09, blue: 0.14, alpha: 1.0).cgColor,
] as CFArray
if let grad = CGGradient(colorsSpace: CGColorSpaceCreateDeviceRGB(), colors: colors, locations: [0.0, 1.0]) {
    cg.drawLinearGradient(
        grad,
        start: CGPoint(x: iconRect.midX, y: iconRect.maxY),
        end: CGPoint(x: iconRect.midX, y: iconRect.minY),
        options: []
    )
}

// Subtle luminous accent glow in top-left
let glowColors = [
    NSColor(calibratedRed: 0.35, green: 0.56, blue: 1.0, alpha: 0.26).cgColor,
    NSColor(calibratedRed: 0.35, green: 0.56, blue: 1.0, alpha: 0.0).cgColor,
] as CFArray
if let glow = CGGradient(colorsSpace: CGColorSpaceCreateDeviceRGB(), colors: glowColors, locations: [0.0, 1.0]) {
    cg.drawRadialGradient(
        glow,
        startCenter: CGPoint(x: iconRect.minX + 220, y: iconRect.maxY - 180),
        startRadius: 0,
        endCenter: CGPoint(x: iconRect.minX + 220, y: iconRect.maxY - 180),
        endRadius: 520,
        options: []
    )
}
cg.restoreGState()

// Crisp inner hairline border
NSColor(calibratedWhite: 1.0, alpha: 0.14).setStroke()
bgPath.lineWidth = 6
bgPath.stroke()

// Minimalist floating omnibox bar near the top
let barRect = CGRect(x: iconRect.minX + 104, y: iconRect.maxY - 220, width: iconRect.width - 208, height: 86)
let barPath = NSBezierPath(roundedRect: barRect, xRadius: 24, yRadius: 24)
NSColor(calibratedWhite: 1.0, alpha: 0.10).setFill()
barPath.fill()
NSColor(calibratedRed: 0.42, green: 0.65, blue: 1.0, alpha: 0.72).setStroke()
barPath.lineWidth = 5
barPath.stroke()

// Search lens glyph inside omnibox
let lensCenter = CGPoint(x: barRect.minX + 46, y: barRect.midY + 3)
let lens = NSBezierPath(ovalIn: CGRect(x: lensCenter.x - 14, y: lensCenter.y - 14, width: 28, height: 28))
NSColor(calibratedRed: 0.56, green: 0.76, blue: 1.0, alpha: 0.95).setStroke()
lens.lineWidth = 6
lens.stroke()
let handle = NSBezierPath()
handle.move(to: CGPoint(x: lensCenter.x + 10, y: lensCenter.y - 10))
handle.line(to: CGPoint(x: lensCenter.x + 22, y: lensCenter.y - 22))
handle.lineWidth = 6
handle.lineCapStyle = .round
handle.stroke()

// Accent caret bar inside omnibox
let caretRect = CGRect(x: barRect.minX + 90, y: barRect.minY + 21, width: 8, height: 44)
let caretPath = NSBezierPath(roundedRect: caretRect, xRadius: 4, yRadius: 4)
NSColor(calibratedRed: 0.45, green: 0.70, blue: 1.0, alpha: 1.0).setFill()
caretPath.fill()

// Stylized note lines + glowing "nv" monogram below
let lineColor1 = NSColor(calibratedWhite: 0.95, alpha: 0.88)
let lineColor2 = NSColor(calibratedWhite: 0.78, alpha: 0.45)

let lines: [(CGFloat, CGFloat, NSColor)] = [
    (iconRect.maxY - 320, iconRect.width - 260, lineColor1),
    (iconRect.maxY - 392, iconRect.width - 340, lineColor2),
    (iconRect.maxY - 464, iconRect.width - 290, lineColor2),
]

for (y, w, color) in lines {
    let r = CGRect(x: iconRect.minX + 116, y: y, width: w, height: 26)
    color.setFill()
    NSBezierPath(roundedRect: r, xRadius: 13, yRadius: 13).fill()
}

// Bold "nv" badge at bottom-right
let attrs: [NSAttributedString.Key: Any] = [
    .font: NSFont.systemFont(ofSize: 210, weight: .bold),
    .foregroundColor: NSColor(calibratedRed: 0.52, green: 0.74, blue: 1.0, alpha: 0.96),
]
let title = NSAttributedString(string: "nv", attributes: attrs)
let textSize = title.size()
title.draw(at: CGPoint(x: iconRect.maxX - textSize.width - 108, y: iconRect.minY + 72))

NSGraphicsContext.restoreGraphicsState()

guard let pngData = rep.representation(using: .png, properties: [:]) else {
    fputs("Failed to encode PNG\n", stderr)
    exit(1)
}

if outputPath.hasSuffix(".icns") {
    func resizedPNG(_ px: Int) -> Data {
        guard let r = NSBitmapImageRep(
            bitmapDataPlanes: nil,
            pixelsWide: px,
            pixelsHigh: px,
            bitsPerSample: 8,
            samplesPerPixel: 4,
            hasAlpha: true,
            isPlanar: false,
            colorSpaceName: .deviceRGB,
            bytesPerRow: 0,
            bitsPerPixel: 0
        ), let c = NSGraphicsContext(bitmapImageRep: r) else {
            fputs("Failed to resize icon to \(px)\n", stderr)
            exit(1)
        }
        NSGraphicsContext.saveGraphicsState()
        NSGraphicsContext.current = c
        c.imageInterpolation = .high
        let img = NSImage(size: NSSize(width: size, height: size))
        img.addRepresentation(rep)
        img.draw(in: NSRect(x: 0, y: 0, width: px, height: px))
        NSGraphicsContext.restoreGraphicsState()
        return r.representation(using: .png, properties: [:])!
    }

    let entries: [(String, Int)] = [
        ("icp4", 16),
        ("icp5", 32),
        ("ic11", 32),
        ("ic12", 64),
        ("ic07", 128),
        ("ic08", 256),
        ("ic13", 256),
        ("ic09", 512),
        ("ic14", 512),
        ("ic10", 1024),
    ]

    var body = Data()
    for (tag, px) in entries {
        let data = (px == size) ? pngData : resizedPNG(px)
        body.append(tag.data(using: .ascii)!)
        var chunkLen = UInt32(data.count + 8).bigEndian
        body.append(Data(bytes: &chunkLen, count: 4))
        body.append(data)
    }

    var icns = Data()
    icns.append("icns".data(using: .ascii)!)
    var totalLen = UInt32(body.count + 8).bigEndian
    icns.append(Data(bytes: &totalLen, count: 4))
    icns.append(body)
    try icns.write(to: URL(fileURLWithPath: outputPath))
} else {
    try pngData.write(to: URL(fileURLWithPath: outputPath))
}
