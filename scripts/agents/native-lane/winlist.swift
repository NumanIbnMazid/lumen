// List on-screen windows without touching them — usage: swift winlist.swift [pid]
//
// Part of the background native lane (LUM-0237): enumeration feeds
// `screencapture -l<wid>`, which captures one window by id without fronting,
// focusing, or raising it. Layer 0 filters out menu bar items and overlays.
// Requires Screen Recording permission on the invoking host (preflight it with
// `CGPreflightScreenCaptureAccess()`; never let a scored run trigger a prompt).
import CoreGraphics
import Foundation

let opts: CGWindowListOption = [.optionOnScreenOnly, .excludeDesktopElements]
let want = CommandLine.arguments.dropFirst().first.flatMap { Int($0) }
guard let raw = CGWindowListCopyWindowInfo(opts, kCGNullWindowID) as? [[String: Any]] else {
    FileHandle.standardError.write(Data("winlist: CGWindowListCopyWindowInfo failed\n".utf8))
    exit(1)
}
for w in raw {
    let pid = w[kCGWindowOwnerPID as String] as? Int ?? -1
    let wid = w[kCGWindowNumber as String] as? Int ?? -1
    let owner = w[kCGWindowOwnerName as String] as? String ?? "?"
    let layer = w[kCGWindowLayer as String] as? Int ?? 0
    let bounds = w[kCGWindowBounds as String] as? [String: Any] ?? [:]
    // CGWindowBounds carries CGFloats; on scaled displays they are not
    // integral, and an `as? Int` cast silently reads 0x0.
    let width = Int(bounds["Width"] as? Double ?? 0)
    let height = Int(bounds["Height"] as? Double ?? 0)
    if layer == 0 && (want == nil || pid == want!) {
        print("pid=\(pid) wid=\(wid) owner=\(owner) size=\(width)x\(height)")
    }
}
