import AppKit
import ImageIO

for path in CommandLine.arguments.dropFirst() {
    guard let bundle = Bundle(path: path),
          bundle.bundleIdentifier == "com.relay.portable-workspace",
          bundle.object(forInfoDictionaryKey: "CFBundleName") as? String == "Thencee",
          bundle.object(forInfoDictionaryKey: "CFBundleDisplayName") as? String == "Thencee",
          let types = bundle.infoDictionary?["CFBundleURLTypes"] as? [[String: Any]],
          types.contains(where: { ($0["CFBundleURLSchemes"] as? [String])?.contains("orka") == true })
    else { fatalError("Incorrect app identity or name in \(path)") }

    let finderName = FileManager.default.displayName(atPath: path)
    guard ["Thencee", "Thencee.app"].contains(finderName) else {
        fatalError("Finder displays \(finderName) for \(path)")
    }

    guard let iconName = bundle.object(forInfoDictionaryKey: "CFBundleIconFile") as? String,
          let iconURL = bundle.url(forResource: (iconName as NSString).deletingPathExtension, withExtension: "icns"),
          let iconSource = CGImageSourceCreateWithURL(iconURL as CFURL, nil),
          let icon = (0..<CGImageSourceGetCount(iconSource))
            .compactMap({ CGImageSourceCreateImageAtIndex(iconSource, $0, nil) })
            .max(by: { $0.width < $1.width })
    else { fatalError("Could not decode the bundle icon in \(path)") }

    let bitmap = NSBitmapImageRep(cgImage: icon)
    let nearEdge = icon.width / 8
    let middle = icon.width / 2
    guard bitmap.colorAt(x: nearEdge, y: nearEdge)?.alphaComponent == 0,
          bitmap.colorAt(x: middle, y: nearEdge)?.alphaComponent == 1,
          bitmap.colorAt(x: middle, y: 0)?.alphaComponent == 0
    else { fatalError("Expected artwork to fill the rounded macOS icon tile in \(path)") }
}
