# Third-party notices and provenance

Lumen's application code is licensed under AGPL-3.0-only. Copyright (C) 2024 Numan Ibn Mazid. The complete license is in [LICENSE](LICENSE), obtained from the [GNU canonical text](https://www.gnu.org/licenses/agpl-3.0.txt). Dependencies and model artifacts retain their own licenses.

## Dependency inventory

JavaScript dependencies are pinned in `pnpm-lock.yaml`; native dependencies are pinned in `Cargo.lock`. Their upstream license files and notices remain authoritative. These lockfiles are an inventory, not a completed license compatibility assessment. Before distributing a binary, review the exact resolved dependency notices and include any required redistribution material.

## Models

The native speaker engine downloads checksum-pinned model artifacts. See `apps/desktop/src-tauri/src/speaker_engine/embedder.rs` and `segmentation.rs` for exact source URLs and hashes.

- [WeSpeaker](https://github.com/wenet-e2e/wespeaker) identifies its code as Apache-2.0. Preserve the notice and verify the terms for the exact converted ONNX weights, not only the source repository.
- [pyannote segmentation 3.0](https://huggingface.co/pyannote/segmentation-3.0) identifies its model as MIT. The exported ONNX artifact and its upstream distribution conditions must be reviewed separately before bundling.
- [Silero VAD](https://github.com/snakers4/silero-vad) is used by evaluation code; its upstream license is MIT. It is not evidence of production capture support.

Model weights are not covered by Lumen's application license merely because the app can download them. Do not remove model notices or imply ownership of upstream training data.

## Public audio fixtures

Keep the attribution and manifest files under `fixtures/audio/librispeech/` and `fixtures/audio/harness-voip/`. Those fixtures carry their own provenance and CC BY 4.0 attribution requirements. Private meeting audio must never be added to the repository.

## Hosted providers and installed assistants

Speech and AI services retain their own terms and billing. Users provide their own accounts. Installed assistant binaries are not redistributed by Lumen; users install and authenticate them through their vendors. Lumen does not grant a right to reuse another application's session credentials.
