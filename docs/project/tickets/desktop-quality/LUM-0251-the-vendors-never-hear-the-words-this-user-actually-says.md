# LUM-0251 — The vendors never hear the words this user actually says

**Status:** In Review
**Track:** desktop-quality
**Priority:** P2
**Type:** feature
**Owner:** Numan Ibn Mazid
**Created:** 2026-08-27
**Updated:** 2026-08-27
**Landed:** commit 0d73da10
**Issue:** #316
**Related:** LUM-0250

## What happens

Asked for as *"custom vocabulary library to enhance and support transcription and summary… user
should be able to live edit or update from transcription… and also can add something to
vocabulary"*.

Nothing of this exists. Every vendor here accepts a biasing hint and Lumen sends none of them:

| vendor | parameter | wired |
| --- | --- | --- |
| Speechmatics | `additional_vocab` | no |
| ElevenLabs | `keyterms` | no |
| Soniox | `context` | no |

`grep -rn "additional_vocab\|keyterms\|context" apps/desktop/src-tauri/src/transcription/` finds no
use of any of them. Product names, teammates' names, internal acronyms and domain jargon are guessed
from acoustics alone, every meeting, forever — and each wrong guess also poisons the recap built on
top of it.

## Scope, in the order it has to be built

1. **A vocabulary store.** Terms, optional pronunciation or sounds-like, optional per-term scope.
   Local-first like the rest of the database; decide explicitly whether it syncs (see privacy note).
2. **Per-vendor wiring.** Each vendor's parameter has its own shape, limits and cost. Find the real
   ceiling for each — an over-long list is silently truncated or rejected by some vendors, which
   would make this feature quietly do nothing.
3. **Recap and summary.** The same terms belong in the summarisation prompt, or the recap will keep
   re-misspelling what the transcript now gets right.
4. **Add a term from the transcript.** Select a mis-transcribed word in the live or recorded
   transcript, correct it, and add the correction to the library in one action. This is the part the
   user actually asked for twice, and it is the difference between a settings page nobody fills in
   and a library that grows itself.
5. **Live edit.** Correcting the transcript in place, during or after recording. Note this overlaps
   the speaker-row editing work and must not fight it.

## Constraints that must not be lost

- **Retroactive vs live.** A term added mid-meeting cannot fix words already transcribed. Decide
  whether adding a term re-runs anything, and if not, say so in the UI rather than implying it.
- **Privacy.** A vocabulary is a list of the user's colleagues, customers and internal project
  names — among the most identifying data in the product. `scripts/check-repository-privacy.mjs`
  already forbids participant identities in the repository, and this must never reach a log, a
  fixture, or a bug report. Sending it to a vendor is a real disclosure and should be a stated,
  visible behaviour.
- **A vocabulary can make things worse.** Biasing toward a term makes the recogniser hear it where
  it was not said. A five-hundred-term library will produce false positives on short common words.
  Whatever ships needs a measured before/after on real audio, not an assumption that more terms is
  better.

## Evidence required

Recognition accuracy on a set of real meetings containing known jargon, measured with the library
empty and populated, *including* a false-positive count for terms that were not spoken. Ship only if
both move the right way.

## What is wired, and what is only built

Split honestly, because "the code exists" and "a meeting uses it" are different claims.

**Wired, end to end:**

- `vocabulary.rs` — term normalization and per-vendor payload building, 13 tests.
- `db/vocabulary_store.rs` — the library persisted per user as one `app_meta` value, 6 tests. No
  table and no migration: it is a small hand-edited list read once per meeting.
- `ipc/vocabulary.rs` — `get_custom_vocabulary`, `save_custom_vocabulary`, and
  `add_custom_vocabulary_term` for the add-from-transcript path.
- **Soniox** — the library is read once per session in `run()` and sent as `context`. Absent rather
  than empty when there is no library, so a user without one gets byte-for-byte the request they
  got before this existed.

**Built but not yet called** (they compile and are tested, and currently warn as unused):

- `speechmatics_additional_vocab` and `elevenlabs_keyterms` — the payloads are correct and tested;
  neither vendor's request is patched yet.
- `recap_prompt_block` — the recap prompt is assembled inside
  `assemblyai_gateway_recap::summarize_transcript_via_assembly_gateway`, which needs its own change
  to accept it. Until that lands, the transcript improves and the summary can still re-misspell.

**Not started:** any UI. Without it nobody can add a term, so the feature is inert in the product
however well the plumbing works. This is the next thing to build, not the last.

### Decisions taken, with reasons

- **A short term is rejected** (under 2 characters). Biasing toward "a" makes the recogniser hear it
  everywhere, which is the false-positive failure this ticket warns about.
- **Repetition and duplicates fold** case-insensitively, keeping the user's first spelling.
- **Per-vendor ceilings are ours, not the vendors'** — 100/200/100 terms, deliberately conservative,
  because a larger library raises false positives and the real limits are not verifiable from here.
  Every send reports `included` and `dropped` so truncation is visible rather than silent, which was
  the specific quiet failure named above.
- **A corrupt stored library reads as empty.** Losing a vocabulary must never be why a recording
  cannot start.
- **Nothing logs a term.** Counts and shapes only, in every path.

### Still unmeasured

The before/after accuracy on real meetings — including the false-positive count for terms that were
never spoken — has not been run. That was named as the ship condition and it still is.

## Vendor coverage, finished where it can be

| vendor | parameter | state |
| --- | --- | --- |
| Soniox | `context` | wired |
| Speechmatics | `additional_vocab` | wired, with a test asserting terms and `sounds_like` reach the request |
| ElevenLabs | `keyterms` | **not wired — deliberately** |

ElevenLabs configures a realtime session through **URL query parameters**, not a JSON config
message. The payload builder and its tests exist, but the exact parameter name and encoding for
keyterms on that endpoint cannot be verified from here, and guessing has two bad outcomes: the
parameter is ignored and the feature quietly does nothing, or the request is rejected and
transcription breaks entirely. Either is worse than the honest gap. Closing it needs one look at the
current realtime API reference.

The recap prompt is now wired too: `recap_prompt_block` is built in `post_meeting` and passed into
the gateway, so the summary spells what the transcript now gets right instead of re-misspelling it.
The block is passed as a parameter rather than read from a global, because the gateway has no
database handle and inventing one to reach it would have been the wrong shape.
