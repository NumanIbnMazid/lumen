
## W1f — small correction to a recorded number (ORCHESTRATOR)

Read from the owner's real `~/.lumen/config.json` (read-only):

- `maxSpeakers = 10`, **not 20**. The session-4 findings recorded
  "`voiceTagBudget = maxSpeakers = 20` against ~53 persisted speakers". The budget
  arithmetic is even tighter than recorded on the owner's actual machine. This does not
  change the conclusion (the tag budget was exhausted post-meeting either way) and
  LUM-0154 removed the post-meeting budget entirely, so it is moot for the fix — but the
  number should not be re-quoted as 20.
- `speakerMatchThreshold = 0.82`. **This is a different knob from the acoustic cosine
  floors** (0.45 two-observation / 0.60 single-observation / the 0.55 managed value W8
  swept). Do not conflate them: 0.82 gates matching a cluster to an *enrolled voiceprint*
  in the library; 0.45/0.60 gate whether two acoustic turns are the same anonymous voice.
  Several past notes have used "the threshold" without saying which.
- No `speakerMatchThreshold` override is present in `cloud_platform_cache.json`, so the
  owner is on the local default.
