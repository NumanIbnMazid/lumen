# LibriSpeech excerpt fixtures — attribution

The 20 WAV files in this directory are short derived excerpts (8 s each,
resampled to 16 kHz mono PCM16) of recordings from the **LibriSpeech ASR
corpus**, `test-clean` subset — one excerpt per reader, used as
exactly-labelled single-speaker material for Lumen's speaker-diarization
regression harness (LUM-0119). Each file is named after its LibriSpeech
reader ID; `manifest.tsv` records the exact source chapter file, cut window,
and SHA-256 of the derived WAV.

- **Source corpus:** LibriSpeech ASR corpus (`test-clean`),
  https://www.openslr.org/12 (OpenSLR SLR12)
- **Authors:** Vassil Panayotov, Guoguo Chen, Daniel Povey, Sanjeev Khudanpur
- **Citation:** V. Panayotov, G. Chen, D. Povey, S. Khudanpur,
  "LibriSpeech: an ASR corpus based on public domain audio books," ICASSP 2015.
- **License:** Creative Commons Attribution 4.0 International (CC BY 4.0),
  https://creativecommons.org/licenses/by/4.0/
- **Changes made:** each excerpt is cut to an 8-second window from the start
  of one chapter recording and transcoded to 16 kHz mono PCM16 WAV. No other
  processing. The underlying audio is read from LibriVox public-domain
  audiobook recordings.

These derived excerpts are redistributed under the same CC BY 4.0 license as
the source corpus.
