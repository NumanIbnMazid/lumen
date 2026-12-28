# Lumen ticket status board

**Updated:** 2026-12-28

This board is a compact status index. Detailed scope, acceptance criteria, and verification evidence live in each ticket. Repository evidence must use registered public-labelled or fully synthetic fixtures; private runtime data and raw agent handoffs are prohibited.

**Rule:** Update the ticket, GitHub issue, Project fields, and this board together whenever status changes.

## In Progress

| Ticket | Status | Priority | Outcome |
| --- | --- | --- | --- |
| [LUM-0361](./tickets/operations/LUM-0361-docs-site-and-weekly-audit-run-again.md) | In Progress | P2 | Publish the docs site and get the weekly audit passing again. #600. |

## In Review

| Ticket | Status | Priority | Outcome |
| --- | --- | --- | --- |
| [LUM-0359](./tickets/desktop-quality/LUM-0359-signed-updates-and-transcript-recovery.md) | In Review | P1 | Deliver signed updates, macOS microphone entitlement and permission preflight, live Bengali text, recap recovery, and the public v1.0.3 release page, README and setup guide. #593. |

## Done

Personal desktop reliability and setup, 2026-11-04.

| Ticket | Status | Priority | Outcome |
| --- | --- | --- | --- |
| [LUM-0360](./tickets/desktop-quality/LUM-0360-voice-model-download-survives-publisher-changes.md) | Done | P1 | Restored the voice model download on new installs, and published v1.0.4 with `.msi` and `.rpm` packages. #595. |
| [LUM-0354](./tickets/desktop-quality/LUM-0354-readable-backup-and-storage-controls.md) | Done | P1 | Selective local/cloud-client backups, readable folders, storage limits and safe cleanup merged in PR #587, commit 7b196520. All 13 CI checks and full local verification passed; updated app installed. Direct cloud integration remains #581. |
| [LUM-0350](./tickets/desktop-quality/LUM-0350-chatgpt-plan-connection.md) | Done | P1 | Official ChatGPT plan connection, account model catalog and recap/chat transport merged in PR #585, commit 3297b528; local verification and all 13 CI checks passed. Live sign-in and inference remain untested. |
| [LUM-0349](./tickets/cloud-platform/LUM-0349-durable-native-credential-storage.md) | Done | P1 | Durable native credential backends and safe migration merged in PR #580, commit 2a1f42e2; 13 CI checks and full local verification passed. Dependency audit follow-up #562. |
| [LUM-0353](./tickets/desktop-quality/LUM-0353-claude-sign-in-diagnostics.md) | Done | P1 | Preserve official CLI sign-in for recaps/chat and add safe auth guidance; PR #577, commit f266e18f, 13 CI checks green, local 3,257 TS and 2,495 Rust tests passed. App updated; user recap retry pending. |

## Done

Installed Claude recap compatibility, 2026-11-03.

| Ticket | Status | Priority | Outcome |
| --- | --- | --- | --- |
| [LUM-0352](./tickets/desktop-quality/LUM-0352-installed-claude-recap-compatibility.md) | Done | P1 | Installed Claude preflight repaired in PR #574 after all 13 checks passed; runtime privacy controls retained. Updated installed app and running development binary verified; #573. |

Recording and actionable desktop errors, 2026-11-03.

| Ticket | Status | Priority | Outcome |
| --- | --- | --- | --- |
| [LUM-0351](./tickets/desktop-quality/LUM-0351-actionable-recording-and-app-errors.md) | Done | P1 | Recording-only startup and contextual safe errors merged in PR #571 after all 13 checks passed; 3,253 TS and 2,490 Rust tests passed. Fixed app opened with owner approval; #570. |

Personal AI model choice and setup, 2026-11-03.

| Ticket | Status | Priority | Outcome |
| --- | --- | --- | --- |
| [LUM-0348](./tickets/desktop-quality/LUM-0348-personal-ai-model-choice-and-setup.md) | Done | P1 | Direct chat, API/Claude model and effort choices, simple startup and Help merged in PR #568 after green CI; 3,184 TS and 2,488 Rust tests passed; synthetic light/dark QA accepted. Credential and ChatGPT plan follow-ups #566/#567 remain Todo; #565. |

## Done — Open-source personal workspace — 2026-11-03

| Ticket | Status | Priority | Outcome |
| --- | --- | --- | --- |
| [LUM-0345](./tickets/desktop-quality/LUM-0345-open-source-personal-workspace.md) | Done | P1 | Personal providers, portable backup and open-source setup merged in PR #561 with all hosted checks green. Integrated verification passed 3,153 TypeScript and 2,479 native tests. JS advisories 25→0; native 26→8. Release follow-ups remain #562/#563; #560. |

## Done — Reviewed after hosted checks returned — 2026-12-28

| Ticket | Summary |
|---|---|
| [LUM-0246](./tickets/desktop-quality/LUM-0246-meetings-pagination-snaps-back-to-page-one.md) | Meetings pagination snaps back to page one. #310. |
| [LUM-0247](./tickets/operations/LUM-0247-wall-clock-assertions-make-the-rust-gate-unreliable.md) | Wall-clock assertions make the Rust gate unreliable. #311. |
| [LUM-0252](./tickets/desktop-quality/LUM-0252-a-bengali-sentence-never-ends.md) | A Bengali sentence never ends. #319. |
| [LUM-0253](./tickets/desktop-quality/LUM-0253-a-transcript-row-begins-with-a-vowel-sign-torn-from-its-consonant.md) | A transcript row begins with a vowel sign torn from its consonant. #320. |
| [LUM-0255](./tickets/desktop-quality/LUM-0255-playback-has-no-volume-and-forgets-your-speed.md) | Playback has no volume, and forgets your speed. #322. |
| [LUM-0260](./tickets/desktop-quality/LUM-0260-lumen-asks-for-a-permission-it-never-uses.md) | Lumen asks for a permission it never uses. #327. |
| [LUM-0304](./tickets/desktop-quality/LUM-0304-a-recording-start-test-no-longer-depends-on-other-tests.md) | A recording-start test no longer depends on state other tests leave behind. #449. |

## In Progress — Personal installer and publication checks — 2026-11-29

| Ticket | Status | Priority | Outcome |
| --- | --- | --- | --- |
| [LUM-0347](./tickets/operations/LUM-0347-verify-open-source-publication-and-installers.md) | In Progress | P1 | Verify personal installer builds across six targets and review GitHub exposure, signing, app behavior, storage and speaker attribution; #563. |

## In Progress — Personal Settings — 2026-11-29

| Ticket | Status | Priority | Outcome |
| --- | --- | --- | --- |
| [LUM-0358](./tickets/desktop-quality/LUM-0358-focus-personal-settings-and-keyboard-navigation.md) | In Progress | P1 | Keep managed device and account controls out of personal Settings and support keyboard tab navigation; #590. |

## Todo — Open-source release follow-ups — 2026-11-03

| Ticket | Status | Priority | Outcome |
| --- | --- | --- | --- |
| [LUM-0346](./tickets/cloud-platform/LUM-0346-resolve-legacy-native-transport-advisories.md) | Todo | P1 | Resolve remaining legacy native transport advisories and assess framework warnings; #562. |

## Todo — Personal subscription and credential follow-ups — 2026-11-03

| Ticket | Status | Priority | Outcome |
| --- | --- | --- | --- |

## In Review — Review and integration of open PRs — 2026-09-26

| Ticket | Status | Priority | Outcome |
| --- | --- | --- | --- |
| [LUM-0291](./tickets/operations/LUM-0291-review-and-integrate-open-pull-requests.md) | In Review | P0 | All six PRs merged (#349, #348, #345, #347, #418, #423); native verification and two-device QA pending. |

Tracked in #424. All six PRs are on `main`; each merge followed the owner-authorized recorded local-verification protocol (independent review, clean-commit `pnpm ci:parity` pass, coverage gaps recorded) because hosted CI is billing-blocked. Remaining before Done: native desktop verification (blocked on this machine; see LUM-0287), two-device QA for #345/#347 (LUM-0269, LUM-0264), and the hosted CI re-run under #390.

## In Review — Encrypted transcript recovery — 2026-09-14

| Ticket | Status | Priority | Outcome |
| --- | --- | --- | --- |
| [LUM-0269](./tickets/cloud-platform/LUM-0269-a-reinstall-loses-every-transcript.md) | In Review | P0 | Encrypted transcript recovery landed in #345; real two-device restoration awaits QA. |
| [LUM-0264](./tickets/cloud/LUM-0264-folders-and-tags-never-leave-this-device.md) | In Review | P1 | Folder/tag convergence landed in #347; real two-device account QA remains. |

## In Review — Configurable diarization and new speech providers — 2026-09-26

| Ticket | Status | Priority | Outcome |
| --- | --- | --- | --- |
| [LUM-0288](./tickets/cloud-platform/LUM-0288-configurable-diarization-preserves-identities.md) | In Review | P0 | Landed with PR #423 (commit 3da345d0): local and provider diarization share permanent identities; native switch check pending. |
| [LUM-0289](./tickets/cloud-platform/LUM-0289-assemblyai-live-transcription-diarization.md) | In Review | P0 | Landed with PR #423 (commit 3da345d0): managed AssemblyAI live transcription and diarization; native managed check pending. |

Tracked in #420 and #421. Landed with PR #423 as commit 3da345d0. Remaining before Done: managed native runs in the app that switch diarization modes across recordings (profiles and corrections intact) and exercise AssemblyAI end to end; blocked on this machine (macOS Accessibility and an unreachable test database; see LUM-0287).

## In Review — Muse live provider verification — 2026-09-26

| Ticket | Status | Priority | Outcome |
| --- | --- | --- | --- |
| [LUM-0290](./tickets/cloud-platform/LUM-0290-meta-muse-speech-to-text.md) | In Review | P0 | Landed with PR #423 (commit 3da345d0): Meta Muse through the managed relay; native managed check pending. |

Tracked in #422. Landed with PR #423 as commit 3da345d0; a direct probe against the real Muse service passed on 2026-09-09. Remaining before Done: a managed native run with provider switching and preserved speaker profiles, blocked on this machine (see LUM-0287).

## In Review — Live speaker reliability across vendors — 2026-09-26

| Ticket | Status | Priority | Outcome |
| --- | --- | --- | --- |
| LUM-0287 | In Review | P0 | Live speakers are decided from each turn's own audio and re-grouped about once a second; Stop uses the same method, so saved matches live. Merged as PR #427 (commit 8ffcfed6). Native desktop acceptance remains open. |

Tracked in #419. Real vendor sessions (headless, held-out voices): correctly named speech rose from 83.4% to 86.0% (Soniox), 79.4% to 89.3% (Speechmatics) and 83.1% to 91.7% (ElevenLabs). Five rounds of independent review; the last accepted it with no blocking item. Remaining limits: LUM-0292 (#425) and LUM-0293 (#426). Before Done: native desktop acceptance, blocked on this machine (Accessibility grant or a restored test database).

## Transcript recovery review repair — 2026-09-09

LUM-0269 / #344 remains In Progress. PR #345 now has repairs for account-bound
key storage, concurrent escrow setup/reset, and transcript cursor recovery.
The focused Rust gate passed 268 tests and Settings interaction passed 8.
Four existing Rust lint failures on the older PR base still require combined
verification; no merge or completion is claimed. The Project item is present,
unarchived, and verified In Progress in both status fields.

## Speaker identity is decided against the roster's own noise floor — 2026-08-27

The reason every earlier round of "speaker identification is wrong" survived its own gates: every
gate here measures public labelled corpora or registered vendor captures, and none of them
reproduces the acoustic condition of a real room. A field replay of five real recordings through
the exact production embedder, against a real 32-voice enrolled library, found the actual defect.

`gates.rs` documents its own calibration assumption — a genuine same-voice match "sits ~0.97". On
real field recordings that is false: same-voice scores run 0.610–0.926, and the most prolific
speaker, with 22 minutes of speech folded into one centroid, reaches **0.647** against their own
enrolled profile. So `MIN_ACOUSTIC_COSINE_FOR_SINGLE_OBS_MATCH = 0.60` asked a two-second
utterance to beat what 22 minutes achieves. The cosine ORDERING transfers between the enrollment
condition and the room; only the SCALE does not.

Three more defects fell out of the same replay: two enrolled profiles that are the same voice
(cosine 0.972) made **both** permanently unnameable, so a 472.9 s / 155-turn speaker was refused
at a 0.010 margin and had to be named by hand; an automatic name that reached authority was never
re-checked, and three names survived to the end of a recording scoring 0.361, 0.158 and **0.043**
against the profile they carried; and a fragment belonging to a voice already in the room had no
path back to it.

Fixed in LUM-0245 (#309, four commits, not yet merged). Through the shipped path: 23 correct names
kept, 0 changed, 3 refuted names dropped, 7 unattributed clusters named — every one by merging
into the cluster already holding that voice. Clusters named on their FIRST turn go from 11/29 to
18/29. Paid live legs pass on all three vendors with exactly the four true speakers and no
over-split. Speaker-harness DER gates byte-identical; `pnpm ci:parity` local-parity-pass.

## The reader's live-meeting findings are already measured here — 2026-08-19

A correction to a claim made earlier in this work: findings 3 and 8 were described as needing a
live capture before anything could be said about them. They do not. `pnpm ci:parity` runs two
suites against **real labelled audio**, and they measure the reader's findings directly. They are
failing, and have been — recorded as "the 18-failure pre-existing baseline", which undersold what
they are. They are not noise. They are the acceptance criteria for exactly what the reader
reported.

What they read today, per vendor, on 120 s of labelled AMI audio:

**Finding 1 — one turn split across several rows.** `prints one speaker header per continuous
same-speaker turn`:
- soniox: 19 continuous spans, **10 of them split across rows**, up to **5 rows for one turn**,
  mean 1.95.
- speechmatics: 11 spans, 2 split, max 4.

**Finding 3 — one speaker's words in another's row.** `never prints one person's name on another
person's row`:
- soniox: 34 named rows, **1 mislabelled**. `A 35.18-38.06s absorbed into a row whose majority is
  D, labelled "Speaker 1"` — the reader's "Absolutely. Yeah." case, in a test.
- speechmatics: 14 named rows, **2 mislabelled**.

**Finding 8 — rows reading "Unknown speaker".** `does not leave a row reading "Unknown speaker"`:
- soniox: 8 runs, median dwell **9.4 s**, worst **28.1 s** on one row.
- speechmatics: 12 runs, median 3.4 s, worst 22.6 s.
- elevenlabs: 0 — but the suite records *why*, and it is not a clean pass: unattributed fragments
  inherit the open row's speaker rather than showing as unknown, which hides the same defect
  behind a confident wrong name.

**Finding 8, "Speaker 8" for a known speaker.** speechmatics `truth=A labels=Speaker 1|Speaker 2`
— one true speaker rendered under two different numbered names.

## A free capture lane already exists, and today's engine is much better than the scorers show — 2026-08-19

The largest finding of this work, and it overturns two earlier conclusions in this same file.

**The free lane exists.** `scripts/build-meeting-evidence-capture.sh`, dated 2026-08-12, replays
already-captured vendor finals through **today's** Rust engine. Its own header: *"Free lane only:
no vendor key, no network call."* It runs in seconds. The owner question standing since that same
date — *spend on new captures, or build a free capture lane?* — was answered by the repository on
the day it was asked. Nobody needs to spend anything.

**The scorers have been grading an old engine.** The committed captures record the speaker ids
assigned *at the paid-capture moment*. Replaying the same soniox finals through the current
pipeline and scoring that instead:

| metric | committed capture | today's engine |
| --- | ---: | ---: |
| soniox rows with no speaker | 5 | **0** |
| soniox rows named for the wrong person | 1 | **0** |
| speechmatics rows with no speaker | 1 | **0** |
| speechmatics rows named for the wrong person | 2 | **1** |
| speechmatics turns split across rows | 2 | **1** |
| elevenlabs rows named for the wrong person | 1 | **0** |

So the **end state** of a meeting is materially better in current code than the failing suite
suggested. The suite could not see that, and equally could not have seen a regression.

**The lane re-derives attribution, not membership — and two conclusions drawn from it are
withdrawn.**

`push_replay_final` in `der_eval.rs` labels each captured final `provider-{index}` when the
capture carries no vendor label, and the committed captures carry none — `speaker_label` is not a
field on `TranscriptSegmentRow`, so the writer never recorded it. Its own doc says so: *"including
its unique-per-final synthetic label."*

A distinct vendor speaker per final means `provider_compatible` is false at every boundary, so
**every final opens its own turn**. Measured: 264 segments across 264 turn_keys, and one
continuous 17.7-second turn rendered as 48 rows of one or two words. The committed captures sit at
the opposite extreme — `turn_key` is `null` on every row, so they carry no membership either.

So:

- **Attribution numbers are meaningful.** `speaker_id` is genuinely re-derived by today's engine,
  which is what the lane was built for. The unattributed and mislabelled counts above stand.
- **Membership numbers are not.** `turnContinuity`, rows-per-span, and interjection row ownership
  all read a turn structure the harness manufactured.

**Withdrawn on that basis:**

1. *"speechmatics turns split across rows: 2 → 1"* — comparing one meaningless number with
   another.
2. *"the engine reaches zero unknown rows by folding short turns into whoever is speaking around
   them, so finding 8 was bought with finding 3."* The evidence was interjection row ownership.
   With one final per row, "absorbed into a row whose majority is D" describes a **vendor final
   that mixes two speakers' words** — the vendor's mixing, which this suite explicitly never
   asserts on — not a membership decision Lumen made. There is no measured trade.

**What this means for findings 1 and 3.** Their membership half is *not currently measurable at
all*, by either capture. That is why these assertions have failed for so long without moving: the
input they need has never existed. Attribution is measurable and has genuinely improved.

**What would unblock them.** A capture that records the vendor's speaker label per final. That is
a small change to the capture writer plus a sidecar, but it only helps *new* captures — the
existing ones cannot be retrofitted, because the label was never written down. So this does need a
fresh capture run, from either a paid vendor session or the on-device vendor in LUM-0210. The
earlier advice here — "nobody needs to spend anything" — holds for attribution and is wrong for
membership.

### What the suite can and cannot prove — corrected

An earlier version of this note said no live meeting is required to work on findings 1, 3 or 8.
That is half right, and the half it gets wrong matters.

These are **TypeScript** tests. They replay frozen vendor captures through the display layer and
never execute the Rust engine. Tested directly: removing the coverage bar in
`local_range_evidence` — the rule that decides whether a row gets a speaker at all — changed the
reported numbers **not at all** (`namedRows=34 mislabelledRows=1 unnamedRows=5` before and after,
on soniox). The engine's decisions are baked into the captures.

The file says so itself: *"The captures are paid vendor runs"*, and `.qa-fixtures/` is gitignored.

So the split is:

- **Display-layer defects are measurable and fixable today.** The grouping runs live over the
  captured rows, so the header duplication in finding 1 — one turn rendered under three names —
  would move if the grouper changed. That number is real feedback.
- **Attribution defects are frozen.** Findings 3 and 8 live in the engine, and no engine change
  can be proven against this suite without regenerating the captures, which costs vendor spend.

That second point is not new. It is the owner question standing since 2026-08-12 in
`.plumbline/runs/20260731-speaker-id-live-transcription-perfection`: *the failing scorers read
frozen paid captures, so no engine fix can be proven without either spending or building a free
capture lane — which do you want?* It is still open, and it gates findings 3 and 8.

It also means the "18-failure baseline" phrasing used throughout this session's tickets is
misleading and should not be repeated: a suite that measures the open defects is not a baseline to
be preserved, it is the target.

## Board reconciliation, verified by read-back — 2026-08-19

- **198 items, zero status drift** against the local tickets, checked field by field.
- **Four tickets had no Project item at all**, including **LUM-0223 at P0** — the ticket that owns
  the reader's "one speaker's words in another speaker's row". They were created earlier the same
  day with issues #285–#288 and the Project step was missed, so the most important open defect was
  invisible on the board it is meant to be tracked on. Added, with Status, Lumen Status, Priority,
  Track, Type and Ticket ID populated and read back.
- **35 local tickets have no visible item**, of which 31 are `Done` or `Deferred` and are archived
  on the Project rather than missing. The four active ones were the gap above.
- A **LUM-0211 id collision** — two different tickets on two branches — is recorded on issue #267
  with a reserved replacement id.
- The blocker ticket pointed at **PR #161, which is closed and on a different branch**; corrected
  to #242.

## Why 157 tickets are open — measured 2026-08-19

`main` last moved on **2026-07-25**. The integration branch is **171 commits ahead** of it, and
one PR (#242) carries them. Hosted GitHub Actions cannot start a job on this repository — a
billing block — so that PR cannot merge (LUM-0181, issue #237).

Of the 157 open tickets (131 In Progress, 15 In Review, 11 Blocked), 28 were demoted from In
Review on 2026-08-19 for exactly one reason: no `**Landed:**` field naming a commit reachable
from `main`, which `scripts/check-ticket-status.mjs` requires. Their work is real and sits in
those 171 commits.

The board is therefore accurate, not untidy, and closing tickets to shorten it would make it
lie — a ticket cannot truthfully claim In Review while nothing a reviewer could read has reached
the integration branch. One owner action (restore Actions billing, merge #242) turns most of
this queue true at once.

## In Progress

| Ticket | Status | Priority | Current focus |
| --- | --- | --- | --- |

| Ticket | Title | Track | Priority | Issue |
| --- | --- | --- | --- | --- |
| [LUM-0285](./tickets/desktop-quality/LUM-0285-a-host-led-call-absorbs-a-participant.md) | Two brief speakers merge on a degraded host-led call (located: the dominant speaker is not the attractor — two low-observation clusters collapse into each other) | desktop-quality | P1 | #403 |
| [LUM-0264](./tickets/cloud/LUM-0264-folders-and-tags-never-leave-this-device.md) | Folders and tags never leave this device (2026-09-14: PR #347 convergence repairs independently accepted; integrating onto current main; exact parity and real two-device QA pending) | cloud-platform | P1 | #334 |
| [LUM-0269](./tickets/cloud-platform/LUM-0269-a-reinstall-loses-every-transcript.md) | A reinstall loses every transcript, and the voice library forgets everyone (root cause measured: transcript bodies have never synced since the LUM-0160 containment) | cloud-platform | P0 | #344 |
| [LUM-0224](./tickets/desktop-quality/LUM-0224-a-saved-meeting-never-benefits-from-a-later-speaker-fix.md) | A saved meeting never benefits from a later speaker fix (option B landed in branch: the saved transcript now says so; option A still the owner's call) | desktop-quality | P1 | #286 |
| [LUM-0227](./tickets/desktop-quality/LUM-0227-copied-transcript-text-is-corrupted-by-the-display-layer.md) | Copied transcript text is corrupted by the display layer (clipboard half landed in branch; the ingest half is blocked on capturing a raw token stream per vendor) | desktop-quality | P1 | #289 |
| [LUM-0229](./tickets/desktop-quality/LUM-0229-a-short-word-is-printed-twice-when-the-vendor-sends-it-twice.md) | A short word is printed twice when the vendor sends it twice (fix WITHDRAWN and reverted — it dropped genuinely distinct speech; see the ticket) | desktop-quality | P1 | #291 |
| [LUM-0231](./tickets/desktop-quality/LUM-0231-a-library-name-needs-less-evidence-than-a-placeholder.md) | A library name needs less evidence than a placeholder (gate + enrolled-library proof landed in branch at commit `ccbbf1c0` / 25655de8) | desktop-quality | P1 | #297 |
| [LUM-0232](./tickets/desktop-quality/LUM-0232-vendor-diarization-is-evidence-the-speaker-engine-never-sees.md) | Vendor diarization is evidence the speaker engine never sees (95.2%-precision epoch bridge landed in branch at commit commit `c76ee8c4`; ambiguous-span extension measured at zero gain) | desktop-quality | P0 | #298 |
| [LUM-0236](./tickets/desktop-quality/LUM-0236-record-fails-with-an-unactionable-unexpected.md) | Record fails with an unactionable UNEXPECTED (silent log fixed in branch at commit commit `397c62fa`; typed UI message + Cloud & sync route remain) | desktop-quality | P2 | #293 |
| [LUM-0237](./tickets/desktop-quality/LUM-0237-the-desktop-can-be-tested-without-disturbing-the-person-at-the-keyboard.md) | The desktop can be tested without disturbing the person at the keyboard (guarded background mode + AX-by-pid helpers) | desktop-quality | P1 | #299 |
| [LUM-0238](./tickets/cloud-platform/LUM-0238-a-bonus-granted-under-a-lagged-billing-period-is-never-applied.md) | A bonus granted under a lagged billing period is never applied (fixed in branch: adjustments keyed on stable period_start; live-verified) | cloud-platform | P1 | #300 |
| [LUM-0239](./tickets/desktop-quality/LUM-0239-the-relay-uplink-takes-the-audio-ring-lock-it-does-not-need.md) | The relay uplink takes the audio ring lock it does not need (fixed in branch; all four stall tests pass on an idle machine) | desktop-quality | P2 | #301 |
| [LUM-0240](./tickets/desktop-quality/LUM-0240-the-paid-capture-lane-never-runs-the-repairs-the-product-runs.md) | The paid capture lane never runs the repairs the product runs (fixed in branch; unattributed rows 51 → 11 with no engine change) | desktop-quality | P1 | #302 |
| [LUM-0244](./tickets/desktop-quality/LUM-0244-live-meetings-speaker-oversplit-unknown-chunks-broken-words-slow-id.md) | Live meetings: speaker over-splitting, unknown short chunks, broken words, slow speaker ID (at commit `1bfdf01b`, PR #308 open, awaiting merge; live-verified 4/4 durable, engine ≤4 on all meeting legs) | desktop-quality | P1 | #307 |
| [LUM-0013](./tickets/dashboard-landing/LUM-0013-dashboard-performance-and-data-loading.md) | Dashboard performance and data loading | dashboard-landing | P1 | #53 |
| [LUM-0019](./tickets/desktop-quality/LUM-0019-ui-ux-consistency-pass.md) | UI/UX consistency pass | desktop-quality | P1 | #59 |
| [LUM-0028](./tickets/dashboard-landing/LUM-0028-api-call-observability-and-vendor-channels.md) | API call observability & vendor channel breakdown | dashboard-landing | P0 | #68 |
| [LUM-0034](./tickets/desktop-quality/LUM-0034-desktop-ui-ux-redesign-and-theme-system.md) | Desktop UI/UX redesign and theme system | desktop-quality | P0 | #74 |
| [LUM-0037](./tickets/dashboard-landing/LUM-0037-admin-dashboard-redesign-operator-console.md) | Admin dashboard redesign as operator console | dashboard-landing | P0 | #77 |
| [LUM-0038](./tickets/dashboard-landing/LUM-0038-landing-seo-growth-and-checkout-redesign.md) | Landing, SEO, growth, and checkout redesign | dashboard-landing | P0 | #78 |
| [LUM-0042](./tickets/desktop-quality/LUM-0042-quality-regression-fixtures-and-design-qa-harness.md) | Quality regression fixtures and design QA harness | desktop-quality | P1 | #82 |
| [LUM-0051](./tickets/desktop-quality/LUM-0051-language-auto-detect-and-manual-selection.md) | Language auto-detect + manual selection across live and batch | desktop-quality | P0 | #91 |
| [LUM-0061](./tickets/cloud-platform/LUM-0061-vendor-routing-strategy-and-mid-subscription-economics.md) | Vendor routing strategy (per-language + mid-session) + mid-subscription cost economics | cloud-platform | P0 | #101 |
| [LUM-0062](./tickets/cloud-platform/LUM-0062-managed-vendor-selection-and-byok-permission-server.md) | Managed-mode vendor selection (dashboard-driven) + BYO-key permission (server side) | cloud-platform | P0 | #102 |
| [LUM-0074](./tickets/desktop-quality/LUM-0074-der-gate-local-first-attribution.md) | DER regression gate for local-first attribution (Track A4) | desktop-quality | P0 | #113 |
| [LUM-0075](./tickets/desktop-quality/LUM-0075-identity-source-server-plumbing.md) | Server plumbing + default flip for `speaker_identity_source` | desktop-quality | P0 | #114 |
| [LUM-0083](./tickets/cloud-platform/LUM-0083-sync-occ-guard-generalize.md) | Cloud sync: generalize `transcript_document`'s OCC-guarded push to the other 10 tables (fixes F1) | cloud-platform | P0 | #122 |
| [LUM-0084](./tickets/cloud-platform/LUM-0084-sync-conflict-ledger-generalize.md) | Cloud sync: generalize `sync_conflict` ledger beyond `transcript_document` (fixes F50 for remaining tables) | cloud-platform | P1 | #123 |
| [LUM-0096](./tickets/desktop-quality/LUM-0096-session-detail-residual-bughunt.md) | Session Detail: residual bug-hunt findings (state race + playback seek + minor) | desktop-quality | P2 | #213 |
| [LUM-0097](./tickets/desktop-quality/LUM-0097-live-recording-residual-bughunt.md) | Live-recording flow: residual bug-hunt findings | desktop-quality | P2 | #214 |
| [LUM-0108](./tickets/desktop-quality/LUM-0108-meeting-app-mute-privacy-sync.md) | Meeting-app mute privacy synchronization | desktop-quality | P1 | #141 |
| [LUM-0110](./tickets/cloud-platform/LUM-0110-live-transcription-tuning-control-plane.md) | Dashboard-managed live transcription tuning | cloud-platform | P0 | #222 |
| [LUM-0115](./tickets/desktop-quality/LUM-0115-meeting-intelligence-production-quality-program.md) | Meeting-intelligence production quality program | desktop-quality | P1 | #162 |
| [LUM-0134](./tickets/desktop-quality/LUM-0134-live-capture-progress-and-speaker-accessibility.md) | Live capture gives no visible progress, and live speakers are distinguished only by colour | desktop-quality | P2 | #175 |
| [LUM-0137](./tickets/desktop-quality/LUM-0137-natural-meeting-accuracy-gap.md) | Accuracy on natural meetings is an order of magnitude worse than the clean-fixture evidence implies | desktop-quality | P0 | #178 |
| [LUM-0140](./tickets/desktop-quality/LUM-0140-natural-meeting-recap-decision-action-recall.md) | Natural-meeting recap misses explicit decisions and owned actions | desktop-quality | P0 | #181 |
| [LUM-0141](./tickets/desktop-quality/LUM-0141-assistant-false-decision-from-alternatives.md) | Assistant turns unresolved alternatives into a false final decision | desktop-quality | P0 | #182 |
| [LUM-0143](./tickets/desktop-quality/LUM-0143-assistant-false-abstention-and-verifier-effectiveness.md) | Assistant false abstention and verifier effectiveness | desktop-quality | P1 | #184 |
| [LUM-0147](./tickets/operations/LUM-0147-ticket-status-not-backed-by-merged-code.md) | A ticket can reach "In Review" with every criterion checked and zero commits | operations | P1 | #188 |
| [LUM-0148](./tickets/desktop-quality/LUM-0148-crash-before-finalize-leaves-meeting-audio-in-plaintext.md) | Crash before finalize can leave plaintext meeting audio | desktop-quality | P0 | #189 |
| [LUM-0151](./tickets/desktop-quality/LUM-0151-recovery-affordance-missing-from-the-product.md) | Transcript recovery is implemented in Rust and unreachable from the product | desktop-quality | P0 | #192 |
| [LUM-0152](./tickets/desktop-quality/LUM-0152-session-view-discards-the-known-failure-reason.md) | The session view discards a diagnosed failure reason and calls it "unexpected" | desktop-quality | P1 | #193 |
| [LUM-0153](./tickets/cloud-platform/LUM-0153-batch-config-sent-as-file-part-rejected-422.md) | Managed batch transcription is rejected by Speechmatics: `config` is sent as a file part | cloud-platform | P0 | #194 |
| [LUM-0156](./tickets/desktop-quality/LUM-0156-assistant-refuses-its-own-mandated-redirect.md) | Assistant verifier rejects the mandated off-topic redirect | desktop-quality | P1 | #197 |
| [LUM-0157](./tickets/desktop-quality/LUM-0157-a-wedged-uplink-socket-leaks-the-streamer-slot-forever.md) | A vendor socket that wedges before Stop leaks the streamer slot for the life of the process | desktop-quality | P0 | #198 |
| [LUM-0158](./tickets/cloud-platform/LUM-0158-managed-batch-transcribes-in-the-recap-language.md) | Managed batch must not transcribe in the recap language | cloud-platform | P0 | #199 |
| [LUM-0159](./tickets/desktop-quality/LUM-0159-transcript-document-carries-biometric-templates-to-the-cloud.md) | Transcript documents must not carry biometric templates | desktop-quality | P0 | #200 |
| [LUM-0160](./tickets/desktop-quality/LUM-0160-third-party-transcripts-and-names-sync-unencrypted.md) | Third parties' names and verbatim transcripts sync unencrypted, with no lawful basis | desktop-quality | P0 | #201 |
| [LUM-0162](./tickets/desktop-quality/LUM-0162-cargo-test-runs-against-the-owners-real-lumen-data-root.md) | Rust tests must fail closed without an isolated data root | desktop-quality | P1 | #203 |
| [LUM-0163](./tickets/desktop-quality/LUM-0163-off-grid-context-duplication-contradicts-its-own-comments.md) | Local acoustic contexts can duplicate and overlap | desktop-quality | P2 | #204 |
| [LUM-0164](./tickets/desktop-quality/LUM-0164-live-transcript-a11y-contrast-and-missing-aria-live.md) | The live transcript's most-read text fails contrast, and nothing is announced | desktop-quality | P2 | #205 |
| [LUM-0165](./tickets/desktop-quality/LUM-0165-ring-drain-is-o-n-and-amplifies-runtime-starvation.md) | The audio ring drain is O(ring length) and amplifies the starvation it suffers from | desktop-quality | P2 | #206 |
| [LUM-0166](./tickets/desktop-quality/LUM-0166-local-db-copies-stay-0644-and-the-managed-path-drops-finish-reason.md) | Harden local database modes and preserve finish reason | desktop-quality | P1 | #207 |
| [LUM-0167](./tickets/desktop-quality/LUM-0167-custom-template-recaps-skip-every-evidence-guard.md) | Custom recap templates bypass evidence guards | desktop-quality | P0 | #208 |
| [LUM-0168](./tickets/desktop-quality/LUM-0168-recap-injects-the-products-own-name-into-user-meeting-content.md) | Recap can inject the product name into meeting content | desktop-quality | P1 | #209 |
| [LUM-0169](./tickets/desktop-quality/LUM-0169-custom-template-section-headings-include-the-internal-hint.md) | Custom-template section headings render with the internal hint appended | desktop-quality | P2 | #210 |
| [LUM-0170](./tickets/desktop-quality/LUM-0170-recap-cost-is-invisible-and-entity-spellings-are-invented.md) | Recap cost is hidden and entity spellings can be invented | desktop-quality | P2 | #211 |
| [LUM-0172](./tickets/desktop-quality/LUM-0172-recap-content-gate-has-no-evidence-predicate.md) | The recap content gate has no evidence predicate, so an unanchored recap can persist silently | desktop-quality | P2 | #229 |
| [LUM-0173](./tickets/desktop-quality/LUM-0173-recap-evidence-promises-verbatim-and-nothing-checks-it.md) | Recap evidence contract overstates verbatim guarantees | desktop-quality | P2 | #230 |
| [LUM-0176](./tickets/desktop-quality/LUM-0176-menu-bar-is-the-stock-tauri-default-with-no-app-commands.md) | The menu bar is Tauri's stock default, so no command has a discoverable keyboard route | desktop-quality | P2 | #232 |
| [LUM-0177](./tickets/operations/LUM-0177-ticket-status-guard-silently-skips-24-tickets.md) | The ticket-status guard silently skips 24 tickets, so its 24 oldest subjects can claim Done unchallenged | operations | P1 | #233 |
| [LUM-0178](./tickets/desktop-quality/LUM-0178-decrypt-recording-leaves-an-unbounded-plaintext-copy-in-the-recordings-root.md) | `decrypt-recording.mjs` leaves a permanent, unbounded plaintext copy of a meeting inside the recordings root | desktop-quality | P2 | #234 |
| [LUM-0179](./tickets/operations/LUM-0179-agent-rust-edits-hot-restart-the-owners-live-app-against-real-data.md) | Development watchers must not reopen non-test data after agent edits | operations | P1 | #236 |
| [LUM-0183](./tickets/operations/LUM-0183-rules-standardization-and-workflow-completion.md) | Standardize the rule surface and complete the agentic workflow rollout | operations | P1 | #241 |
| [LUM-0184](./tickets/operations/LUM-0184-productize-agentic-workflow-toolkit.md) | Productize the agentic workflow as a reusable public toolkit | operations | P1 | #243 |
| [LUM-0185](./tickets/operations/LUM-0185-ci-unavailable-verification-contingency.md) | The blocked-CI protocol is unreachable for most tools and looser than the workflow it replaces | operations | P0 | #245 |
| [LUM-0186](./tickets/operations/LUM-0186-scrub-private-meeting-derived-repository-artifacts.md) | Scrub private meeting-derived repository artifacts before merge | operations | P0 | #246 |
| [LUM-0188](./tickets/dashboard-landing/LUM-0188-dashboard-storage-truth-and-vendor-control-accessibility.md) | Dashboard storage truth and vendor-control accessibility | dashboard-landing | P1 | #249 |
| [LUM-0189](./tickets/cloud-platform/LUM-0189-vendor-routing-must-be-distinct-operational-and-fail-closed.md) | Vendor routing must be distinct, operational, and fail closed | cloud-platform | P0 | #250 |
| [LUM-0192](./tickets/desktop-quality/LUM-0192-short-turns-never-get-a-speaker.md) | Short turns never get a speaker | desktop-quality | P0 | #253 |
| [LUM-0194](./tickets/desktop-quality/LUM-0194-screen-readers-hear-transcript-rows-as-one-run-on-word.md) | Screen readers hear transcript and session rows as one run-on word | desktop-quality | P2 | #255 |
| [LUM-0195](./tickets/desktop-quality/LUM-0195-a-narrow-window-clips-the-home-surface.md) | A narrow window clips the home surface instead of reflowing it | desktop-quality | P2 | #256 |
| [LUM-0196](./tickets/desktop-quality/LUM-0196-the-caption-hint-tells-you-to-open-what-you-are-reading.md) | The caption hint tells you to open what you are already reading | desktop-quality | P2 | #257 |
| [LUM-0200](./tickets/operations/LUM-0200-the-vendor-probe-scores-words-that-were-never-played.md) | The vendor probe scores words that were never played | operations | P1 | #261 |
| [LUM-0202](./tickets/desktop-quality/LUM-0202-attribution-arriving-late-moves-words-to-another-line.md) | Attribution arriving late moves words to another line | desktop-quality | P0 | #263 |
| [LUM-0204](./tickets/desktop-quality/LUM-0204-room-tone-becomes-a-participant.md) | Room tone becomes a participant | desktop-quality | P1 | #265 |
| [LUM-0206](./tickets/desktop-quality/LUM-0206-a-new-speakers-opening-words-stay-unknown-forever.md) | A new speaker's opening words stay Unknown speaker forever | desktop-quality | P0 | #271 |
| [LUM-0211](./tickets/desktop-quality/LUM-0211-large-meeting-histories-stay-fast.md) | Large meeting histories stay fast and lightweight | desktop-quality | P0 | #268 |
| [LUM-0010](./tickets/desktop-quality/LUM-0010-first-run-cloud-onboarding.md) | First-run cloud onboarding | desktop-quality | P0 | #50 |
| [LUM-0021](./tickets/operations/LUM-0021-launch-qa-and-release-readiness.md) | Launch QA and release readiness | operations | P0 | #61 |
| [LUM-0030](./tickets/operations/LUM-0030-lumen-2-redesign-program-command-center.md) | Lumen 2.0 redesign program command center | operations | P0 | #70 |
| [LUM-0058](./tickets/cloud-platform/LUM-0058-cloud-sync-redesign-from-scratch.md) | Cloud sync + data platform: redesign from scratch | cloud-platform | P0 | #98 |
| [LUM-0065](./tickets/cloud-platform/LUM-0065-live-session-slot-self-heal.md) | Live-session concurrency slot self-heal (fix permanent `concurrency_limit` lockout) | cloud-platform | P0 | #105 |
| [LUM-0079](./tickets/desktop-quality/LUM-0079-voiceprint-optin-recovery-onboarding.md) | Track B/4: opt-in + recovery-passphrase UI + new-device onboarding | desktop-quality | P1 | #118 |
| [LUM-0104](./tickets/cloud-platform/LUM-0104-backfill-provider-rate-cards-on-startup.md) | Backfill provider rate cards on existing databases | cloud-platform | P0 | #220 |
| [LUM-0105](./tickets/dashboard-landing/LUM-0105-localhost-dashboard-cors.md) | Support dashboard access through localhost in local development | dashboard-landing | P1 | #221 |
| [LUM-0109](./tickets/cloud-platform/LUM-0109-local-cloud-live-vendor-environment-parity.md) | Local cloud stack must pass configured live-vendor credentials | Unspecified | P0 | #142 |
| [LUM-0112](./tickets/dashboard-landing/LUM-0112-local-dashboard-auth-parity.md) | Local dashboard admin-auth parity | dashboard-landing | P0 | #224 |
| [LUM-0121](./tickets/desktop-quality/LUM-0121-live-grant-reconnect-remint.md) | Re-mint the live grant on mid-session vendor reconnect | desktop-quality | P2 | #159 |
| [LUM-0122](./tickets/cloud-platform/LUM-0122-voiceprint-withdrawal-remote-wipe.md) | Voiceprint consent withdrawal: remote wipe of ciphertext + escrow | cloud-platform | P1 | #160 |
| [LUM-0123](./tickets/desktop-quality/LUM-0123-elevenlabs-partial-transcript-stability.md) | ElevenLabs partial-transcript stability | desktop-quality | P1 | #164 |
| [LUM-0124](./tickets/desktop-quality/LUM-0124-conversation-insights-speaker-count-parity.md) | Conversation-insights speaker-count parity | desktop-quality | P1 | #165 |
| [LUM-0125](./tickets/desktop-quality/LUM-0125-recap-gateway-response-format-compatibility.md) | Recap gateway response-format compatibility | desktop-quality | P1 | #166 |
| [LUM-0126](./tickets/desktop-quality/LUM-0126-assistant-safe-abstention-canonicalization.md) | Assistant safe-abstention canonicalization | desktop-quality | P1 | #167 |
| [LUM-0127](./tickets/cloud-platform/LUM-0127-unpriced-managed-llm-model-fail-closed.md) | Fail closed for unpriced managed LLM models | cloud-platform | P0 | #168 |
| [LUM-0128](./tickets/desktop-quality/LUM-0128-assistant-provisional-speaker-identity-leak.md) | Prevent provisional speaker labels from masquerading as identity in Assistant | desktop-quality | P1 | #169 |
| [LUM-0129](./tickets/desktop-quality/LUM-0129-recap-speaker-certainty-boundary.md) | Keep internal speaker clusters out of recaps and session titles | desktop-quality | P0 | #170 |
| [LUM-0132](./tickets/desktop-quality/LUM-0132-empty-recap-accepted-as-normal-result.md) | A recap with no supported content is shown as a normal result | desktop-quality | P1 | #173 |
| [LUM-0135](./tickets/desktop-quality/LUM-0135-assistant-exposes-internal-cluster-ids.md) | Assistant shows users internal speaker cluster ids | desktop-quality | P2 | #176 |
| [LUM-0138](./tickets/cloud-platform/LUM-0138-reconnect-blocked-by-own-concurrency-slot.md) | A mid-meeting reconnect is blocked by the concurrency slot it already holds | cloud-platform | P0 | #179 |
| [LUM-0142](./tickets/dashboard-landing/LUM-0142-admin-table-false-row-interaction-hint.md) | Admin tables advertise unavailable row interaction | dashboard-landing | P2 | #183 |
| [LUM-0203](./tickets/desktop-quality/LUM-0203-a-vendor-that-rarely-commits-renders-as-one-wall-of-text.md) | A vendor that rarely commits renders as one wall of text | desktop-quality | P1 | #264 |

## In Review

| Ticket | Title | Track | Priority | Issue |
| --- | --- | --- | --- | --- |
| [LUM-0336](./tickets/desktop-quality/LUM-0336-words-the-vendor-had-not-confirmed-are-kept-when-a-live-session-ends.md) | Session-end words preserved in PR #554; strict verification cleanup landed in PR #558, commit 4a92af27. Native network-drop measurement remains unverified. | desktop-quality | P1 | #539 |
| [LUM-0330](./tickets/desktop-quality/LUM-0330-a-person-back-after-a-long-silence-is-the-same-speaker-while-recording.md) | Returning-speaker improvement landed in PR #556, commit fc61cd31; fresh parity and full speaker harness passed. Long-window and early-rename limits remain in LUM-0340, LUM-0341 and LUM-0343. | desktop-quality | P1 | #532 |
| [LUM-0337](./tickets/desktop-quality/LUM-0337-soniox-gets-its-key-with-the-connection-before-15-january-2027.md) | Soniox gets its key with the connection before 15 January 2027 (landed 2026-10-14 as commit b258bdf6, PR #549: the key goes in the Authorization header of the request that opens the connection; waits for a release before 15 January 2027 (criterion 5)) | desktop-quality | P1 | #540 |
| [LUM-0306](./tickets/desktop-quality/LUM-0306-name-an-unnamed-speaker-in-one-step.md) | Naming an unnamed speaker from one of their lines takes one step (owner decision 2026-09-30: a brand-new name needs no confirmation; moving lines to an existing person still asks) | desktop-quality | P2 | #460 |
| [LUM-0307](./tickets/desktop-quality/LUM-0307-a-short-unnamed-reply-sits-compactly.md) | A short unnamed reply sits compactly in the transcript (owner decision 2026-09-30: one quiet row with an unknown marker instead of its own "Unknown speaker" block) | desktop-quality | P2 | #462 |
| [LUM-0308](./tickets/operations/LUM-0308-the-parity-gate-names-a-failing-test.md) | The local CI gate names the test that failed (a Rust test failed once at PR #455's head and could not be named) | operations | P2 | #464 |
| [LUM-0302](./tickets/desktop-quality/LUM-0302-a-saved-meeting-shows-its-content-first.md) | A saved meeting shows its content first, and speakers are easy to name and fix (landed in four phases, #444, #452, #453, #454: content first, plain lines with actions on hover, naming in one step, a calmer voice library) | desktop-quality | P1 | #443 |
| [LUM-0300](./tickets/desktop-quality/LUM-0300-a-voice-library-name-goes-only-on-its-owners-voice.md) | A voice-library name goes only on its owner's voice (landed, #446 and #451: wrong-name time -88% in-domain, -98% on the AMI meeting; the replay criterion is still to read) | desktop-quality | P0 | #438 |
| [LUM-0299](./tickets/desktop-quality/LUM-0299-a-new-voice-gets-its-own-speaker-label-within-seconds.md) | A new voice gets its own speaker label within seconds (landed, #447: a new speaker is numbered a median 4.4 s after their first line in the driven lane, was 8.8 s; the on-screen reading is still to take) | desktop-quality | P0 | #437 |
| [LUM-0296](./tickets/desktop-quality/LUM-0296-live-names-stop-changing-on-read-lines.md) | Live speaker names stop changing on lines people have already read (native run 7: 15 of 37 lines changed speaker after first being named, with nobody enrolled) | desktop-quality | P1 | #432 |
| [LUM-0295](./tickets/desktop-quality/LUM-0295-name-the-first-speakers-in-seconds.md) | Name the first speakers within seconds, not half a minute (landed: names show a median 1.8 s after a line appears, was ~25 s; the roster's first-name delay continues in LUM-0299) | desktop-quality | P1 | #430 |
| [LUM-0294](./tickets/desktop-quality/LUM-0294-live-captions-keep-up-with-the-newest-line.md) | Live captions keep up with the newest line, and waiting lines stop repeating their label (found in LUM-0287's native acceptance: the recording window stops following about 8 s in) | desktop-quality | P1 | #429 |
| [LUM-0221](./tickets/desktop-quality/LUM-0221-elevenlabs-rows-with-no-speaker-render-as-somebody.md) | ElevenLabs rows with no speaker are rendered as somebody | desktop-quality | P1 | #283 |
| [LUM-0265](./tickets/desktop-quality/LUM-0265-absence-of-evidence-is-spent-as-evidence.md) | Absence of acoustic evidence is spent as evidence | desktop-quality | P0 | #336 |
| [LUM-0197](./tickets/desktop-quality/LUM-0197-the-main-window-cannot-show-a-meeting-being-transcribed.md) | The main window cannot show a meeting being transcribed | desktop-quality | P1 | #258 |
| [LUM-0191](./tickets/desktop-quality/LUM-0191-live-captions-must-not-reflow-between-lines.md) | Live captions must not reflow between lines | desktop-quality | P0 | #252 |
| [LUM-0228](./tickets/desktop-quality/LUM-0228-a-block-of-one-speakers-lines-can-only-be-corrected-one-row-at-a-time.md) | A block of one speaker's lines can only be corrected one row at a time (landed in branch: the block header now changes the whole block's speaker) | desktop-quality | P1 | #290 |
| [LUM-0205](./tickets/desktop-quality/LUM-0205-live-words-appear-under-unknown-speaker-then-move.md) | Live words appear under Unknown speaker, then move to the line above | desktop-quality | P0 | #270 |
| [LUM-0161](./tickets/desktop-quality/LUM-0161-short-rows-are-attributed-by-a-rule-measured-at-0-20-percent-correct.md) | Short rows can inherit the wrong acoustic speaker | desktop-quality | P1 | #202 |
| [LUM-0154](./tickets/desktop-quality/LUM-0154-unknown-speaker-dominates-the-saved-transcript.md) | Excessive unknown-speaker lines in saved transcripts | desktop-quality | P0 | #195 |
| [LUM-0146](./tickets/desktop-quality/LUM-0146-persistence-speaker-budget-nulls-attributed-segments.md) | Persistence speaker budget must not null attributed segments | desktop-quality | P1 | #187 |
| [LUM-0091](./tickets/desktop-quality/LUM-0091-turn-boundary-speaker-mislabel.md) | New speaker's first seconds get attributed to the previous speaker | desktop-quality | P1 | #130 |
| [LUM-0118](./tickets/desktop-quality/LUM-0118-speaker-attribution-terminal-convergence.md) | Speaker attribution terminal convergence | desktop-quality | P0 | #163 |
| [LUM-0286](./tickets/desktop-quality/LUM-0286-speaker-attribution-goes-through-a-grid-instead-of-the-row.md) | Saved row attribution: PR #418 merged as commit f3b87cb9 on 2026-09-26; stays In Progress because acceptance criterion 1 (`dominant-live`) measures the live path, which is not fixed yet, and native acceptance is still open | desktop-quality | P0 | #417 |
| [LUM-0207](./tickets/desktop-quality/LUM-0207-one-speakers-monologue-shatters-into-many-rows.md) | One speaker's monologue shatters into many rows | desktop-quality | P1 | #269 |
| [LUM-0270](./tickets/desktop-quality/LUM-0270-a-meeting-records-with-the-microphone-only-and-lumen-never-says-so.md) | A meeting records with the microphone only, and Lumen never says so (landed in commit `08243de9`; the native click-through on a machine actually missing the permission is still outstanding) | desktop-quality | P0 | #351 |
| [LUM-0267](./tickets/desktop-quality/LUM-0267-a-known-voice-is-named-as-the-wrong-person-or-not-named-at-all.md) | A known voice is named as the wrong person, or not named at all (fix written and measured; whole speaker harness re-run clean 2026-09-01 — wrong rows 23.3% → 3.3% unpaced, 26.7% → 10.0% paced. landed in commit `45c5a809`; the superseded acceptance criteria need the owner's confirmation) | desktop-quality | P0 | #340 |
| [LUM-0022](./tickets/operations/LUM-0022-observability-and-diagnostics.md) | Observability and diagnostics | operations | P1 | #62 |
| [LUM-0025](./tickets/desktop-quality/LUM-0025-speaker-correction-negative-learning.md) | Speaker correction: negative learning (un-teach wrong matches) | desktop-quality | P0 | #65 |
| [LUM-0277](./tickets/desktop-quality/LUM-0277-the-device-owner-is-known-and-the-engine-has-to-guess.md) | The device owner is known, and the engine still has to guess (landed in commit `ac333ec7`: a microphone row can no longer be given to a far-end cluster; local speaker identified 14/14) | desktop-quality | P0 | #365 |
| [LUM-0276](./tickets/desktop-quality/LUM-0276-a-second-speaker-can-be-structurally-unable-to-exist.md) | A second speaker can be structurally unable to exist (landed in commit `82ba671b`: cluster assignment is judged against its own noise floor, so a degraded leg stops merging people — wrong rows 16.7% to 0%, all four participants present) | desktop-quality | P0 | #360 |
| [LUM-0041](./tickets/operations/LUM-0041-privacy-security-compliance-redesign-review.md) | Privacy, security, and compliance redesign review | operations | P0 | #81 |
| [LUM-0043](./tickets/cloud-platform/LUM-0043-vendor-abstraction-and-routing-platform.md) | Vendor abstraction, capability routing, and hot-swap side-effect propagation | cloud-platform | P0 | #83 |
| [LUM-0050](./tickets/cloud-platform/LUM-0050-speechmatics-diarization-adapter.md) | Speechmatics diarization capability adapter | cloud-platform | P1 | #90 |
| [LUM-0054](./tickets/desktop-quality/LUM-0054-persist-per-meeting-language.md) | Persist per-meeting transcription + detected language | desktop-quality | P1 | #94 |
| [LUM-0060](./tickets/operations/LUM-0060-error-handling-reporting-logging.md) | Error handling, safe error reporting, and structured logging (app + dashboard + landing) | operations | P0 | #100 |
| [LUM-0063](./tickets/desktop-quality/LUM-0063-acoustic-tap-vendor-clock-alignment.md) | Acoustic tap ↔ vendor clock alignment (fix wrong-window turn embeddings) | desktop-quality | P1 | #103 |
| [LUM-0064](./tickets/desktop-quality/LUM-0064-wire-acoustic-library-match-recognition.md) | Wire acoustic library-match into recognition (vendor-agnostic voice recognition) | desktop-quality | P1 | #104 |
| [LUM-0072](./tickets/desktop-quality/LUM-0072-load-voice-library-into-live-engine.md) | Load the enrolled voice library into the live acoustic engine | desktop-quality | P0 | #112 |
| [LUM-0082](./tickets/cloud-platform/LUM-0082-sync-composite-cursor-generalize.md) | Cloud sync: generalize `meeting`'s composite pull cursor to the other 11 tables (fixes F2) | cloud-platform | P1 | #121 |
| [LUM-0085](./tickets/desktop-quality/LUM-0085-sync-conflict-ui-per-table.md) | Cloud sync: extend conflict-resolution UI to non-transcript conflicts | desktop-quality | P2 | #124 |
| [LUM-0089](./tickets/desktop-quality/LUM-0089-cross-vendor-speaker-identity.md) | One named voice must resolve to the SAME identity across all vendors | desktop-quality | P0 | #128 |
| [LUM-0093](./tickets/desktop-quality/LUM-0093-onnx-coreml-execution-provider.md) | CoreML execution provider for on-device ONNX (cut speaker-ID inference latency) | desktop-quality | P3 | #132 |
| [LUM-0099](./tickets/cloud/LUM-0099-admin-users-500-and-error-observability.md) | `/admin/users` HTTP 500 + un-logged 500 causes (error observability) | cloud (apps/api) | P1 | #216 |

## Todo

| Ticket | Title | Track | Priority | Issue |
| --- | --- | --- | --- | --- |
| [LUM-0355](./tickets/cloud-platform/LUM-0355-direct-cloud-backup-providers.md) | Connect personal cloud drives with verified uploads | cloud-platform | P1 | #581 |
| [LUM-0342](./tickets/desktop-quality/LUM-0342-a-live-session-that-fails-on-sending-reports-the-vendors-reason-and-keeps-its-words-at-stop.md) | A live session that fails on sending reports the vendor's reason and keeps its words at Stop (opened 2026-10-14 from LUM-0336's reviews: when the send side fails first, a refusal the vendor sent is not what the reconnect loop sees, and a Stop during a stalled send loses the last words, as on main) | desktop-quality | P2 | #553 |
| [LUM-0340](./tickets/desktop-quality/LUM-0340-a-look-alike-is-not-shown-under-a-quiet-speakers-name-while-recording.md) | A look-alike is not shown under a quiet speaker's name while recording (opened 2026-10-14 from LUM-0330: the two rules that kept a look-alike off a quiet speaker's earlier lines were measured and taken out, and the bench cannot name speakers yet) | desktop-quality | P2 | #548 |
| [LUM-0341](./tickets/desktop-quality/LUM-0341-a-person-who-spoke-once-early-is-the-same-speaker-when-they-come-back-while-recording.md) | A person who spoke once early is the same speaker when they come back while recording (opened 2026-10-14 from LUM-0330: the seventh review's fix for a speaker heard on one unit before the window was measured and taken out) | desktop-quality | P2 | #551 |
| [LUM-0343](./tickets/desktop-quality/LUM-0343-a-rename-made-early-on-a-return-keeps-the-persons-next-lines-while-recording.md) | A rename made early on a return keeps the person's next lines while recording (opened 2026-10-14 from LUM-0330: the ninth review asked that a rename of a return's speaker be measured where it happens, live and at Stop, after both of the eighth review's fixes failed the rule on the bench's other rename) | desktop-quality | P2 | #555 |
| [LUM-0331](./tickets/desktop-quality/LUM-0331-the-saved-speaker-pass-reads-a-long-recording-in-pieces.md) | The saved speaker pass reads a long recording in pieces (opened 2026-10-11 from LUM-0328: the pass over a saved recording now takes meetings of up to 3 hours and loads the whole recording first, 2.06 GB at its peak on a 143-minute public meeting) | desktop-quality | P3 | #533 |
| [LUM-0332](./tickets/desktop-quality/LUM-0332-a-speaker-nobody-named-stays-one-speaker-at-stop-when-others-are-named.md) | A speaker nobody named stays one speaker at Stop when others are named (opened 2026-10-12 from LUM-0328: in a long meeting where the reader named two or more speakers, a person the reader did not name can stay split in two at Stop, because a stray line of theirs shown under a named speaker counts as the reader's decision for the whole stretch) | desktop-quality | P2 | #534 |
| [LUM-0334](./tickets/desktop-quality/LUM-0334-a-sliver-split-off-a-person-does-not-keep-them-as-two-speakers-at-stop.md) | A sliver split off a person does not keep them as two speakers at Stop (opened 2026-10-12 from LUM-0328: in some long meetings a person is saved as two speakers because their later speech sounds a little nearer a few seconds a window split off them; the rule that mends it was measured on 56 real-audio runs and not shipped, because it joins a look-alike who said little early to the wrong person) | desktop-quality | P2 | #536 |
| [LUM-0321](./tickets/desktop-quality/LUM-0321-a-recap-sections-time-points-at-the-lines-it-cites.md) | A recap section's time points at the lines it cites (opened 2026-10-07: 31% of section times in 71 saved recaps were past the meeting's end and are clamped to its last second; not shown anywhere yet, so low priority) | desktop-quality | P3 | #504 |
| [LUM-0301](./tickets/desktop-quality/LUM-0301-recaps-on-the-eu-gateway-fail-with-the-default-model.md) | Recaps on the EU gateway fail with the default model (the EU host answers "model gpt-5-nano is not supported"; found while measuring LUM-0298) | desktop-quality | P2 | #441 |
| [LUM-0230](./tickets/desktop-quality/LUM-0230-live-meeting-findings-2026-08-19.md) | The eight live-meeting findings, and where each one lives (index only — no scope of its own) | desktop-quality | P1 | #292 |
| [LUM-0103](./tickets/desktop-quality/LUM-0103-sparse-observation-speaker-overdetection.md) | Sparse-observation speaker over-detection | desktop-quality | P0 | #138 |
| [LUM-0090](./tickets/desktop-quality/LUM-0090-soniox-live-latency.md) | Soniox live transcription latency must remain realtime | desktop-quality | P0 | #129 |
| [LUM-0292](./tickets/desktop-quality/LUM-0292-live-speaker-units-hold-one-person.md) | Live speaker units that hold one person each (live turns follow the grid's timing: the same Speechmatics lines scored 85–91% across runs) | desktop-quality | P1 | #425 |
| [LUM-0293](./tickets/desktop-quality/LUM-0293-stop-discarded-grid-work.md) | Stop the grid's discarded work while the live attributor owns rows (source crops and Soniox boundary planning; CPU only) | desktop-quality | P2 | #426 |
| [LUM-0297](./tickets/desktop-quality/LUM-0297-screen-reader-scrolling-in-live-captions.md) | Live captions honour a screen reader's scrolling while people speak (known limit of LUM-0294's follow fix) | desktop-quality | P2 | #433 |
| [LUM-0284](./tickets/desktop-quality/LUM-0284-simultaneous-speech-is-forced-into-a-single-speaker.md) | Simultaneous speech is forced into a single speaker (13.7-16.4% of speech filed under a non-dominant speaker on AMI; every multi-speaker row is simultaneous, so no split can fix it) | desktop-quality | P1 | #401 |
| [LUM-0279](./tickets/desktop-quality/LUM-0279-a-speaker-label-changes-in-the-middle-of-a-sentence.md) | A speaker label changes in the middle of a sentence (corrected: ~90% of residual breaks are unowned rows, not label changes, and every real label change measured was a genuine speaker change) | desktop-quality | P3 | #385 |
| [LUM-0280](./tickets/operations/LUM-0280-the-vendor-gates-cannot-fail-when-a-participant-is-lost.md) | The vendor gates cannot fail when a participant is lost (`durable_speakers <= truth` passes 3 of 4, and 0 of 4) | operations | P2 | #386 |
| [LUM-0241](./tickets/desktop-quality/LUM-0241-the-unknown-speaker-assertions-contradict-the-decided-rendering-rule.md) | The Unknown speaker assertions contradict the decided rendering rule (scorer vs policy; needs independent review) | desktop-quality | P2 | #303 |
| [LUM-0274](./tickets/desktop-quality/LUM-0274-one-test-file-needs-three-and-a-half-gigabytes.md) | One test file needs three and a half gigabytes (CI heap cap raised as a mitigation; the weight itself remains) | desktop-quality | P2 | #357 |
| [LUM-0275](./tickets/desktop-quality/LUM-0275-a-starvation-test-encodes-a-macos-socket-buffer.md) | A starvation test encodes a macOS socket buffer as a general truth (deterministic Linux-only failure; the last check red on every PR) | desktop-quality | P1 | #358 |
| [LUM-0271](./tickets/cloud-platform/LUM-0271-the-batch-fallback-answers-a-failed-meeting-with-a-500.md) | The fallback that should rescue a failed meeting answers with a 500 (needs the API logs for the recorded correlation ids) | cloud-platform | P1 | #353 |
| [LUM-0190](./tickets/dashboard-landing/LUM-0190-dashboard-narrow-width-navigation-and-form-accessibility.md) | Dashboard narrow-width navigation and form accessibility | dashboard-landing | P1 | #251 |
| [LUM-0039](./tickets/cloud-platform/LUM-0039-payment-gateway-and-global-subscription-review.md) | Payment gateway and global subscription review | cloud-platform | P0 | #79 |
| [LUM-0057](./tickets/desktop-quality/LUM-0057-cross-device-voiceprint-sync-e2e.md) | Cross-device voiceprint sync (end-to-end encrypted, zero-knowledge) | desktop-quality | P1 (after LUM-0055 device-local matching lands) | #97 |
| [LUM-0087](./tickets/cloud-platform/LUM-0087-sync-contract-cleanup.md) | Cloud sync: contract phase — remove dormant pre-redesign cursor/upsert code | cloud-platform | P2 | #126 |
| [LUM-0092](./tickets/desktop-quality/LUM-0092-session-detail-layout-redesign.md) | Session detail redesign: transcript readability, recap width, AI assistant UX | desktop-quality | P1 | #131 |
| [LUM-0095](./tickets/desktop-quality/LUM-0095-consolidation-over-merges-distinct-speakers.md) | Residual speaker over-split on one meeting (English-6) under shipping pyannote segmentation | desktop-quality | P3 | #134 |
| [LUM-0136](./tickets/desktop-quality/LUM-0136-recap-generation-variance.md) | Regenerating a recap silently changes which sections exist | desktop-quality | P2 | #177 |
| [LUM-0144](./tickets/cloud-platform/LUM-0144-unclean-shutdown-never-releases-live-session-slot.md) | Unclean shutdown can retain a live-session slot | cloud-platform | P0 | #185 |
| [LUM-0150](./tickets/desktop-quality/LUM-0150-evaluate-sqlcipher-for-the-transcript-database.md) | Evaluate SQLCipher for transcript data at rest | desktop-quality | P1 | #191 |
| [LUM-0180](./tickets/desktop-quality/LUM-0180-daybreak-speaker-palette-was-derived-against-a-background-the-app-never-paints.md) | The daybreak speaker palette was derived against a background the app never paints | desktop-quality | P2 | #238 |
| [LUM-0219](./tickets/desktop-quality/LUM-0219-a-voice-tag-test-still-pattern-matches-source-text.md) | A voice-tag test still asserts by pattern-matching source text | desktop-quality | P2 | #281 |
| [LUM-0220](./tickets/desktop-quality/LUM-0220-the-live-caption-voice-tag-has-no-test-coverage.md) | The live-caption voice tag has no test coverage | desktop-quality | P2 | #282 |

## Ready

| Ticket | Title | Track | Priority | Issue |
| --- | --- | --- | --- | --- |
| [LUM-0174](./tickets/desktop-quality/LUM-0174-pulse-asserts-live-captions-are-coming-after-the-backend-refused-them.md) | Pulse shows a green dot, a `Live` badge and "Captions appear after a few seconds" after the backend refused to caption at all | desktop-quality | P0 | #235 |
| [LUM-0175](./tickets/desktop-quality/LUM-0175-live-transcript-waiting-copy-unsupported-timing-promise.md) | Live transcript waiting copy makes an unsupported timing promise | desktop-quality | P2 | #231 |
| [LUM-0098](./tickets/desktop-quality/LUM-0098-live-session-inbrowser-sim-uiux.md) | In-browser live-session simulator + live UI/UX flaw pass | desktop-quality | P2 | #215 |
| [LUM-0056](./tickets/desktop-quality/LUM-0056-transcription-quality-scorer-and-bakeoff.md) | Multilingual transcription and diarization bakeoff | desktop-quality | P0 | #96 |
| [LUM-0133](./tickets/desktop-quality/LUM-0133-turn-boundary-word-leakage.md) | Words leak across speaker turn boundaries in the saved transcript | desktop-quality | P2 | #174 |
| [LUM-0171](./tickets/desktop-quality/LUM-0171-recap-action-items-are-addressed-to-diarization-tokens.md) | Recap action items can target diarization tokens | desktop-quality | P1 | #228 |
| [LUM-0199](./tickets/desktop-quality/LUM-0199-one-unusable-voice-vector-fills-a-meeting-with-strangers.md) | One unusable voice vector fills a meeting with strangers | desktop-quality | P0 | #260 |
| [LUM-0198](./tickets/desktop-quality/LUM-0198-the-live-transcript-trusts-whatever-the-vendor-sends.md) | The live transcript trusts whatever the vendor sends | desktop-quality | P1 | #259 |
| [LUM-0201](./tickets/operations/LUM-0201-the-vendor-probe-truncates-a-slow-settling-vendors-transcript.md) | The vendor probe truncates a slow-settling vendor's transcript | operations | P2 | #262 |
| [LUM-0119](./tickets/desktop-quality/LUM-0119-real-audio-speaker-harness-runnability.md) | Make the real-audio speaker harness runnable from a clean clone | desktop-quality | P1 | #151 |
| [LUM-0107](./tickets/desktop-quality/LUM-0107-live-audio-echo-elimination.md) | Eliminate duplicated / echoing live-capture audio | desktop-quality | P0 | #140 |
| [LUM-0094](./tickets/desktop-quality/LUM-0094-headless-session-harness.md) | Headless live-session harness (drive a session without the native Record button) | desktop-quality | P0 | #133 |
| [LUM-0088](./tickets/desktop-quality/LUM-0088-live-session-test-harness.md) | Live-session + vendor-switching test harness | desktop-quality | P1 | #127 |
| [LUM-0018](./tickets/desktop-quality/LUM-0018-transcription-quality-and-latency.md) | Transcription quality and latency | desktop-quality | P0 | #58 |
| [LUM-0130](./tickets/desktop-quality/LUM-0130-transcript-reliability-aware-meeting-intelligence.md) | Make recaps and Assistant aware of transcript reliability | desktop-quality | P1 | #171 |
| [LUM-0210](./tickets/desktop-quality/LUM-0210-lumen-transcribes-with-no-vendor-and-no-network.md) | Lumen transcribes with no vendor and no network (on-device STT engine) | desktop-quality | P1 (Phase 0 spike starts after LUM-0204–0209 merge) | #266 |
| [LUM-0212](./tickets/desktop-quality/LUM-0212-long-audio-seek-highlight-and-tab-responsiveness.md) | Keep long-audio seeking and transcript highlighting responsive | desktop-quality | P0 | #274 |
| [LUM-0213](./tickets/desktop-quality/LUM-0213-inline-live-and-saved-transcript-editing.md) | Edit saved and live transcripts inline | desktop-quality | P1 | #275 |
| [LUM-0214](./tickets/desktop-quality/LUM-0214-cross-vendor-visible-partial-freshness.md) | Measure and bound visible live-caption freshness across vendors | desktop-quality | P0 | #276 |
| [LUM-0215](./tickets/desktop-quality/LUM-0215-live-vendor-queue-and-task-teardown.md) | Bound live vendor queues and join receive tasks on stop or reconnect | desktop-quality | P0 | #277 |
| [LUM-0216](./tickets/desktop-quality/LUM-0216-cross-vendor-route-and-reconnect-parity.md) | Make every live vendor route and reconnect path operationally equivalent | desktop-quality | P0 | #278 |
| [LUM-0217](./tickets/desktop-quality/LUM-0217-downstream-transcript-truth-consistency.md) | Keep corrected transcript truth consistent in search, export, and recap | desktop-quality | P1 | #279 |
| [LUM-0218](./tickets/operations/LUM-0218-final-cross-vendor-browser-native-acceptance.md) | Run final cross-vendor browser and native desktop acceptance | operations | P0 | #280 |

## Blocked

| Ticket | Title | Track | Priority | Issue |
| --- | --- | --- | --- | --- |
| [LUM-0243](./tickets/operations/LUM-0243-re-run-the-blocked-workflows-once-actions-billing-is-restored.md) | Hosted CI cannot start because of billing. Repository owner must restore billing, then rerun the recorded PR Checks and speaker harness workflows. | operations | P1 | #305 |
| [LUM-0209](./tickets/desktop-quality/LUM-0209-the-release-gate-scores-a-threshold-nobody-ships.md) | The speaker release gate scored a threshold nobody ships | desktop-quality | P1 | #273 |
| [LUM-0073](./tickets/desktop-quality/LUM-0073-speaker-identity-v2-local-first-cross-device.md) | Speaker identity v2: local-first diarization + cross-device recognition | desktop-quality | P0 | #212 |
| [LUM-0101](./tickets/desktop-quality/LUM-0101-transcription-flow-deep-reverification.md) | Transcription flow: deep reverification (epic) | desktop-quality | P1 | #218 |
| [LUM-0078](./tickets/cloud-platform/LUM-0078-voiceprint-sync-merge.md) | Track B/3: voiceprint sync push/pull + count-weighted merge | cloud-platform | P1 | #117 |
| [LUM-0155](./tickets/desktop-quality/LUM-0155-voiceprint-consent-copy-erasure-and-name-scoping.md) | Voiceprint consent, erasure, and name scoping | desktop-quality | P0 | #196 |
| [LUM-0149](./tickets/desktop-quality/LUM-0149-consent-gated-cross-device-voice-matching.md) | Consent-gated cross-device voice matching | desktop-quality | P0 | #190 |
| [LUM-0145](./tickets/desktop-quality/LUM-0145-shipped-privacy-claims-false-and-biometric-identifier-egress.md) | Shipped privacy claims are false, and voice-derived identifiers leave the device ungated | desktop-quality | P0 | #186 |
| [LUM-0067](./tickets/desktop-quality/LUM-0067-embedder-swap-wespeaker-resnet34.md) | Swap speaker embedder CAM++ zh-en → WeSpeaker ResNet34-LM (DER-validated) | desktop-quality | P0 | #107 |
| [LUM-0068](./tickets/desktop-quality/LUM-0068-speaker-aware-segmentation-live-pipeline.md) | Speaker-aware segmentation front-end + vendor-independent live diarization | desktop-quality | P0 | #108 |
| [LUM-0069](./tickets/desktop-quality/LUM-0069-acoustic-fork-over-splitting-live.md) | Acoustic fork over-splitting: one voice became Speaker 3 + Speaker 4 live | desktop-quality | P0 | #109 |
| [LUM-0070](./tickets/desktop-quality/LUM-0070-heal-vendor-speaker-relabel-splits.md) | Heal vendor speaker re-label splits acoustically | desktop-quality | P0 | #110 |
| [LUM-0071](./tickets/desktop-quality/LUM-0071-recalibrate-acoustic-threshold-resnet34.md) | Recalibrate acoustic match threshold for ResNet34 (0.70 → 0.45) | desktop-quality | P0 | #111 |
| [LUM-0076](./tickets/desktop-quality/LUM-0076-voiceprint-encrypted-columns-desktop.md) | Track B/1: desktop encrypted voiceprint columns + seal/open wiring | desktop-quality | P1 | #115 |
| [LUM-0077](./tickets/cloud-platform/LUM-0077-voiceprint-server-schema-escrow.md) | Track B/2: server schema for encrypted voiceprint + key escrow | cloud-platform | P1 | #116 |
| [LUM-0080](./tickets/operations/LUM-0080-deploy-acoustic-floor-migration-0014.md) | Deploy: apply acoustic-floor migration 0014 (0.70→0.45) to production | operations | P0 | #119 |
| [LUM-0181](./tickets/operations/LUM-0181-repository-rules-skill-routing-project-board-sync.md) | Harden repository rules, skill routing, and project-board synchronization | operations | P1 | #237 |
| [LUM-0182](./tickets/operations/LUM-0182-autonomous-agentic-operations-harness.md) | Autonomous agentic operations: cross-tool harness, budget, resume, and owner-attention protocol | operations | P1 | #239 |
| [LUM-0187](./tickets/operations/LUM-0187-rerun-hosted-verification-after-billing-recovery.md) | Re-run hosted verification after GitHub Actions billing recovery | operations | P0 | #247 |

## Done

| Ticket | Title | Track | Priority | Issue |
| --- | --- | --- | --- | --- |
| [LUM-0344](./tickets/desktop-quality/LUM-0344-locked-transcript-backup-does-not-stall-sync.md) | Locked backup shows recovery and no longer starves other uploads or downloads; PR #558, commit 4a92af27. Full local gates and review passed. Actual transcript uploads require owner unlock in the app. | desktop-quality | P1 | #557 |
| [LUM-0339](./tickets/operations/LUM-0339-agent-builds-stay-inside-a-disk-budget.md) | Agent builds stay inside a disk budget (closed 2026-10-14: an agent's 24 build folders, about 530 GB, had filled the owner's disk; `pnpm agents:disk` now measures agent work against a cap of 40 GB and prunes what a build no longer needs, and AGENTIC-WORKFLOW.md section 7.4 states the rule; landed as commit 34563373, PR #546) | operations | P1 | #544 |
| [LUM-0329](./tickets/desktop-quality/LUM-0329-a-long-meeting-does-not-keep-early-extra-speakers-on-screen.md) | A long meeting does not keep early extra speakers on screen (opened 2026-10-11 from LUM-0328: speakers numbered in the first minutes keep their number until Stop, so a long meeting of four shows 8 to 19 speakers while recording; started 2026-10-12 with a measurement of the options on saved bench runs); since 2026-10-13 the rule is built in the list's gate (a small speaker that has gone silent for two minutes is not shown, and shows again when it speaks); the numbering in the app is built and the branch stands on `main` by itself; a review's findings are answered; the gates, the run through the app and the pull request are still to do (closed 2026-10-14: a small speaker that has gone quiet now rests off the live list until it speaks again, with its number kept; on long replays of four people the list fell from 10.3 to 7.5 speakers, and in a run through the app it held the four people after ten minutes; landed as commit 30fb6572, PR #547) | desktop-quality | P1 | #531 |
| [LUM-0338](./tickets/desktop-quality/LUM-0338-the-live-reconnect-loop-reads-vendor-errors-by-the-vendors-own-words.md) | The live reconnect loop reads vendor errors by the vendors' own words (closed 2026-10-14: a refused key or a spent quota now ends the stream at once with the vendor's own message, a number inside a request ID no longer ends captions, and a full account still waits the long time of LUM-0257; landed as commit a1dc6ea5, PR #550) | desktop-quality | P2 | #541 |
| [LUM-0328](./tickets/desktop-quality/LUM-0328-a-long-meeting-has-its-speakers-settled-over-the-whole-meeting-at-stop.md) | A long meeting has its speakers settled over the whole meeting at Stop (closed 2026-10-13: past about 24 minutes the engine only regrouped the most recent 700 turns and the pass after Stop refused the meeting; Stop now decides a long meeting in overlapping windows and ties the speakers across them; a two-hour public meeting through the app saves 89% of speech under the right speaker where `main` saved 42%, PR #537) | desktop-quality | P1 | #530 |
| [LUM-0335](./tickets/desktop-quality/LUM-0335-no-audio-is-dropped-when-the-vendor-ends-its-session.md) | No audio is dropped when the vendor ends its session after an hour (closed 2026-10-13: Soniox ends a managed session at 60 minutes and the app read its words as a full account, waited 10 s or more and dropped about four seconds of audio at every hour mark; a session the vendor ended is now reconnected at once, nothing is dropped and the meeting is saved as complete, PR #542; the words not yet confirmed at that moment are LUM-0336) | desktop-quality | P1 | #538 |
| [LUM-0333](./tickets/desktop-quality/LUM-0333-a-replay-of-an-app-capture-gives-the-speakers-the-app-saved.md) | A replay of an app capture gives the speakers the app saved (closed 2026-10-13: in a driven run the app's line times run seconds ahead of the audio file, so replays heard the wrong audio and every score of a long app run was on the wrong clock; a development build can capture what its speaker engine held at Stop, and on the file's clock a replay of that capture ends like the app on 96.3% of the line time, PR #543) | desktop-quality | P2 | #535 |
| [LUM-0327](./tickets/operations/LUM-0327-the-sealed-boundary-allocation-test-fails-rarely.md) | The sealed-boundary allocation test fails rarely on unchanged code (closed 2026-10-09: in one test process another test's pause could reach the measured commit; the test-only pause slot is now keyed to its buffer, and the pair in one process went from 94 failures in 100 to none, PR #527) | operations | P3 | #526 |
| [LUM-0222](./tickets/operations/LUM-0222-two-live-common-tests-alternate-pass-and-fail-on-an-identical-tree.md) | Two `live_common` tests alternate pass and fail on an identical tree (closed 2026-10-09: of the tests it listed, all but one were fixed in the code since August; the slow-vendor ring test now checks its preload before the uplink can shed it, and LUM-0327 fixed the allocation test, PR #527; ten consecutive full suites pass) | operations | P1 | #284 |
| [LUM-0323](./tickets/operations/LUM-0323-the-head-of-line-test-passes-on-a-busy-machine.md) | The head-of-line test passes on a busy machine (closed 2026-10-09: the Soniox head-of-line test now checks what the runtime hog causes, a starved uplink and a stall longer than one wake can clear, instead of a drain rate that moved with where the feeder's pushes fell against the shed rule's soft cap, PR #524; 10 of 10 runs pass with the machine loaded; merged on recorded local verification while hosted CI was billing-blocked) | operations | P3 | #511 |
| [LUM-0326](./tickets/desktop-quality/LUM-0326-a-quiet-person-with-a-distinct-voice-is-shown-at-stop.md) | A quiet person with a distinct voice is shown at Stop (closed 2026-10-08: at Stop a speaker under the floor is kept when it holds 10 s, sounds unlike everyone shown and its turns sound alike, PR #522; on the app's recordings of ES2002a all four people show on the three captures replayed, about 5 more points of speech under the right speaker, and a fresh capture in the app kept quiet person A but not C; no replay or library run changed; merged on recorded local verification while hosted CI was billing-blocked) | desktop-quality | P1 | #521 |
| [LUM-0324](./tickets/desktop-quality/LUM-0324-a-persons-small-leftover-groups-join-them-at-stop.md) | A person's small leftover groups join them at Stop (closed 2026-10-08: at Stop a small group under the speaker floor joins the shown speaker its voice clearly matches, PR #517; on the app's own recordings of three public meetings 2 to 7 more points of speech end under the right speaker, and in the app ES2002a ended with 15.9% of its speech unnamed instead of 20.6%; no replay or library run lost accuracy or gained wrong names; merged on recorded local verification while hosted CI was billing-blocked) | desktop-quality | P1 | #516 |
| [LUM-0303](./tickets/desktop-quality/LUM-0303-two-voices-that-sound-alike-stay-two-speakers.md) | Two voices that sound alike stay two speakers (closed 2026-10-07: the look-alike voices A and C stayed two speakers in all 11 native runs of the five-voice fixture since 2026-10-01; the merge in 5 of 10 runs ended with PR #455) | desktop-quality | P1 | #448 |
| [LUM-0322](./tickets/desktop-quality/LUM-0322-a-long-talker-shows-as-one-speaker-while-the-meeting-runs.md) | A long talker shows as one speaker while the meeting runs (closed 2026-10-07: live passes now count the turn model's same-speaker readings once there are at least ten, PR #510; on the app's own recording of a public meeting the live view put 79.1% of speech under the right speaker instead of 74.9%; no replay or library run changed) | desktop-quality | P2 | #509 |
| [LUM-0320](./tickets/desktop-quality/LUM-0320-a-long-talker-stays-one-speaker-when-one-turn-call-is-wrong.md) | A long talker stays one speaker when one turn call is wrong (closed 2026-10-07: the turn model's same-speaker readings can outvote one wrong call at Stop, PR #507; in the app a public meeting saved 4 speakers for 4 people, where main had saved 6 with the main talker in three; no replay run changed) | desktop-quality | P1 | #501 |
| [LUM-0319](./tickets/desktop-quality/LUM-0319-an-enrolled-person-keeps-their-name-when-a-small-fragment-overlaps.md) | An enrolled person keeps their name when a small fragment overlaps their lines (closed 2026-10-07: the group holding ten times the other's speech, and fitting the person at least as well, keeps the name, PR #505; with everyone enrolled, whole meetings' accuracy rose from 19% to 44% and from 14% to 37%, with no run worse on wrong names) | desktop-quality | P1 | #500 |
| [LUM-0315](./tickets/desktop-quality/LUM-0315-a-crosstalk-group-kept-for-an-enrolled-person-ends-up-named.md) | A crosstalk group kept for an enrolled person ends up named (closed 2026-10-07: with a voice library, a crosstalk group kept for the library gives up a contested name alone when the other group is the person's own, and one that still ends unnamed is taken away at Stop, PR #502; with everyone enrolled, the ES2004a whole meetings' accuracy rose about 10 points and no run got worse; more crosstalk lines read Unknown speaker at Stop; nothing changes with nobody enrolled) | desktop-quality | P2 | #484 |
| [LUM-0314](./tickets/operations/LUM-0314-the-ci-gate-fails-when-a-check-never-ran.md) | The CI gate fails when a check never ran (closed 2026-10-06: `CI Pass` now fails unless every job it waits for succeeded, naming any cancelled, skipped or failed job, PR #498; verified on a run cancelled by hand) | operations | P2 | #481 |
| [LUM-0318](./tickets/desktop-quality/LUM-0318-a-new-speaker-appears-only-once-they-have-talked-enough.md) | A new speaker appears only once they have talked enough (closed 2026-10-06: a new Speaker N needs 3% of the talk so far, from 2 s to 20 s, and Stop saves speakers under the whole meeting's bar as Unknown speaker, PR #496; whole public meetings of 4 people save 4-5 speakers instead of 15-24, with nobody lost; more lines read Unknown speaker, which were wrongly labelled before) | desktop-quality | P1 | #494 |
| [LUM-0317](./tickets/desktop-quality/LUM-0317-a-recap-is-not-lost-to-a-key-timestamp-past-the-meeting.md) | A recap is not lost to a key timestamp past the meeting (closed 2026-10-06: a key timestamp that is empty, before the start or past the meeting is left out instead of failing the recap, PR #493; on a public 17-minute meeting 3 of 10 recaps had been lost this way, and the repair often did not fix them; a replay keeps all 40 measured recaps) | desktop-quality | P1 | #491 |
| [LUM-0298](./tickets/desktop-quality/LUM-0298-managed-recaps-stop-at-the-output-limit.md) | Recaps of managed meetings stop at the model's output limit (closed 2026-10-06: reasoning models ask for low effort, PR #439; a long section is trimmed, PR #442; a recap whose only fault is an uncited point is kept with a banner, PR #488, merged as commit 82971a94; the fixture meeting gets a complete recap in the native lane; the remaining cause moves to LUM-0316) | desktop-quality | P0 | #436 |
| [LUM-0313](./tickets/desktop-quality/LUM-0313-the-speaker-harness-gives-one-verdict-on-every-platform.md) | The speaker harness gives one verdict on Linux and macOS (found 2026-10-01 when hosted CI returned: the two platforms scored differently rendered test audio, and one 600 ms reply tipped between named and unnamed; fix: a leftover line joins the corroborated group it decisively matches, in the final pass only — identical on all 72 replay runs — and the VoIP meetings are pinned; PR #478 merged as commit 84d40d2e, harness green on Linux and macOS) | desktop-quality | P1 | #476 |
| [LUM-0282](./tickets/operations/LUM-0282-re-run-ci-on-the-locally-verified-commits.md) | Re-run CI on the commits verified only by local parity (closed 2026-10-01 on the owner's "current main only" decision: PR Checks pass on hosted Linux for main; the speaker harness fails on Linux on main, now LUM-0313) | operations | P1 | https://github.com/NumanIbnMazid/lumen/issues/390 |
| [LUM-0131](./tickets/desktop-quality/LUM-0131-live-provider-special-token-leak.md) | Live provider model-control tokens reach the saved transcript | desktop-quality | P1 | #172 |
| [LUM-0208](./tickets/desktop-quality/LUM-0208-correcting-one-speaker-row-relabels-its-neighbours.md) | Correcting one speaker row silently relabels the rows either side | desktop-quality | P0 | #272 |
| [LUM-0283](./tickets/desktop-quality/LUM-0283-the-recap-turn-splitter-cannot-see-a-non-latin-sentence-end.md) | The recap's turn splitter cannot see a non-Latin sentence end (an ASCII-only predicate gated the only split condition; a Bengali turn reached 629 chars where Latin split at 399) | desktop-quality | P1 | #393 |
| [LUM-0278](./tickets/desktop-quality/LUM-0278-the-exported-transcript-still-breaks-sentences.md) | The exported transcript still breaks sentences in half (the display rule never reached the Rust exporters; 38% of adjacent exported lines split a sentence, now 2%) | desktop-quality | P1 | #381 |
| [LUM-0281](./tickets/operations/LUM-0281-the-head-of-line-test-needs-a-quiet-machine.md) | The head-of-line test fails deterministically on Linux (the harness gives every arm a 4 KiB receive window, including the ones whose premise is that the socket is not the bottleneck) | operations | P1 | #387 |
| [LUM-0233](./tickets/desktop-quality/LUM-0233-a-paragraphs-line-breaks-fall-mid-sentence.md) | A paragraph's line breaks fall mid-sentence (landed in commit `f6c65b59`; live breaks 44 → 5, and LUM-0278 carries the same rule to the readable exporters) | desktop-quality | P1 | #294 |
| [LUM-0273](./tickets/desktop-quality/LUM-0273-a-boundary-plan-is-visible-before-it-is-counted.md) | A boundary plan is visible before it is counted (landed in commit `33b4682d`; the test no longer fails in CI) | desktop-quality | P2 | #356 |
| [LUM-0272](./tickets/operations/LUM-0272-the-landed-state-guard-is-red-on-every-pull-request.md) | The landed-state guard is red on every pull request (landed in commit `33b4682d`; the check went green in real CI) | operations | P1 | #354 |
| [LUM-0001](./tickets/cloud-platform/LUM-0001-production-auth-fail-closed.md) | Production auth must fail closed | cloud-platform | P0 | #41 |
| [LUM-0002](./tickets/cloud-platform/LUM-0002-signed-entitlements-and-config.md) | Signed entitlement/config snapshots | cloud-platform | P0 | #42 |
| [LUM-0003](./tickets/cloud-platform/LUM-0003-user-status-enforcement.md) | Enforce suspended/deleted user status | cloud-platform | P0 | #43 |
| [LUM-0004](./tickets/cloud-platform/LUM-0004-live-session-concurrency.md) | Live-session concurrency enforcement | cloud-platform | P0 | #44 |
| [LUM-0005](./tickets/cloud-platform/LUM-0005-usage-ingest-ledger.md) | Usage ingest idempotency and rollups | cloud-platform | P0 | #45 |
| [LUM-0006](./tickets/cloud-platform/LUM-0006-paddle-webhook-idempotency.md) | Paddle webhook idempotency | cloud-platform | P0 | #46 |
| [LUM-0007](./tickets/cloud-platform/LUM-0007-managed-batch-transcription-proxy.md) | Managed batch transcription proxy | cloud-platform | P0 | #47 |
| [LUM-0008](./tickets/cloud-platform/LUM-0008-managed-recap-chat-proxy.md) | Managed recap/chat proxy fails safely | cloud-platform | P0 | #48 |
| [LUM-0009](./tickets/desktop-quality/LUM-0009-managed-config-runtime-parity.md) | Managed config runtime parity | desktop-quality | P0 | #49 |
| [LUM-0011](./tickets/desktop-quality/LUM-0011-managed-release-byok-cleanup.md) | Managed release BYOK cleanup | desktop-quality | P1 | #51 |
| [LUM-0012](./tickets/dashboard-landing/LUM-0012-dashboard-user-management.md) | Dashboard user management | dashboard-landing | P0 | #52 |
| [LUM-0014](./tickets/dashboard-landing/LUM-0014-landing-checkout-auth.md) | Landing checkout auth and trial hardening | dashboard-landing | P1 | #54 |
| [LUM-0015](./tickets/dashboard-landing/LUM-0015-subscription-switching.md) | Subscription switching safety | dashboard-landing | P1 | #55 |
| [LUM-0016](./tickets/desktop-quality/LUM-0016-cloud-sync-ux-consistency.md) | Cloud sync UX consistency | desktop-quality | P1 | #56 |
| [LUM-0020](./tickets/operations/LUM-0020-supabase-migrations-and-rls.md) | Supabase migrations and RLS hygiene | operations | P0 | #60 |
| [LUM-0023](./tickets/desktop-quality/LUM-0023-regression-fixtures-for-core-quality.md) | Regression fixtures for transcription/speaker/sync | desktop-quality | P1 | #63 |
| [LUM-0024](./tickets/operations/LUM-0024-project-management-enforcement.md) | Project-management enforcement | operations | P1 | #64 |
| [LUM-0026](./tickets/dashboard-landing/LUM-0026-managed-config-studio-and-vendor-ops.md) | Managed config studio, per-user overrides, and vendor ops | dashboard-landing | P0 | #66 |
| [LUM-0027](./tickets/dashboard-landing/LUM-0027-vendor-sync-rollouts-utilization.md) | Vendor billing sync, config rollouts, utilization margins | dashboard-landing | P0 | #67 |
| [LUM-0029](./tickets/desktop-quality/LUM-0029-recap-json-duplicate-evidence.md) | Recap JSON duplicate evidence recovery | desktop-quality | P0 | #69 |
| [LUM-0035](./tickets/dashboard-landing/LUM-0035-meeting-calendar-and-app-integrations.md) | Meeting calendar and app integrations | dashboard-landing | P1 | #75 |
| [LUM-0036](./tickets/desktop-quality/LUM-0036-mobile-tablet-and-cross-platform-strategy.md) | Mobile, tablet, iOS, and Android strategy | desktop-quality | P2 | #76 |
| [LUM-0046](./tickets/dashboard-landing/LUM-0046-crm-webhook-and-export-automation-packs.md) | CRM, webhook, and export automation packs | dashboard-landing | P2 | #86 |
| [LUM-0047](./tickets/dashboard-landing/LUM-0047-meeting-clips-and-shareable-moments.md) | Meeting clips and shareable moments | dashboard-landing | P2 | #87 |
| [LUM-0048](./tickets/desktop-quality/LUM-0048-audio-preprocessing-and-noise-reduction-strategy.md) | Audio preprocessing and noise reduction strategy | desktop-quality | P2 | #88 |
| [LUM-0052](./tickets/dashboard-landing/LUM-0052-conversation-analytics.md) | Conversation analytics (talk-time, speaker stats, trends) | dashboard-landing | P1 | #92 |
| [LUM-0053](./tickets/dashboard-landing/LUM-0053-collaborative-annotations.md) | Collaborative annotations (comments, highlights, action-item assignment) | dashboard-landing | P1 | #93 |
| [LUM-0059](./tickets/dashboard-landing/LUM-0059-meeting-ai-live-and-post-redesign.md) | Meeting AI: live in-meeting Q&A + post-meeting chat, redesigned | dashboard-landing | P1 | #99 |
| [LUM-0081](./tickets/cloud-platform/LUM-0081-sync-row-version-backfill.md) | Cloud sync: backfill `row_version` on any content table missing it | cloud-platform | P1 | #120 |
| [LUM-0086](./tickets/cloud-platform/LUM-0086-sync-remote-tombstone-purge.md) | Cloud sync: heartbeat-gated remote tombstone purge job | cloud-platform | P1 | #125 |
| [LUM-0100](./tickets/desktop-quality/LUM-0100-cloud-sync-settings-ui-bughunt.md) | Cloud-sync / Settings UI bug-hunt findings | desktop-quality | P2 | #217 |
| [LUM-0111](./tickets/desktop-quality/LUM-0111-parallel-auth-test-isolation.md) | Parallel auth-test isolation | desktop-quality | P1 | #223 |
| [LUM-0113](./tickets/operations/LUM-0113-pr-ci-merge-gate-repair.md) | Repair PR CI merge gate | operations | P1 | #225 |
| [LUM-0114](./tickets/desktop-quality/LUM-0114-summary-templates-ai-assistant-redesign.md) | Summary, template library, and AI Assistant redesign | desktop-quality | P0 | #226 |
| [LUM-0116](./tickets/cloud-platform/LUM-0116-sync-non-meeting-tombstone-purge.md) | Cloud sync: extend tombstone purge to non-meeting tables | cloud-platform | P3 | #147 |
| [LUM-0117](./tickets/cloud-platform/LUM-0117-durable-admin-bonus-allowances.md) | Make admin bonus grants persist with development admin auth | cloud-platform | P0 | #227 |
| [LUM-0120](./tickets/desktop-quality/LUM-0120-clip-export-c1.md) | Meeting clips C1: local clip export | desktop-quality | P2 | #157 |
| [LUM-0044](./tickets/operations/LUM-0044-github-board-and-pr-automation.md) | GitHub board + PR automation (free, agent-driven) | operations | P1 | #84 |
| [LUM-0106](./tickets/desktop-quality/LUM-0106-pulse-window-compact-responsive-redesign.md) | Pulse window compact responsive redesign | desktop-quality | P1 | #139 |
| [LUM-0234](./tickets/desktop-quality/LUM-0234-two-vendors-row-sequence-legs-can-never-measure-anything.md) | Two vendors' row-sequence legs can never measure anything | desktop-quality | P2 | #295 |
| [LUM-0235](./tickets/desktop-quality/LUM-0235-the-engine-mints-a-speaker-from-near-silence.md) | The engine mints a speaker from near-silence | desktop-quality | P2 | #296 |

## Deferred

| Ticket | Title | Track | Priority | Issue |
| --- | --- | --- | --- | --- |
| [LUM-0356](./tickets/operations/LUM-0356-refresh-vulnerable-native-network-dependencies.md) | Native dependency audit follow-up consolidated into LUM-0346 / #562 | operations | P1 | #583 |
| [LUM-0310](./tickets/desktop-quality/LUM-0310-a-new-speaker-shows-as-someone-new-at-once.md) | A new speaker shows as someone new as soon as their first line arrives (deferred 2026-10-09: superseded by the speaker floor the owner chose on 2026-10-06, LUM-0318, which waits for a new speaker's number on purpose; PR #472 landed part of the work) | desktop-quality | P1 | #471 |
| [LUM-0309](./tickets/desktop-quality/LUM-0309-speaker-names-appear-within-seconds-of-speech.md) | A speaker's name appears within a few seconds of their words (deferred 2026-10-09: ElevenLabs lines finish after 0.8 s, PR #470; the remaining managed Soniox options were measured and rejected; reconsider with a vendor finalization control that keeps speaker accuracy) | desktop-quality | P1 | #468 |
| [LUM-0325](./tickets/desktop-quality/LUM-0325-a-stronger-voice-model-keeps-one-person-together.md) | A stronger voice model keeps one person together (deferred 2026-10-08: wespeaker ResNet152 measured in five threshold settings; it lifts the meeting that splits most and whole meetings on average, but every setting leaves 42-49 of 72 replay runs worse and one of the app's own recordings loses 3 points; the owner keeps the current model; reconsider with a new voice model or a different rule for judging a model change) | desktop-quality | P1 | #518 |
| [LUM-0305](./tickets/desktop-quality/LUM-0305-a-short-reply-keeps-its-speaker.md) | A short reply like "Yes." is given to the person who said it (deferred 2026-10-07: three approaches measured, the audio around the reply, the turn model's reading of its moment, and the speech service's own label; each names short replies only by adding wrong names; unnamed replies already show compactly, LUM-0307; reconsider when a new source can tell who said a short reply) | desktop-quality | P1 | #457 |
| [LUM-0316](./tickets/desktop-quality/LUM-0316-the-recap-prompt-stops-asking-for-lines-the-app-refuses.md) | The recap prompt stops asking for lines the app refuses (deferred 2026-10-06: two wordings measured on 80 real gateway recaps; one dropped facts, the other lost as many recaps through the whole repair pipeline; the real cause of lost recaps moves to LUM-0317; reconsider if another model or template follows a cite-everything rule without losing facts) | desktop-quality | P1 | #489 |
| [LUM-0311](./tickets/desktop-quality/LUM-0311-one-person-stays-one-speaker-in-a-real-meeting.md) | One person stays one speaker through a real meeting (deferred 2026-10-06: PR #474 and PR #483 landed, merged as commit d233d470 and commit 28c9dce2, joining a person's groups and keeping crosstalk from founding phantom speakers; the remaining fragments, about 9% of whole-meeting speech, resist every measured approach without some replay runs getting worse: hiding small look-alike groups, judging each line by its main voice, and a 40% rule counting only agreed moments; reconsider with a new approach, or if a better average is judged worth a few worse runs; follow-up LUM-0315; 2026-10-07: joining very similar groups below the plain floor also joined look-alike strangers, not shipped) | desktop-quality | P1 | #473 |
| [LUM-0312](./tickets/desktop-quality/LUM-0312-quiet-speech-is-still-heard.md) | Quiet speech is still heard and named (deferred 2026-10-01: on a quiet public meeting, hearing the quiet lines adds wrong names; recognising them only into established speakers gives about four right names per wrong one but still adds wrong names at every bar; reconsider with a voice model that judges quiet speech reliably) | desktop-quality | P1 | #475 |
| [LUM-0017](./tickets/desktop-quality/LUM-0017-speaker-identification-quality.md) | Speaker identification quality | desktop-quality | P0 | #57 |
| [LUM-0055](./tickets/desktop-quality/LUM-0055-speaker-embedding-space-unification.md) | Speaker embedding-space unification + match-confidence gate (fix merge + wrong-label defects) | desktop-quality | P0 | #95 |
| [LUM-0066](./tickets/desktop-quality/LUM-0066-acoustic-first-speaker-clustering.md) | Acoustic-first speaker clustering (originate identity, not just refine vendor labels) | desktop-quality | P0 | #106 |
| [LUM-0193](./tickets/desktop-quality/LUM-0193-a-brief-participant-is-merged-into-another-speaker.md) | A brief participant is merged into another speaker | desktop-quality | P0 | #254 |
| [LUM-0031](./tickets/dashboard-landing/LUM-0031-competitive-product-research-and-feature-synthesis.md) | Competitive product research and feature synthesis | dashboard-landing | P0 | #71 |
| [LUM-0032](./tickets/desktop-quality/LUM-0032-speech-vendor-benchmark-and-routing-decision.md) | Speech vendor benchmark and routing decision | desktop-quality | P0 | #72 |
| [LUM-0033](./tickets/cloud-platform/LUM-0033-cloud-sync-data-platform-reset.md) | Cloud sync and data platform reset | cloud-platform | P0 | #73 |
| [LUM-0045](./tickets/dashboard-landing/LUM-0045-multi-meeting-ai-chat-and-search.md) | Multi-meeting AI chat and semantic search | dashboard-landing | P1 | #85 |

## Retracted

| Ticket | Title | Track | Priority | Issue |
| --- | --- | --- | --- | --- |
| [LUM-0139](./tickets/desktop-quality/LUM-0139-stop-does-not-drain-acoustic-engine.md) | Stop does not drain the local acoustic engine, so late speech loses its speaker | desktop-quality | P1 | #180 |

## Design

| Ticket | Title | Track | Priority | Issue |
| --- | --- | --- | --- | --- |

## Fixed

| Ticket | Title | Track | Priority | Issue |
| --- | --- | --- | --- | --- |
| [LUM-0102](./tickets/desktop-quality/LUM-0102-rename-onto-existing-profile-corrupts-identity.md) | Renaming an auto-recognized speaker onto an existing name corrupts voice identity | desktop-quality | P1 (data-corruption of the voice library; undermines "learn from correction") | #219 |
