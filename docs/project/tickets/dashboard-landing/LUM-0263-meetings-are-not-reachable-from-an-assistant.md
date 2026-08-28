# LUM-0263 — Meetings are not reachable from an assistant

**Status:** Todo
**Track:** dashboard-landing
**Priority:** P2
**Type:** feature
**Owner:** Numan Ibn Mazid
**Created:** 2026-08-28
**Updated:** 2026-08-28
**Issue:** #331
**Related:** LUM-0259

## What happens

The third gap from the competitor research (LUM-0259). Wispr Flow's Notetaker exposes meetings to
Claude and ChatGPT over MCP. Lumen has no server, no transport and no tool definitions — the only
matches anywhere in the repository are three prose mentions in docs, and there is no
`@modelcontextprotocol` dependency in any package.

## Why this is scoped rather than built

Every other gap on this branch was a fix or a wiring job. This one is greenfield **and** it is the
only surface here that hands meeting content to something outside Lumen. A half-built version of it
is not an unfinished feature, it is an unreviewed data-egress path, so the security shape has to be
decided before the first line rather than discovered afterwards.

## The decisions that must be made first

**Read-only, and provably so.** No tool may create, edit, delete or re-transcribe. The value is
answering questions about meetings; write access adds risk and no benefit.

**Local transport only.** Stdio to a client on the same machine, not a listening port. Lumen is
local-first, and a network-reachable meeting server is a different product with a different threat
model.

**Never the audio, never the whole library by default.** A tool that returns a recording, or every
transcript at once, is an exfiltration primitive. Search returns snippets with meeting ids; reading
a full transcript is a separate call for one named meeting.

**The redaction boundary already exists — reuse it.** `cross_meeting_search.rs` and
`cross_meeting_chat.rs` already answer questions across meetings on-device, snippets-only, with a
citation guard. The MCP surface should be a transport in front of that, not a second, weaker path to
the same data. Two ways to reach meeting content is how the strict one gets bypassed.

**Private notes are the hard case.** They are the reader's own words, and the composer now says
"used to write your recap" (LUM-0256) — which is not consent to hand them to a third-party
assistant. Default them out, and if they are ever included say so in the same words the composer
uses.

**Consent is per-session and visible.** The reader should be able to see that an assistant is
connected and stop it, the way they can see a recording is running.

## A suggested tool surface

- `list_meetings(query?, from?, to?, limit)` → id, title, date, duration. No content.
- `search_meetings(query)` → snippets with meeting ids, reusing the existing retrieval.
- `get_transcript(meeting_id)` → one named meeting, speaker-labelled.
- `get_recap(meeting_id)` → the stored recap, not a fresh model call.

No audio tool. No delete. No re-transcribe.

## Evidence required

A test per tool asserting what it *refuses*: no audio path returned, no whole-library dump, notes
excluded by default, and writes rejected. Those are the assertions that matter — the happy paths
will be exercised by the first person who connects a client.
