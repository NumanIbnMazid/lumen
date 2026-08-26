import { mkdirSync, mkdtempSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { describe, expect, it } from 'vitest';
import type { MeetingEvidenceManifest } from './meetingEvidenceCapture.testSupport.js';
import { loadFinalLabels } from './meetingEvidenceCapture.testSupport.js';

/**
 * `loadFinalLabels` reads the per-final vendor diarization-label sidecar
 * `write_final_labels_sidecar` (`live_vendor_session.rs`) writes beside a
 * capture generation's row/speaker-frame artifacts — one file per generation,
 * named from the same `generation_id` the already-verified manifest carries.
 *
 * Loading only: this file asserts nothing about what a label means. It does
 * assert the three-state contract that keeps "this capture predates the
 * sidecar" distinct from "the sidecar is here and cannot be trusted":
 * `absent` only for the file genuinely not existing (every capture generated
 * before this sidecar shipped), `malformed` with a reason for anything that
 * exists but is unusable, `present` otherwise.
 */

const GENERATION_ID = '0123456789abcdef0123456789abcdef';

function manifestWith(finals: number): Pick<MeetingEvidenceManifest, 'generation_id' | 'counts'> {
  return {
    generation_id: GENERATION_ID,
    counts: { events: 0, partials: 0, finals, frames: 0, late_attributions: 0 },
  };
}

function temporaryCaptureDirectory(): { root: string; captureDir: string } {
  const root = mkdtempSync(join(tmpdir(), 'lumen-final-labels-'));
  const captureDir = join(root, '.qa-fixtures', 'live-sequence');
  mkdirSync(captureDir, { recursive: true });
  return { root, captureDir };
}

const sidecarPath = (captureDir: string) =>
  resolve(captureDir, `soniox-meeting-${GENERATION_ID}-final-labels.json`);

describe('loadFinalLabels', () => {
  it('loads a generation-scoped sidecar when the capture wrote one', () => {
    const { root, captureDir } = temporaryCaptureDirectory();
    try {
      const labels = [
        { start_ms: 1_000, end_ms: 2_000, provider_token: 'p0001' },
        { start_ms: 2_100, end_ms: 3_000, provider_token: null },
      ];
      writeFileSync(sidecarPath(captureDir), JSON.stringify(labels));

      const result = loadFinalLabels(captureDir, 'soniox', manifestWith(labels.length));

      expect(result).toEqual({ status: 'present', labels });
    } finally {
      rmSync(root, { recursive: true, force: true });
    }
  });

  it('reports absent, not a load failure, for a capture generated before the sidecar existed', () => {
    const { root, captureDir } = temporaryCaptureDirectory();
    try {
      // No `soniox-meeting-<generation_id>-final-labels.json` written at all —
      // exactly what every capture generated before this sidecar shipped looks
      // like on disk.
      const result = loadFinalLabels(captureDir, 'soniox', manifestWith(0));

      expect(result).toEqual({ status: 'absent' });
    } finally {
      rmSync(root, { recursive: true, force: true });
    }
  });

  it('reports malformed, not a thrown error, for a sidecar that is not valid JSON', () => {
    const { root, captureDir } = temporaryCaptureDirectory();
    try {
      writeFileSync(sidecarPath(captureDir), '{ this is not json');

      const result = loadFinalLabels(captureDir, 'soniox', manifestWith(1));

      expect(result.status).toBe('malformed');
      expect((result as { reason: string }).reason).toContain('JSON');
    } finally {
      rmSync(root, { recursive: true, force: true });
    }
  });

  it('rejects a raw-vendor-label-shaped token instead of accepting it as an opaque one', () => {
    const { root, captureDir } = temporaryCaptureDirectory();
    try {
      // "S1" is the shape of a raw Speechmatics/Soniox diarization label, not
      // the writer's `p\d{4,8}` opaque token. Accepting it here would be the
      // regression this file's own doc comment warns about: a raw vendor
      // label reaching a fixture on disk.
      const labels = [{ start_ms: 1_000, end_ms: 2_000, provider_token: 'S1' }];
      writeFileSync(sidecarPath(captureDir), JSON.stringify(labels));

      const result = loadFinalLabels(captureDir, 'soniox', manifestWith(labels.length));

      expect(result).toEqual({ status: 'malformed', reason: 'sidecar entry shape is invalid' });
    } finally {
      rmSync(root, { recursive: true, force: true });
    }
  });

  it('refuses a symlinked sidecar rather than following it', () => {
    const { root, captureDir } = temporaryCaptureDirectory();
    try {
      const outsideTarget = resolve(root, 'outside-target.json');
      writeFileSync(
        outsideTarget,
        JSON.stringify([{ start_ms: 0, end_ms: 1, provider_token: null }])
      );
      symlinkSync(outsideTarget, sidecarPath(captureDir));

      const result = loadFinalLabels(captureDir, 'soniox', manifestWith(1));

      expect(result).toEqual({
        status: 'malformed',
        reason: 'sidecar file is unsafe or oversized',
      });
    } finally {
      rmSync(root, { recursive: true, force: true });
    }
  });
});
