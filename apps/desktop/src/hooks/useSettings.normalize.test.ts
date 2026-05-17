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
    liveCaptionMode: 'enhanced',
    micDevice: null,
    captureSystemAudio: false,
    theme: 'system',
    speakerMatchThreshold: 0.82,
    recordingsDirectory: '',
    cloudAccountProfile: {
      displayName: '',
      dateOfBirth: '',
      profession: '',
      organization: '',
      jobTitle: '',
      avatarFileName: null,
    },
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

  it('defaults speechmatics region', () => {
    const n = normalizeSettingsInbound(baseSettings({ speechmaticsRegion: '' }));
    expect(n.speechmaticsRegion).toBe('eu1');
  });

  describe('liveCaptionMode', () => {
    it('defaults to enhanced when missing, blank, or unknown', () => {
      // Speechmatics rejects unknown `operating_point` with HTTP 400 on the
      // StartRecognition handshake, so the frontend must clamp anything we
      // don't explicitly recognise to one of the two valid values before it
      // can ever round-trip back to the wire.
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

    it('preserves standard regardless of case and whitespace', () => {
      const upper = normalizeSettingsInbound(
        baseSettings({ liveCaptionMode: 'STANDARD' as unknown as Settings['liveCaptionMode'] })
      );
      expect(upper.liveCaptionMode).toBe('standard');

      const padded = normalizeSettingsInbound(
        baseSettings({ liveCaptionMode: '  standard  ' as unknown as Settings['liveCaptionMode'] })
      );
      expect(padded.liveCaptionMode).toBe('standard');

      const exact = normalizeSettingsInbound(baseSettings({ liveCaptionMode: 'standard' }));
      expect(exact.liveCaptionMode).toBe('standard');
    });
  });
});
