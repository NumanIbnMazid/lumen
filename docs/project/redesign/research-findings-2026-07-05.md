# Lumen 2.0 research findings — 2026-07-05

Source dates checked: 2026-07-05. All vendor claims below are provider/marketing statements and must still be verified against Lumen's own benchmark fixtures before final selection (see `LUM-0032`).

## Speech vendors — Bengali + multilingual + streaming

| Vendor | Bengali STT | Real-time/streaming Bengali | Code-switching | Notes |
|---|---|---|---|---|
| Speechmatics | Yes (batch + real-time) | Yes (real-time Bengali advertised) | Yes (Enhanced/Standard multi-language + Melia multilingual, batch preview) | Current vendor. ~56+ languages, sub-1s finals advertised. Melia multilingual is batch-first in production preview. |
| AssemblyAI | Yes for async (Universal-2/Universal-3) | Bengali NOT in the low-latency multilingual streaming set (EN/ES/FR/DE/IT/PT only); Bengali streaming only via `whisper-rt` auto-detect | Universal-2 async code-switching; multilingual streaming limited | Current vendor. Streaming Bengali is weaker than async. Strong diarization improvements (2025). |
| Deepgram | Yes — Nova-3 added Bengali (`bn`) monolingual in Jan 2026, batch + streaming | Yes (Nova-3 streaming) | Nova-3 real-time code-switch set is 10 languages that do NOT include Bengali | Bengali is monolingual-only for code-switching today. $200 free credits for benchmarking. |
| Soniox | Yes — markets Bengali as a first-class language, multiple dialects | Yes — real-time, word-by-word | Yes — mid-sentence Bengali+English code-switch with no config | Claims to beat AWS/ElevenLabs/Speechmatics/Azure/Google/OpenAI/AssemblyAI on Bengali WER (unverified). Translation ~$0.18/hr. Speaker diarization supported. Strongest Bengali+code-switch candidate on paper. |
| ElevenLabs Scribe | Yes — Bengali in "High accuracy (>5% to <=10% WER)" tier | Batch-first (99 languages) | n/a strong claim | Good batch accuracy option; verify streaming/latency + diarization for live meetings. |
| Google / Azure / AWS | Bengali listed | Varies | Varies | Include as benchmark baselines; do not assume best for meetings. |

### Interim vendor direction (pre-benchmark)

- **Live low-latency Bengali + code-switching:** Soniox and Speechmatics are the leading candidates; Deepgram Nova-3 as strong third (monolingual Bengali).
- **Batch high-accuracy repair:** Speechmatics, ElevenLabs Scribe, AssemblyAI Universal-3.
- **Diarization:** benchmark Speechmatics vs AssemblyAI (2025 speaker-label gains) vs Soniox vs pyannote local.
- Do not switch production vendors until Lumen fixtures confirm WER/CER/DER and latency. This is `LUM-0032`.

## Payment gateway — global sales from Bangladesh

- **Paddle (recommended default):** Merchant of Record; calculates/collects/remits tax in 200+ countries; blocks sanctioned-country buyers automatically. Payouts anywhere except sanctioned countries via **wire transfer or Payoneer**, monthly schedule, min $100 threshold, possible $15 SWIFT fee for some countries. Pricing ~5% + $0.50. This fits a Bangladesh-based solo seller: payout via Payoneer/Wise details avoids needing a US bank.
- **Lemon Squeezy:** MoR, similar ~5% + $0.50 (+1.5% intl), payouts to bank/PayPal in supported countries. Now owned by Stripe; roadmap uncertainty.
- **Polar / Dodo Payments / Creem:** newer MoR options with transparent pricing; Polar reportedly approves some founders rejected elsewhere. Keep as fallback candidates only.
- **Stripe direct:** you become merchant of record and owe global tax handling; needs US entity/bank for non-US founders. Higher compliance burden; not recommended as primary for a solo BD seller. Stripe MoR beta exists (~+3.5%).

Decision: keep **Paddle** as default (matches existing brief 0025). Verify Paddle account onboarding/KYC from Bangladesh and Payoneer payout during `LUM-0039`. Keep Lemon Squeezy/Polar as documented fallbacks.

## Competitor synthesis — the real axes

The 2026 market splits on clear axes, not feature checklists:

1. **Bot vs bot-free capture.** Granola, Jamie, Meetily (and Fellow's governed mode) are bot-free/system-audio; Otter, Fireflies, Fathom, tl;dv, Read AI use a visible bot. Bot-free is the direction of travel and the trust wedge for sensitive/client calls.
2. **Personal notes vs team archive.** Granola = personal calm capture; Otter = searchable team archive + live captions; Fireflies = CRM + cross-meeting search + conversation intelligence; Fathom = most generous free tier + fast summaries; tl;dv = clips + sales.
3. **Post-meeting execution.** The emerging differentiator is action items that actually move (CRM/Notion/Jira/email drafting), not just a summary.
4. **Multilingual depth.** Explicitly weak across the category. Fireflies (60+ languages) is the broadest, but reviewers say none are built for deep multilingual coverage. Bengali-first is an open gap.

### Lumen positioning implications

- Lumen's defensible wedge = **bot-free capture + genuine Bengali/multilingual accuracy + speaker identity repair + cloud-synced memory + post-meeting execution**. This combination is not currently owned by any single competitor.
- Table stakes to match: Zoom/Meet/Teams support, post-meeting AI summary with action items, Slack/Notion sharing, speaker identification, search, generous/clear free-or-trial entry, calendar auto-join/auto-capture.
- Differentiators to build: Bengali+code-switch quality, Speaker Studio (reassign/merge/split/negative-learning/voice match), cross-meeting AI Q&A, and execution hooks (CRM/task/email drafts).
- Privacy is a feature: bot-free + clear retention + no-training-by-default posture (Soniox and Jamie both market this) should be explicit in Lumen.

## Follow-up actions

- `LUM-0032`: build fixtures and run Speechmatics/AssemblyAI/Deepgram/Soniox/ElevenLabs/Google/Azure on identical Bengali, code-switch, noisy, multi-speaker, long-meeting audio; measure WER/CER/DER + latency + cost.
- `LUM-0031`: convert the four axes into a product requirements matrix and create implementation tickets for accepted features.
- `LUM-0039`: verify Paddle onboarding/payout from Bangladesh; document Lemon Squeezy/Polar fallbacks.
- `LUM-0035`: map bot-free system-audio capture vs meeting-app APIs for Zoom/Meet/Teams and mute-state reflection limits.
