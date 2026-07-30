# Speaker identification and live transcription labelled audit — 2026-07-25

**Tickets:** LUM-0090, LUM-0103, LUM-0119
**Status:** public-labelled regression evidence complete; final-SHA live vendor
matrix remains
**Scope:** live transport, local diarization/clustering, named voice matching,
and benchmark validity

## Executive result

The benchmark previously scored only turns found by segmentation, allowing
missed speakers to disappear from the denominator. The corrected harness
reports zero-collar, overlap-aware, time-weighted diarization error rate (DER)
with missed speech, false alarm, and confusion components.

The live transport review also established a vendor-independent liveness rule:
every uplink queue must be bounded, audio loss must be typed, and Stop must have
a cancellation deadline. Soniox implements the target behavior. Speechmatics
and ElevenLabs require equivalent hardening before all-vendor acceptance.

## Registered evidence

- AMI ES2004a Mix-Headset audio and manual annotations 1.6.2, fetched from
  authoritative AMI endpoints and SHA-256 verified by the harness.
- Twenty LibriSpeech `test-clean` excerpts with exact boundaries and per-file
  SHA-256 values in `fixtures/audio/librispeech/manifest.tsv`.
- Deterministic FFmpeg corruptions derived from those registered files.

No personal database, voice library, meeting recording, transcript, or
application identifier is used.

## Metric contract

```text
DER = (missed speaker time + false-alarm speaker time + confused speaker time)
      / total reference speaker time
```

The scorer applies an optimal global one-to-one mapping, no forgiveness collar,
and includes overlap. B3-F1 remains a clustering diagnostic and cannot replace
DER.

## Public-labelled baseline

| Fixture | Truth speakers | Hypothesis clusters | B3-F1 | DER |
| --- | ---: | ---: | ---: | ---: |
| AMI ES2004a 720–840 s | 4 | 6 at sweep best | 0.934 | 32.78% |
| LibriSpeech exact-boundary mixture | 20 | 20 at sweep best | 0.980 | 15.95% |

The current gates are:

- LibriSpeech: DER ≤ 20%, B3-F1 ≥ 0.93.
- AMI ES2004a 720–840 s: DER ≤ 38%, pipeline B3-F1 ≥ 0.90.

The AMI miss is dominated by segmentation miss on a natural, overlapping
headset mix. Its looser gate complements the exact-boundary LibriSpeech leg;
neither is substituted for the other.

The earlier VoxConverse result is withdrawn: its audio came from an unofficial
mirror whose lawful provenance was not established. A checksum proved byte
integrity, not source authorization.

## Deterministic adverse audio

The corruption matrix covers level reduction, hard clipping, narrowband
resampling, and seeded white noise. The exact transforms are temporary and
uncommitted; the registered clean source remains checksum-pinned. Noise and
room impulse responses from MUSAN and OpenSLR SLR28 are the next additions.

## Speaker identity safety

Named identity must abstain unless the candidate clears the authority,
runner-up-margin, negative-evidence, and observation-count gates. Public
impostors exercise false-accept behavior using synthetic enrolled profiles;
tests must never open a personal voice library. Wrong-name rate and unknown
rate are reported separately.

## Implemented safeguards

1. Managed direct grants validate the vendor host before use.
2. Soniox queue growth is bounded and typed as degradation.
3. The speaker harness authenticates cached and downloaded model/audio bytes.
4. Stop-time convergence applies late acoustic evidence conservatively.
5. Internal cluster identifiers do not become visible names or action owners.
6. The recap and Assistant paths consume transcript-reliability signals.

## Remaining all-vendor work

- Apply the unconditional queue bound and Stop deadline to Speechmatics and
  ElevenLabs.
- Add slow-socket and wedged-finalization tests for all three adapters.
- Run managed and BYOK desktop sessions for each implemented live vendor from
  the exact final commit.
- Exercise clean, noise, dropout, silence, reconnect, long-session, and
  stop-with-backlog cases.
- Capture only aggregate timing/error evidence under opaque run IDs.

## Reproduction

```bash
scripts/speaker-harness.sh
pnpm verify
```

Both legs are mandatory in `all` mode. Any unavailable download or checksum
mismatch fails the gate.
