# LUM-0251 — The vendors never hear the words this user actually says

**Status:** Todo
**Track:** desktop-quality
**Priority:** P2
**Type:** feature
**Owner:** Numan Ibn Mazid
**Created:** 2026-08-27
**Updated:** 2026-08-27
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
