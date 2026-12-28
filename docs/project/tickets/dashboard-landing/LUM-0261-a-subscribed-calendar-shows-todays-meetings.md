# LUM-0261 — A subscribed calendar shows today's meetings

**Status:** In Review
**Track:** dashboard-landing
**Priority:** P1
**Type:** feature
**Owner:** Numan Ibn Mazid
**Created:** 2026-08-28
**Updated:** 2026-08-28
**Landed:** commit 26c80c22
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

## The roster now reaches a consumer — the weak half of what it is worth

Recording a meeting from the Today card starts it through the same `start()` the main button uses,
then titles it from the event and attaches the invite's roster to the meeting. The recap prompt gets
that roster.

The block is careful about what a roster is evidence *for*. It says the names are for spelling and
for preferring a listed name over an invented one, and that they are **not** evidence anyone spoke —
an invitee may not have attended, and somebody may have joined who was never invited. A recap that
puts words in an absent invitee's mouth because their name was on a calendar entry is worse than one
that never saw the list. Tested.

The roster is stored **on the meeting**, not re-read from the calendar later, because an invite can
be edited or deleted after the meeting happened and the recap would then be built from a list that
no longer matches the recording.

## The roster reaches the naming UI

The speaker picker now offers a **From the invite** section: the attendees who are not already a
named speaker in this meeting or a profile in the voice library. That is the *"which of these
four?"* benefit delivered to the person doing the naming rather than to the matcher — a short list
of the right names instead of a blank field.

Two things keep this safe. The options route through the existing `new_name` target, the same path
the free-text box already uses, so there is no new assignment logic to get wrong. And names already
present as a speaker or a profile are filtered out, because offering the same person twice makes
them look like two different choices.

It touches no acoustic threshold.

## Still not done — the strong half

The roster does **not** reach the speaker engine as a closed candidate set. That is the argument
that ranked this work first: four names turns open-set clustering into closed-set assignment, which
is the shape of problem the engine is bad at. Doing it means changing matching logic that has forty
tickets of tuning and a DER gate behind it, and it must be measured — named, mislabelled and
unnamed row counts with and without a roster — not assumed.

Two things I nearly got wrong wiring even the weak half, both worth knowing before the strong half
is attempted: `begin_recording` is a private function, not a command, and `start_recording` takes no
title and returns no id. The meeting has to exist before it can be titled or rostered.
