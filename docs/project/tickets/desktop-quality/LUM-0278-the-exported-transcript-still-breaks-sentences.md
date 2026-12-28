# LUM-0278 — The exported transcript still breaks sentences in half

**Status:** Done
**Track:** desktop-quality
**Priority:** P1
**Type:** bug
**Owner:** Numan Ibn Mazid
**Created:** 2026-09-03
**Updated:** 2026-09-04
**Issue:** https://github.com/NumanIbnMazid/lumen/issues/381
**Landed:** commit e9ff1922
**Related:** LUM-0233 (fixed this in the display layer and stopped there)

## Problem

Owner report, 2026-09-03: transcript sentences "are not meaningful sometime,
like it breaks one complete sentence to multiple lines".

The app itself does not do this any more. LUM-0233 re-flows a paragraph's
display lines so a break only ever falls at a sentence end, and measured on the
reported session it works:

| | lines | adjacent pairs splitting one sentence |
|---|---:|---:|
| in-app display, re-flowed | 41 | **2%** |

But **every file the app writes still prints one physical line per stored row**:

| | lines | adjacent pairs splitting one sentence |
|---|---:|---:|
| exported `.txt` / `.md` / `.srt` | 73 | **39%** |

So the transcript reads correctly inside Lumen and arrives broken everywhere it
is actually shared — which is the copy a reader keeps.

## Cause

`export.rs::export_turns` groups stored rows into turns by `turn_key`, and every
formatter then prints each retained text on its own line:

```rust
for text in turn.texts {
    out.push_str(&text);
    out.push('\n');
}
```

There is no sentence-completeness test anywhere in the export path. The rule
that repairs this — "merge a line into the next when the break is mid-sentence,
and cut only at terminal punctuation" — exists once, in
`transcriptParagraphReflow.ts`, and is applied only at render time in React.
Nothing carried it into the Rust exporters.

Measured on the reported session, the two available levels of repair:

- joining each **turn**'s own texts into one line: 39% → **9%**
- also merging across consecutive turns of the **same owner** while the tail is
  not sentence-complete, which is exactly the display rule: → **~2%**, the same
  number the app already shows.

## Scope

- Apply the display's sentence-merge rule to the **readable** export projection
  so `.txt` and `.md` read the way the app reads.
- One rule, tested once, shared by both readable formatters — not two copies.
- Cut only at terminal punctuation, and never edit a stored row's text.

## Out of scope

- Changing what is stored. The rows are the record and stay as they are; this is
  a projection concern, exactly as it is in the display layer.
- **`.srt` and `.json`.** The first draft of this ticket had them merging too.
  `adjacent_same_speaker_keys_share_paragraph_but_timed_formats_keep_turns`
  already pins the opposite, deliberately: a cue and a JSON segment each carry
  their own span, and collapsing two stored turns into one throws away timing
  the stored rows still hold. That decision stands; the re-flow is a readable
  projection and the timed formats keep one entry per stored turn.
- The recap and the assistant, which read stored rows through their own paths.

## Acceptance criteria

1. An exported transcript's sentence-splitting rate matches the display's on the
   same session, rather than the stored rows'.
2. No exported line is cut anywhere except at terminal punctuation.
3. A stretch of speech the recogniser never punctuated is still emitted whole
   rather than cut arbitrarily.
4. Speaker attribution in the export is unchanged: a merge never crosses owners.

## Also fixed on the way

Joining a turn's fragments on a plain space printed `alice speaking . Right
then`, because a vendor can commit punctuation as its own fragment — this
repository's own fixture carries a bare `.` between two spoken runs. Fragments
opening with punctuation that belongs to the previous word now attach to it:
`alice speaking. Right then`. `"` and `'` are deliberately excluded, since they
open a quotation at least as often as they close one.

## Verification

Measured through the shipped code path, not a model of it, over the reported
session's stored rows (structure only — line counts and break counts, no
content):

| projection | lines | mid-sentence breaks |
|---|---:|---:|
| stored rows, as exported before | 73 | 28 (**38%**) |
| readable projection, after | 43 | 1 (**2%**) |

The one remaining break is the honest case the rule refuses to touch: a stretch
the recogniser never punctuated, left whole rather than cut mid-clause.

- 11 unit tests, including the two guards that keep a merge from inventing
  attribution: never across two owners, never between two unattributed turns.
- `cargo test`: 1577 passed, 0 failed.
