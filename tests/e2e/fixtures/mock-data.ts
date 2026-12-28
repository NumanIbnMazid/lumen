/**
 * Realistic mock data that mirrors a real 45-minute product-demo call.
 * Used across the recording-journey and session-detail specs.
 */

export const MEETING_ID = 'e2e-test-meeting-001';
export const NOW_MS = Date.now();

// ── Meeting row ──────────────────────────────────────────────────────────────

export const MOCK_MEETING = {
  id: MEETING_ID,
  title: 'Q3 Product Demo — Engineering Review',
  status: 'done',
  createdAt: NOW_MS - 2700_000, // 45 min ago
  startedAt: NOW_MS - 2700_000,
  segmentCount: 8,
  speakerCount: 3,
  durationMs: 2700_000,
  endedAt: NOW_MS - 60_000,
  encryptedAudioPath: '/tmp/test-recording.aes',
  deviceLabel: 'MacBook Pro Microphone',
  platform: 'macos',
  transcriptionBackend: 'speechmatics',
  systemAudioActive: true,
};

// ── Speakers ──────────────────────────────────────────────────────────────────

export const MOCK_SPEAKERS = [
  {
    id: 'spk-001',
    meeting_id: MEETING_ID,
    label: 'L1',
    name: 'Alex Johnson',
    match_source: 'manual',
    created_at: NOW_MS - 2700_000 + 1,
  },
  {
    id: 'spk-002',
    meeting_id: MEETING_ID,
    label: 'L2',
    name: 'Sam Rivera',
    match_source: 'manual',
    created_at: NOW_MS - 2700_000 + 2,
  },
  {
    id: 'spk-003',
    meeting_id: MEETING_ID,
    label: 'L3',
    name: 'Jordan Lee',
    match_source: 'manual',
    created_at: NOW_MS - 2700_000 + 3,
  },
];

// ── Transcript segments (≈ 90 seconds of dialogue) ────────────────────────────

export const MOCK_TRANSCRIPT_SEGMENTS = [
  {
    id: 'seg-001',
    meetingId: MEETING_ID,
    speakerLabel: 'L1',
    text: "Good morning everyone. Let's get started with today's product demo. I'm excited to show you what we've been building.",
    startMs: 1_000,
    endMs: 7_200,
    isComplete: true,
    confidence: 0.97,
    isFinal: true,
  },
  {
    id: 'seg-002',
    meetingId: MEETING_ID,
    speakerLabel: 'L2',
    text: 'Thanks Alex. Before we dive in, could you confirm the recording is capturing system audio as well?',
    startMs: 8_000,
    endMs: 13_500,
    isComplete: true,
    confidence: 0.96,
    isFinal: true,
  },
  {
    id: 'seg-003',
    meetingId: MEETING_ID,
    speakerLabel: 'L1',
    text: 'Yes, system audio is active. You can see the dual-channel indicator in the sidebar. Now, let me walk through the new transcription pipeline.',
    startMs: 14_000,
    endMs: 22_000,
    isComplete: true,
    confidence: 0.98,
    isFinal: true,
  },
  {
    id: 'seg-004',
    meetingId: MEETING_ID,
    speakerLabel: 'L3',
    text: 'This is incredible. The real-time speaker diarization is working even with overlapping speech patterns. How did you handle the edge cases?',
    startMs: 23_000,
    endMs: 31_000,
    isComplete: true,
    confidence: 0.95,
    isFinal: true,
  },
  {
    id: 'seg-005',
    meetingId: MEETING_ID,
    speakerLabel: 'L1',
    text: 'Great question Jordan. We use a two-pass approach — the first pass identifies speaker boundaries, the second refines confidence scores using acoustic fingerprinting.',
    startMs: 32_000,
    endMs: 43_000,
    isComplete: true,
    confidence: 0.97,
    isFinal: true,
  },
  {
    id: 'seg-006',
    meetingId: MEETING_ID,
    speakerLabel: 'L2',
    text: 'The latency looks very low. Are we targeting under one second for the live preview?',
    startMs: 44_000,
    endMs: 50_000,
    isComplete: true,
    confidence: 0.96,
    isFinal: true,
  },
  {
    id: 'seg-007',
    meetingId: MEETING_ID,
    speakerLabel: 'L1',
    text: "Correct, we've hit about eight hundred milliseconds end-to-end on the happy path. There's an inherent buffering cost with Speechmatics but it's well within acceptable range.",
    startMs: 51_000,
    endMs: 62_000,
    isComplete: true,
    confidence: 0.98,
    isFinal: true,
  },
  {
    id: 'seg-008',
    meetingId: MEETING_ID,
    speakerLabel: 'L3',
    text: 'Can you show the cloud sync behaviour? I want to see how conflicts are resolved when two devices edit the same transcript.',
    startMs: 63_000,
    endMs: 72_000,
    isComplete: true,
    confidence: 0.94,
    isFinal: true,
  },
  // Partial (in-flight) segment — tests live partial rendering
  {
    id: 'seg-009-partial',
    meetingId: MEETING_ID,
    speakerLabel: 'L1',
    text: 'Sure, let me demonstrate',
    startMs: 73_000,
    endMs: 75_000,
    isComplete: false,
    confidence: 0.88,
    isFinal: false,
  },
];

// ── Summary ───────────────────────────────────────────────────────────────────

export const MOCK_SUMMARY = {
  id: 'sum-001',
  meetingId: MEETING_ID,
  template: 'meeting',
  provider: 'mock',
  outputLanguage: 'en',
  detailLevel: 'standard',
  createdAt: NOW_MS - 30_000,
  title: 'Q3 Product Demo — Engineering Review',
  sections: [
    {
      id: 'sec-001',
      summaryId: 'sum-001',
      position: 0,
      title: 'Overview',
      content:
        'The engineering team demonstrated the new real-time transcription pipeline featuring speaker diarization, sub-second latency, and cloud sync with conflict resolution. The demo covered both the technical architecture and UX for a 45-minute call.',
      anchorTimeS: 1,
      endTimeS: 30,
    },
    {
      id: 'sec-002',
      summaryId: 'sum-001',
      position: 1,
      title: 'Transcription & Speaker Diarization',
      content:
        'Alex explained the two-pass diarization approach: the first pass identifies speaker boundaries, the second refines confidence scores using acoustic fingerprinting. End-to-end latency measured at approximately 800ms. The system supports real-time partial segments with a final consolidation step.',
      anchorTimeS: 23,
      endTimeS: 65,
    },
    {
      id: 'sec-003',
      summaryId: 'sum-001',
      position: 2,
      title: 'Cloud Sync & Conflict Resolution',
      content:
        'Jordan requested a live demonstration of the Turso-based OCC conflict resolution mechanism. The workflow was shown for the case where two devices edit the same transcript offline and then sync — the UI surfaces a conflict banner with keep-local / keep-remote options.',
      anchorTimeS: 63,
      endTimeS: 90,
    },
  ],
  actionItems: [
    'Alex: Write design doc for two-pass diarization refinement algorithm',
    'Sam: Benchmark latency on Windows WebView2 for parity check',
    'Jordan: Test conflict resolution UX with the mobile team before release',
  ],
  keyTimestamps: [
    { label: 'Transcription pipeline walkthrough', timeS: 23 },
    { label: 'Cloud sync demo', timeS: 63 },
  ],
};

// ── Notes (Margins) ───────────────────────────────────────────────────────────

export const MOCK_NOTES = [
  {
    id: 'note-001',
    meetingId: MEETING_ID,
    timestampMs: 14_000,
    transcriptSegmentId: null,
    text: 'Check the dual-channel spec in the docs',
    createdAt: NOW_MS - 2_600_000,
    updatedAt: NOW_MS - 2_600_000,
  },
  {
    id: 'note-002',
    meetingId: MEETING_ID,
    timestampMs: 63_000,
    transcriptSegmentId: null,
    text: 'Follow up: Turso OCC behaviour under high-contention writes',
    createdAt: NOW_MS - 2_500_000,
    updatedAt: NOW_MS - 2_500_000,
  },
];

// ── Settings (full) ───────────────────────────────────────────────────────────

export const MOCK_SETTINGS = {
  // configRevision is required — save_settings returns it incremented; without it
  // normalizeSettingsInbound throws on the response.
  configRevision: 1,
  theme: 'midnight',
  locale: 'en',
  firstRunComplete: true,
  micDevice: null,
  transcriptionLanguage: 'auto',
  captureSystemAudio: true,
  summaryTemplate: 'meeting',
  summaryOutputLanguage: 'en',
  summaryDetailLevel: 'standard',
  summaryExtraInstructions: '',
  summaryAutoGenerate: false,
  speechmaticsApiKey: 'test-api-key-xxxx',
  speechmaticsRegion: 'eu1',
  liveCaptionMode: 'enhanced',
  liveTranscriptMode: 'accuracy',
  liveTranscriptMaxDelay: 0.7,
  liveTranscriptSkipToLiveEnabled: false,
  liveTranscriptUplinkMaxSeconds: 2,
  liveTranscriptSkipToLiveAfterSeconds: 1,
  liveTranscriptSkipToLiveKeepMs: 300,
  transcriptionBackend: 'speechmatics',
  assemblyAiApiKey: null,
  assemblyAiLlmGatewayModel: 'gpt-5-nano',
  assemblyAiLlmGatewayRegion: 'us',
  hfToken: null,
  speakerMatchThreshold: 0.82,
  recordingsDirectory: '',
  cloudSyncEnabled: false,
  cloudAccountProfile: null,
  summaryTemplateStoreVersion: null,
  summaryCustomTemplates: [
    {
      id: 'custom-001',
      name: 'Engineering Review',
      icon: 'document-text',
      createdBy: 'you',
      sessionContext: 'Technical engineering review with architecture decisions and action items',
      instructions: '',
      sections: [
        {
          id: 'cs-001',
          title: 'Architecture Decisions',
          details: 'Key technical decisions made',
          group: '',
        },
        { id: 'cs-002', title: 'Action Items', details: 'Follow-up tasks with owners', group: '' },
        {
          id: 'cs-003',
          title: 'Open Questions',
          details: 'Unresolved technical questions',
          group: '',
        },
      ],
      createdAt: NOW_MS - 86_400_000,
    },
  ],
};

// ── Voice library profiles ────────────────────────────────────────────────────

export const MOCK_VOICE_PROFILES = [
  {
    id: 'vp-001',
    name: 'Alex Johnson',
    sessionsAttended: 12,
    totalSegments: 340,
    totalSpeakingMs: 1_800_000,
    firstSeenAt: NOW_MS - 30 * 86_400_000,
    lastSeenAt: NOW_MS - 86_400_000,
  },
  {
    id: 'vp-002',
    name: 'Sam Rivera',
    sessionsAttended: 8,
    totalSegments: 210,
    totalSpeakingMs: 900_000,
    firstSeenAt: NOW_MS - 20 * 86_400_000,
    lastSeenAt: NOW_MS - 2 * 86_400_000,
  },
];

// ── Recent meetings list ──────────────────────────────────────────────────────

export const MOCK_SESSION_LIST = [
  MOCK_MEETING,
  {
    id: 'prev-meeting-001',
    title: 'Weekly Engineering Standup',
    status: 'done',
    segmentCount: 5,
    speakerCount: 2,
    createdAt: NOW_MS - 86_400_000,
    durationMs: 900_000,
    encryptedAudioPath: '/tmp/standup.aes',
    deviceLabel: 'MacBook Pro Microphone',
    platform: 'macos',
    transcriptionBackend: 'speechmatics',
    systemAudioActive: false,
  },
  {
    id: 'prev-meeting-002',
    title: 'Design Review — Session Detail UX',
    status: 'done',
    segmentCount: 5,
    speakerCount: 2,
    createdAt: NOW_MS - 2 * 86_400_000,
    durationMs: 3600_000,
    encryptedAudioPath: '/tmp/design.aes',
    deviceLabel: 'External USB Microphone',
    platform: 'macos',
    transcriptionBackend: 'speechmatics',
    systemAudioActive: true,
  },
];
