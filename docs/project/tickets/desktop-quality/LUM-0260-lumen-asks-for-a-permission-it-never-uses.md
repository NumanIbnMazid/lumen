# LUM-0260 — Lumen asks for a permission it never uses

**Status:** Done
**Track:** desktop-quality
**Priority:** P2
**Type:** bug
**Owner:** Numan Ibn Mazid
**Created:** 2026-08-28
**Updated:** 2026-12-28
**Landed:** commit 6380f0c0
**Issue:** #327
**Related:** LUM-0259

## What happens

Found while researching the competitor (LUM-0259), not reported.

`useDesktopNotificationWarmup` runs on the first visit to the main shell and asks macOS for
notification permission. Its own doc comment says why:

> Prompts for OS notification permission when possible so "summary ready" toasts can appear while
> the app is in the background.

`sendNotification` appeared **zero times in the entire repository**. The permission was requested,
granted, and never used — for as long as the hook has existed.

That is a small dishonesty in the product, and it has a cost beyond tidiness: a prompt that leads to
nothing teaches people to deny the next one, including the ones that matter.

## The fix

Send the toast the comment promised, on `summary-complete`.

The rules are the whole feature, and each is tested:

- **Only when the reader is elsewhere.** Notifying while the window is focused is noise — the recap
  tab is already on screen and updates itself. Focus is read at delivery rather than at subscribe,
  because a recap takes minutes and the reader may have switched away in between.
- **Only on success.** A failed recap is not good news and must never be announced as ready.
- **Name the meeting**, so the notification is actionable from the notification centre rather than
  sending the reader hunting.
- **Never break the recap.** Every failure path is swallowed: a notification that cannot be sent is
  not a reason for post-processing to fail.

The title is shortened by characters, not code units. `slice` would split an emoji or orphan a
Bengali vowel sign — the same defect LUM-0253 fixed in the transcript, which would have been easy to
reintroduce here.

## Evidence

Eight tests covering each rule, including the emoji and Bengali truncation cases. Full TypeScript
suite 1806 passed, with only the 16 pre-existing speaker capture-replay failures that skip in a
clean checkout.

## Not done

Nothing else notifies. A recording that stops unexpectedly, a sync conflict, or a vendor refusing
for capacity (LUM-0257) are all things a reader would want to know about while looking elsewhere,
and none of them send anything. This ticket deliberately wires one signal well rather than four
badly; the rest should be argued for individually rather than added because the mechanism now
exists.

## Closed, 2026-12-28

The owner asked for finished issues to be reviewed and closed. The eight recap notification tests pass in hosted CI. Other notifications were out of scope. PR Checks run 52356613213 passed on the PR #596 tree, which is identical to commit ff01fb5d on `main`.
