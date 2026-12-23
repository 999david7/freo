// Squares one document icon (a PNG of any size) and writes it at the sizes the packages need.
//   swift scripts/file-icons.swift <src.png> <ico_out> <iconset_dir> <png_dir>
// <iconset_dir>/icon_*.png feeds `iconutil -c icns`; <png_dir>/<n>x<n>.png are the Linux hicolor sizes;
// <ico_out> is a Windows .ico holding PNG images (Windows Vista and later read those).
import AppKit
import Foundation

let a = CommandLine.arguments
guard a.count == 5, let src = NSImage(contentsOfFile: a[1]),
      let cg = src.cgImage(forProposedRect: nil, context: nil, hints: nil) else {
    FileHandle.standardError.write("usage: file-icons.swift <src.png> <ico_out> <iconset_dir> <png_dir>\n".data(using: .utf8)!)
    exit(1)
}

/// The icon centred on a transparent n×n square, scaled so its longer side fills it.
func render(_ n: Int) -> Data {
    let ctx = CGContext(data: nil, width: n, height: n, bitsPerComponent: 8, bytesPerRow: 0,
                        space: CGColorSpace(name: CGColorSpace.sRGB)!,
                        bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
    ctx.interpolationQuality = .high
    let s = Double(n) / Double(max(cg.width, cg.height))
    let w = Double(cg.width) * s, h = Double(cg.height) * s
    ctx.draw(cg, in: CGRect(x: (Double(n) - w) / 2, y: (Double(n) - h) / 2, width: w, height: h))
    return NSBitmapImageRep(cgImage: ctx.makeImage()!).representation(using: .png, properties: [:])!
}

let fm = FileManager.default
for d in [a[3], a[4]] { try? fm.createDirectory(atPath: d, withIntermediateDirectories: true) }
// macOS iconset
for (name, n) in [("16x16", 16), ("16x16@2x", 32), ("32x32", 32), ("32x32@2x", 64), ("128x128", 128),
                  ("128x128@2x", 256), ("256x256", 256), ("256x256@2x", 512)] {
    try! render(n).write(to: URL(fileURLWithPath: "\(a[3])/icon_\(name).png"))
}
// Linux hicolor
for n in [16, 22, 24, 32, 48, 64, 128, 256] {
    try! render(n).write(to: URL(fileURLWithPath: "\(a[4])/\(n)x\(n).png"))
}
// Windows .ico: header, one directory entry per image, then the PNGs
let sizes = [16, 20, 24, 32, 40, 48, 64, 128, 256]
let pngs = sizes.map(render)
var ico = Data()
func u16(_ v: Int) { ico.append(contentsOf: [UInt8(v & 0xff), UInt8(v >> 8 & 0xff)]) }
func u32(_ v: Int) { u16(v & 0xffff); u16(v >> 16) }
u16(0); u16(1); u16(sizes.count)
var off = 6 + 16 * sizes.count
for (n, p) in zip(sizes, pngs) {
    ico.append(UInt8(n >= 256 ? 0 : n)); ico.append(UInt8(n >= 256 ? 0 : n)); ico.append(0); ico.append(0)
    u16(1); u16(32); u32(p.count); u32(off)
    off += p.count
}
pngs.forEach { ico.append($0) }
try! ico.write(to: URL(fileURLWithPath: a[2]))
