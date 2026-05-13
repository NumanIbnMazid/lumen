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
});
