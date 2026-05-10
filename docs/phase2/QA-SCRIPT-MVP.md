# QA script — Deepgram Phase 2 MVP (manual)

Check each box during first release candidate pass.

---

## Preconditions

- [ ] Clean install OR reset settings profile
- [ ] Valid Deepgram API key present
- [ ] macOS microphone + screen recording permissions granted (if applicable build)

---

## Settings

- [ ] Key save survives app restart (no plaintext in `~/Library/...` plist dump spot-check)
- [ ] Toggle each intelligence flag → persisted after relaunch
- [ ] Attempt invalid key → actionable error surfaced

---

## Recording

- [ ] Start streaming → transcript appears continuously for 120s synthetic speech playback
- [ ] Pause/resume → no duplicated sentence blocks visually
- [ ] Toggle airplane mid-session → expected degrade policy triggers
- [ ] Stop → session row appears ≤ 10s nominal on dev hardware

---

## Post-processing

- [ ] Intelligence panels populate when prerecord succeeds
- [ ] Non-English sample (if tested) disables English-only summarization visibly
- [ ] Click topic segment → transcript scroll aligns within tolerance

---

## Regression / safety

- [ ] Logs contain no bare API keys
- [ ] Very short audio (<30s sparse speech) behaves per EC-01 path
