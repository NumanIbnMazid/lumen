# Speaker negative-learning QA protocol

**Owner ticket:** `LUM-0025`  
**Purpose:** Prove that a wrong voice-library match can be corrected and that the
correction wins in the next session.

## Preconditions

- Desktop app built from the branch under test.
- At least two voice profiles in the local library, for example `Alice` and `Bob`.
- A repeatable two-speaker audio source or live test pair where one speaker can
  intentionally be corrected from the wrong profile to the right profile.
- Optional cloud sync enabled only if you are also testing cross-device sync of
  the corrected `voice_profile_identifier` rows.

## Smoke steps

1. **Create or select profiles**
   - Ensure `Alice` and `Bob` exist in Voices Library.
   - Confirm at least one profile has enrolled Speechmatics identifiers from a
     prior session.

2. **Force or observe a wrong match**
   - Start a meeting where Speaker A is auto-recognised as the wrong library
     profile.
   - Evidence to capture: screenshot or log line showing the speaker row has
     `match_source = voice_library` and the wrong display name.

3. **Correct the attribution**
   - Use one of the manual correction paths:
     - rename the whole speaker;
     - merge/assign to a different voice profile;
     - per-line correction to an existing or new speaker.
   - Evidence to capture: the corrected speaker now displays the right person and
     the UI provenance shows a manual/confirmed state.

4. **Verify identifier re-pointing**
   - Re-open Voices Library or diagnostics and confirm the corrected profile owns
     the relevant identifier(s).
   - If inspecting SQLite, the row in `voice_profile_identifier` should now have
     `voice_profile_id = <correct profile>`, `deleted_at IS NULL`, and a fresh
     `updated_at`.

5. **Run a second-session check**
   - Start a new meeting with the same speaker.
   - Confirm the voice now auto-recognises as the corrected profile instead of the
     old wrong profile.

## Pass criteria

- The manual correction moves the relevant Speechmatics print from the wrong
  profile to the corrected profile.
- Repeating the same correction is idempotent: it does not duplicate identifiers
  or flip back to the wrong profile.
- A tombstoned identifier is revived when the corrected profile owns it again.
- A later auto-recognition attempt does not steal the print away from the manual
  correction target.
- UI provenance distinguishes auto-recognised speakers from manual/confirmed
  speakers.

## Automated checks that cover the core logic

```bash
cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml --bin lumen reassign
cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml --bin lumen speaker
pnpm --filter @lumen/desktop typecheck
```

## Evidence template

```markdown
- Date/environment:
- Build/commit:
- Profiles used:
- Wrong initial match:
- Correction path used:
- Identifier moved/revived evidence:
- Second-session result:
- Screenshots/logs:
- Verdict: Pass / Fail
```
