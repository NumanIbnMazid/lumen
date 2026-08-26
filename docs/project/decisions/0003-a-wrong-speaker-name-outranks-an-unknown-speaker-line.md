# ADR 0003 — A wrong speaker name outranks an unknown-speaker line

**Status:** Accepted
**Date:** 2026-07-29
**Deciders:** Product owner and engineering
**Related:** LUM-0103, LUM-0154, LUM-0161

## Context

Short, overlapping, clipped, or low-confidence turns do not always contain
enough acoustic evidence for a durable identity. Guessing a name makes a silent
error that propagates into recaps, action ownership, search, and future speaker
learning. Showing “Unknown speaker” is visible and correctable.

Public-labelled AMI and LibriSpeech fixtures demonstrate that
short turns have materially weaker evidence than longer turns. Private runtime
data is not part of this decision record.

## Decision

- Prefer explicit abstention over a name that has not cleared the evidence gate.
- Never assign by adjacency alone across a possible speaker boundary.
- A short gap may inherit a speaker only when both close neighbours agree and
  the span is below the documented repair limit.
- User correction may teach a positive match; correcting a wrong match must
  also record negative evidence.
- Internal cluster identifiers never appear as user-visible identities.

## UX consequence

Compact provisional rows should remain readable and offer a direct correction
path. The product should explain uncertainty without presenting internal model
details.

## Verification

Use registered public-labelled and fully synthetic fixtures covering overlap,
brief acknowledgements, handoffs, noise, missing evidence, positive learning,
and negative correction. Track wrong-name rate separately from unknown rate;
optimizing the latter must never worsen the former.
