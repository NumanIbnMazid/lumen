# LUM-0261 — A subscribed calendar shows today's meetings

**Status:** In Progress
**Track:** dashboard-landing
**Priority:** P1
**Type:** feature
**Owner:** Numan Ibn Mazid
**Created:** 2026-08-28
**Updated:** 2026-08-28
**Issue:** #329
**Related:** LUM-0035, LUM-0259

## What this is

The first, local-first half of LUM-0259: read a calendar, show today's meetings, and expose the
attendee roster. No OAuth, no EventKit, no platform binding.

## Why ICS rather than Google or Microsoft

Every calendar worth reading publishes a private ICS URL. That means no third party holding a token
on the reader's behalf, no consent screen, no per-platform code, and read-only access — the worst
this can do to a calendar is nothing. It is also what the existing design chose, for the same
reasons.

macOS EventKit would add a permission prompt and work on exactly one operating system.

## What the parser is, and is not

It reads UID, SUMMARY, DTSTART, DTEND and ATTENDEE and ignores everything else. A calendar file is
untrusted input from the network, so the smallest surface that answers the question is the right
one.

**Recurrence is deliberately not expanded.** An `RRULE` event is returned with the start the feed
literally gave, which for a weekly meeting is its first occurrence. Doing it properly means
timezones, `EXDATE`, `RECURRENCE-ID` overrides and DST — a real implementation, not a helper — and a
half-right version puts meetings on the wrong day, which is worse than not offering them. Written
into the module doc so no caller assumes otherwise.

**A floating time is read as UTC** rather than guessed. Guessing a zone puts a meeting an hour out
for half the year; being explicit about the assumption is better than being quietly wrong.

## Decisions

- **The home card renders nothing when no calendar is subscribed.** An empty "Today" card shown to
  everyone who never set one up is worse than silence.
- **A missing calendar returns an empty list, not an error.** It is the normal state, not a fault,
  and an error would put a red banner on every home screen.
- **Only `http(s)` and `webcal://`.** The URL is user text that becomes a network request, so
  `file://` and `javascript:` must never be reachable through it. Tested.
- **Saving the link immediately fetches it** and reports how many meetings it found, rather than
  letting the reader discover the link was wrong at the start of their next meeting.

## A placement mistake, found by testing it

This first landed under **Settings → Transcription**, beside the vocabulary library, because that
was convenient for me. It is wrong: a calendar is not a transcription setting, and nobody looks for
it there. Browser design-QA caught it, and it moved to **General** with its own heading.

Worth recording because it is the same failure this branch has spent its life removing — five
features that existed and could not be found — and I reproduced it in the act of fixing it.

## Evidence

14 Rust tests: folded lines rejoined (without which a long title silently loses everything past 75
octets), escaped text, a colon inside a quoted parameter, date-only events, an untitled event, a
repeated UID collapsing to one meeting, a bounded attendee list, today-only filtering in start
order, an event spanning midnight counting for both days, and seven malformed or hostile feeds that
must yield nothing rather than panic. Plus URL validation, including the schemes that must be
refused.

Verified in the browser design-QA lane: the Settings field renders under General, and the home card
stays invisible with no calendar subscribed.

## Not done

The roster does **not** yet reach the speaker engine, and that is the entire reason LUM-0259 ranked
this first. Passing the attendee list in as a closed roster — and measuring whether it moves named,
mislabelled and unnamed row counts — is the next piece and the one that carries the value. This
ticket delivers the calendar; it does not yet deliver the speaker-naming improvement, and should
not be read as doing so.
