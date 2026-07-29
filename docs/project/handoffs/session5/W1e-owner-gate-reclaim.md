
## W1e / LUM-0148 — the destructive half of the sweep is now OWNER-GATED (ORCHESTRATOR)

The plaintext-audio workstream found and fixed a genuinely large exposure (7.9 GiB of
fully decrypted meeting copies at 0644 in `~/.lumen/tmp`, accruing on *successful* use)
and correctly flagged the reclaim as needing an owner decision. Acting on that flag.

**What shipped unchanged:** the securing half. Every plaintext copy is tightened to 0600,
always, no age gate, no policy. That is the actual privacy fix and it destroys nothing.

**What is now gated:** deletion. `sweep_decrypt_cache` takes a new `Reclaim` policy and
the shipped default is `Reclaim::ReportOnly` — it counts what *could* be freed, secures
it, and deletes nothing. `Reclaim::Delete` requires `LUMEN_RECLAIM_DECRYPT_CACHE=1`.

Rationale: the standing rule gates destructive and irreversible actions to the owner. The
first real run would have removed ~116 files / ~7.5 GiB of his disk on next launch, before
he had been told the feature existed. The deletion logic is careful — only copies >24 h old
whose source ciphertext still exists, and cache filenames carry fresh v4 UUIDs so nothing
can reference them — so this is not distrust of the implementation. It is that **the
privacy harm is fully closed by the 0600 half**, which makes the delete a pure
disk-reclaim convenience, and a 7.5 GiB irreversible convenience is the owner's call.

Startup now logs the number so the decision is informed:
```
[crypto] N decrypted cache copies (X MiB) are provably redundant and could be removed.
They are secured to 0600 and RETAINED — deleting is irreversible, so it is opt-in.
Set LUMEN_RECLAIM_DECRYPT_CACHE=1 to reclaim the space.
```

**Tests.** The existing sweep test now runs **both** policies against the same fixture
tree: `ReportOnly` must secure all four files to 0600, delete none, and still report
`reclaimable = 1 / 4096 bytes`; `Delete` must then reclaim exactly the provable duplicate.
Asserting only the delete path would have let a silent default flip go unnoticed.
`cargo test crypto::` → `test result: ok. 30 passed; 0 failed`.
Full desktop suite → `test result: ok. 900 passed; 0 failed; 13 ignored`.

**Follow-up (not done):** surface the reported number in Settings with a button, so the
owner does not need an env var. Env-gating was chosen because the read happens during
Tauri `setup`, before the settings store is up.

### Follow-on defect found while auditing the sweep: QA isolation did NOT isolate plaintext

`crypto::decrypt_to_temp_with_progress` computed its output root as
`dirs::home_dir().join(".lumen").join("tmp")` — hard-coded, bypassing
`runtime_paths::lumen_data_dir()` and therefore **ignoring `LUMEN_TEST_DATA_DIR`**.

Consequence: a QA replay running in a deliberately isolated root still wrote **fully
decrypted meeting audio into the owner's real `~/.lumen/tmp`**, and the startup sweep —
correctly pointed at the isolated root — could never see or secure it. *Isolation that
leaks the one thing it exists to contain is worse than no isolation, because it is
trusted.* Every QA session in this project has been running under that assumption.

Two more instances of the same hard-coded root, both fixed:
- `post_meeting.rs:320` — the "recording is unencrypted on disk, recovering from a temp
  copy" path. Also upgraded `create_dir_all` → `create_private_dir_all` so the directory
  is not world-listable.
- `playback_http.rs:280` — a **test** that wrote a real WAV into the owner's live
  `~/.lumen/tmp`. Pollution, and a bad pattern to model in the file that serves audio.

Deliberately NOT changed: `dev.key`, the voiceprint DEK (`voiceprint_key.rs:101`) and the
`models/` paths still resolve against the real home. Sharing the read-only model files is
correct; the key paths are a separate decision with its own trade-off (a QA run currently
uses the owner's real device key) and belongs with the consent workstream, not here.

**Measured:** the owner's `~/.lumen/tmp` gained **no** new files during this session
(`find -newermt '-8 hours'` → empty), so nothing this round added to the 7.9 GiB. His
`lumen.db` mtime is still `Jul 28 22:33:07` at 66,162,688 bytes, `dev.key` still 0600, and
both `.wav.enc` files are byte-for-byte untouched.

Full desktop suite after these changes: `test result: ok. 900 passed; 0 failed; 13 ignored`.
`cargo fmt --check` clean.
