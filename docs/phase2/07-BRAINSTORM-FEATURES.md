# Brainstorm: innovative features unlocked by Deepgram + existing Lumen affordances

This is **ideas backlog**, prioritized later—anchors architecture extensibility.

---

## B1 — Topic heatmap timeline

Map `topics.segments` onto meeting duration axis; width ∝ confidence.

Sync with audio scrubber; uses existing seek plumbing.

---

## B2 — Sentiment curve + speaker overlay

When diarization available, color sentiment line by dominant speaker at segment.

---

## B3 — Intent-triggered bookmark chips

If intent recognition flags `request_refund` style patterns, auto-create **private margin notes** (extends Notes tab) with linked timestamp.

---

## B4 — Entity quick actions

Detected phone numbers / emails → contextual micro-actions (copy, start draft)**[OS permission gated]**.

---

## B5 — Multilingual degrade ladder

Adaptive UI stacking:

```
If summarize unsupported → propose Topics only → else plain transcript recap button (client heuristic summary)
```

---

## B6 — Search facets from topics

Autogenerate ephemeral tags appended to meetings list cards for skim scanning.

---

## B7 — “Truth snapshot” screenshot mode

Flatten summary + sentiment sparkline export to PNG/SVG branded share card (marketing friendly).

---

## B8 — Real-time QA assistant (experimental)

Streaming intent classification hints “commitment phrases” surfaced as toast for sales persona—needs careful false positive UX.

---

## B9 — Posthoc diff between streaming & prerecord

Show inline highlight if finalize pass alters words—builds trust (diff viewer micro panel).

---

## B10 — Plugin hook (future)

Expose normalized `MeetingIntelligenceBundle` via local plugin WebExtension API (long-term).

---

## Prioritization rubric (apply later)

| Axis | Weight |
| --- | --- |
| Engineering cost | 0.35 |
| User-visible delight | 0.30 |
| Coupling risk | 0.20 |
| Privacy impact | 0.15 |

Only B1–B5 considered near-term post-MVP.
