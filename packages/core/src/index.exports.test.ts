import { describe, expect, it } from 'vitest';

import * as Core from './index.js';

/** Guards against accidental dropped or renamed public exports (breaks desktop imports). */
describe('@lumen/core public exports', () => {
  it('exports entity factories and predicates', () => {
    expect(Core.createMeeting).toBeTypeOf('function');
    expect(Core.createRecording).toBeTypeOf('function');
    expect(Core.createTranscriptSegment).toBeTypeOf('function');
    expect(Core.createSpeaker).toBeTypeOf('function');
    expect(Core.createSummary).toBeTypeOf('function');
    expect(Core.isMeetingStatus).toBeTypeOf('function');
    expect(Core.isRecordingStatus).toBeTypeOf('function');
    expect(Core.isSummaryTemplate).toBeTypeOf('function');
  });

  it('exports template and status constants', () => {
    expect(Core.MEETING_STATUSES.length).toBeGreaterThan(0);
    expect(Core.RECORDING_STATUSES.length).toBeGreaterThan(0);
    expect(Core.SUMMARY_TEMPLATES.length).toBeGreaterThan(0);
  });
});
