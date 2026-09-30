// Bring one process to the front by its pid, through Accessibility.
//
// Usage:
//   swift front-pid.swift who            # print the frontmost app's pid (no name)
//   swift front-pid.swift front <pid>    # make that pid frontmost
//
// Part of the background native lane (LUM-0237). A window that other windows
// cover fully stops painting in WKWebView (its fade-in never runs), so a
// window-id screenshot comes out blank while the accessibility tree still shows
// every control. When the Mac has been idle for a long time, front the replay
// pid, take the screenshot, and restore the pid `who` printed before — the
// person at the keyboard gets their app back exactly as it was.
//
// Why not `osascript … System Events … set frontmost`: that needs the host
// terminal to hold an Automation grant for System Events. Without it the call
// waits two minutes and fails (-1712), and may show a consent prompt on the
// person's screen. This uses the Accessibility permission the lane already
// requires for ax-press.swift, on the target pid's own element, so it can
// never front another instance that shares the bundle id.
import AppKit
import ApplicationServices

let args = CommandLine.arguments
guard args.count >= 2 else {
    FileHandle.standardError.write("usage: front-pid.swift who | front <pid>\n".data(using: .utf8)!)
    exit(2)
}
switch args[1] {
case "who":
    print(NSWorkspace.shared.frontmostApplication?.processIdentifier ?? -1)
case "front":
    guard args.count == 3, let pid = pid_t(args[2]), pid > 0 else {
        FileHandle.standardError.write("front needs a pid\n".data(using: .utf8)!)
        exit(2)
    }
    guard AXIsProcessTrusted() else {
        FileHandle.standardError.write("this host is not Accessibility-trusted; not prompting\n".data(using: .utf8)!)
        exit(3)
    }
    let app = AXUIElementCreateApplication(pid)
    AXUIElementSetMessagingTimeout(app, 2.0)
    let err = AXUIElementSetAttributeValue(app, kAXFrontmostAttribute as CFString, kCFBooleanTrue)
    print("front \(pid): \(err == .success ? "ok" : "error \(err.rawValue)")")
    exit(err == .success ? 0 : 1)
default:
    FileHandle.standardError.write("usage: front-pid.swift who | front <pid>\n".data(using: .utf8)!)
    exit(2)
}
