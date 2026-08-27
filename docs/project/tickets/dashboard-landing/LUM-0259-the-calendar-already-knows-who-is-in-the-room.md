# LUM-0259 — The calendar already knows who is in the room

**Status:** Todo
**Track:** dashboard-landing
**Priority:** P1
**Type:** feature
**Owner:** Numan Ibn Mazid
**Created:** 2026-08-28
**Updated:** 2026-08-28
**Issue:** #326
**Related:** LUM-0035, LUM-0147, LUM-0245

## Where this came from

Asked for as *"research the app whisperflow and find anything can be added to our app"*.

Two unrelated products share that name and both were checked. The competitor is **Wispr Flow**
(wisprflow.ai), which shipped **Notetaker** on 2026-08-05 — a bot-free meeting recorder aimed
squarely at what Lumen does. The other, `whisper-flow` on PyPI, is a developer library for streaming
audio into Whisper, not a product, and is only mentioned so the two are not confused.

**Most of what Notetaker does, Lumen already has** — and searching before assuming mattered here.
Bot-free system-audio capture (and cross-platform, where Notetaker is Mac-only), ask-across-all-
meetings, "catch me up" during a live meeting, full-text search, one-click speaker relabel across a
whole meeting, a personal vocabulary, action items, private notes, talk-time analytics, clips and
export, and an always-on-top caption window. None of that needs building.

Three things it has that Lumen has **no code for at all**.

## 1. Calendar awareness — and why it is not just an integration

This is the recommendation, and the reason is not "competitors have it".

The last forty-odd tickets in this repository are almost entirely about naming speakers correctly.
LUM-0245 measured why it stays hard: on real recordings a genuine same-voice similarity runs
0.610–0.926 against an enrolled profile, so the engine is asked to separate an unbounded set of
unknown voices on a badly calibrated scale.

**A calendar invite hands you the roster.** Four names on the invite turns *"who is this, out of
everyone alive?"* into *"which of these four?"* — open-set clustering becomes closed-set assignment,
which is a fundamentally easier problem and lets the engine accept much weaker acoustic evidence
before committing. It also supplies a real meeting title and a reason to offer to record.

There is already a good design for it: `docs/project/research/calendar-meeting-app-integrations-requirements-2026-07-25.md`
specifies macOS EventKit plus a universal ICS subscription URL, local-first and OAuth-free.

**But LUM-0035 says `Status: Done`, and nothing was built.** Searching `eventkit`, `caldav`,
`calendar`, `attendees` across the desktop app finds only date-label formatting. There is no event
table, no EventKit binding, no ICS reader. "Done" there means the requirements document was merged.
That is precisely the failure LUM-0147 exists to catch, and this ticket corrects that status as its
first act.

## 2. No MCP server

Notetaker exposes meetings to Claude and ChatGPT over MCP. Lumen has no server, no transport and no
tool definitions — the only matches in the repository are three prose mentions in docs. Worth its
own ticket; the interesting question is what a read-only meeting server should expose given that
Lumen's whole posture is local-first.

## 3. Capture is never offered — you have to remember to press Record

No meeting detection, no frontmost-app or process detection, no global hotkey, no tray icon.

And one concrete defect found while checking: **Lumen asks for notification permission and has never
sent a notification.** The plugin is registered, `useDesktopNotificationWarmup` requests permission
at startup, and `sendNotification` has **zero occurrences in the entire repository.** Asking someone
for a permission you never use is a small dishonesty in the product, and it is also the cheapest
half of this item to fix.

## What to build first, and what not to

Calendar, and only the read side: list today's events, offer to record when one starts, pre-title the
session from the event, and — the valuable part — pass the attendee list to the speaker engine as a
closed roster.

Explicitly **not** in a first pass: writing to the calendar, OAuth to Google or Microsoft (the
existing design is deliberately local-first and OAuth-free), or auto-starting a recording without
being asked. Recording someone because a calendar said so is the kind of default that should never
be a default.

## Evidence required

The measurement that matters is not "the calendar list renders". It is whether a closed roster moves
speaker identification: the same meetings scored with and without the attendee list, reporting named
rows, mislabelled rows and unnamed rows for each. If a roster does not move those numbers, the
feature is a title generator and should be scoped as one.
