// The programs of this Mac, for the settings of the modes and for opening a meeting.
import AppKit
import UniformTypeIdentifiers

private struct Program: Encodable {
  let id: String
  let name: String

  init?(_ url: URL) {
    guard let id = Bundle(url: url)?.bundleIdentifier else { return nil }
    let name = FileManager.default.displayName(atPath: url.path)
    self.id = id
    self.name = name.hasSuffix(".app") ? String(name.dropLast(4)) : name
  }
}

private func json(_ programs: [Program]) -> UnsafeMutablePointer<CChar>? {
  (try? JSONEncoder().encode(programs)).flatMap { strdup(String(decoding: $0, as: UTF8.self)) }
}

/// A JSON list of the installed programs, by name. Not on the main thread.
@_cdecl("dictation_programs")
public func dictationPrograms() -> UnsafeMutablePointer<CChar>? {
  let files = FileManager.default
  let home = files.homeDirectoryForCurrentUser.appendingPathComponent("Applications")
  let folders = ["/Applications", "/Applications/Utilities", "/System/Applications", "/System/Applications/Utilities"]
  var programs: [String: Program] = [:]
  for folder in folders.map({ URL(fileURLWithPath: $0) }) + [home] {
    for url in (try? files.contentsOfDirectory(at: folder, includingPropertiesForKeys: nil)) ?? [] where url.pathExtension == "app" {
      guard let program = Program(url), programs[program.id] == nil else { continue }
      programs[program.id] = program
    }
  }
  return json(programs.values.sorted { $0.name.localizedCaseInsensitiveCompare($1.name) == .orderedAscending })
}

/// The same for those that open a Markdown file. The one that the Finder would take comes first.
@_cdecl("dictation_markdown_programs")
public func dictationMarkdownPrograms() -> UnsafeMutablePointer<CChar>? {
  guard let markdown = UTType(filenameExtension: "md") else { return nil }
  let programs = NSWorkspace.shared.urlsForApplications(toOpen: markdown).compactMap(Program.init)
  let usual = NSWorkspace.shared.urlForApplication(toOpen: markdown).flatMap(Program.init)
  // One of them can be there in two versions
  var others: [String: Program] = [:]
  for program in programs where program.id != usual?.id && program.id != Bundle.main.bundleIdentifier { others[program.id] = program }
  return json([usual].compactMap { $0 } + others.values.sorted { $0.name.localizedCaseInsensitiveCompare($1.name) == .orderedAscending })
}

/// The icon as a PNG of 32 pixels in base64
@_cdecl("dictation_program_icon")
public func dictationProgramIcon(_ id: UnsafePointer<CChar>) -> UnsafeMutablePointer<CChar>? {
  guard let url = NSWorkspace.shared.urlForApplication(withBundleIdentifier: String(cString: id)),
    let bitmap = NSBitmapImageRep(
      bitmapDataPlanes: nil, pixelsWide: 32, pixelsHigh: 32, bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true,
      isPlanar: false, colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)
  else { return nil }
  let icon = NSWorkspace.shared.icon(forFile: url.path)
  NSGraphicsContext.saveGraphicsState()
  NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: bitmap)
  icon.draw(in: NSRect(x: 0, y: 0, width: 32, height: 32))
  NSGraphicsContext.restoreGraphicsState()
  return bitmap.representation(using: .png, properties: [:]).flatMap { strdup($0.base64EncodedString()) }
}
