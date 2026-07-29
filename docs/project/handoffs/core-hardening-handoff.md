# Lumen core-quality hardening handoff

> ## CURRENT TRUTH — read this before quoting any number
>
> Reconstructed 2026-07-28 after the previous `/tmp` copy was truncated. These are
> the ground-truth-verified figures; everything else may be superseded.
>
> **Transcription accuracy on natural meetings** (AMI, convention-normalized WER,
> scored ONLY within each meeting's annotated span):
>
> | Vendor | ES2002a | ES2004a | Realtime cost/hour |
> | --- | ---: | ---: | ---: |
> | Soniox (production default) | 0.2079 | 0.2112 | $0.12 |
> | Speechmatics (`rt_enhanced`) | 0.2103 | 0.1980 | $0.56 |
> | ElevenLabs | **0.1619** | **0.1606** | $0.39 |
>
> ~8x worse than stitched read speech (0.025). **Quote 0.16-0.21, never 0.025 and
> never the earlier 0.31.**
>
> **Speaker attribution** (share of speech time vs AMI timing truth): 69-85% correct,
> 9-24% confused, 6-11% unattributed. Oracle ceiling for perfect fragment-merging
> ~88%. In all six runs the engine mapped exactly 4 clusters onto the 4 real speakers;
> 12-16 extra clusters are fragments.
>
> ⚠ **NOT comparable across vendors.** Each vendor is scored only inside its own rows,
> so each is graded on a different share of the meeting's annotated speech: Soniox
> ~58-62%, ElevenLabs ~81%, Speechmatics ~95%. Soniox's higher score partly reflects
> sitting out ~330 s it never emitted rows for. Never repeat "attribution inverts the
> transcription ranking" without a common denominator.
>
> **Row-vs-word granularity — PARTLY RETRACTED.** Rows spanning a real speaker change
> are common (ElevenLabs 48-52% of rows / 64-73% of time, Soniox 19-20%, Speechmatics
> 17-22% — reproducible only at a >200 ms presence threshold, reverse-engineered, not
> documented). **But "the fix must work below the row" does not follow.** Holding
> identity perfect and varying only granularity buys single digits in every overlap
> convention tested: ~+0.1 pt Speechmatics (rows already 0.54 s, finer than the 1.2 s
> engine floor), largest for ElevenLabs (+3.7 to +8.2 pt depending on convention).
> The row is a slightly blunt unit, not the wrong unit.
>
> The remaining ~15-25 points are identity/clustering error, and its size is **NOT
> measurable offline** — persisted schema-v3 segments carry one `speaker_id` per row
> and nothing below it. Any "identity error is Nx larger" claim is unsupported.
> Next step is instrumenting the acoustic timeline, far smaller than the fix.
>
> **Implementation trap** if word-level work ever happens: lexical spans must be
> *tiled* (each word owns onset to next onset, edges absorbing row bounds), never used
> literally. Literal spans cover only 39-78% of row time and ceiling *below* today's
> baseline — Soniox emits zero-width/60 ms token stamps (21.7% zero-length),
> Speechmatics rows are padded past their last word.
>
> **Engine constants (verified):** `MIN_EMBED_SAMPLES = 19_200` and
> `MIN_TURN_SAMPLES = 19_200` (1.2 s @16 kHz). The embedder comment records 0.8 s as
> calibrated and regressive — do not lower without a DER measurement.
> `segmentation.rs::push_turn` **discards** sub-turns under the floor rather than
> padding them.
>
> **Fixture provenance:** `ami-*.speaker-truth.json` is turn-level (AMI segments up to
> 31.6 s / 43.4 s, folding internal pauses) and had NO generator in the repo. A
> committed generator now exists at `scripts/transcription-qa/build-ami-speaker-truth.mjs`
> (14 tests) producing `ami-*.{word,turn}-truth.json` from the AMI words layer at
> `.qa-fixtures/corpora/ami-annotations/words/`. Bias measured: 12.2-12.6% of old
> segment span is silence; 32-44% of turn-level "overlap" is not overlap at word level.
> Caveat: AMI word times are contiguous within a run, so intra-run pauses are absorbed
> into word durations — those figures are FLOORS on the bias, not point estimates.
>
> **RETRACTED from sessions 1-2, do not reuse:** "20 clusters for 4 speakers /
> five-fold over-detection" (that was the `maxSpeakers` cap over hidden provisional
> rows); "tail attribution collapse" (unannotated-region artifact); LUM-0139 stop-drain
> (premise refuted, issue closed); "meeting difficulty varies by a third" (same
> windowing artifact); "Soniox +11% word surplus" (0.7% when windowed correctly).
>
> **Method rules that would have prevented all of the above:**
> 1. Intersect every scoring window with the reference's own annotated span.
> 2. Never infer a mechanism from aggregate counts when timestamped truth exists.
> 3. When a metric depends on an arbitrary convention (overlap handling, presence
>    threshold), publish EVERY convention side by side. Reporting one and asserting
>    robustness is how a ceiling table failed review — the unfavourable convention had
>    been computed and dropped.
> 4. A raw speaker-row count is NOT an end-user count (`provisional` rows are hidden).


## SESSION 3 (2026-07-28) — real-meeting defect round

Owner ran Lumen in two real meetings and reported six defects. Meetings in
`~/.lumen/lumen.db` (tables SINGULAR: `meeting`, `transcript_segment`, `speaker`):
- `a6ee2513-…` "AI Assistant Demo Review" 37.2 min / 1002 segments / 4 real speakers
- `0e2e0bee-…` "Sentrana - 07/28" 19.8 min / 459 segments / 4 real speakers

**Verified from the owner's own app log (evidence tier 1, not inference):**
- Five sessions 20:00:53–20:04:45 produced ZERO transcript. **Two distinct causes**:
  sessions 1–3 = Soniox `lossless uplink backlog` growing to **35.00s** with
  `skip-to-live is disabled`, then `stop-time finalization drain expired` and
  `Transcription produced no usable lines`. Session 4 = `live captions blocked:
  concurrency_limit` **1.4 s after start**.
- Hypothesis under test: the backlog mechanism is ONE defect presenting first as
  the >1 min delay (Defect C) and then as total loss (Defect A).
- Attribution on real meetings: demo 97/1002 null speaker (9.7%), 4 of 4 named.
  Sentrana 94/459 null (20.5%) and **only 2 of 4 speakers ever named**.

**PROCESS DEFECT — the most important finding.** LUM-0138 has **zero commits on any
branch**, main still carries the old code, and the fix exists only as an uncommitted
working-tree diff in `apps/api/src/app.ts` (112 insertions) — yet the board marks it
**"In Review" with every acceptance criterion checked**. The owner then hit that exact
bug in a real meeting. Tickets are being marked done without shipping. This will keep
producing "still broken in my real meeting" reports independently of engineering
quality. Needs a status-transition guard requiring a merged commit reference.

**Ticket ids:** next free is **LUM-0144** (0140–0143 exist). Defects E/C/D are
RECURRENCES of LUM-0143 / LUM-0090 / LUM-0103+0118 — append evidence, don't duplicate.

**New `.claude/agents/`** (registers next session): `product-owner-orchestrator`
(CEO/PO entry point), `staff-engineer`, `realtime-audio-engineer`,
`speaker-identity-engineer`, `security-privacy-auditor`, `qa-live-tester`,
`ux-reviewer`. CLAUDE.md skill list corrected — five namespaced names
(`product-skills:`, `ra-qm-skills:`, `pm-skills:`, `marketing-skills:`) never resolved
and silently no-op'd.

---

# ⏸ CHECKPOINT 2026-07-28 (end of session 3) — READ FIRST NEXT SESSION

## Live state when this session ended
A `product-owner-orchestrator` agent was running autonomously with the full fix
mandate below. Its transcript is under the session `tasks/` dir. **It had NOT
reported back.** Assume its work is incomplete; re-spawn a fresh orchestrator with
the mandate below rather than waiting for it. Nothing was committed. Index clean,
HEAD unchanged. Only docs + `.claude/` were written this session.

## OWNER DECISION — cross-device voice matching (implement)
Verbatim: "by default it will off. User can enable it and is so then it will sync
those data to cloud database and then sync, so it needs to provide user enough
details about the feature and also the privacy concern and get approval."
= default OFF, explicit user opt-in, pre-consent disclosure of BOTH what the
feature does AND the privacy consequence (voice embeddings = GDPR Art. 9 biometric
data leaving the device), consent captured + revocable, sync only after approval.
**Inherited trap the new model must NOT carry over:** `db/mod.rs:6987-7006` treats
"owner typed a name" as confirmation and `:1011` drops the ship threshold from 3
prints to 1 — so naming a colleague makes THEIR voiceprint more likely to ship.
That is the owner labelling a third party, not the data subject consenting.

## FIX MANDATE — ranked by user harm (none applied yet)
1. **P0 silent kickoff retry trap** `ipc/transcription.rs:125-127` — returns with no
   log/event/error while a backend is held. Soniox holds its socket 15 s after stop
   (`FINAL_DRAIN_MS`), so pressing record again is silently refused. **This is why
   the owner retried six times.** Latch is global, not keyed by meeting.
2. **P0 LUM-0146** persistence budget nulls already-attributed segments. Speaker WAS
   identified; a downstream write discarded it. Reframes LUM-0103 entirely.
3. **P0 LUM-0143** assistant 6/6 false refusals on the owner's real questions.
4. **P0 LUM-0090** latency median **74.6 s**, peak **167.2 s**. Uplink starvation:
   tap advances ~1/5 real time on an unbounded ring with `skip_to_live` off; the 15 s
   finalize deadline runs CONCURRENTLY with draining the backlog, so a 35 s backlog
   cannot drain. Decision 0001 authorizes a bounded ring.
5. **P0 recovery** new IPC `retranscribe_meeting()` over `post_meeting.rs:405-430`
   with `replace_live_transcript=false`. 10b75402 + 17ed5fae recoverable on the
   owner's existing plan; 05c73275 has 1 segment so counts as reprocess and is gated.
   Also `post_meeting.rs:315-318`: run batch when live transcript empty + audio exists
   regardless of `post_meeting_batch_enabled`.
6. LUM-0144 leaked session slot on unclean shutdown — `main.rs:293-299` close_session
   each swept id.
7. `~/.lumen/lumen.db` is **0644 world-readable, 66 MB, no SQLCipher** (+7.7 MB WAL,
   4 `.bak` at 0644). Audio IS properly AES-GCM encrypted under a 0600 key —
   transcripts are the exposed asset, not audio.
8. `db/mod.rs:4539` filters `deleted_at IS NULL` → 548df061 permanently unrecoverable.
9. Persist stream evidence even at zero segments — 4 of 5 dead sessions have no
   `transcript_document`, which is why this needed forensics instead of one query.
10. `cloud/sync.rs:174` PUTs third-party speaker **names** with no consent scoping.

## OWNER-GATED — do not act
- Whether Lumen has an enterprise Order Form / DPA with Speechmatics overriding ToS
  **§10.3** (perpetual, irrevocable ML licence on Transcripts, verified from primary
  source; page carries no effective date). **Do not change the sign-in privacy copy
  (`SignInPage.tsx:34`, rendered `:342`) until the owner confirms the contract.**
- Any paid tier / DPA / contract change. Session cost reached ~$1,124.

## RETRACTED THIS SESSION — do not repeat
- "Five dead recordings produced nothing" — aggregate hiding **three** signatures.
  Truth: 05c73275 done/37.9 s/audio saved/**1 segment**; 10b75402 done/44.1 s/audio/0;
  42e7f1ae interrupted/0 ms/no audio/0 (SIGKILLed, no stop path ran); 548df061
  recording/no audio/0; 17ed5fae done/3.1 s/audio/0.
- "Defects A and C are one mechanism" — refuted per-session; not one session passes
  all three merge criteria.
- "`concurrency_limit` killed the recording" — it blocks captions only. 17ed5fae got
  the identical refusal at 20:04:43 and **still recorded and saved audio**. Two
  refusals existed (20:04:16 and 20:04:43); the second was missed due to log rotation
  at 20:04:42. Sessions 1-3 show ZERO `concurrency_limit`.
- "Production never got the LUM-0138 fix, proven by the log" — **circular**. Old and
  new code return byte-identical 429 payloads, so the log cannot discriminate. The
  fix also would NOT have helped: the leaked slot was ≤8 s stale against a 120 s TTL
  and survives the reap either way. (Corroboration that DOES hold: refused 20:04:16
  and 20:04:43, allowed 20:08:35 = 267 s after last heartbeat, past the TTL.)
- "Ungated biometric egress, P0" — **nothing has left the device.**
  `voice_profile_identifier` = **0 rows**, `sync_state` = 0 rows, across 334 meetings
  and 23 voice profiles. Local-first is the compiled default and self-extinguishes the
  harvest. Real severity: LOW as shipped, HIGH if re-armed — it is a runtime default,
  not a consent gate. This is what the owner's decision above fixes.
- "ElevenLabs is comparable to Speechmatics on training" — ElevenLabs offers opt-out
  at ALL tiers; Speechmatics §10.3 is irrevocable. Do not stack them.

## STILL UNVERIFIED (name these, don't assert)
- Why the uplink tap stalled to ~1/5 real time. `sent_audio_ms` is a tap proxy and
  cannot distinguish "not read from ring" from "read but not transmitted". Needs a
  byte counter at the socket write.
- Whether `concurrencyLimit == 1` for this account — control-plane only; all the TTL
  arithmetic depends on it.
- Whether a Speechmatics `speaker_identifier` is a biometric template or an opaque
  handle — table is empty, no sample. Decides whether that column is Art. 9 or mundane.
- Remote Turso state; local inspection only. Pull cursors show **two distinct user
  ids** — multi-device or multi-account, worth checking.

## Ticket ids
Next free: **LUM-0148**. Filed this session: LUM-0144 (leaked slot, P0), LUM-0145
(privacy claims — SEVERITY NOW DOWNGRADED per retraction above, rewrite it),
LUM-0146 (speaker nulling, P1→P0), LUM-0147 (ticket status not backed by merged code).
Recurrences appended, not duplicated: LUM-0090, LUM-0143, LUM-0103.
**LUM-0138's ticket file is itself untracked** — ticket and code both uncommitted,
while the board marks it "In Review" with all criteria checked and test counts quoted.
Verified exhaustively: pickaxe across all refs/reflog/4 worktrees/3 stashes/25 dangling
commits finds nothing, which EXCLUDES "landed then reverted".

## New this session
`.claude/agents/` — `product-owner-orchestrator` (CEO/PO entry point), `staff-engineer`,
`realtime-audio-engineer`, `speaker-identity-engineer`, `security-privacy-auditor`,
`qa-live-tester`, `ux-reviewer`. **They register at session start, so they ARE
available next session** as real `subagent_type` values (this session had to inline
them via `general-purpose`). CLAUDE.md skill list corrected — five namespaced names
(`product-skills:`, `ra-qm-skills:`, `pm-skills:`, `marketing-skills:`) never resolved.

## Standing user instructions
Keep working until the four core features are genuinely perfect. **Always spawn an
owner/orchestrator agent to manage and delegate.** Live-test in the real app with
screenshots — the owner has twice said he is not seeing live testing. Never commit
without being asked. Never broad-stage; the worktree carries unrelated work.

## Companion file — full specialist detail
`docs/project/handoffs/agent-findings-2026-07-28.md` holds the verbatim technical
output of every completed specialist and adversarial verifier (stream-evidence JSON,
per-session falsifier tables, privacy verdicts with file:line). Read it before
re-investigating anything in the fix mandate. Running agents were instructed to append
their findings there directly, because subagent return values are lost at session end.

---

# ⏸ CHECKPOINT 2026-07-29 (session 4) — SUPERSEDES the session-3 checkpoint above

## ⚠ The session-3 checkpoint is factually wrong about code — do not trust it
It says *"Nothing was committed... Only docs + `.claude/` were written this session."*
**False.** The killed orchestrator wrote ~1,300 lines of production Rust between
**23:38:11 and 23:54:26** on 2026-07-28; the checkpoint was written at **23:53:43**,
i.e. *during* that work. HEAD is still `28e5da4` and nothing is staged — that part holds.
Full file-by-file table in `agent-findings-2026-07-28.md` under **SESSION 4 STATE
CORRECTION**.

## Verified build/test state (session 4, measured not assumed)
- `cargo check --all-targets` on `apps/desktop/src-tauri` → **exit 0**.
- `cargo test` → **`test result: FAILED. 862 passed; 2 failed; 11 ignored`**.
- **METHOD TRAP that hid this:** `cargo test ... 2>&1 | tail -40` returns **tail's** exit
  code and reports a false **exit 0** while tests fail. Every "tests are green" claim in
  this project made through a pipe is worthless. Always grep for `test result:`.

The 2 failures were the killed run's **own** tests encoding two P0 fixes, so those P0s
were incomplete rather than merely unverified:
1. `session_chat_ai::tests::the_mandated_identity_reply_survives_its_own_guard`
   — **FIXED this session** (see findings doc). Root cause: the identity-reply exemption
   was added to `is_scaffolding_unit` but never reconciled with the `kept_factual == 0`
   rule in `filter_units_to_evidence`, so the guard still refused it. Now passes,
   `cargo test session_chat_ai` → 31 passed / 0 failed. **Unit-tier evidence only.**
2. `transcription::soniox::uplink_replay::slow_vendor_cannot_grow_the_uplink_ring_without_bound`
   — **STILL FAILING.** Peak 30.02 s vs a `< 13.0` assertion; 28.02 s of audio shed.
   Leading hypothesis under adversarial review: the test **seeds the ring with 30 s**
   (`soniox.rs:1310` `PRELOAD_SECONDS = 30`, pushed at `:1316` *before* the stream starts)
   and the sampler's first read captures that initial condition, making the assertion
   unsatisfiable by construction — i.e. a windowing artifact, not the bound failing.
   **Not yet adjudicated. Do not act on this hypothesis without the verdict.**

## Half-wired fixes — dead-code warnings are load-bearing
Written but never called; treat as NOT shipped until proven otherwise:
- `crypto/mod.rs:213/:244` `OrphanSweepReport` / `sweep_orphaned_plaintext_recordings`
  → LUM-0148 plaintext-audio sweep is never invoked at startup.
- `db/mod.rs:826` `IdentifierPushDecision::is_allowed` never used
  → prima facie evidence the LUM-0149 consent gate is advisory, not enforcing.
- `live_common.rs:269` `audio_ms_sent` never used → candidate abandoned socket-write byte
  counter, the very instrument needed to settle why the uplink tap ran at ~1/5 real time.

## Ticket ids
`LUM-0150` exists (`desktop-quality/LUM-0150-evaluate-sqlcipher-for-the-transcript-database.md`).
**Next free is LUM-0151**, not 0148 as the session-3 checkpoint states.

## Standing constraints (unchanged, still binding)
Read-only git ONLY — the worktree carries the owner's unrelated work across ~60 files
**plus this round's unfinished fixes**; a `git checkout`/`stash` would destroy both.
Never mutate the owner's real meetings or identity library. Never expose vendor
credentials. Nothing committed this session.

## ✅ END-OF-SESSION-4 STATE (supersedes the mid-session block above)

**Both suites green, verified by reading `test result:` not an exit code:**
- `cargo test` (desktop) → **864 passed / 0 failed / 11 ignored** (was 862/2).
- `pnpm test` → **1624 passed / 1 skipped / 0 failed** (was 1607). `pnpm typecheck` 14/14.

**Fixed and unit-verified this session:** LUM-0143 identity-reply false refusal; the P0
stop-path hang regression (restored an unconditional bound in `flush_and_finalize`); the
P0 under-sized kickoff retry budget (now *derived* from `soniox::WORST_CASE_STOP_HOLD_MS`
with a compile-time assert); `dropped_audio_ms` accumulation; the uplink ring test's
windowing defect. Built the missing recovery UI (LUM-0151).

**First measurement of the ring's steady-state depth** (was recorded as unmeasurable):
`all-time peak 30.02s (incl. 30s preload) | steady-state peak 0.10s | dropped 28.02s`.
The bound converges to one frame. The all-time peak was the harness preload, not a failure.

**Still NOT verified in the running app:** the kickoff retry (item 1) and live latency
(item 2). A QA live tester was mid-run at session end. **Its binary predates the soniox and
kickoff changes** — anything it reports about those two must be re-run against a rebuild.

**Ticket ids: next free is LUM-0153.** Filed this session: LUM-0151 (recovery affordance
missing from the product, P0, In Progress), LUM-0152 (session view discards the known
failure reason, P1).

**Known-live defects NOT fixed, ranked** — full detail in the findings doc:
1. LUM-0146 is a real data-integrity fix but **does not change what the user sees**:
   "Unknown speaker" population measured **identical before and after** (143/1002,
   148/459), because `useSpeakers.ts:139-146` and `speakerDisplay.ts:120-122` render
   provisional and NULL identically. Closing the owner's complaint needs a UI change.
2. Assistant HARD RULE 3 (redirect) still has no guard exemption and is still refused —
   same class as the identity-reply bug, not yet fixed.
3. `finish_reason` is not plumbed on the managed path and `CHAT_MAX_TOKENS` is still
   1_024 server-side (`app.ts:182`) though only the BYO constant was raised.
4. LUM-0149 is **not shippable**: consent copy at `db/mod.rs:9547-9549` promises servers
   "can never read it" while `turso.rs:986-998` binds the identifier as plain TEXT;
   withdrawal does not delete pushed identifiers or names; the named-speaker scoping
   landed on the off-by-default postgres shadow plane, not the primary Turso path.
5. LUM-0148 sweep has zero callers — measured **5 plaintext WAVs, 18.0 MiB, all 0644**;
   and `audio/mod.rs:159` writes every live WAV at umask, so this is every meeting, not
   just crashes. Item 7's `restrict_local_db_permissions` is wired but `lumen.db` is still
   0644 on disk pending a rebuilt-binary launch.
6. Producer-side ring cap still absent: `MAX_FRAMES_PER_WAKE` bounds feed *count*, not
   duration, so one blocked write can still grow the ring between wakes.
7. Root cause of the ~1/5-realtime uplink tap **remains unmeasured** — no byte counter at
   the socket write; `live_common.rs:269 audio_ms_sent` is the abandoned instrument.
   The ring bound is a mitigation, not a fix.

---

# ⏸ CHECKPOINT 2026-07-29 (session 5) — SUPERSEDES the session-4 checkpoint above

## Orchestrator #3. Live state — UPDATE THIS AS THINGS LAND

HEAD still `28e5da4`. **Nothing committed.** Working tree now carries session 3, 4 and 5
changes across ~80+ files. Read-only git only — a `checkout`/`stash` destroys all of it.

## NEW tier-1 asset: the owner's real meeting audio is decrypted and available
The owner authorized it verbatim ("you can use the audio real meeting i shared").
Decrypted read-only into the session scratchpad at `…/scratchpad/qa-real-audio/`:

| File | Meeting | Duration | Format |
|---|---|---|---|
| `a6ee2513-demo-review.wav` | `a6ee2513-…` "AI Assistant Demo Review" | 2215.24 s (36.92 min) | WAV pcm_s16le 48 kHz mono |
| `0e2e0bee-sentrana.wav` | `0e2e0bee-…` "Sentrana - 07/28" | 1189.96 s (19.83 min) | same |

Recipe (`scratchpad/decrypt-recording.mjs`): `~/.lumen/recordings/<id>/*.wav.enc` is
AES-256-GCM as `[12-byte nonce][ciphertext+16-byte tag]`, key = the 32 bytes of
`~/.lumen/dev.key`. Durations match the DB records, so the decrypt is verified sound.
Files are 0600, in the scratchpad only. **Never copy them into the repo. Never commit
them.** The owner's `~/.lumen` was never opened read-write (`lumen.db` mtime still
Jul 28 22:33; `.enc` mtimes unchanged).

**Why this changes the bar:** a 37-minute real meeting is available for native replay.
The previous QA latency numbers came from a 90 s fixture on an idle machine (n=6,
censored at 2 s) — that clip cannot reproduce a 35 s backlog and a "could not reproduce"
on it is a misleading negative.

## Ticket ids
`LUM-0153` filed this session (batch 422). Reserved and handed to running agents:
**LUM-0154** (Unknown Speaker label), **LUM-0155** (consent, if needed beyond LUM-0149),
**LUM-0156** (assistant redirect), **LUM-0157** (uplink). **Next free after those: LUM-0158.**

## Standing constraints (unchanged, still binding)
Read-only git ONLY. Never mutate the owner's real meetings, `~/.lumen/lumen.db`, or his
identity library. Never expose vendor credentials. Never commit.
**Read test results from the `test result:` / vitest summary line, never a shell exit code.**

## Companion file
`docs/project/handoffs/agent-findings-2026-07-28.md` — every specialist appends there
verbatim as it works, because subagent return values are lost when a session is killed.
Per-workstream copies also live in `docs/project/handoffs/session5/`.

## SESSION 5 RESULTS — what landed (all uncommitted, HEAD still `28e5da4`)

Nine specialists ran, each persisting verbatim findings to
`docs/project/handoffs/session5/*.md` and appending to the companion doc.

**Tickets filed:** LUM-0153 (batch 422, P0), LUM-0154 (Unknown Speaker, P0),
LUM-0155 (voiceprint consent), LUM-0156 (assistant redirect), LUM-0157 (wedged uplink
socket leaks the streamer slot), LUM-0158 (batch transcribes in the recap language, P0).
**Next free: LUM-0159.**

### The three findings that change the picture

1. **The owner's loudest complaint was understated ~2.7x and its cause is not where the
   record said.** The user reads *grouped sentences*, not segments: **73/190 (38.4%)** and
   **88/191 (46.1%)** of on-screen lines read "Unknown speaker". ~73% of them carry **no
   `speaker_id` at all** — they are sub-1.2 s backchannels that `segmentation.rs::push_turn`
   discards below `MIN_TURN_SAMPLES`, so they are never embedded and can never be
   attributed. The recorded display-layer hypothesis (relabel provisional clusters as
   `Speaker N`) was **rejected on tier-1 evidence**: all four real speakers already have
   visible labels, so every provisional cluster is a fragment of an already-visible person
   and numbering it would split one person across two labels. **The remedy is engine-side.**

2. **Managed batch was broken twice over, and the second one was silent.** `config` was
   sent as a file part (422/602 — the loud one), and `auto` was collapsed into the
   *recap output language* before the vendor saw it, so under stock settings a
   non-English meeting came back as confident, complete English. A third: the vendor
   rejects `default_language` for Bengali and has no `zh` language pack at all, so those
   users got a hard 400. All live-verified against the real API.

3. **`LUM-0147` is now enforced, not described** — and it caught two of this session's own
   agents marking tickets In Review with no commit, in real time.

### The refutation step paid for itself twice
Both times, the **verifier** — not the implementer — found the worse defect: LUM-0158, and
the `default_language` P0 that the new test file had certified as correct. A fix reviewed
only by its author would have shipped a 400 for every Bengali and Chinese user.

### Owner-gated (do not act without the owner)
- **LUM-0148 disk reclaim.** 7.9 GiB of fully-decrypted meeting copies at 0644 in
  `~/.lumen/tmp` (123 files, accrued on *successful* playback/batch, not crashes). The
  securing half (chmod 0600) ships unconditionally; the **delete** half is now
  `Reclaim::ReportOnly` by default and needs `LUMEN_RECLAIM_DECRYPT_CACHE=1`, because the
  first run would remove ~116 files / ~7.5 GiB irreversibly.
- Speechmatics ToS §10.3 / DPA — unchanged, `SignInPage.tsx:34` still frozen.
- Remote Turso inspection; the API `/sync/named-speakers` DELETE route.

### Known-live, NOT fixed
- `transcript_document.content` is **gzipped JSON, not encrypted**, carrying speaker
  `name` and `pending_speechmatics_identifiers` on the primary sync plane with **no
  consent scoping**. Measured: 183 named speakers. **Do not write copy claiming other
  people's names never leave the device.**
- `finish_reason` still does not reach `guard_assistant_reply_with_stop` on the managed
  path — last hop is `cloud/api_client.rs`.
- Meetings list still shows a plain `Done` on an empty session (diff written, unapplied).

## RECOMMENDED COMMIT ORDER (session 5) — nothing is committed; this is the plan

Ordered so each commit is independently revertible and the risky ones land last. Run
`pnpm tickets:check`, `pnpm typecheck`, `pnpm test`, and `cargo test` (reading the
`test result:` line, never an exit code) between commits. **Do not broad-stage** — the
tree also carries the owner's unrelated work across ~190 files.

1. **`chore(process): ticket status must be backed by merged code (lum-0147)`**
   `scripts/check-ticket-status.{mjs,test.mjs}`, `docs/project/ticket-status-baseline.json`,
   `package.json`, `.github/workflows/pr.yml`, `docs/project/templates/ticket-template.md`.
   First on purpose: it is the guard every later commit should be measured against, and it
   is pure tooling with no runtime surface. 29/29 tests. Baseline pins the 102 pre-existing
   violations so CI fails only on new ones.

2. **`fix(api): send Speechmatics batch config as a form field, not a file (lum-0153)`**
   `apps/api/src/providers/batch.ts`, `batch.test.ts` (new), `language.ts`,
   `language.test.ts`. The P0 that broke every managed batch submit, plus the
   `default_language` and `zh -> cmn` fixes and the coverage that was entirely absent.

3. **`fix(desktop): stop sending an unsupported default_language on batch (lum-0153)`**
   `apps/desktop/src-tauri/src/speechmatics_batch.rs`. Same defect class on the Rust
   direct path; separate commit because it is a different runtime.

4. **`fix(api): keep auto language auto for the vendor (lum-0158)`**
   `apps/api/src/app.ts`, `apps/api/src/batch-language.test.ts` (new). Depends on 2.

5. **`fix(desktop): seal plaintext meeting audio at rest (lum-0148)`**
   `crypto/mod.rs`, `audio/mod.rs`, `main.rs`, `playback_http.rs`, `post_meeting.rs`
   (temp-root hunk only), `scripts/decrypt-recording.mjs`. Includes the owner-gated
   `Reclaim::ReportOnly` default — **do not flip that to `Delete` without the owner.**

6. **`fix(desktop): carry the known failure reason into the session view (lum-0152)`**
   `SessionDetail.tsx`, the Recap/empty-state components, `ipc/pipeline.rs`,
   `ipc/recovery.rs`, `post_meeting/capture_failure.rs`. Verified in the running app.

7. **`fix(desktop): surface a voice tag on the saved transcript (lum-0154)`**
   `speakerDisplay.ts`, `useSpeakers.ts`, `useVoiceTags.ts`, `LiveTranscript*.tsx`.
   Partial fix — it does NOT drop the Unknown-speaker count; see the ticket.

8. **`fix(desktop): assistant answers its own mandated redirect (lum-0156)`**
   `session_chat_ai.rs`, `ipc/session_chat.rs`, `prompts/`, `providers/llm.ts`,
   `app.ts` chat hunks.

9. **`fix(desktop): voiceprint consent — erasure, scoping, sealed egress (lum-0155/0149)`**
   `sync/turso.rs`, `sync/push_tick.rs`, `db/mod.rs` consent hunks, consent UI.
   Last because it is the largest behavioural change and the easiest to revert alone.

10. Realtime/uplink and speaker-engine commits, once those workstreams report.

11. **Docs last, in one commit**: `docs/project/tickets/**`, `status-board.md`,
    `handoffs/**`. Keeping them out of the code commits keeps the code diffs reviewable.

**Before ANY of this:** the LUM-0147 guard means a ticket may only move to In Review once
its commit exists and is an ancestor of `main`. Every ticket touched this session is
deliberately left **In Progress** for exactly that reason. Update each ticket's
`**Landed:**` field as its commit lands, then re-run `pnpm tickets:check`.

## ✅ END-OF-SESSION-5 VERIFIED STATE (read from summary lines, never exit codes)

- `cargo test` (desktop) → **`test result: ok. 900 passed; 0 failed; 13 ignored`** (was 864).
- `pnpm test` → **1716 passed / 1 skipped / 0 failed** across 208 files (was 1624).
- `pnpm typecheck` → **14 successful, 14 total**.
- `node scripts/check-ticket-status.mjs` → **no new unbacked status claims**, 156 tickets.
- `cargo fmt --check` → clean. `biome check` → clean on every file changed this session.
- **Dead-code warnings: 3, and all three pre-date HEAD `28e5da4`** (`session_chat_ai.rs:250`
  and `:556`, `db/mod.rs:5898`). Verified by `git grep` against HEAD. **No fix written this
  session is half-wired** — on this project that warning class is the load-bearing signal
  that a fix exists but was never called, and it is clean.

### Owner's data — untouched, verified at end of session
`~/.lumen/lumen.db` mtime `Jul 28 22:33:07`, size `66,162,688` (identical to session start).
`dev.key` 0600, unchanged. Both real meetings' `.wav.enc` byte-for-byte unchanged.
`~/.lumen/tmp` gained **no** files. No git state-changing command was run; HEAD is still
`28e5da4`, 3 stashes intact, nothing staged, nothing committed.

### Credential hygiene — verified
A repo-wide `grep -rF` for the Speechmatics key finds it **only** in `.env`. It appears in
no ticket, no handoff, no test, no fixture, no script. The decrypted real-meeting audio
lives only in the session scratchpad at 0600 and is not in the repo.

## LUM-0157 — the new P0 found this session (realtime workstream)

A socket that wedges **before** Stop leaks the streamer slot **forever**. Session 4's
restored bound covers only the stop-time flush; the identical wedge one statement earlier
in `send_audio_loop` is not covered — the loop never reaches its stop check, so
`flush_and_finalize` and its timeout are never entered, `finalize_sent` is never armed,
neither `select!` arm can complete, and `stop_and_join` blocks on `h.join()` **for the life
of the process, refusing every later recording**. That is the owner's exact reported
signature. Fixed with a third `select!` arm enforcing `WORST_CASE_STOP_HOLD_MS` from the
moment Stop is observed.

Proven by **native replay** with a real loopback peer that stops reading (the wedge is the
OS collapsing the TCP window, not a fake sink): `stop_and_join returned in 25.25s
(bound 25.25s)`. **This closes "stopping can no longer hang", which QA had recorded as
untested**, and the `waiting` kickoff branch was induced for the first time
(`slot acquired on attempt 7 after 3000 ms; 6 waiting event(s) emitted`).

**Still not established: why the tap ever ran at ~1/5 real time.** Two candidates refuted
(Nagle — already disabled at `soniox.rs:390`; the resampler). Two survive and are
indistinguishable in the old data. **15 minutes of the owner's real audio did not reproduce
it**, so duration alone is not the trigger. The ring bound remains a mitigation, not a fix.
A real latency distribution now exists: **n=900, p50 = p90 = p99 = max = 60 ms**, tap clock
== wire clock exactly — and every sample sits below the old 2 s log gate, which is why the
previous "median 5.0 s, n=6" was a property of the gate rather than of the system.

## ⭐ THE MOST IMPORTANT RESULT OF SESSION 5 — a fix that was rejected on measurement

Widening the acoustic query around a degenerate final removes **19 and 34** "Unknown
speaker" lines from the owner's two real meetings — **−26% and −39%**, the largest lever
anyone has found for his loudest complaint. It is **0–16% CORRECT** against AMI word-level
truth at every window and cut-off tested; the control sits at 87.5–93.8%.

Short utterances are backchannels produced by *listeners*, so the nearby speaker is
systematically the wrong answer. **This fix would have shipped on a line count and put the
wrong name on roughly 9 of every 10 lines it "recovered"** — and a wrong name is worse than
"Unknown", because it silently corrupts the transcript and propagates into the recap and
the assistant. It was caught only because correctness was measured separately from the
count, at a tier that had timing truth.

This is the fourth time in this project's history that a plausible speaker fix would have
regressed real quality while looking green. **Rule to carry forward: for any attribution
change, report (a) rows repaired, (b) rows attributed, (c) fraction CORRECT — in that
order, and never (b) without (c).**

### Where the owner's "Unknown speaker" lines actually come from
| cause | share of NULL lines | owner | status |
|---|---|---|---|
| **degenerate ≤250 ms vendor finals over silent audio** (median RMS ≈0.0005, below the embedder's own gate) | **70/97 and 74/94 NULL rows; 37/73 and 57/88 unknown lines are entirely these** | vendor final path / `live_transcript_buffer.rs` | **LUM-0103 follow-up dispatched** |
| engine had a kept acoustic owner, row persisted NULL anyway | 40% / 25% | **LUM-0146** durability gate | agrees with LUM-0103's own 33/36-row measurement, reached independently |
| sub-floor `MIN_TURN_SAMPLES` discard | 15% / 27% | LUM-0103 | measured; padding recovers 1–2 lines of 73/88 — **not worth its risk** |
| overlap (popcount ≥ 2) | 17% / 6% | LUM-0068 | SepFormer oracle already rejected (too slow) |

**"Unknown speaker" is the CORRECT rendering for the largest bucket.** For a 60 ms stamp
over silence there is no honest way to name the speaker. The product answer for that
population is presentational (which is what LUM-0154 shipped) plus **timestamp repair
upstream** — not attribution.

### The instrumentation block is lifted
`speaker_engine/subfloor_probe.rs` + `segmentation.rs::mask_runs_unfiltered()` replay a WAV
through the **exact production seam** at RTF ≈0.05 and dump every pyannote run — kept,
floor-discarded, overlap, silence — plus a padded-to-floor embedding per discarded run.
Validated first: the decrypted recording shares a clock with the transcript (best offset
**0 ms** over a ±3 s sweep) and the offline replay reproduces the persisted cluster-size
distribution. **This closes the standing "sub-row acoustic decisions are not observable
offline" block that has limited every previous round.** All of it is `#[cfg(test)]`.

### Flagged, not asserted
On the owner's real audio the **managed 0.55** threshold appears to split one real speaker
into two clusters (two "top-4" centroids at cosine 0.796, far above the same-voice p50 of
0.659) where the compiled **0.45** does not (dominant centroids mutually ≤0.339). The same
data independently re-validates 0.45 — it sits in the valley between the same-voice and
different-voice modes. This came from a simplified greedy replica without the production
consolidation/heal gates, so it is **a lead for a controlled A/B, not a claim about shipped
behaviour.**

## ▶ NEXT SESSION — ranked, with the reason each is ranked there

1. **Land the work.** Nothing is committed. Follow the commit order above, and set each
   ticket's `**Landed:**` as its commit lands. The LUM-0147 guard now blocks In Review
   without a merged SHA, so the board cannot drift again — but only if the guard itself
   lands. **Commit it first.**
2. **Degenerate-timestamp repair (LUM-0103 follow-up).** The largest single cause of the
   owner's loudest complaint, now precisely located and with before-numbers. Gate:
   correctness from AMI word truth **before** any line count. In flight at session end —
   check `docs/project/handoffs/session5/W10-degenerate-timestamps.md` before restarting it.
3. **End-to-end recovery through the real vendor.** The one unchecked criterion shared by
   LUM-0151 / LUM-0153 / LUM-0158. In flight at session end —
   check `docs/project/handoffs/session5/W9-live-e2e.md` first.
4. **LUM-0146 durability gate** — 25–40% of the owner's Unknown lines are rows the engine
   *did* have an acoustic owner for. Two independent measurements now agree on this bucket.
5. **`transcript_document.content` is gzipped JSON, not encrypted**, carrying speaker names
   and vendor prints on the primary sync plane with no consent scoping. This is the largest
   remaining privacy hole and it is **bigger than the one LUM-0155 just closed.**
6. **`finish_reason` last hop** — `cloud/api_client.rs`; the server emits it and the desktop
   ignores it, so a truncated answer still looks complete.
7. **Producer-side ring cap** (`audio/buffer.rs`) — 5.8 MB per wedged minute, bounded only
   by meeting length. Never data loss; the hang half is fixed by LUM-0157.
8. **The ~1/5-realtime uplink root cause** remains unestablished. Two candidates survive
   (socket backpressure vs runtime head-of-line blocking on the shared current-thread
   runtime). 15 min of the owner's real audio did not reproduce it, so duration is not the
   trigger. All five chain fields now persist, so **one more real occurrence settles it.**
9. **A/B the managed 0.55 speaker threshold against the compiled 0.45** — flagged, not
   asserted; needs the production consolidation gates in the loop.

### Method rules earned this session — add to the standing list
5. **For any attribution change, report (a) rows repaired, (b) rows attributed, (c) fraction
   CORRECT — in that order, and never (b) without (c).** A −39% line count was 0–16% correct.
6. **A fake that cannot fail the way the real vendor fails is coverage of the fake, not of
   the integration.** Every batch test used a fake that accepted anything; the real API had
   been rejecting every request.
7. **Quote mutation scores per-mutant, not in aggregate.** A strict stub makes one root
   cause cascade into many reds and inflates the number — 21/30 was really 2.
8. **"Not affected — do not re-investigate" is only as broad as the check behind it.** The
   Rust batch path was cleared of one defect and carried another for months.

---

# ⏸ CHECKPOINT 2026-07-29 (session 6) — SUPERSEDES the session-5 checkpoint above

## Orchestrator #4. Live state — UPDATE THIS AS THINGS LAND

HEAD still `28e5da4`. **Nothing committed.** 3 stashes intact, nothing staged. Working tree
carries sessions 3/4/5/6 changes across ~195 files. Read-only git only.
Owner's `~/.lumen/lumen.db` baseline: mtime `Jul 28 22:33:07`, size `66162688`, mode `0644`.

## ⚠ CORRECTION — "Unknown speaker is the correct rendering for the largest bucket" is WRONG

The session-5 checkpoint records (`:568`, `:573`) that the degenerate ≤250 ms NULL rows are
*"vendor finals over silent audio (median RMS ≈0.0005)"* covering *"70/97 and 74/94 NULL
rows"*, and concludes **"'Unknown speaker' is the CORRECT rendering for the largest bucket."**

**Re-measured tier-1 against the owner's own audio (orchestrator, session 6). Of the 144
degenerate ≤250 ms NULL rows, only 61 (42%) are below the embedder's 0.0018 gate. 83 (58%)
sit over AUDIBLE audio** — median RMS 0.0352 / 0.0009, p90 0.1357 / 0.1052, against 0.0908 /
0.0934 for ordinary attributed speech rows.

Per meeting: `a6ee2513` 21/70 silent (30%), 49/70 audible (70%). `0e2e0bee` 40/74 silent
(54%), 34/74 audible (46%).

Origin of the error: W8 §4a measured RMS on the **15 and 27 lines it had already bucketed as
silence** by pyannote mask and correctly found them silent; the summary then attached that
RMS to the **70 and 74** row-level population, 4.7x and 2.7x larger. W8 §10 itself listed the
split as unmeasured. Full derivation in the findings doc under **SESSION 6 / W10-CORRECTION**.

**What still holds unchanged:** W8 §6c's refutation of *inferring a short row's speaker from
its neighbours / a widened acoustic query* — 0–16% correct vs an 87.5–93.8% control, because
short utterances are backchannels from listeners. That refutation stands and any such
proposal is still dead. Asking whether the engine **already had** a kept acoustic owner at
that instant is a lookup, not an inference, and is a different (still-unscored) candidate.

**Also confirmed from W10's finished work:** row `[start_ms,end_ms]` already equals its own
words' extent on 1002/1002 and 459/459 rows, so W8 §8's "widen the row to its words' extent"
remedy gains **0 ms on every row** — do not build it. The degenerate stamp is the vendor's:
Soniox stamps on a 60 ms decoder-frame grid and a degenerate row is a decoder *burst* (first
token a real 60 ms frame, every later token zero-length pinned to that boundary; 6.5% and
13.0% of tokens are zero-length). Consequence: `TranscriptLexicalEvidenceJson.start_ms/end_ms`
(`db/transcript_document.rs:223-226`) are **decoder emission frames, not acoustic word
alignment** — any consumer treating them as word alignment reads something else.

## Workstreams dispatched this session
- **W11** live end-to-end recovery + batch through the real Speechmatics API (the one unchecked
  criterion on LUM-0151 / LUM-0153 / LUM-0158). QA API must be on a fresh port — 8787 is the
  owner's, 8788 has an unrelated node/tsx process, 8799 was the dead predecessor's.
- **W12** degenerate-row attribution path: refute-or-confirm the correction above, then partition
  the 83 audible-NULL rows by cause, and score any candidate against AMI **word-level** truth.
- **W13** `transcript_document.content` gzipped-not-encrypted on the primary sync plane.
- **W14** db-permission one-time fix, uplink self-diagnosis instrument, producer-side ring cap,
  `finish_reason` last hop.

Per-workstream files land in `docs/project/handoffs/session6/`.

## Ticket ids
**Next free: LUM-0159.** Running agents were told to take the next free if it is taken.

## Orchestrator's own work this session (uncommitted, like everything else)

**Applied the last unapplied LUM-0152 leftover.** `SessionsList.tsx:717-729` — a `done`
session with `segmentCount === 0` now renders a warn "No transcript" pill instead of the
green `Done`. Premise re-verified before applying (`MeetingRow` is `rename_all="camelCase"`
with a non-optional `segment_count` from `COUNT(ts.id)`, so no backend work was needed, as
W3 claimed). `SessionCard` exported for testability. New
`SessionsList.statusPill.test.tsx` — **5 passed; reverting only the new branch gives
2 failed | 3 passed**, so the test is proven to catch the regression rather than merely
green. `tsc --noEmit` clean, `biome check` clean. **Unit tier only — not photographed in
the running app.**

**⚠ THE DEAD-CODE BASELINE IS 4, NOT 3.** Session 5 recorded 3 pre-existing warnings.
`cargo check --all-targets` reports **4** unique: `db/mod.rs:5898`, `session_chat_ai.rs:250`,
**`session_chat_ai.rs:551` (variant `Session` is never constructed)**, `session_chat_ai.rs:556`.
`:551` is a *cascade* of `:556` (`ChatMeteringOp::Session` is constructed only inside the dead
`complete_chat_raw`) and both pre-date HEAD — not a new half-wired fix.

**It was missed because the check has a literal blind spot.** The grep in use matches
`never used|never read`; rustc's wording for an unconstructed variant is **`is never
constructed`**, which that pattern drops. Reproduced: `grep -cE "^warning: .* is never
(used|read)"` → 3 against a true count of 4. There is **no committed script** doing this
check, so it is retyped by hand each session and drifts. This matters more than its size:
the dead-code warning is *the* signal this project uses to catch a fix that was written but
never called, and a never-constructed enum variant / struct field is exactly the shape of a
consent flag, a degradation signal or a failure-reason code — all of which have been added
here recently. **Use `grep -E "is never (used|read|constructed)"` and compare the SET, not a
count. Baseline for session 6 is the four above; a fifth is new.**
Recommended (not built): make it a committed script with a pinned baseline, like
`scripts/check-ticket-status.mjs`.

## RECOMMENDED COMMIT ORDER — session 6 addendum

The session-5 order (11 commits) is unchanged and still the base. Nothing has been
committed, so it is all still pending. Session 6 adds the following, slotted in:

**Insert after session-5 commit 6 (`fix(desktop): carry the known failure reason into the
session view (lum-0152)`), because it completes that same ticket:**

> **6b. `fix(desktop): the meetings list no longer calls an empty session "Done" (lum-0152)`**
> `apps/desktop/src/pages/SessionsList.tsx`,
> `apps/desktop/src/pages/SessionsList.statusPill.test.tsx` (new).
> The last unapplied W3 diff. 5 tests; reverting only the new branch gives 2 failed / 3
> passed, so the test is proven to catch the regression. No backend change — `segmentCount`
> was already populated. Unit tier only.

**Amend session-5 commit 5 (`fix(desktop): seal plaintext meeting audio at rest (lum-0148)`)
— it must now also carry the local-DB permission repair:**

> `apps/desktop/src-tauri/src/db/mod.rs` — `is_local_db_artifact`,
> `restrict_db_artifacts_in_dir`, `DbHandle::open()` split into `open()`/`open_at(path)`,
> plus the `db::local_db_permission_tests` module (5 tests, `test result: ok. 5 passed;
> 0 failed`, including a **native-replay** test that drives the real startup sequence against
> a seeded 0644 install).
> This closes a fifth exposure location nobody had named: `~/.lumen/backups/<stamp>/` holds a
> full plaintext `lumen.db` + WAL at 0644 that the old sweep could not reach (non-recursive
> `read_dir`, and the files keep their original names so the `.bak` filter rejected them).
> **True exposure is 121.7 MiB across 10 files in 3 directories, not the "66 MB" the record
> has carried since session 3.**
> Keep the `Reclaim::ReportOnly` default — still owner-gated.

**Ordering constraints that have not changed:**
- Commit 1 (the LUM-0147 ticket-status guard) stays first. It is the guard every later
  commit is measured against and it is pure tooling.
- Docs stay last, in one commit, so the code diffs stay reviewable:
  `docs/project/tickets/**`, `status-board.md`, `handoffs/**`.
- Between every commit: `pnpm tickets:check`, `pnpm typecheck`, `pnpm test`, `cargo test` —
  **reading the `test result:` / vitest summary line, never an exit code.**
- **Do not broad-stage.** The tree carries the owner's unrelated work across ~195 files.

**Still to be slotted once their workstreams report:** the `transcript_document` egress
remedy (W13 — expected to touch `sync/turso.rs`, `sync/push_tick.rs`, `db/mod.rs`; it belongs
**after** session-5 commit 9, the LUM-0155 consent commit, because it extends the same
mechanism), and W14's items B/C/D (uplink instrument, producer-side ring cap,
`finish_reason` last hop in `cloud/api_client.rs`).

**Gate baselines to hold, measured this session:**
- `cargo check --all-targets` dead-code warnings: **exactly 4** (see the corrected baseline
  above). Compare the SET with `grep -E "is never (used|read|constructed)"`, not a count.
- `npx vitest run --project desktop` → **965 passed | 1 skipped**, 0 failed (was 960/1; +5 is
  the new status-pill file).
- `node scripts/check-ticket-status.mjs` → *"OK — 156 tickets checked, no new unbacked status
  claims"*, 101 known violations baselined.

## SESSION 6 RESULTS — what landed (all uncommitted, HEAD still `28e5da4`)

### ✅ INTERRUPTED TASK 1 IS CLOSED — live end-to-end recovery + batch, real vendor, running app

The single unchecked acceptance criterion shared by **LUM-0151 / LUM-0153 / LUM-0158**, open
since session 4. All three closed at the required tier (running Tauri app, driven as a user,
window-id screenshots, real Speechmatics API). Detail: `handoffs/session6/W11-live-e2e.md`.

1. **LUM-0153 — the 422 fix holds end to end.** Captured outbound request shows `config` as a
   plain form field (`Content-Disposition: form-data; name="config"`, **no `filename=`**) while
   `data_file` correctly carries `filename="session.wav"`. Vendor answered
   **`201 {"id":"xsffs87a97"}`**.
2. **LUM-0151 — a zero-transcript session really recovers.** Session `190f9ff6`, `done`,
   **0 segments**, 8.79 MB `.wav.enc` on disk → pressed "Transcribe from saved audio" → real
   text on the Transcript tab, header `SPEAKERS 1` / `1 line`.
3. **LUM-0158 — `auto` reaches the vendor.** Discriminator chosen so the bug and the fix differ
   *user-visibly*: `transcriptionLanguage=auto` + `summaryOutputLanguage=bn` on English audio.
   Vendor received **`"language":"auto"`** + `language_identification_config` and **no
   `default_language`** — confirmed on the wire, by the vendor echoing it back on
   `GET /v2/jobs/…`, and by its own `language_description: "English"`. On screen: **transcript
   in English, title/recap in Bengali** — properly decoupled.

**Method correction worth carrying:** session 5's lever for manufacturing a zero-transcript
session (`LUMEN_RELAY_WSS_URL` at a dead port) **does not work** — the desktop calls
`POST /session/token` and then connects to Speechmatics **directly**, so the dead-relay session
still produced 26 live segments. The working lever is stopping the QA **API**.

### ⚠ INTERRUPTED TASK 2 — the lost correction was re-derived, and it inverted twice

See the CORRECTION block in this file's session-6 checkpoint above, and LUM-0154's ticket.
Short form: *"the largest bucket is over silence, so Unknown is the correct rendering"* is
**false** (51–58% of the degenerate NULL rows are audible at the embedder's gate) — **but** a
null model shows they are still 23–35 points *enriched* for silence, so *"they sit over
ordinary speech"* is equally false, and the two meetings disagree (63% vs 39% audible) and must
never be averaged. **No fix is justified**: the "engine already had an owner" family touches
≤19% of on-screen Unknown lines and ~3/4 of that is LUM-0146, already fixed in tree.

### 🔴 THE FINDING THAT MATTERS MOST — the refuted rule is the shipped rule (LUM-0161)

Session 5 categorically rejected "infer a short row's speaker from the nearby acoustic owner"
at 0–16% correct. **Session 6 found that is already the shipped implementation.**
`live_transcript_buffer.rs::local_speaker_evidence:797-814` takes the max-overlap kept run at
`overlap > 0` — 1 ms suffices — and a kept pyannote run is single-speaker by construction, so a
*listener's* backchannel inherits the floor holder, the one person who did not say it.

AMI word truth: **0.0% correct at ≤250 ms (0/9)**, 18.6% ≤600 ms, 20.7% ≤1200 ms, interjections
10.7%, against a **91.1%** control at ≥2000 ms. Owner exposure: fires on **129 and 105** rows,
69–78% canonical backchannels, **161 pointed at a NAMED `voice_library` identity**.

**Decision 0003 taken: a wrong name outranks an Unknown line — abstention is the correct
default, prepared but NOT shipped.** Conditions: native replay not static simulation; the cost
stays visible (**Unknown 73→140 and 88→144, +67/+56** — it makes the owner's loudest complaint
*worse*); and a third option is being scoped first because "wrong name vs Unknown" may be an
artifact of row-per-final rendering. **Void if the adversarial verifier invalidates the
AMI-to-Soniox population transfer.**

### 🔴 P0 IN A FIX WRITTEN THIS SESSION — caught by the verifier, not the author

`db/mod.rs:3871-3944` `scrub_vendor_speaker_prints_from_documents`, wired to run on **every DB
open** (`db/mod.rs:2038-2046`), strips vendor prints from the documents (correct) **and writes
them back into the live `speaker` table** at `:3912-3918` where the column is `NULL`/`''`/`'[]'`.
**`'[]'` is not "never had one"** — the column is `TEXT NOT NULL DEFAULT '[]'` (`db/mod.rs:270`),
so `'[]'` is also the post-removal state written by consumption (`:7352-7357`), speaker-merge
(`:8440`) and the **voice-library wipe** (`:8711-8715`), whose own comment says it clears these
*"they would otherwise re-seed the library"*. Measured: **6 of 7** doc-borne prints would be
written back on the owner's next launch. This turns "erasure does not reach the snapshot" into
**"erasure is actively undone from the snapshot, every launch, by the privacy fix itself."**
Local-only (`speaker` is in `LEGACY_DROPPED_REMOTE_TABLES`), so retention not egress. Sent back
to the implementing agent.

### Tickets filed this session
**LUM-0161** (short rows attributed by a 0–20%-correct rule, P1 provisional),
**LUM-0162** (`cargo test` runs against the owner's real `~/.lumen`, P1). LUM-0159 was taken by
a running workstream. **Next free: check the directory — 0160 and 0163 upward were free at
08:30.** Decision **0003** recorded.

### 🔴 CONFIRMED: transcript documents HAVE left this device. The prior retraction does NOT transfer.

The record's most-cited retraction is *"ungated biometric egress, P0 — **nothing has left the
device**"* (`voice_profile_identifier` 0 rows, `sync_state` 0 rows). That retraction was
correct **for voiceprints** and is **not transferable to `transcript_document`.**

`transcript_document.content` is **gzip, not encrypted** — proven by bytes, not by reading the
codec: all **239** rows begin `1F8B08` and all 239 decompress with a bare `gzip.decompress` and
**no key material of any kind**. It carries **1,435,435 characters of verbatim meeting
transcript** across 95,187 segments, **183 speaker `name` entries resolving to 23 distinct
identifiable natural persons** — the owner's colleagues and counterparties, who are third
parties to Lumen and have never seen its consent UI — and **7 Speechmatics speaker
identifiers**. `sync/turso.rs:1206` copies the blob verbatim and `:1211/:1241/:1266` bind it as
a BLOB parameter; there is **no seal before binding** (`remote_execute`, `turso.rs:103-110`, is
a bare `conn.execute`). The push block has **no consent check at the reader
(`transcript_document.rs:985-1014`), at enqueue (`db/mod.rs:2495-2502`) or at claim
(`:3751-3798`)**. LUM-0155 fail-closed the `voice_profile_identifier` table on exactly this
material; the same bytes ride out unguarded inside the gzip blob.

**The transmit receipt** — found by the *verifier*, in data the auditor had quoted and misread.
`sync_pull_cursor` holds **three** principals; the audit quoted a stale one. The principal
owning 204 of the 239 documents has `pulled_through = 1785250063666` = **2026-07-28T14:47:43.666Z**.
`pull_tick.rs:783-785` advances that cursor **only when the remote actually returned rows**, and
the watermark **is the remote row's `updated_at`** (`turso.rs:2319-2321`, fetch `:2362-2381`).
The newest **local** document carries the **identical millisecond**, 1,056,305 bytes, 1,002
segments, for a meeting recorded on this machine from a local `.wav.enc`. **A ~1 MB gzip
transcript of the owner's own meeting was on the Turso remote on 2026-07-28.**

**Four of the audit's five original pillars were REFUTED** and must not be re-quoted:
`cloud_sync_last_success_unix_ms` fires on a ping+pull tick with an **empty queue**
(`push_tick.rs:197-198` — *"any rows or none"*); `row_version` is bumped by **local**
re-serialisation (`transcript_document.rs:892-903`), never by a push; `user_id` is stamped at
**local write**; and *"empty `sync_state` ⇒ drained ⇒ pushed"* is invalid — at least three
non-push drain paths exist. That last sentence is **the weakest load-bearing claim in the whole
audit** and is the same *shape* of inference as the retraction it was written to invert. The
`.env` reachability attack **failed** — `main.rs:151-189/234` really does load it — but a
non-empty URL is *necessary, not sufficient* (`turso.rs:40-65`, `push_tick.rs:607-609`).

**The Speechmatics identifier is Art. 9 — but not for the reason first given.** The
"1,100 bytes ≈ an embedding / 98.91% of bytes differ" argument is **numerology and is
refuted**: entropy 7.79–7.85 bits/byte and χ² 222–305 on df 255 make it indistinguishable from
uniform random, i.e. **ciphertext**, and 98.91% difference proves nothing. Art. 9 holds on
vendor text the audit never cited (`sm_deployments_container_speaker-identification.md:5,18`):
secrets *"generate and validate"* identifiers and the transcriber accepts ones *"encrypted with
older secrets"*, inside a self-contained mounted container — **validation is local to the
deployment, so it is not a server-side handle.** Severity stays HIGH on co-location with the
183 names plus ungated egress, not on "raw voiceprint in the clear".

**Erasure never reaches the snapshot (Art. 17).** 7 templates live in the frozen documents; **6
of them exist ONLY there** — already cleared from the live column by an intentional-removal
path. Every erasure path in the codebase clears the live column and leaves the gzip snapshot
intact and syncable.

**⚠ Every `db/mod.rs` line citation in the original audit is stale** (offsets +68 to +449,
non-uniform). `:3461-3479`/`:3483-3494` actually live at **3803-3821**/**3825-3837**;
**`:3482-3504` is conflict-resolution code**, so a reader "verifying" the audit lands in the
wrong function. Trust `W13-REFUTE.md`'s citations over the original.

### ⚠ LUM-0161's "0%" HEADLINE IS NOT DEFENSIBLE — interim, verifier still running

The adversarial verifier assigned to break LUM-0161 has **not** refuted the finding but has
**re-forced it**, and the ticket's headline number must be restated before anyone quotes it.

1. **"0% at ≤250 ms" fails on its own terms.** Wilson 95% CI on 0/9 is **[0.0, 29.9]**;
   neighbouring bands are 11.5% and 33.3%; the sub-1200 ms region is non-monotone
   (0 → 11.5 → 33.3 → 25.0 → 27.3, all CIs overlapping). 0/9 is *consistent with* the trend, it
   does not establish a distinct 0%.
2. **The population transfer — the load-bearing risk the ticket named — is INVALID.** Requiring
   a silent lead-in so a burst boundary is visible (and applying the identical filter to normal
   ≥1200 ms rows as a control, so the filter cannot manufacture the effect): only **3 of 47**
   measurable degenerate rows have a true acoustic extent ≤250 ms. **Median true extent is
   610–670 ms, ~10× the stamped span.** The AMI band that actually matches this population is
   **250–1200 ms**, which the shipped rule scores at **17/73 = 23.3%**, not 0%.
3. **But a NEW and arguably worse mechanism appeared: the stamp LEADS the audio.** Median
   **+80 / +115 ms** (p90 ≈ +300 ms) for degenerate rows, against **+0 / +10 ms** for normal rows
   through the same filter. So the production query window `[stamp, stamp+60]` **usually contains
   none of the utterance's own audio** — it samples the acoustic timeline *before* the text it is
   labelling. This is the opposite of the "stamp trails the audio" hypothesis, and it makes the
   AMI emulation `[true_onset, true_onset+60]` **too generous** to the shipped rule.
4. **Two attacks died and strengthen the finding:** window width is nearly irrelevant (60 / 150 /
   300 ms within noise in every band), so "it is about window width, not the rule" is dead; the
   driver is **turn duration with a step at ~1200 ms — exactly `MIN_EMBED_SAMPLES`**, which
   confirms the mechanism (a turn only earns its own kept run above the floor).

**Net for Decision 0003: the ruling stands, the number does not.** Restate as **~23% correct on
the population that actually exists**, against an **89–91%** control on long turns — still a
rule that is wrong roughly three times in four while attaching a named person to a line.
**Do not quote "0%".** Final verdict pending a δ-sweep; `handoffs/session6/W12-REFUTE.md` is
authoritative over `W12-degenerate-attribution.md` §3 wherever they differ.

### ✅ The P0 in the privacy fix was caught and closed — inside one session

The `scrub_vendor_speaker_prints_from_documents` write-back that would have resurrected 6 of 7
Art. 9 templates on every DB open is **gone**. Verified in the tree, not from a claim: the
function no longer contains any `UPDATE speaker SET pending_speechmatics_identifiers = ?1`; the
only remaining write to that column is the wipe path at `db/mod.rs:8707` setting it to `'[]'`,
which is correct. The reason is now documented in the code at `db/mod.rs:3869-3871` — *"cleared
or they would otherwise re-seed the library on the next `speaker_rename`… would have resurrected
**6 of 7** Art. 9 templates that local storage had already discarded"* — and pinned by
`scrub_never_resurrects_a_print_the_user_already_removed()`, with the ambiguity that caused it
spelled out at `:14767`: *an empty column cannot tell "never had one" from "removed", and
guessing resurrects Art. 9 data.*

**This is the loop working.** The implementer shipped it, the verifier found it in the fix
rather than in the analysis, and it was closed before anything was committed. It is the third
time in two sessions that the verifier — not the author — found the worse defect.

`cargo test` after the fix: **`test result: ok. 914 passed; 0 failed; 13 ignored`** (baseline
900). Dead-code set still **exactly the four** pre-existing warnings, checked with
`grep -E "is never (used|read|constructed)"` — the corrected pattern, not the old one that would
have missed the variant. Two tests were **inverted on purpose** because they pinned the bug:
`merge_then_get_survives_round_trip_through_document` asserted the document *must* carry the
stash and is now `document_round_trip_withholds_stash_and_keeps_it_local`.

### ⚠ AND THE BIGGEST HOLE IS STILL OPEN — LUM-0159 does NOT close it

LUM-0159 removes the **7 vendor prints** from the synced document. It does **not** touch the
part that matters most: **23 identifiable third parties' names and 1,435,435 characters of
verbatim meeting transcript still sync unencrypted on the primary Turso plane**, and a
transcript document of the owner's own meeting is **verified to have been on the remote**.

That is **not fixable by stripping** — it is the cross-device feature working as designed. It
needs its own ticket, a lawful-basis story for people who are not Lumen users and have never
seen its consent UI, and probably a sealed envelope. **Until then, no copy may claim other
people's names stay on the device.**

### ✅ LUM-0161 — FINAL FORM after adversarial review (supersedes the interim block above)

The verifier ran 14 attempts and **did not refute the finding**. It corrected the force in four
places, killed two attacks in the finding's favour, and found a further defect.

**Quote only this:**

> `local_speaker_evidence` (`live_transcript_buffer.rs:797-814`; greatest-overlap kept run,
> predicate `overlap > 0`, ties to newest) attributes **234** degenerate rows across the owner's
> two meetings, **161** to a **named** `voice_library` identity, 69–78% canonical backchannels.
> On the AMI duration band those rows actually occupy and at the query offset production
> actually uses, it is **13–23% correct** against **86–91%** for turns ≥2 s. Excluding the ~26%
> that sit inside one speaker's own continuing turn leaves **~174 rows / ~101 named** exposed.

**DROPPED — never re-quote:** (1) **"0%"** — Wilson CI on 0/9 is [0.0, 29.9]; the *count* is
robust (0/31 in W8 §6c with a different rule, 0/20 in a δ-sweep) but the point estimate is
over-precise, and the banded data are **non-monotone** (0 → 11.5 → 33.3 → 25.0 → 27.3), so
≤250 ms is not a distinct floor. (2) **"≤250 ms" as the population** — REFUTED by three
independent estimators; true acoustic extent is **250–1200 ms, median ~600–700 ms**, only 3–21%
at ≤250 ms. (3) **"91.1%"** — it is **91.0%** own-span, **85.6%** at the honest 60 ms window.
(4) **"the shipped lookup IS the rule W8 §6c rejected"** — W8 rejected *window-dominant over
±500–2500 ms*; this is *max-overlap over the row's own 60 ms*. **Same mechanism, different rule.**

**Two attacks failed and strengthen it.** Window width is near-irrelevant (60/150/300 ms within
noise) — the driver is **turn duration with a step at ~1200 ms = `MIN_EMBED_SAMPLES`**, the
mechanism showing itself. And the backchannel lexicon is **~100% specific**: whole-row matches
are **0/749 and 0/230** among ≥1200 ms rows.

**A worse mechanism surfaced: the stamp LEADS the audio** by 80–115 ms median (p90 ≈ +300 ms)
where normal rows sit at +0/+10 ms through the same filter — so `[stamp, stamp+60]` **usually
contains none of the utterance's own audio**. At that faithful offset the matched band falls to
**13.3–15.6%**.

**Severity: P1, explicitly NOT P0.** Nothing is lost or irreversible; there is **no measured
owner-side error rate and none can exist** without truth for his audio; and the only remedy
costs **+38 to +67** Unknown lines, making the owner's original complaint visibly worse.

**⚠ THE ONE MEASUREMENT NOBODY HAS, and it is the weakest load-bearing claim.** Every
correctness number — the author's and the verifier's — is computed on the replay's **sparse,
non-overlapping** kept-run timeline. Production's carries **+135% / +77% more context windows
and they overlap** (**LUM-0163**), which changes both the attribution rate and the tie-break.
Tied for weakest: **"backchannel ⇒ a listener said it" is still NOT ESTABLISHED** by either
agent — the sandwich test is partly circular. **A native production-faithful replay with forced
alignment on the owner's audio settles both at once** and is the highest-value measurement left
in this area.

### 🔵 NEW — LUM-0163 (P2), the confound that blocks the measurement above

Two in-tree comments assert a property the code does not have: `embedding_worker.rs:435-446`
says the audio clock **"exclusively"** owns local contexts, and
`live_transcript_buffer.rs:1313-1315` says they are **"deliberately non-overlapping"**. Neither
holds — with `local_first` true, `live_transcript_buffer.rs:1151` takes the **else-if** branch
for every vendor final ≥ `MIN_EMBED_TURN_MS` (1_200) and `embedding_worker.rs:585-586` rewrites
the start to `end − 4000`, adding an **off-grid overlapping 4 s context** on top of the cadence
grid. Measured: **554 grid vs 749 extra (+135%)** and **298 vs 230 (+77%)**.

Consequences: ~**2× the designed embedding work** on the live path during a meeting; a denser
self-overlapping timeline so **more rows clear `overlap > 0`** — an **amplifier of LUM-0161**;
and a tie-break that becomes load-bearing while resolving to *whatever async job finished last*.
**Intent is NOT established** — do not assume it is a bug; check history first.
**Sequence LUM-0163 before LUM-0161.**

### Ticket ids after session 6
Filed: **LUM-0159** (vendor prints scrubbed from the synced document — done, tested),
**LUM-0160** (third-party names + transcript text sync unencrypted, **P0**, open),
**LUM-0161** (short-row attribution, P1), **LUM-0162** (`cargo test` uses the real `~/.lumen`,
P1), **LUM-0163** (off-grid context duplication, P2). Decision **0003** recorded.
**Next free: LUM-0164.**

### ⭐ THE MOST USEFUL RESULT OF SESSION 6 — the "wrong name vs Unknown" trade-off dissolved

Decision 0003 was taken believing abstention would cost **+67 / +56** Unknown lines and make the
owner's loudest complaint visibly worse. **It does not have to.** Measured through the **real**
`groupIntoSentences` / `buildSpeakerNameMap` / `speakerCaptionName` functions — imported, not
replicated, and validated by reproducing the published 73/190 and 88/191 denominators exactly
before anything else was computed:

| world | UNKNOWN labelled lines `a6ee2513` | `0e2e0bee` |
|---|---:|---:|
| today | 73 | 88 |
| abstention alone (as ruled) | **140 (+67)** | **144 (+56)** |
| demotion alone | 44 (−29) | 39 (−49) |
| **abstention + demotion** | **58 (−15 vs today, −82 vs abstention alone)** | **49 (−39, −95)** |

**Abstention + demotion is the only option measured that improves correctness AND the owner's
headline complaint at once.** Decision 0003 is amended accordingly: **do not ship abstention
alone.**

**Two findings make this non-obvious, and both are more important than the table:**

1. **"Merge the backchannel into the adjacent line" is ALREADY the shipped behaviour, and it IS
   the falsehood mechanism.** It was on the candidate list; **reject it.**
   `groupIntoSentences` (`transcript.ts:161`) concatenates same-speaker adjacent finals, so
   **94.6% / 90.5%** of the mis-attributed rows are **not standalone** — the wrong `yeah`
   vanishes *inside a named person's paragraph*. An absorbed falsehood is strictly worse than a
   standalone wrong row, which is at least inspectable and correctable.
2. **The real exposure is not "161 rows" — it is contaminated NAMED LINES.**
   **60/190** and **46/191** on-screen lines that print a **real person's name** contain at
   least one mis-attributed row: **55.6% and 45.5% of ALL named lines.** Abstention takes both
   to **0**. A row is invisible to the user; a line is what he reads. **This is the number to
   lead with.**

**Demotion cannot replace abstention** — on its own it removes **zero** wrongly-named lines, for
exactly that absorption reason. **It does not substitute for abstention; it pays for it.**

The adopted predicate is a **pure function of one grouped line** (no meeting state, no neighbour
inspection, no cross-realm coupling — which matters because Pulse is a separate JS realm with
only a rolling caption window), gated on the line already being `Unknown speaker`, ≤3 words,
≤12 alphanumeric chars, ≤1200 ms, terminal punctuation, not a question. `isComplete` is the
load-bearing guard against turn-openings: the vendor splits a real turn mid-sentence, so a
chopped opening has no terminal punctuation and cannot fire.

**A semantic backchannel classifier was tried and rejected on measurement:** `yeah.` and
`Cyberlink.` are structurally the same object, a word list will not survive `auto` language
detection, and the per-meeting recurrence gate that *does* separate them is unusable — it is
meeting-global (underivable in Pulse), it **flips retroactively** (the 3rd `yeah` would demote
the 1st and 2nd lines the user already read), and it costs the entire benefit (Unknown lands at
87 and 76, worse than today's 73).

**False positives, measured:** **0/94** and **0/86** on long correctly-attributed named lines;
**0/212** and **0/134** on the ≥2000 ms control class. Lexicon disagreement 15.9% / 25.3% is
reported as the honest upper bound, but its severity is **bounded by construction** — the
predicate only fires on lines that are *already* Unknown, so a false positive can never remove
an attribution, only visual prominence, and every demoted line keeps its full text, timestamp,
seek target and correction affordance.

### 🟢 THE ~1/5-REALTIME UPLINK TAP — one cause is now a REPRODUCED sufficient cause

Standing record: *"root cause remains unestablished; two candidates survive and are
indistinguishable in the old data; 15 min of the owner's real audio did not reproduce it."*

**Head-of-line blocking on the shared current-thread runtime is now a reproduced failure mode
on the real code path** — not a hypothesis. Native replay with the real `send_audio_loop`, a
real loopback TCP vendor on its own thread and runtime, and real `stream_with_reconnect`:

```
[hol] RUNTIME arm: blocked     0ms starved 8177ms wire  6.60s wall 12.63s drain 0.52x
[hol] SOCKET  arm: blocked 33395ms starved  452ms wire 27.00s wall 48.88s drain 0.55x
test result: ok. 1 passed; 0 failed; 0 ignored; 928 filtered out; finished in 65.40s
```

**74x separation one way, infinite the other. No overlap.** The persisted pair now separates
the two causes unambiguously on real code.

**Why nobody could reproduce this before, and it is a method lesson:** every pre-existing
uplink harness in that file uses `#[tokio::test(flavor = "multi_thread")]`. With a spare
worker the send loop **always** gets a thread, so head-of-line blocking is unreproducible **by
construction**. Production has one thread (`soniox.rs:158-164`; `receive_loop` spawned onto the
same runtime at `:416`; `flush_segment` at `:1299` is a **non-async fn**, so it holds the only
thread for the whole of `push_final_segment_with_lexical_evidence`). **A harness whose
concurrency shape differs from production cannot reproduce a concurrency bug.**

**Two instrumentation holes the record never named:**
- **`relay.rs` never called `record_uplink_wire`, so the wire clock was blank for every managed
  session** — the path most users are on. **Fixed.**
- `drain_then_finalize` (`soniox.rs:~898-919`) does no metering, so the stop-time flush is
  invisible to the wire clock. **Flagged, not fixed.**

**⚠ A recorded fact is STALE — stop repeating it.** *"`live_common.rs:269 audio_ms_sent` is an
abandoned socket-write byte counter with zero callers"* is **false**. It has production callers
(`soniox.rs:683` persist, `:712` stall log; `bytes_written()` at `:684`) and sits at the correct
accounting point — `record_flush` (`live_common.rs:236`) runs only after `Sink::flush` returned
Ok, six lines after the real socket write. **The instrument the mandate asked for already
existed and was wired.**

**NOT established, and must not be written up as solved: which cause occurred in the owner's
2026-07-28 meeting.** Nothing short of a recurrence with these fields present can settle it,
and the fields did not exist then. The honest statement is: **one candidate is now a reproduced
sufficient cause, and the next occurrence is self-diagnosing from the DB alone, with no log
file.**

**New testable prediction the old evidence could not make:** head-of-line blocking only
produces a sub-realtime tap when the synchronous hold exceeds
`MAX_FRAMES_PER_WAKE × frame_ms` = **1 s**. An 800 ms hog at 80% duty recorded `starved 6011ms`
— correctly attributed — yet the tap stayed at **0.90x**, because the send loop drains up to a
full second per wake and absorbed it; at a 4 s hold it collapsed to **0.52x**. So
`MAX_FRAMES_PER_WAKE` is doing real protective work against short synchronous commits, and the
failure needs a **multi-second** synchronous hold. **A speaker-embedding commit on a slow
machine is exactly that shape** — which is where to look next.

### 🔵 Producer-side ring cap — assessed and DELIBERATELY NOT implemented (correct call)

`AudioRingBuffer::push` (`audio/buffer.rs:49-54`) is unbounded; every bound in the system is
consumer-side and requires the send loop to be *running*. The 5.8 MB/min figure is exact and
was re-derived independently (mono `i16` at `MIXED_RATE = 48_000` = 96 KB/s = **5.76 MB per
wedged minute**; resampling happens at *drain*, not at push, so the ring holds 48 kHz
throughout, and `Vec` doubling means resident allocation can reach ~2x).

**A naive cap in `push` is the trap, not the fix.** It would introduce **silent** audio loss
into a codebase whose standing rule is that dropping audio is a product decision that must be
typed and observable — `report_shed` (`soniox.rs:759`) exists solely so consumer-side shedding
produces `dropped_audio_ms` plus a typed `soniox_uplink_ring_overflow` signal. `push` has no
access to the `LiveTranscriptBuffer`, so a cap written there **cannot type its loss**, and a
silent producer-side drop is **worse than the unbounded growth it fixes**: growth is visible in
RSS and bounded by meeting length; silent loss is a hole in the transcript no field records.
The correct shape is ~40 lines across three files plus a **product decision** on the cap value.
**Severity is lower than the record implies — P2, not P1:** the hang half is fixed (LUM-0157),
steady-state ring peak is 0.10 s, and unbounded growth now needs a *wedge*, which LUM-0157
bounds.

### 🔵 NEW LEAD — a positive feedback loop in the ring drain, and it is cheap to remove

`try_drain_chunk` (`buffer.rs:66-78`) is `buf.drain(..chunk_samples).collect()` on a **`Vec`**.
`Vec::drain` **memmoves the entire remaining tail on drop**, so each drain is **O(ring length)**,
not O(chunk). At the owner's measured 149.92 s peak backlog that is 7.2 M samples = **14.4 MB
memmoved per 100 ms frame**, and the loop drains up to `MAX_FRAMES_PER_WAKE` = 10 frames per
wake — **~144 MB of memmove per wake, on the single thread the uplink shares with the receive
loop.** A deep ring makes draining dramatically more expensive, which starves the runtime
further, which deepens the ring.

Given that head-of-line blocking is now a *reproduced* sufficient cause and that this is an
amplifier of exactly that mechanism, this is the **best first move on this file**: it involves
**no loss policy and no product decision** (`VecDeque`, or a head cursor with periodic
compaction). **It is a lead, not a claim** — arithmetic on the data structure, not a measurement
of the owner's session.

## ▶ NEXT SESSION (after session 6) — ranked, with the reason each is ranked there

1. **Land the work. Nothing is committed and the pile is now six sessions deep (~204 files).**
   Follow the commit order above (session-5 list + the session-6 addendum), commit the LUM-0147
   guard **first**, and set each ticket's `**Landed:**` as its commit lands. Every session that
   passes without landing increases the chance the owner hits a bug that is already fixed on
   disk — which is exactly what happened with LUM-0138.
2. **LUM-0160 (P0) — third-party names and 1.43 M characters of transcript sync unencrypted, and
   documents are VERIFIED to have left the device.** The largest open privacy hole and the only
   P0. Not fixable by stripping; needs a sealed envelope plus a lawful basis for people who are
   not Lumen users. **Until it lands, no copy may claim other people's names stay on-device.**
3. **LUM-0163 (P2) before LUM-0161 (P1).** LUM-0163 is not just a defect, it is the **confound**
   that makes LUM-0161 un-measurable: production's acoustic timeline carries +135%/+77% more
   context windows than the replay everyone has been scoring against, and they overlap.
   Sequencing them the other way produces another number that has to be retracted.
4. **LUM-0161 — then ship abstention AND demotion together, validated by native replay.**
   Decision 0003 is recorded and amended. Do **not** ship abstention alone: it costs +67/+56
   Unknown lines, fragments the exported .txt/.md and the recap prompt, and the pair instead
   *reduces* Unknown lines below today's while taking contaminated named lines from 60/46 to 0.
5. **LUM-0162 (P1) — `cargo test` runs against the owner's real `~/.lumen`.** Cheap, and it is
   the same fail-open hazard class that already wrote decrypted meeting audio into his real
   directory once. It has not fired; it is luck, not design.
6. **The uplink: measure a speaker-embedding commit's synchronous hold.** Head-of-line blocking
   is now a *reproduced sufficient* cause, and the new prediction is that it only bites when the
   hold exceeds **1 s** (`MAX_FRAMES_PER_WAKE × frame_ms`). A speaker-embedding commit on a slow
   machine is exactly that shape. **LUM-0165** (the O(n) ring drain) is the cheap amplifier to
   remove first — no loss policy, no product decision.
7. **A native production-faithful replay with forced alignment on the owner's audio.** This is
   the single highest-value measurement left in the speaker area: it settles both of LUM-0161's
   weakest links at once — the timeline confound *and* the still-unestablished
   "backchannel ⇒ a listener said it".
8. **LUM-0164 (P2)** a11y, and the two LUM-0152 regressions the live run found (a vendor
   *connection* failure misclassified as `no_speech_detected` and telling the user to check a
   microphone that was working; the capture-failure banner not cleared after a successful
   recovery).
9. **Make the dead-code check a committed script**, matching `never used|never read|never
   constructed` against a pinned baseline. It is currently a retyped grep and it has already
   drifted, while being the load-bearing signal for half-wired fixes.
10. **A/B the managed 0.55 speaker threshold against the compiled 0.45** — still open, still
    only a lead. Correctly **declined** again this session: settling it needs the production
    consolidation/heal gates in the loop, and approximating them is what made it a lead rather
    than a finding.

### Method rules earned this session — add to the standing list

9. **A harness whose concurrency shape differs from production cannot reproduce a concurrency
   bug.** Every pre-existing uplink harness used `multi_thread`; production is `current_thread`.
   With a spare worker the send loop always gets a thread, so head-of-line blocking was
   unreproducible **by construction** — for two sessions.
10. **Prove the test population is the same object as the production population BEFORE
    transferring a corpus score to it.** "0% correct at ≤250 ms" was measured on AMI turns that
    really are ≤250 ms; the production rows it was applied to have a median true extent of
    ~600–700 ms. The score did not transfer.
11. **Report a confidence interval with any rate built on fewer than ~30 observations.** "0%"
    came from 0/9, whose Wilson 95% CI is [0.0, 29.9].
12. **A grep-based gate must be checked against the tool's actual output vocabulary.** The
    dead-code check matched `never used|never read` while rustc says **`never constructed`** for
    an unconstructed variant — and a never-constructed enum variant is precisely the shape of a
    consent flag or a failure code.
13. **When a claim is generalised from a subset, name the subset in the same sentence.** "The
    largest bucket is over silence" came from measuring 15 and 27 lines and quoting it over 70
    and 74 rows.

## ✅ END-OF-SESSION-6 VERIFIED STATE (read from summary lines, never exit codes)

- `cargo test` (desktop) → **`test result: ok. 916 passed; 0 failed; 13 ignored`** (was 900).
- `npx vitest run` → **1721 passed | 1 skipped | 0 failed** across 210 files (was 1716 / 208).
- `pnpm typecheck` → **14 successful, 14 total**.
- `node scripts/check-ticket-status.mjs` → **no new unbacked status claims**, 163 tickets,
  101 known violations baselined.
- `cargo fmt --check` → clean.
- **Dead-code set: EXACTLY the four pre-existing warnings**, verified with the *corrected*
  pattern `grep -E "is never (used|read|constructed)"` and compared as a **set**, not a count:
  `db/mod.rs` `flush_live_transcript_buffer`; `session_chat_ai.rs` `build_system_prompt`,
  variant `Session`, `complete_chat_raw`. **No fix written this session is half-wired.**

### Git — untouched, verified at end of session
HEAD still **`28e5da4`**. **Nothing committed, nothing staged.** 3 stashes intact. 207 modified
paths. No git state-changing command was run by any agent this session.

### Owner's data — untouched, verified at end of session
`~/.lumen/lumen.db` mtime **`Jul 28 22:33:07`**, size **`66162688`**, mode `0644` — byte-identical
to session start. `dev.key` 0600, unchanged. `~/.lumen/tmp` **126 files, 8,275,416 KB** — gained
nothing. **`find ~/.lumen -newermt '2026-07-29 08:00:00' -type f` → ZERO FILES**, checked twice,
including once mid-session immediately after the `cargo test` hazard (LUM-0162) was reported
while three agents were running Rust tests.

### Credential hygiene — verified
No vendor key was printed, logged, or written to any file. The live QA workstream read the
Speechmatics key programmatically into a child process and reported only
`present: yes (len 32)`. The decrypted real-meeting audio stayed in the session scratchpad at
0600 and was never copied into the repo.

### ⚠ Still true from session 5, and the owner should know
`apps/desktop/src-tauri/target/debug/lumen` still carries a **QA-only
`LUMEN_ENTITLEMENT_PUBLIC_KEY`** baked in at session 5's build. It was **not** rebuilt this
session (no Rust source had changed since that build when the live run started, verified by
`find -newermt`), so the warning stands unchanged: **rebuild without that env var to restore
normal entitlement behaviour.**

---

# ⏸ CHECKPOINT 2026-07-29 (session 7) — SUPERSEDES the session-6 checkpoint above

## 🔴 THE STATE CHANGE THAT INVALIDATES SIX SESSIONS OF "NOTHING IS COMMITTED"

**The owner landed the entire backlog himself**, at **10:20:19–10:20:59 +0600 on 2026-07-29**,
while this session's orchestrator was reading the handoff. Verified read-only from the reflog
and commit authorship — **no agent did this**; author and committer are
`Numan Ibn Mazid <numanibnmazid@gmail.com>` on all four.

| SHA | subject |
|---|---|
| `510e286` | `fix(desktop): live capture reliability, recovery, and plaintext hardening` |
| `7b0920c` | `fix(desktop): assistant false refusals, recovery UI, honest empty states` |
| `4855cc0` | `fix(api): batch submit multipart, language auto, truncation reporting` |
| `46ae469` | `feat(qa): word-level truth generator and ticket-status guard` |

**HEAD is `46ae469`, not `28e5da4`.** `git status --porcelain` is now **one file**
(`docs/project/handoffs/agent-findings-2026-07-28.md`, which running agents append to).
The ~207 modified paths are gone — they all landed. **3 stashes still intact.**

Every "nothing is committed / read-only git only because the tree carries six sessions of
uncommitted work" sentence above this line is **historical**. The read-only-git and
never-commit constraints on agents are **unchanged and still binding** — the owner committing
does not delegate that authority.

## Verified immediately, so nobody re-derives it

- **No credential leaked.** `.env` is untracked and `.gitignore:56`-ignored. All 10 long
  secret-shaped values in `.env` were scanned against the full `28e5da4..HEAD` patch:
  **NONE present.**
- **`x/dev.key` is a TEST FIXTURE, not the owner's key** — 32 bytes of `0x07`; sha256 differs
  from `~/.lumen/dev.key`. It and `x/1234.wav.enc` were swept in by broad staging. Junk in
  history, **not** a security incident. Remedy is a follow-up `git rm`, not a history rewrite.
- **`Reclaim::ReportOnly` is the committed default** (`crypto/mod.rs:370`; `Delete` requires
  `LUMEN_RECLAIM_DECRYPT_CACHE=1`, gate text `:687`). **The owner-gated destructive half did
  NOT land armed.** The 7.5 GiB decrypt-cache deletion remains opt-in and owner-gated.
- **`runtime_paths.rs` is byte-unchanged by the four commits** — `LUM-0162 is still open`. A
  bare `cargo test` still resolves to the owner's real `~/.lumen`. Every agent brief this
  session carries the four-variable isolation quartet as a hard requirement.

## What the landing did NOT do

- **Broad-staged.** One commit is **122 files / 47,384 insertions**. The session-5/6 plan's
  central warning — *"do not broad-stage, the tree carries the owner's unrelated work across
  ~40 files"* — was not honoured. Whether his own in-progress work is now inside commits
  labelled as hardening fixes is under audit (W23) and is the thing he most needs to know,
  because it determines what he can safely revert.
- **Follow the planned order.** The LUM-0147 ticket-status guard was supposed to land **first
  and alone**, as the guard every later commit is measured against. It landed in commit 4 of 4.
- **Satisfy that guard.** The branch is `feat/lum-0119-speaker-harness`, **not `main`**, so the
  guard's ancestor-of-`main` condition is probably still unsatisfied. **Until this branch
  merges, every ticket stays In Progress** — a landed commit on a side branch is not a merged
  commit.

## Consequence for severity, and it cuts both ways

Everything measured in sessions 3–6 was a working-tree draft. It is now **shipped code on the
owner's branch**. Two consequences:

1. Defects still open in that code are now live product defects, not proposals. In particular
   the shipped short-row attribution rule (LUM-0161, 13–23% correct, contaminating **55.6% and
   45.5% of every named line**) and anything in the recap path that can pressure a model into
   inventing content.
2. The old risk — *"the owner hits a bug that is already fixed on disk"*, which is exactly what
   happened with LUM-0138 — is **retired**.

## Session 7 workstreams dispatched

- **W20** — summaries measured on the owner's real meetings (default + custom template +
  Bengali/mixed language), fabrication-first scoring, latency and cost per recap. **P1: this is
  the untested core feature.**
- **W21** — read-only static audit of the recap path for fabrication-enabling and
  silent-degradation seams (chunking, repair/retry pressure, custom-template injection,
  cross-language quote grounding).
- **W22** — LUM-0163 first (the confound), then LUM-0161 abstention+demotion validated by
  **native replay**, not static simulation.
- **W23** — repurposed mid-flight from "produce the commit plan" to **post-landing audit**:
  what landed that should not have, whose files got swept in, per-ticket `**Landed:**` table.
- **W24** — LUM-0162 (first, it gates the other agents' Rust runs), LUM-0165, LUM-0166, LUM-0164.

Per-workstream files land in `docs/project/handoffs/session7/`; every agent also appends
verbatim to `agent-findings-2026-07-28.md` as it works, because subagent return values are
lost when a session is killed — which has happened six times.

## Push state — the commits are already on the remote

`git rev-list --left-right --count @{u}...HEAD` → **`0  0`**: the four commits are **pushed to
`origin/feat/lum-0119-speaker-harness`**. `git cat-file -e origin/…:x/dev.key` succeeds, so the
two swept-in fixture files are on the remote too. **Still not a breach** — `x/dev.key` is 32
bytes of `0x07` and its sha256 differs from `~/.lumen/dev.key`; no real credential is involved.
Recommended remedy is a follow-up commit removing `x/` and adding it to `.gitignore` (it is
currently **not** ignored), **not** a history rewrite of a pushed branch.

`git rev-list --left-right --count main...HEAD` → **`0  23`**: this branch is **23 commits ahead
of `main` and 0 behind**. Nothing has merged. **LUM-0147's guard condition (a commit that is an
ancestor of `main`) is therefore still unsatisfied for every ticket in this arc** — they stay
**In Progress** until the branch merges, regardless of the code being landed and pushed.

## Owner-gated inventory, re-measured 2026-07-29 (session 7) — report, never act

Measured read-only from the live `~/.lumen`; **no file was modified**
(`find ~/.lumen -newermt '2026-07-29 09:00:00' -type f` → empty, checked at measurement time).

| item | measured now | status |
|---|---|---|
| decrypt cache `~/.lumen/tmp` | **126 files, 7.9 GB, 123 of them world-readable (0644)** | `Reclaim::ReportOnly` is the committed default — **deletion did NOT land armed**; needs `LUMEN_RECLAIM_DECRYPT_CACHE=1` |
| world-readable plaintext DB artifacts | **98.7 MiB across 8 files** — `lumen.db` 66,162,688; `backups/local-20260520T180145Z/lumen.db` 19,161,088 + `-wal` 8,182,352 + `-shm` 32,768; two legacy `.sqlite.bak` 8,032,256 + 765,952; `lumen.db-wal` 1,149,512; `lumen.db-shm` 32,768 | the LUM-0166 permission repair **is committed**, but the files stay 0644 until a rebuilt binary launches. The one-time `chmod 600` is owner-gated. |

⚠ My filter was name-pattern based (`*.db`, `*.db-wal`, `*.db-shm`, `*.bak`, `*.sqlite`) and
gives **98.7 MiB / 8 files**, against the record's **121.7 MiB / 10 files**. The two numbers were
produced by different filters and **neither should be quoted as canonical** until one method is
pinned. The direction is unchanged and that is what matters: ~100 MiB of plaintext transcript
database is world-readable on the owner's machine right now.

### Two FALSE claims are shipped on public legal pages — verified again post-landing

`docs/legal/sub-processors.md:16` — *"Meeting transcripts and audio stay on the user's device"*;
`:22-24` — Turso is described as syncing the label graph *"**not** transcripts or audio"*.
`docs/legal/data-retention-and-dsar.md:7-11` — *"meeting audio and transcripts live on the user's
device… the cloud control plane holds account, billing, usage, and label-graph data — **not**
audio or transcripts."*

**The audio half is TRUE. The transcript half is FALSE**, and LUM-0160 proves it by bytes: 239
`transcript_document.content` rows are gzip (`1F8B08`, all 239 decompress with no key material),
carrying 1,435,435 characters of verbatim transcript and 183 speaker names resolving to **23
identifiable natural persons who are not Lumen users**, pushed on the primary Turso plane with no
consent check — and a ~1 MB document of the owner's own meeting is **verified to have been on the
remote on 2026-07-28**.

**The product's own UI already has the correct wording.**
`apps/desktop/src/components/settings/CloudSyncSettingsPanel.tsx:216-218` says: *"Audio files
always stay on the device that recorded them — only transcripts, notes, and recaps travel to the
cloud."* The in-app copy is honest and the public legal copy contradicts it.

Also still frozen and still shipped: `apps/desktop/src/pages/SignInPage.tsx:34` renders the
privacy assurance **"Never trained on your data"**, byte-unchanged by the four commits. That claim
is in direct tension with Speechmatics ToS **§10.3** (perpetual, irrevocable ML licence on
Transcripts, verified from primary source) unless an enterprise Order Form / DPA overrides it.
**Owner decision required; do not edit this copy.**

---

# ⏸ CHECKPOINT 2026-07-29 — SESSION END. READ FIRST.

## SHIPPED — pushed to origin/feat/lum-0119-speaker-harness (28e5da4..46ae469)
- `510e286` desktop live capture: retry trap (LUM-0157), unbounded `stop_and_join`,
  ring bound, recovery path, 0600 write paths, biometric scrub (LUM-0159)
- `7b0920c` desktop frontend: assistant false refusals (LUM-0143/0156), recovery UI
  (LUM-0151), honest empty states (LUM-0152)
- `4855cc0` api: batch multipart 422 (LUM-0153), silent language collapse (LUM-0158),
  truncation misreported as grounding failure, concurrency self-deadlock (LUM-0138)
- `46ae469` QA tooling + full record (122 files — message understates contents; the
  docs/tickets/decisions/.claude got swept in when an earlier attempt failed
  mid-sequence. Amend the message if history tidiness matters.)

**This commit set also contains ~40 files of the owner's own unrelated in-progress
work** — he said "commit all". Recoverable from these commits if they need splitting.

Gated on `cargo check` + typecheck (clean, 4 known pre-existing warnings), NOT the
full suites, because an agent was mid-edit. **Next session: run the full suites first**
(`cargo test --bin lumen`, `pnpm test`, `pnpm typecheck`, `node scripts/check-ticket-status.mjs`)
and read results from the `test result:` line, never a shell exit code.

## IN FLIGHT WHEN THE SESSION ENDED — assume incomplete, re-spawn
An orchestrator was working PRIORITY 1 (summaries) and PRIORITY 2 (ship LUM-0161).
Its findings should be in `agent-findings-2026-07-28.md` if it persisted before dying.
**Check there first; do not re-derive.**

## THE TWO REAL GAPS
1. **SUMMARIES ARE UNMEASURED.** Core feature 3. Across every round it got one ticket
   (LUM-0140) and almost no work. Nobody has checked whether recaps on the owner's real
   meetings fabricate decisions, misattribute action items, or mangle timestamps. The
   custom-template path is untested. **This is the biggest hole and it is not a bug
   list — it is an absence of evidence.** Do it first, on his real audio (authorized),
   copied into an isolated root.
2. **LUM-0161 decided but NOT shipped.** Decision 0003: abstention + demotion, measured
   better on both axes (Unknown 73→58 and 88→49, vs abstention alone at +67/+56).
   Must be validated by NATIVE REPLAY, not static simulation — this path is adjacent to
   the change that once regressed WER 0.0253→0.0823. Blocked on LUM-0163.
   Scale: shipped rule is 13–23% correct on short rows vs 86–91% long; 55.6% and 45.5%
   of every NAMED line contains a mis-attributed row.

## OWNER-GATED — never act without him
- **LUM-0160 (P0):** `transcript_document.content` is gzip, not encrypted. 1.43 M chars,
  183 names → 23 identifiable NON-USERS, ungated on the primary sync plane. A ~1 MB
  transcript was verifiably on the Turso remote 2026-07-28 (receipt: `sync_pull_cursor`).
  **Not strippable — it IS the cross-device feature as designed.** Needs a product
  decision and a lawful-basis story for people who never agreed to anything.
- **Two FALSE claims on shipped legal pages:** `docs/legal/sub-processors.md:16,22-24`
  and `data-retention-and-dsar.md:7-11` say transcripts stay on device / are not
  persisted in the cloud. The AUDIO half is true; the transcript half is not.
  `CloudSyncSettingsPanel.tsx:216-218` has the correct wording to copy.
- Speechmatics ToS §10.3 (perpetual irrevocable ML licence on Transcripts) vs any
  enterprise Order Form/DPA — `SignInPage.tsx:34` stays FROZEN until he answers.
- 7.5 GiB plaintext-cache deletion (behind `LUMEN_RECLAIM_DECRYPT_CACHE=1`); one-time
  `chmod 600` on the 10 files (121.7 MiB across 3 dirs); remote Turso inspection.
- Session cost reached ~$1,184.

## STILL OPEN
LUM-0162 (cargo test runs against the owner's REAL `~/.lumen` — fix before any QA run),
LUM-0163, LUM-0164 (a11y), LUM-0165 (O(n) ring drain), LUM-0166.
Uplink root cause: head-of-line blocking is a *reproduced sufficient* cause only
(0.52x tap, `current_thread` topology — every prior harness used `multi_thread`, which
is why nobody could reproduce it). Not established as what hit the owner. All chain
fields now persist, so the next real occurrence self-diagnoses from the DB alone.

## PROCESS RULES EARNED THE HARD WAY
- This project's own fixes produced THREE P0 regressions, including a privacy fix that
  would have resurrected six erased biometric templates on every launch. **Every
  non-trivial finding must survive adversarial refutation by a second agent.**
- Twelve confident claims have been retracted. The list is in the CURRENT TRUTH block.
- Never trust a shell exit code for test results (`cargo test | tail` returns tail's).
- Never let a subagent run git state-changing commands.
- Persist findings to disk after EVERY subagent returns — session limits have killed
  agents six times in this effort.

---

# ⏸ CHECKPOINT 2026-07-29 (session 8) — SUPERSEDES the session-7 checkpoint above

## Live state at session start
`main` = `95b44b8`. HEAD = `cb3637d` on `feat/lum-0119-speaker-harness`, **24 ahead / 0
behind**. Nothing in this arc has merged, so LUM-0147's ancestor-of-`main` condition is
still unsatisfied for every ticket in it — **they all stay In Progress.**
Gate baseline measured at start: `node scripts/check-ticket-status.mjs` →
*"101 known violations baselined … OK — 168 tickets checked, no new unbacked status claims."*

## ✅ TWO OWNER-GATED ITEMS HAVE SELF-RESOLVED — re-measured, do not keep reporting them as open

The record through session 7 says ~100 MiB of plaintext database is world-readable on the
owner's machine and that `~/.lumen/tmp` holds 123 world-readable decrypted meeting copies.
**Both are now false.** Re-measured 2026-07-29 (read-only `find` + `stat`, nothing modified):

| artifact | recorded through session 7 | measured now |
|---|---|---|
| `lumen.db` + `-wal` + `-shm` | 0644 | **0600** |
| `backups/local-…/lumen.db` + `-wal` + `-shm` | 0644 | **0600** |
| 2 legacy `.sqlite.bak` | 0644 | **0600** |
| `~/.lumen/tmp` decrypt cache | 126 files, 123 world-readable | **127 files, 0 world-readable** |

All 8 DB artifacts and all 127 cache files are now owner-only. The LUM-0166 permission
repair and the LUM-0148 sealing half **shipped and took effect** — the owner has launched a
rebuilt binary (`lumen.db` mtime `Jul 29 10:55:02`). The one-time `chmod 600` that was
owner-gated is **no longer needed**; it already happened through the fixed code path.

**What remains of that item is disk space, not exposure:** `~/.lumen/tmp` is **8.1 GB**.
The deletion half is still `Reclaim::ReportOnly` and still owner-gated behind
`LUMEN_RECLAIM_DECRYPT_CACHE=1`. Do not arm it.

⚠ Note for the record: session 7 flagged that its 98.7 MiB / 8-file figure and the earlier
121.7 MiB / 10-file figure came from different filters and neither was canonical. The
name-pattern filter (`*.db`, `*.db-wal`, `*.db-shm`, `*.bak`, `*.sqlite*`, maxdepth 3) yields
**8 files** and is the one used above. The mode question is now moot either way.

## Stale a11y justification swept (orchestrator's own work, docs only)
The false *"several `--lumen-speaker-label-*` slots measure ≈3.5:1 … tolerable for the 13 px
bold name"* justification existed in two places and both halves were wrong: the worst slot
measured **2.10:1** (aurora slot 20; 2.10–2.62:1 band, 13/30 failing), and **13 px bold is not
WCAG large text** (that is 18.66 px bold / 24 px regular), so the applicable floor was 4.5:1
and the 3:1 allowance never applied. Corrected in place with the original text preserved at
`docs/project/tickets/desktop-quality/LUM-0134-…md` (two spots).

**The second relayed pointer was wrong and the file carried a different falsehood.**
`apps/desktop/DESIGN.md` did not contain the 3.5:1 claim at all. It claimed
*"`muted` text is the faintest allowed and still clears ~3:1"* — also false:
`--lumen-text-muted` measures **3.27 / 3.51 / 3.00 / 2.90:1** across the four themes, failing
4.5:1 everywhere and 3:1 in one theme. Corrected, and the WCAG large-text definition written
in so the 13 px-bold error cannot be re-derived.

---

# ⏸ CHECKPOINT 2026-07-29 (session 10) — SUPERSEDES the session-8/9 checkpoints above

Orchestrator #7. HEAD `cb3637d` on `feat/lum-0119-speaker-harness`. **Nothing committed this
session.** 3 stashes intact. Read-only git only, still binding.

## ✅ THE BLOCKING GATE IS CLEARED — `cargo fmt --check` is clean

The record said "six files". It is **six locations across FOUR files** — a miscount worth
correcting because it was used to scope the fix:
`assemblyai_gateway_recap.rs:377/:2211/:2632`, `ipc/transcription.rs:90`,
`live_transcript_buffer.rs:3126`, `post_meeting.rs:1220`.

Fixed with **targeted `rustfmt` on those four files only**, deliberately NOT a crate-wide
`cargo fmt`, so no unrelated file could be rewritten. `cargo fmt --check` now returns **0 diffs**.

## ✅ ALL FOUR GATES GREEN — read from summary lines, never exit codes

| gate | result |
|---|---|
| `cargo test --bin lumen` | **`test result: ok. 947 passed; 0 failed; 14 ignored`** (was 916) |
| `npx vitest run` | **1755 passed / 1 skipped / 0 failed**, 210 files (was 1721) |
| `pnpm typecheck` | **14 successful, 14 total** |
| `node scripts/check-ticket-status.mjs` | **101 known violations baselined; 177 tickets; no new unbacked status claims** |
| `cargo fmt --check` | **clean** |
| dead-code set | **exactly the 4 known pre-existing**: `build_system_prompt`, `complete_chat_raw`, `flush_live_transcript_buffer`, variant `Session`. **No fix this session is half-wired.** |

Per-feature groups: `session_chat_ai` 34 passed / 0 failed; `recap` 64 passed / 0 failed;
`assemblyai_gateway_recap` 32 passed / 0 failed.

## 🔴 THE TICKET GATE IS WEAKER THAN ITS OWN OUTPUT CLAIMS (LUM-0177, verified independently)

`check-ticket-status.mjs` is **byte-unmodified since HEAD** — LUM-0177 is filed, NOT fixed.
Re-measured from scratch, not taken from the ticket: **177 ticket files on disk, 24 whose H1
lacks `LUM-####`.** `:73` parses the id from the H1 only and `:139` drops any ticket with a null
id, so those 24 (`LUM-0001`…`LUM-0024`) are **never evaluated** while the script prints
"177 tickets checked". The "101 baselined / 0 new" result is real but **blind to the 24 oldest
tickets**, 22 of which claim a status the guard exists to challenge.

This is the exact failure class that produced LUM-0138 — marked "In Review, all criteria
checked", zero commits anywhere, and the owner then hit that bug in a real meeting.
**Do not quote the ticket gate as clean without this caveat until the fix lands.**

## 🔴 LUM-0179 IS LIVE, NOT HISTORICAL — an agent's Rust write restarts the owner's app

Confirmed empirically this session, on myself: the owner's `tauri dev` watcher (PID 62306) was
running, and my `rustfmt` on four files under `src-tauri/src/` triggered a rebuild that
relaunched his live desktop app (PID 64621) at **18:45:33**, against his real `~/.lumen`, with
no isolation variables. **A write that only changes mtime is enough.**

**No data was damaged** — `lumen.db` stayed byte-identical (mode `0600`, size `66985984`,
mtime `Jul 29 18:45:43`), `~/.lumen/tmp` stayed at 128 files, and `find ~/.lumen -newermt
'-10 minutes'` returned empty. Every agent this session was sent a mid-flight correction to
batch Rust edits, prefer `#[cfg(test)]`, and re-verify the baseline after. A session-length
tripwire on `~/.lumen` ran throughout.

**This is the fifth collision with the owner's live environment.** The durable fix is his, not
ours: the watcher must be stopped during agent rounds, or `src-tauri` excluded from it.

## Verified by direct inspection this session (not relayed — the relay has been wrong 4x)

- **LUM-0174 Pulse honesty is genuinely fixed and photographed.** I opened
  `w40/shots/04-collapsed-after-dismiss.png` myself: the collapsed strip after dismissal reads
  amber **`Captions off — Live captions need an active Lumen plan…`** where it previously
  claimed *"Listening… Captions appear after a few seconds of speech."* Tier: live-app
  observation. **Still uncommitted.**
- **`finish_reason` reaches the assistant guard on BOTH paths — the last hop is closed.**
  Parsed at `cloud/api_client.rs:580-588` from flat camelCase `finishReason` (deliberately not
  also accepting `finish_reason`), carried at `session_chat_ai.rs:175`, threaded at `:411` and
  `:493`, consumed by `guard_assistant_reply_with_stop` at `:432/:451/:522/:545/:1095`.
- **LUM-0157 and the derived kickoff retry budget ARE in HEAD**, not just on disk:
  `WORST_CASE_STOP_HOLD_MS` appears 4x in `HEAD:transcription/soniox.rs`, and
  `HEAD:ipc/transcription.rs:156-166` derives `KICKOFF_RETRY_BUDGET_MS` from it with a
  compile-time assert.
- **The four deleted components are correctly deleted.** `ActiveSpeakerIndicator` /
  `LiveActiveSpeaker` were verified dead code (`agent-findings` §12341): the pair's only
  consumers were each other and their own tests. Not a product regression, no owner work swept.

## Working-tree provenance — the owner's unrelated work is NOT at risk

The session-5/6 warning "the tree carries ~40 files of the owner's unrelated work" is
**historical**: that work was swept into the owner's own four commits on 2026-07-29 and is now
in HEAD. The current **77 uncommitted paths were checked one by one and every one traces to
this hardening arc.** The commit plan below therefore cannot sweep his work in — but it still
never broad-stages, because that is how his work got mixed in last time.

## 📋 ORDERED COMMIT PLAN (session 10) — NOTHING IS COMMITTED; this is the plan only

Principles, in force from prior rounds: **never broad-stage** (that is how the owner's unrelated
work got mixed into hardening commits last time); each commit independently revertible; risky
last; between every commit run `cargo fmt --check`, `cargo test --bin lumen`, `npx vitest run`,
`pnpm typecheck`, `node scripts/check-ticket-status.mjs` — reading the `test result:` / summary
LINE, never an exit code.

**Ticket statuses stay `In Progress` for the whole plan.** This branch is 24+ commits ahead of
`main` and nothing has merged, so LUM-0147's ancestor-of-`main` condition is unsatisfied for
every ticket in this arc. A landed commit on a side branch is not a merged commit. Update each
`**Landed:**` only when the branch merges.

### Group A — tooling and process. Safe, independent, land FIRST.

**A1. `fix(qa): the ticket-status guard must evaluate every ticket (lum-0177)`**
`scripts/check-ticket-status.mjs`, its test, `docs/project/ticket-status-baseline.json`.
First on purpose: it is the guard every later commit is measured against, and today it is blind
to `LUM-0001`…`LUM-0024`. **The baseline moves from 101 upward; that delta is newly-VISIBLE
pre-existing violations, not newly-introduced ones, and the commit message must say so.**

**A2. `feat(qa): ticket/issue parity guard (lum-0024 follow-up)`**
`scripts/check-ticket-issues.mjs`, `scripts/check-ticket-issues.test.mjs`,
`docs/project/ticket-issue-baseline.json`, `package.json`, `.github/workflows/pr.yml`,
`docs/project/templates/ticket-template.md`. Pure tooling, no runtime surface.

### Group B — formatting. Land BEFORE the functional commits that touch the same files.

The four rustfmt-normalised files (`assemblyai_gateway_recap.rs`, `ipc/transcription.rs`,
`live_transcript_buffer.rs`, `post_meeting.rs`) **also carry functional changes**, so the
formatting cannot be split into its own commit without splitting hunks. **Do not attempt to
isolate it** — let the whitespace ride with the functional commit that owns each file (C1, C2,
D1). Note it in those commit messages so a reviewer is not surprised by unrelated reflow.

### Group C — core feature commits, ranked by user-visible harm.

**C1. `fix(desktop): pulse tells the truth when captions are refused (lum-0174)`** — P0.
`src/windows/Pulse.tsx`, `src/windows/PulseTranscriptPanel.tsx`,
`src/components/PulseCaptureProgress.tsx` + test, `src/lib/captureProgress.ts` + test,
`src/hooks/useRecording.ts`, `src-tauri/src/ipc/transcription.rs`, `src/index.css`.
**Gate that proves it: the four `w40/shots/*.png` window-id screenshots** (live-app tier), plus
the vitest files. This is the strongest-evidenced fix in the round.
⚠ Couples with E1 on `index.css` and with the a11y work on `useRecording.ts` /
`captureProgress.ts` — land C1 first, rebase the others onto it.

**C2. `fix(desktop): recap evidence guards (lum-0171/0172/0173)`**
`src-tauri/src/assemblyai_gateway_recap.rs`, `src-tauri/src/ipc/recap_prompt.rs`,
`src-tauri/prompts/summarize/json_contract.md`, `src-tauri/src/ipc/pipeline.rs`.
Gate: `cargo test --bin lumen recap` (64 passed) + `assemblyai_gateway_recap` (32 passed).
**HOLD until W47's adversarial verdict lands** — unit-green is explicitly not the bar for the
one core feature that has never been measured on real meetings.

**C3. `fix(desktop): assistant truncation reaches the guard (lum-0156 follow-up)`**
`src-tauri/src/cloud/api_client.rs`. Small, self-contained, code-trace verified.

### Group D — reliability and isolation.

**D1. `fix(desktop): uplink evidence + ring drain (lum-0165)`**
`src-tauri/src/audio/buffer.rs`, `src-tauri/src/transcription/soniox.rs`,
`src-tauri/src/live_transcript_buffer.rs`.
**Do NOT describe this commit as closing the uplink root cause.** See the W43/W49 verdict below.

**D2. `fix(qa): cargo test must never resolve the real data root (lum-0162)`**
`src-tauri/src/runtime_paths.rs`. Verified this session: a debug test process redirects to a
per-process temp root and **fails closed**. Independently valuable — land it even if D1 slips.

**D3. `feat(desktop): real application menu (lum-0176)`**
`src-tauri/src/app_menu.rs` (new), `src-tauri/src/main.rs`, `src/hooks/useKeyboardShortcuts.ts`.
⚠ `main.rs` is also touched by D2 — serialise these two.

### Group E — presentation and accessibility. (Pending workstream reports; see below.)

**E1.** contrast/focus-ring token work — `src/themes.css`, `src/index.css`,
`src/themes.tokens.test.ts`, `apps/desktop/DESIGN.md`.
**E2.** live-capture `aria-live` — `src/components/LiveTranscriptAnnouncer.tsx`,
`src/lib/liveTranscriptAnnouncer.ts` + test, `src/hooks/useRecording.captionBlock.test.tsx`,
`src/components/LiveTranscript.tsx`.
**E3.** speaker presentation — `src/components/SpeakerVoiceTag.tsx`,
`src/components/SpeakerQuickPicker.tsx` + interaction test,
`src/components/TranscriptSentenceRow.voiceTag.test.tsx`, `src/pages/VoicesLibrary.tsx`,
`src-tauri/src/speaker_engine/*`, `src-tauri/src/ipc/settings.rs`,
`src-tauri/src/ipc/recording.rs`, `src-tauri/src/main.rs`, `src-tauri/src/post_meeting.rs`.

**E4. `chore(desktop): remove the dead active-speaker pair`**
Deletes `ActiveSpeakerIndicator.tsx`/`.test.tsx`, `LiveActiveSpeaker.tsx`/`.test.tsx`.
Verified dead (only consumers were each other and their own tests). Safe alone; one stale
comment reference in `PulseCaptureProgress.tsx:43` should be cleaned in the same commit.

### Group F — docs LAST, in one commit, so code diffs stay reviewable.
`docs/project/tickets/**`, `docs/project/status-board.md`, `docs/project/handoffs/**`,
`docs/project/PROCESS.md`.

### ⛔ WHAT MUST NOT LAND
- **No ticket may move to In Review or Done.** Nothing has merged to `main`.
- **Do not arm `Reclaim::Delete`.** `Reclaim::ReportOnly` stays the default; the 8.1 GB
  decrypt-cache deletion is owner-gated and irreversible.
- **Do not touch `SignInPage.tsx:34`** ("Never trained on your data") — frozen pending the
  owner's answer on Speechmatics ToS §10.3.
- **Do not edit `docs/legal/*.md`** to fix the two false transcript claims. The wording change
  is trivial; the decision that the product is allowed to make the claim is the owner's.
- **Do not commit anything under `x/`** and do not rewrite pushed history to remove it.
- **Never `git add -A` / `git commit -a`.** Stage explicit paths only.
