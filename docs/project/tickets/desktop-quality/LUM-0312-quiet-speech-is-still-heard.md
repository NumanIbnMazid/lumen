# LUM-0312 — Quiet speech is still heard and named

**Status:** Deferred
**Issue:** #475
**Created:** 2026-10-01
**Updated:** 2026-10-01
**Landed:**
**Owner:** Numan Ibn Mazid
**Track:** desktop-quality
**Priority:** P1
**Type:** bug
**Related:** LUM-0311, LUM-0305, LUM-0235, LUM-0199

## Problem

The speaker engine refuses to listen to any line whose level is under a fixed floor
(`EMBED_SILENCE_FLOOR_RMS`, an RMS of 0.0018, about -55 dBFS): such a line gets no voice and can
only ever read "Unknown speaker". The floor is absolute, while the voice model's own features are
level-normalised, so a quiet recording loses whole lines that are plainly speech.

Found while measuring LUM-0311 on the whole public AMI meeting TS3004a (a quiet mix: overall RMS
0.0023): 49 lines longer than a second, from all four people, were never heard, and 15–20% of the
meeting's speech stayed unnamed. Those lines pass the speech-shape check that already rejects dither
and steady noise (LUM-0235: loudness variation 0.42–0.74 against a bar of 0.15) and sit far above
the meeting's own background (its quietest tenth of 100 ms frames is about 0.0001). ES2002a (RMS
0.0075) loses 3 such lines, ES2004a (0.0157) none.

## User impact

In a quiet capture — low microphone gain, a participant far from their microphone, a quiet remote
voice — whole lines stay "Unknown speaker", which is part of what the owner reported as "a lot of
unknown speakers".

## Goals

- A quiet line that is speech is heard and can be named.
- Silence, dither and steady noise are still never heard (the LUM-0235 guarantees).

## Scope

### In scope

- Measure the levels involved: the AMI meetings' lines and backgrounds, the registered
  degenerate-audio fixtures (dither, near-silence), and the LibriSpeech fixtures at reduced gain.
- A level floor that follows the recording (for example relative to its own background) or a lower
  fixed floor that leans on the speech-shape check, chosen from that measurement.
- Tests at the embedder and degenerate-audio layers; the replay legs; the native lane.

### Out of scope

- How well a speech service transcribes quiet speech.
- Microphone gain or automatic level control.
- Short lines too brief to embed (LUM-0305).

## Plan

1. Measure; record the distributions.
2. Choose the rule; keep every existing degenerate-audio test green.
3. Build it with tests; measure every replay leg and the whole meetings of LUM-0311.

## Acceptance criteria

1. TS3004a's long quiet lines are heard (counted) and its unnamed share falls.
2. Dither, near-silence and steady-noise fixtures still yield no voice.
3. No replay leg loses final accuracy or gains groups.

## Verification

Embedder and degenerate-audio tests; the LUM-0311 replay legs and whole meetings; the full Rust
suite; the native lane; an independent review.

## Notes

2026-10-01 — Opened from the LUM-0311 measurement (journal of the run, 2026-10-01). Capabilities:
the catalog lists skills (engineering, design, code review and others); none changes this
measurement; an independent reviewer (a separate agent) before any merge.

2026-10-01 — Step 1, the levels (run-local `quiet-levels.py`; the AMI turns of at least a second
that the whole-meeting legs use; the embedder's two gates computed exactly as it does: RMS over
the row's last 12 s, and the variation of 100 ms frame levels).

| Meeting | Lines heard | Lines under the level floor, all speech-shaped | Their RMS | Meeting background (quietest tenth of 100 ms frames) |
| --- | --- | --- | --- | --- |
| ES2004a (loud mix, RMS 0.0157) | 145 | 0 | — | 0.00019 |
| ES2002a (RMS 0.0075) | 143 | 3 lines, 12 s | 0.0008–0.0012 (7–9x background) | 0.00010 |
| TS3004a (quiet mix, RMS 0.0023) | 153 | 50 lines, 172 s | 0.0003–0.0018, median 0.0015 (median 16x, least 3x background) | 0.00009 |

No line of a second or more is refused for its shape on any of the three meetings (the lowest
variation among heard lines is 0.20, against the bar of 0.15), so every refused line is refused on
level alone. The committed LibriSpeech readers keep a variation of at least 0.57 at any gain (the
measure does not depend on loudness), and fall under the level floor from about -26 dB (3 of 20
readers at gain 0.05) to almost all at -34 dB (19 of 20 at gain 0.02).

2026-10-01 — Step 2, a lower level floor measured on every replay leg (72 runs per floor: AMI two
minutes on four services, the look-alike legs, the 16 composed meetings, the LibriSpeech shapes and
twenty readers, and the three whole public AMI meetings in two line shapes; separations on, nobody
enrolled). Averages per run, the two whole-meeting line shapes as stamped / own turns:

| Level floor | Other families | Whole meetings: speech under the right person | Unnamed | Final wrong | Live wrong | Name changes |
| --- | --- | --- | --- | --- | --- | --- |
| 0.0018 (today) | — | 64.8% / 56.4% | 8.2% / 7.6% | 27.0% / 36.0% | 26.9% / 34.0% | 112 / 271 |
| 0.0009 | identical | 66.9% / 58.3% | 2.6% / 2.0% | 30.4% / 39.7% | 32.3% / 39.7% | 214 / 409 |
| 0.0005 | identical | 67.2% / 58.5% | 2.0% / 1.4% | 30.8% / 40.1% | 32.6% / 39.9% | 221 / 413 |
| 0.0003 | identical | 67.2% / 58.5% | 2.0% / 1.4% | 30.8% / 40.1% | 32.6% / 39.9% | 222 / 413 |

The quiet lines are heard, but on the quiet far-field meeting their voices are not reliable: of
about six points of speech that stops being unnamed, roughly two become right and three to four
become wrong, groups rise by two or three, and the live display changes names about twice as often
(TS3004a carries nearly all of it; for example one cut's final wrong share 24.0% → 39.6%). Every
whole-meeting run is worse on wrong names at every lower floor, so a lower level floor on its own
does not meet the bar this work is held to (no leg may lose accuracy or gain wrong names). The other
families do not move because their audio is louder than every floor tried.

2026-10-01 — Step 3, "recognise only" (the owner's choice), and the decision: Deferred.

- **The change tried** (branch `fix/lum-0312-quiet-speech-is-heard`, pushed for reference, not merged):
  a row refused only for its level is heard at a lower floor (0.0005) but takes part in no step at
  all; every other step runs exactly as today, and only then may such a row join a group founded
  from long rows, at a stricter bar, when that group beats every other by the recognition margin,
  holds no row it overlaps, and the library does not name the row as someone else. Measured on the
  same 72 replay runs; with it off, the result equals today's on every field.

  | Bar for a quiet row | Whole meetings: speech under the right person | Unnamed | Final wrong | Live wrong | Name changes | Other families |
  | --- | --- | --- | --- | --- | --- | --- |
  | today (not heard) | 64.8% / 56.4% | 8.2% / 7.6% | 27.0% / 36.0% | 26.9% / 34.0% | 112 / 271 | — |
  | z 2.0 | 68.6% / 59.3% | 3.6% / 3.9% | 27.9% / 36.8% | 27.9% / 34.9% | 146 / 321 | identical |
  | z 3.0 | 68.6% / 59.3% | 3.6% / 3.9% | 27.8% / 36.8% | 27.9% / 34.9% | 143 / 319 | identical |
  | z 4.0 | 68.6% / 59.3% | 3.7% / 4.0% | 27.8% / 36.7% | 27.8% / 34.8% | 139 / 314 | identical |

  (Stamped lines / own turns.) No new groups at any bar.
- **What it shows.** Recognising only into established groups is far more precise than lowering the
  floor: about 3.4 points of speech become right for 0.85 that become wrong (a lower floor alone:
  about 2 right for 3.5 wrong). But every bar still adds wrong names on the whole meetings, nearly
  all on the quiet TS3004a meeting (final wrong +2 to +3 points per run), and doubling the bar from
  2.0 to 4.0 barely changes it: for audio this quiet the voice score is as confident when it is
  wrong as when it is right, so no bar separates the two.
- **Decision: Deferred**, by the owner's rule for this work (ship only if no replay leg loses
  accuracy or gains wrong names; otherwise defer with the evidence). Quiet lines keep reading
  "Unknown speaker", which stays honest when the voice cannot be trusted.
- **Reconsider when** either the voice model can judge quiet far-field speech reliably (for
  example after a level-normalised or denoised front end, measured the same way), or the owner
  decides that about four more right names for each additional wrong one is worth it on quiet
  meetings.
