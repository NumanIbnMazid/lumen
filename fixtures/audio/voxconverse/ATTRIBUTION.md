# VoxConverse fixture — attribution

`cqfmj.rttm` is the reference diarization for VoxConverse test-set recording
`cqfmj`, taken verbatim from the official annotation repository
(https://github.com/joonson/voxconverse, CC BY 4.0):

- **Dataset:** VoxConverse — an audio-visual diarisation dataset,
  https://mm.kaist.ac.kr/datasets/voxconverse/
- **Citation:** J. S. Chung, J. Huh, A. Nagrani, T. Afouras, A. Zisserman,
  "Spot the conversation: speaker diarisation in the wild," Interspeech 2020.
- **License (annotations):** CC BY 4.0.

The AUDIO is deliberately **not** committed (its redistribution terms are not
ours to grant): `scripts/speaker-harness.sh` fetches `cqfmj.wav` at runtime
from the URL in `manifest.tsv` and verifies its SHA-256 before use.
