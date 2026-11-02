// @vitest-environment happy-dom
import { act, useState } from 'react';
import { type Root, createRoot } from 'react-dom/client';
import { afterEach, describe, expect, it } from 'vitest';
import type { Settings } from '../hooks/useSettings.js';
import { PersonalAiSettings } from './PersonalAiSettings.js';

(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
let host: HTMLDivElement;
let root: Root | null = null;
let latest: Settings;
const base = {
  assemblyAiApiKey: null,
  assemblyAiLlmGatewayModel: 'configured-summary-model',
  assemblyAiLlmGatewayRegion: 'us',
  chatModel: 'configured-chat-model',
} as Settings;

function Harness({ initial }: { initial: Settings }) {
  const [settings, setSettings] = useState(initial);
  latest = settings;
  return (
    <PersonalAiSettings
      settings={settings}
      onChange={(key, value) => setSettings((old) => ({ ...old, [key]: value }))}
    />
  );
}

function render(settings: Partial<Settings> = {}) {
  host = document.createElement('div');
  document.body.appendChild(host);
  root = createRoot(host);
  act(() => root?.render(<Harness initial={{ ...base, ...settings }} />));
}

function selectProvider(value: string) {
  const select = host.querySelector<HTMLSelectElement>('#personal-ai-provider');
  expect(select).not.toBeNull();
  act(() => {
    if (select) {
      select.value = value;
      select.dispatchEvent(new Event('change', { bubbles: true }));
    }
  });
}

afterEach(() => {
  act(() => root?.unmount());
  root = null;
  host?.remove();
});

describe('PersonalAiSettings', () => {
  it('keeps existing Gateway selection for settings saved before personal providers', () => {
    render();
    expect(host.querySelector<HTMLSelectElement>('#personal-ai-provider')?.value).toBe(
      'assemblyai'
    );
    expect(host.querySelector<HTMLInputElement>('#personal-ai-assembly-key')?.type).toBe(
      'password'
    );
    expect(host.textContent).toContain('API requests are billed');
    expect(host.textContent).toContain('does not encrypt these settings');
  });

  it('selects the requested API without reusing another vendor’s key', () => {
    render({ assemblyAiApiKey: 'synthetic-assembly-key' });
    selectProvider('openai');
    expect(latest.personalAiProvider).toBe('openai');
    expect(host.querySelector<HTMLInputElement>('#personal-ai-openai-key')?.value).toBe('');
    expect(host.querySelector('#personal-ai-assembly-key')).toBeNull();
    expect(latest.assemblyAiApiKey).toBe('synthetic-assembly-key');
    expect(host.textContent).toContain('OpenAI model ID');
  });

  it('requires separate explicit consent for CLI requests', () => {
    render();
    selectProvider('claude-code');
    expect(latest.claudeCodeEnabled).toBeUndefined();
    expect(host.textContent).toContain('Disabled. No meeting text');
    expect(host.textContent).toContain('subscription or API billing');
    expect(host.textContent).toContain('Organization-managed hooks and settings still apply');
    expect(host.textContent).toContain('not a confidentiality sandbox');
    const checkbox = host.querySelector<HTMLInputElement>('#personal-ai-claude-consent');
    act(() => checkbox?.click());
    expect(latest.claudeCodeEnabled).toBe(true);
    expect(host.textContent).toContain('Unsupported versions are refused');
    expect(host.querySelector('input[type="password"]')).toBeNull();
  });

  it('offers workspace-scoped Anthropic setup and no fabricated subscription login', () => {
    render({ personalAiProvider: 'anthropic' });
    expect(host.querySelector('#personal-ai-anthropic-workspace')).not.toBeNull();
    expect(host.querySelector<HTMLInputElement>('#personal-ai-anthropic-key')?.type).toBe(
      'password'
    );
    expect(host.textContent).toContain('A chat subscription is not an API key');
    expect(host.querySelector('button')?.textContent).toBe('Refresh models');
    expect(host.querySelector('button')?.disabled).toBe(true);
  });
});
