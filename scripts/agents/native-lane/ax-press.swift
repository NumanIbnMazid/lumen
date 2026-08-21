// Press one button in one process by accessibility action, never by pointer.
//
// Usage:
//   swift ax-press.swift <pid> dump                 # read-only tree summary
//   swift ax-press.swift <pid> press "<label>"      # AXPress the named button
//
// Part of the background native lane (LUM-0237). The element handle is
// resolved from the target pid's own accessibility tree, so there is no
// coordinate, no pointer move, no key event, and no dependency on focus or
// z-order — the wrong-window failure mode of coordinate clicks is
// structurally impossible. Requires the invoking host to be AX-trusted
// (`AXIsProcessTrusted()`); never let a scored run trigger the prompt.
//
// WKWebView exposes its DOM to the AX tree lazily; `AXManualAccessibility`
// is the documented wake-up. It is set before every walk — harmless when
// already awake.
import ApplicationServices
import Foundation

func attr(_ el: AXUIElement, _ name: String) -> CFTypeRef? {
    var value: CFTypeRef?
    let err = AXUIElementCopyAttributeValue(el, name as CFString, &value)
    return err == .success ? value : nil
}

func children(_ el: AXUIElement) -> [AXUIElement] {
    guard let raw = attr(el, kAXChildrenAttribute as String) else { return [] }
    return (raw as? [AXUIElement]) ?? []
}

func text(_ el: AXUIElement, _ name: String) -> String {
    (attr(el, name) as? String) ?? ""
}

let args = CommandLine.arguments
guard args.count >= 3, let pid = pid_t(args[1]) else {
    FileHandle.standardError.write(Data("usage: ax-press.swift <pid> dump|press [label]\n".utf8))
    exit(2)
}
let mode = args[2]
let wantedLabel = args.count >= 4 ? args[3] : ""
if mode == "press" && wantedLabel.isEmpty {
    FileHandle.standardError.write(Data("press mode needs a label\n".utf8))
    exit(2)
}

guard AXIsProcessTrusted() else {
    FileHandle.standardError.write(Data("ax-press: this host is not AX-trusted; grant Accessibility first\n".utf8))
    exit(3)
}

let appEl = AXUIElementCreateApplication(pid)
// A hung or busy target must not hang this tool: the node cap bounds the
// number of AX round trips, and this bounds the wall clock of each one.
AXUIElementSetMessagingTimeout(appEl, 2.0)
// Wake WebKit's lazy accessibility tree; ignore the result (older builds
// reject the attribute and expose the tree anyway).
AXUIElementSetAttributeValue(appEl, "AXManualAccessibility" as CFString, kCFBooleanTrue)

// Breadth-first with hard caps: a webview tree can be large, and a scored run
// must terminate promptly whether or not the element exists.
var queue: [AXUIElement] = [appEl]
var visited = 0
let nodeCap = 20_000
var matches: [AXUIElement] = []
while !queue.isEmpty && visited < nodeCap {
    let el = queue.removeFirst()
    visited += 1
    let role = text(el, kAXRoleAttribute as String)
    let title = text(el, kAXTitleAttribute as String)
    let desc = text(el, kAXDescriptionAttribute as String)
    // Web tab bars surface as radio buttons or tabs, sidebar items as links;
    // all of them are legitimate AXPress targets addressed by name.
    let pressable =
        role == "AXButton" || role == "AXRadioButton" || role == "AXTab" || role == "AXLink"
    if mode == "dump" {
        // AXWebArea is the role the runbook's stop condition looks for: its
        // absence after the wake-up means the webview never exposed its DOM.
        if pressable || role == "AXWindow" || role == "AXWebArea" {
            print("role=\(role) title=\(title) desc=\(desc)")
        }
    } else if pressable && (title == wantedLabel || desc == wantedLabel) {
        matches.append(el)
    }
    queue.append(contentsOf: children(el))
}

if mode == "dump" {
    print("visited=\(visited) capped=\(visited >= nodeCap)")
    exit(0)
}

if visited >= nodeCap {
    // The ambiguity refusal below is only sound over the tree that was
    // actually walked; a second identically named button past the cap would
    // be invisible. Refuse rather than press on a partial claim.
    FileHandle.standardError.write(
        Data("ax-press: tree walk hit the \(nodeCap)-node cap — refusing to press over a partial tree\n".utf8))
    exit(7)
}

guard var target = matches.first else {
    FileHandle.standardError.write(
        Data("ax-press: no AXButton titled or described \"\(wantedLabel)\" in pid \(pid) (visited \(visited))\n".utf8))
    exit(4)
}
if matches.count > 1 {
    // A primary control often surfaces the label as BOTH title and
    // description while a secondary one carries only one of them. When
    // exactly one match carries both, that is the unambiguous primary;
    // anything else stays a refusal — pressing "the first one" of two
    // identically named buttons is the AX cousin of the repeated-click
    // hazard in the runbook.
    let exact = matches.filter {
        text($0, kAXTitleAttribute as String) == wantedLabel
            && text($0, kAXDescriptionAttribute as String) == wantedLabel
    }
    if exact.count == 1 {
        target = exact[0]
    } else {
        FileHandle.standardError.write(
            Data("ax-press: \(matches.count) buttons match \"\(wantedLabel)\" — refusing an ambiguous press\n".utf8))
        exit(5)
    }
}
let err = AXUIElementPerformAction(target, kAXPressAction as CFString)
guard err == .success else {
    FileHandle.standardError.write(Data("ax-press: AXPress failed (\(err.rawValue))\n".utf8))
    exit(6)
}
print("pressed \"\(wantedLabel)\" in pid \(pid)")
