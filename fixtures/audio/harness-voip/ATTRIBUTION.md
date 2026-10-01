# Speaker harness VoIP meetings — attribution and provenance

The two FLAC files in this directory are the rendered "VoIP" meetings that the speaker harness's
row-anchored leg scores (`scripts/speaker-harness.sh rows`, shapes "conference 8k" and
"dominant 24k VoIP"). They are pinned because the harness used to render them at test time with
the machine's own ffmpeg and Opus encoder, and two encoder versions produce two different
recordings: hosted Linux and macOS scored different audio and gave different verdicts (LUM-0313).
With these files every platform scores the same audio.

- **Built from:** only the committed LibriSpeech excerpts in `../librispeech/` (readers 1089, 1188,
  121, 1221 and 1284), by `scripts/der-meeting-turn-benchmark.sh` with `PROFILE=conference`
  (8 kbit/s far end) and `PROFILE=dominant-conference` (24 kbit/s far end). The far-end readers are
  band-limited and round-tripped through the Opus codec, then summed with the near-end reader.
- **Rendered on:** GitHub-hosted `ubuntu-24.04` (ffmpeg 6.1, libopus 1.4), speaker-harness workflow
  run 36871929197, the CI platform the required checks run on. Stored here as lossless FLAC; the
  decoded 16 kHz mono PCM is byte-identical to that rendering (`manifest.tsv` records both
  checksums, and the harness refuses audio whose decoded checksum differs).
- **Source corpus:** LibriSpeech ASR corpus (`test-clean`), https://www.openslr.org/12 (OpenSLR
  SLR12), by Vassil Panayotov, Guoguo Chen, Daniel Povey and Sanjeev Khudanpur ("LibriSpeech: an
  ASR corpus based on public domain audio books," ICASSP 2015).
- **License:** Creative Commons Attribution 4.0 International (CC BY 4.0),
  https://creativecommons.org/licenses/by/4.0/. These derived recordings are redistributed under
  the same license.

To render them again (for example after changing a meeting's layout), run the Speaker harness
workflow by hand with "render_voip" ticked (it sets `HARNESS_RENDER_VOIP=1`), take its
`speaker-harness-audio` artifact, convert the two meetings with
`ffmpeg -i row-<shape>.wav -c:a flac -compression_level 12 <name>.flac`, and update
`manifest.tsv`.
