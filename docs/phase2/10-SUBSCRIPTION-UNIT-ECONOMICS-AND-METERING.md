# Subscription economics, Deepgram pricing, margins & metering (planning doc)

This document connects **future Lumen subscriptions** with **Deepgram’s variable COGS**. It is not legal or tax advice; numbers are illustrative and must be refreshed from vendor pricing periodically.

---

## 0. Disclaimer & how to maintain this doc

| Item | Guidance |
| --- | --- |
| Vendor pricing | Deepgram publishes list rates at [deepgram.com/pricing](https://deepgram.com/pricing). Rebates (Growth), negotiated enterprise deals, FX, taxes, and promotional rates will differ. |
| Token intelligence | Audio Intelligence rows on that page quote **summarization in $/1k tokens**; other intelligence lines may share or diverge — confirm in-console before locking retail prices. |
| This file | Update the **Pricing snapshot date** whenever you rebaseline COGS assumptions. |

**Pricing snapshot referenced below:** synthesized from Deepgram “Pay As You Go” column as captured during planning ([Deepgram Pricing](https://deepgram.com/pricing)).

---

## 0.1 Architecture linkage (implementation must stay modular)

Retail prices, vendor $/minute rates, and **Deepgram auto-load** settings are **operational / finance** concerns. The **application** implements:

| Concern | Where |
| --- | --- |
| **SKU → quotas & allowed technical profiles** | Remote config + `plan_snapshot` cache — **`05-DATA-MODEL.md` §7** |
| **Gating before vendor I/O** | **`EntitlementPort` + `BillingOrchestration`** — **`04-ARCHITECTURE.md` §2, §4, §5** |
| **Immutable usage facts** | **`usage_event`** + **`UsageLedgerPort`** |
| **No USD in authorization path** | Config carries **profile ids** and **integer quotas** only; finance maps profiles to COGS using this doc |

 Any change to subscription packaging should update **config schema + docs**, not scatter new conditionals through adapters.

### 0.2 Cloud enforcement & usage truth

For the **cloud-authoritative** architecture (**`11-CLOUD-DATABASE-SYNC-AUTH-SUBSCRIPTION.md`**):

- **Entitlements** ultimately come from **Postgres + `/me/entitlements`**, not embedded in the desktop bundle.
- **Metering** aggregates from **`usage_event` in Postgres** fed by **`/usage/ingest`** (client queue is a transport, not the financial SoT).
- Stripe webhooks update **SKU** server-side; tier changes propagate to clients on next pull or realtime.

This keeps **pricing math in `§2–§8`** aligned with **enforceable** quotas and supportable dispute resolution (server has the append-only ledger).

---

## 1. Research summary — how subscription SaaS usually packages API-cost-heavy features

Common patterns (industry practice; see e.g. Stripe materials on usage-based pricing):

| Pattern | When it works | Risk |
| --- | --- | --- |
| **Flat subscription + included usage** | Predictable buyer; simple marketing | Power users can consume all margin |
| **Flat + soft cap + overage** | Balances predictability with fairness | Need clear UX for “overage” |
| **Credits / buckets** (hours, “meeting minutes”) | Maps well to STT | Users must understand reset rules |
| **Pure metered** | Maximizes fairness | Hard to sell; bill shock |
| **Hybrid (base fee + metered)** | Often best for AI wrappers | More billing engineering |

**Key insight:** API wrapper COGS are **Pareto-shaped** — a small fraction of accounts can dominate usage. Price and caps using a **high-percentile** user, not the average.

---

## 2. Deepgram list pricing relevant to Lumen (planning snapshot)

Always verify on the live pricing page. The table below reflects the public “Pay As You Go” orientation for **Speech-to-Text** and add-ons (two columns on site are **Streaming** and **Pre-Recorded** per-minute rates where both exist).

### 2.1 Speech-to-Text (core transcription)

| Model | Streaming (illustrative) | Pre-recorded (illustrative) |
| --- | --- | --- |
| Nova-3 Monolingual | **$0.0048 / min** | **$0.0077 / min** |
| Nova-3 Multilingual | **$0.0058 / min** | **$0.0092 / min** |
| Flux English | $0.0065 / min | $0.0077 / min |
| Flux Multilingual | $0.0078 / min | (see site) |

**Growth plan** shows ~10–20% lower $/min for many rows (prepaid annual credits, **$4k+/year** commitment on site).

### 2.2 STT add-ons (per minute, in addition to base STT)

| Add-on | Pay As You Go | Notes |
| --- | --- | --- |
| Speaker diarization | **$0.0020 / min** | Meeting app likely wants this on |
| Smart formatting | Included | Readability |
| Redaction | $0.0020 / min | Optional privacy SKU |
| Keyterm prompting | $0.0013 / min | Optional domain boost |

### 2.3 Audio Intelligence (token-based on public page)

Quoted on site for **Summarization** as:

- **Input:** ~**$0.0003 / 1k tokens**
- **Output:** ~**$0.0006 / 1k tokens**

The same section lists Topic / Sentiment / Intent — treat their **effective** marginal cost as **additional token-priced inference** unless you confirm a bundled rate separately in contract or console.

### 2.4 Operational limits that affect UX & architecture

Public plan table includes:

- REST concurrency (Speech-to-Text)
- Websocket concurrency (higher tiers on Growth)
- Audio Intelligence concurrency (REST)

**Implication:** your app must enforce **per-tenant concurrency** below vendor limits even if a subscriber pays you for unlimited UI.

### 2.5 Multichannel & silence (FAQ referenced on pricing page)

- **Multichannel audio can multiply charges** by channel — if Lumen uploads stereo/multi-track, reconcile whether Deepgram bills per combined minute vs per channel (confirm in Deepgram FAQ / metering).
- Public FAQ claims **bill on seconds** rather than naive rounding assumptions — still treat usage telemetry as **authoritative** from response metadata.

---

## 3. Deriving Lumen’s internal “COGS model”

Define internal cost components for one meeting:

\\[
\\text{COGS}\\_{\\text{STT}} \\approx (t\\_{\\text{stream}} \\cdot r\\_{\\text{stream}}) + (t\\_{\\text{file}} \\cdot r\\_{\\text{file}}) + \\text{add-ons}
\\]

Where:

- \\(t_{\\cdot}\\) = **billable minutes** (streaming connection time ≠ speaking time unless vendor says otherwise — confirm for streaming sockets).
- \\(r_{\\cdot}\\) = blended $/minute by model modality.
- **Add-ons**: diarization, redaction, keyterm … each multiplies additive $/minute when enabled.

**Intelligence:**

\\[
\\text{COGS}\\_{\\text{intel}} \\approx \\frac{\\text{in\\_tokens}}{1000}\\cdot p\\_{in} + \\frac{\\text{out\\_tokens}}{1000}\\cdot p\\_{out}
\\]

Add small constant for failed/retry duplicates (network).

### 3.1 Worked example A — heavy feature meeting (conservative PAYG)

**Assumptions (explicit):**

| Parameter | Value | Why |
| --- | --- | --- |
| Live streaming duration | **60 min** socket | Busy user |
| Model | Nova-3 Monolingual stream | Faster/cheaper tier |
| STT streaming rate | $0.0048/min | List PAYG streaming column |
| Diarization | On | Meeting UX |
| Diarization add-on | $0.0020/min | List PAYG |
| Post-record extra pass | **0 min** example | Omit for simplicity |

**Total STT + diarization / minute:**  
$0.0048 + $0.0020 = **$0.0068/min**

**60 minutes:**  
60 × $0.0068 = **$0.408** Deepgram list COGS for that hour (before intelligence).

**Intelligence sketch:** suppose combined intelligence uses **30k input tokens** and **8k output tokens** (fabricated round numbers for planning math):

COGS_intel ≈ 30 × $0.0003 + 8 × $0.0006 = $0.009 + $0.0048 = **$0.0138**

**Total variable COGS (example A):** about **$0.42 per 60 streamed minutes** (+ tiny intelligence in this fabricated token assumption).

Real meetings with **multiple intelligence features**, **retry**, longer transcripts, **pre-record uplift**, multilingual model, Growth discounts, enterprise custom pricing → **rebias this model**.

### 3.2 Worked example B — multilingual uplift

Nova-3 **Multilingual** streaming list **$0.0058/min** + diarization $0.0020 → **$0.0078/min**.

60 minutes → **$0.468** before intelligence.

---

## 4. Designing Lumen retail plans (illustrative — not a price commitment)

You asked for ideas without locking final prices. Use this **method**:

1. Pick a **target gross margin after payment processing** \\(g\\) on included usage bundle (many AI-enabled apps land **55–75%** on good caps; thinner if you mis-estimate tails).
2. Estimate **median** and **P95** monthly audio hours per tier from beta telemetry.
3. Add **hard entitlements**: included hours, concurrency, intelligence toggles.

### 4.1 Illustrative SKU ladder (hypothetical)

| Plan | Monthly price (illustrative) | Included “live transcription hours” | Intelligence | Intended user |
| --- | ---: | ---: | --- | --- |
| Starter | **$12** | 8 h | Summary only | light solo |
| Pro | **$29** | 25 h | Summary + Topics + Sentiment | consultants |
| Team | **$79** seat | 80 h pooled | All supported | managers |

These numbers are placeholders to **stress-test** COGS algebra.

### 4.2 Example margin check — “Pro” user who fully uses quota

Assume user consumes **exactly** 25 hours on Nova-3 mono streaming + diarization, PAYG snapshot:

Included minutes = 25 × 60 = **1500 minutes**  
Effective $/minute = **$0.0068**  

Variable COGS (STT+dia only) ≈ 1500 × $0.0068 = **$10.20**

Add **intelligence** (very rough): suppose **$0.40** across the month (placeholder):

Total variable COGS ≈ **$10.60**

Revenue = **$29.00**  
Stripe-like fees (illustrative 2.9% + $0.30) ≈ $1.14  
Net of processing ≈ **$27.86**

**Gross margin after variable COGS + Stripe (illustrative):**  
(27.86 − 10.60) / 27.86 ≈ **62%**

If the same user were **multilingual** (higher $/min) or added **redaction + keyterm**, COGS rises quickly — your retail plan must either **disable add-ons** or **price them as upsells**.

### 4.3 Power user who hits 3× intended usage (stress)

User on “Pro” runs **75 h** in a month (3× the 25 h bundle).

Extra 50 h → 3000 extra minutes × $0.0068 = **$20.40** extra COGS.

Without overage charges, you **lose money vs $29** if they only pay $29 and you don’t throttle.

**Control strategies:**

| Control | Description |
| --- | --- |
| **Hard stop** | Block recording/transcription when wallet exhausted |
| **Overage price** | e.g. $0.45 per extra “transcription hour” (markup on ~$0.408/hr example A) |
| **Soft throttle** | Downgrade model / disable diarization when near cap |
| **Fair use / abuse** | ToS + manual review for obvious automation |

---

## 5. “Auto buy” confusion — how vendor billing vs your subscription actually relate

### 5.1 What does *not* happen automatically

When a customer buys **Lumen Pro**, **Deepgram does not automatically** create or fund a matching subscription for that end user. Deepgram bills **your developer account**.

### 5.2 What you actually operate

Think in **three ledgers**:

| Ledger | Owner | Moves when |
| --- | --- | --- |
| **A — Customer subscription (Lumen)** | You (Stripe, Paddle, App Store…) | Monthly charge / trial |
| **B — Vendor usage (Deepgram)** | You (Deepgram account) | API calls streamed / prerecord consumed |
| **C — Internal “usage entitlement” per Lumen tenant** | Your backend | Derived from Plan A minus consumption |

Economics survive only if **A + planned overages** reliably fund **B** plus your margin.

### 5.3 Deepgram-side “auto-load” (credits)

Deepgram docs describe **Pay-as-you-go credits** & **Auto-Load functionality** ([pricing page FAQ anchor](https://deepgram.com/pricing) — section on managing PAYG credits).

**Typical pattern:**

| Mechanism | Who it protects | Relation to subscriber |
| --- | --- | --- |
| Deepgram Auto-Load | Your company’s uptime (avoid service halt at 3am) | **Indirect** |
| Stripe subscription | Your revenue | **Direct customer relationship** |
| Lumen metering service | Margin + fairness | Maps customer → entitlement |

Operational recommendation:

1. Turn on **vendor auto-load** with **conservative thresholds** tied to weekly burn.
2. Enforce **Lumen-side metering** independent of vendor — never rely on “we’ll notice when broke.”

### 5.4 Growth / enterprise prepay

If you commit to **Deepgram Growth** ($4k+ / year credits on site), that is a **your-company** cash flow decision. Recoup it through **annual Lumen plans** or higher ARPU segments.

---

## 6. Usage control architecture (product + engineering)

### 6.1 Principles

1. **Measure first** — every streaming session emits **second-accurate** usage events to your server (even if app is local-first, you need an online **entitlement + metering** path for subscriptions).
2. **Decide source of truth** — vendor dashboard reconciles monthly; your events reconcile daily.
3. **Fail closed** — ambiguous entitlement → block cloud STT (offer download/export instead).

### 6.2 Event model (sketch)

| Event | Fields (example) | Purpose |
| --- | --- | --- |
| `stt.stream.open` | tenant, meeting_id, model, features_bitset | Concurrency |
| `stt.stream.tick` | billable_audio_seconds | streaming cost |
| `stt.prerecord.complete` | bytes, duration_s, model | batch |
| `intel.job.complete` | feature, in_tokens, out_tokens | COGS layer |

### 6.3 Enforcement points

| Location | Role |
| --- | --- |
| **Server** | Authoritative: can this tenant start a session? |
| **Desktop client** | UX + pre-check; can be tampered — don’t trust alone |
| **Rust host** | Already central for capture; should call **signed short-lived session token** from your server before opening vendor socket when using **Lumen-managed** keys |

### 6.4 BYOK (bring your own Deepgram key) — optional enterprise mode

Some customers want to pay Deepgram directly.

| Mode | Pros | Cons |
| --- | --- | --- |
| Lumen-managed key | simplest UX | you carry COGS |
| BYOK | COGS offload | harder support + compliance splits |

Architect ports so either mode maps to **same transcription port** (`04-ARCHITECTURE.md`).

---

## 7. Financial controls & governance

| Control | Recommendation |
| --- | --- |
| Daily Deepgram usage vs Stripe MRR spreadsheet | CFO sanity |
| Per-tenant anomaly detection | Burst usage, bot patterns |
| Model routing | Prefer cheaper preset by default (`Nova-3 Monolingual` vs multilingual) |
| Feature flags tied to SKU | Topics/Sentiment only on higher tier if tokens add up |

---

## 8. Appendix — quick COGS cheatsheet formulas

Let:

- \\(H\\) = included hours/month in retail plan  
- \\(P\\) = monthly price  
- \\(c\\) = blended $ per **audio minute** (STT + additive $/min features)  
- \\(f\\) = payment fee rate on \\(P\\) (plus fixed per invoice if needed)

**Break-even usage hours on variable COGS only (upper bound naive):**

\\[
 H\\_{\\text{breakeven}} \\approx \\frac{P \\cdot (1-f)}{60 \\cdot c}
\\]

Illustrative: \\(P=29\\), \\(f=0\\) (ignore fee), \\(c=0.0068\\):

\\[
H_{be} \\approx \\frac{29}{0.408} \\approx \\textbf{71.1 hours/month}
\\]

Interpretation — at PAYG-ish $0.0068/min, **\$29/month** “all-in unlimited” blows up unless vendor discounts or averages are radically better — hence **included hours + overages** matter.

(Add intelligence + payment fees → lower breakeven hours.)

---

## 9. Action checklist before public pricing

| # | Task |
| --- | --- |
| 1 | Export a month of realistic internal beta usage distributions (P50, P95, P99 hours). |
| 2 | Re-read live Deepgram pricing; rebuild `c` with your **actual** model + add-on mix. |
| 3 | Choose hybrid model: base + included hours + overage. |
| 4 | Implement metering + hard caps before marketing “unlimited.” |
| 5 | Legal: update privacy policy for cloud STT + retention. |

---

## 10. References (non-exhaustive)

- [Deepgram Pricing](https://deepgram.com/pricing) — list rates, Growth plan, concurrency table, credits FAQ.
- [Stripe — usage-based pricing strategy](https://stripe.com/resources/more/usage-based-pricing-strategy-for-saas) — packaging patterns.
- Internal: `docs/phase2/08-RISKS-AND-EDGE-CASES.md` — operational risks complement this economics view.
