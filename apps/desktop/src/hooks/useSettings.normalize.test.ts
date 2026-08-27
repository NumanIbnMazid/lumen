import { describe, expect, it } from 'vitest';
import { normalizeSettingsInbound } from './useSettings.js';
import type { Settings } from './useSettings.js';

function baseSettings(overrides: Partial<Settings> = {}): Settings {
  return {
    configRevision: 1,
    hfToken: null,
    summaryTemplate: 'meeting',
    summaryCustomTemplates: [],
    summaryTemplateStoreVersion: 2,
    summaryOutputLanguage: 'en',
    summaryDetailLevel: 'standard',
    summaryExtraInstructions: '',
    transcriptionLanguage: 'auto',
    firstRunComplete: true,
    transcriptionBackend: 'speechmatics',
    assemblyAiApiKey: null,
    assemblyAiLlmGatewayModel: 'gpt-5-nano',
    assemblyAiLlmGatewayRegion: 'us',
    speechmaticsApiKey: 'k',
    speechmaticsRegion: 'eu1',
    liveTranscriptionBackend: 'speechmatics',
    sonioxApiKey: null,
    elevenlabsApiKey: null,
    liveCaptionMode: 'enhanced',
    batchTranscriptionMode: 'enhanced',
    postMeetingBatchEnabled: false,
    liveTranscriptMaxDelay: 0.7,
    liveTranscriptMode: 'accuracy',
    liveTranscriptSkipToLiveEnabled: false,
    liveTranscriptUplinkMaxSeconds: 2,
    liveTranscriptSkipToLiveAfterSeconds: 1,
    liveTranscriptSkipToLiveKeepMs: 300,
    micDevice: null,
    captureSystemAudio: false,
    meetingMutePrivacyEnabled: true,
    theme: 'system',
    glassLevel: 'standard',
    panelTransparency: 50,
    accent: 'iris',
    speakerMatchThreshold: 0.82,
    maxSpeakers: 10,
    recordingsDirectory: '',
    cloudAccountProfile: {
      displayName: '',
      dateOfBirth: '',
      profession: '',
      organization: '',
      jobTitle: '',
      avatarFileName: null,
    },
    chatModel: 'gemini-2.5-flash-lite',
    ...overrides,
  };
}

describe('normalizeSettingsInbound', () => {
  it('forces transcriptionBackend to speechmatics', () => {
    const n = normalizeSettingsInbound(
      baseSettings({ transcriptionBackend: 'assemblyai' as Settings['transcriptionBackend'] })
    );
    expect(n.transcriptionBackend).toBe('speechmatics');
  });

  it('defaults empty gateway model', () => {
    const n = normalizeSettingsInbound(baseSettings({ assemblyAiLlmGatewayModel: '  ' }));
    expect(n.assemblyAiLlmGatewayModel).toBe('gpt-5-nano');
  });

  it('keeps soniox/elevenlabs as the live backend but defaults unknown values to speechmatics', () => {
    expect(
      normalizeSettingsInbound(baseSettings({ liveTranscriptionBackend: 'soniox' }))
        .liveTranscriptionBackend
    ).toBe('soniox');
    expect(
      normalizeSettingsInbound(baseSettings({ liveTranscriptionBackend: 'elevenlabs' }))
        .liveTranscriptionBackend
    ).toBe('elevenlabs');
    expect(
      normalizeSettingsInbound(
        baseSettings({
          liveTranscriptionBackend: 'deepgram' as Settings['liveTranscriptionBackend'],
        })
      ).liveTranscriptionBackend
    ).toBe('speechmatics');
  });

  it('normalizes gateway region to us or eu', () => {
    expect(
      normalizeSettingsInbound(baseSettings({ assemblyAiLlmGatewayRegion: 'EU' }))
        .assemblyAiLlmGatewayRegion
    ).toBe('eu');
    expect(
      normalizeSettingsInbound(baseSettings({ assemblyAiLlmGatewayRegion: 'xx' }))
        .assemblyAiLlmGatewayRegion
    ).toBe('us');
  });

  it('leaves the mic unmuted for a config that never chose', () => {
    // A recording that silently starts muted reads as one that is not working,
    // and the speech lost before somebody notices cannot be recovered. Muting
    // is one click away at any time; the audio is not.
    const { meetingMutePrivacyEnabled: _legacyField, ...legacy } = baseSettings();
    const n = normalizeSettingsInbound(legacy as Settings);
    expect(n.meetingMutePrivacyEnabled).toBe(false);
  });

  it('keeps a choice the config already carries', () => {
    expect(
      normalizeSettingsInbound(baseSettings({ meetingMutePrivacyEnabled: true }))
        .meetingMutePrivacyEnabled
    ).toBe(true);
  });

  it('filters sys- templates and dedupes ids', () => {
    const n = normalizeSettingsInbound(
      baseSettings({
        summaryCustomTemplates: [
          {
            id: 'sys-hidden',
            name: 'x',
            icon: 'document-text',
            createdBy: 'you',
            sessionContext: '',
            sections: [],
            instructions: '',
          },
          {
            id: 'a',
            name: 'A',
            icon: 'document-text',
            createdBy: 'you',
            sessionContext: '',
            sections: [],
            instructions: '',
          },
          {
            id: 'a',
            name: 'Dup',
            icon: 'document-text',
            createdBy: 'you',
            sessionContext: '',
            sections: [],
            instructions: '',
          },
        ],
      })
    );
    expect(n.summaryCustomTemplates.map((t) => t.id)).toEqual(['a']);
  });

  it('clamps speaker threshold from string', () => {
    const n = normalizeSettingsInbound(
      baseSettings({ speakerMatchThreshold: '0.99' as unknown as number })
    );
    expect(n.speakerMatchThreshold).toBe(0.95);
  });

  it('clamps and rounds maxSpeakers', () => {
    expect(normalizeSettingsInbound(baseSettings({ maxSpeakers: 50 })).maxSpeakers).toBe(20);
    expect(normalizeSettingsInbound(baseSettings({ maxSpeakers: 1 })).maxSpeakers).toBe(2);
    expect(
      normalizeSettingsInbound(baseSettings({ maxSpeakers: '7.6' as unknown as number }))
        .maxSpeakers
    ).toBe(7);
    expect(
      normalizeSettingsInbound(baseSettings({ maxSpeakers: undefined as unknown as number }))
        .maxSpeakers
    ).toBe(10);
  });

  it('defaults speechmatics region', () => {
    const n = normalizeSettingsInbound(baseSettings({ speechmaticsRegion: '' }));
    expect(n.speechmaticsRegion).toBe('eu1');
  });

  describe('liveCaptionMode', () => {
    it('defaults to enhanced when missing, blank, or unknown', () => {
      const missing = normalizeSettingsInbound(
        baseSettings({ liveCaptionMode: undefined as unknown as Settings['liveCaptionMode'] })
      );
      expect(missing.liveCaptionMode).toBe('enhanced');

      const unknown = normalizeSettingsInbound(
        baseSettings({ liveCaptionMode: 'balanced' as unknown as Settings['liveCaptionMode'] })
      );
      expect(unknown.liveCaptionMode).toBe('enhanced');

      const blank = normalizeSettingsInbound(
        baseSettings({ liveCaptionMode: '   ' as unknown as Settings['liveCaptionMode'] })
      );
      expect(blank.liveCaptionMode).toBe('enhanced');
    });

    it('preserves standard and enhanced regardless of case', () => {
      const upper = normalizeSettingsInbound(
        baseSettings({ liveCaptionMode: 'STANDARD' as unknown as Settings['liveCaptionMode'] })
      );
      expect(upper.liveCaptionMode).toBe('standard');

      const enhanced = normalizeSettingsInbound(
        baseSettings({ liveCaptionMode: 'ENHANCED' as unknown as Settings['liveCaptionMode'] })
      );
      expect(enhanced.liveCaptionMode).toBe('enhanced');
    });
  });

  describe('liveTranscriptMaxDelay', () => {
    it('defaults to 0.7', () => {
      const n = normalizeSettingsInbound(baseSettings());
      expect(n.liveTranscriptMaxDelay).toBe(0.7);
    });

    it('normalizes to 2 when set to 2', () => {
      const n = normalizeSettingsInbound(baseSettings({ liveTranscriptMaxDelay: 2 }));
      expect(n.liveTranscriptMaxDelay).toBe(2);
    });
  });

  describe('liveTranscriptUplink', () => {
    it('defaults skip-to-live tuning', () => {
      const n = normalizeSettingsInbound(baseSettings());
      expect(n.liveTranscriptSkipToLiveEnabled).toBe(false);
      expect(n.liveTranscriptUplinkMaxSeconds).toBe(2);
      expect(n.liveTranscriptSkipToLiveAfterSeconds).toBe(1);
      expect(n.liveTranscriptSkipToLiveKeepMs).toBe(300);
    });

    it('defaults live transcript mode to speed', () => {
      const n = normalizeSettingsInbound(
        baseSettings({ liveTranscriptMode: undefined as unknown as Settings['liveTranscriptMode'] })
      );
      expect(n.liveTranscriptMode).toBe('speed');
    });
  });
});
