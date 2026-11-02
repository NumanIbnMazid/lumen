import type { PersonalAiProvider, Settings } from '../hooks/useSettings.js';

type Props = {
  settings: Settings;
  onChange: <K extends keyof Settings>(key: K, value: Settings[K]) => void;
};

const providers: Array<{ id: PersonalAiProvider; label: string }> = [
  { id: 'assemblyai', label: 'AssemblyAI LLM Gateway · API key' },
  { id: 'openai', label: 'OpenAI · API key' },
  { id: 'anthropic', label: 'Anthropic · API key' },
  { id: 'claude-code', label: 'Installed Claude Code · own sign-in' },
];

/** Local AI settings. The parent only mounts this for permitted personal use. */
export function PersonalAiSettings({ settings, onChange }: Props) {
  const provider = settings.personalAiProvider ?? 'assemblyai';
  const supported = providers.some((item) => item.id === provider);
  const isCli = provider === 'claude-code';
  const fieldClass = 'glass-input w-full rounded-lg px-3 py-2 text-sm';
  const field = (
    id: string,
    label: string,
    value: string,
    change: (value: string) => void,
    secret = false,
    hint?: string
  ) => (
    <div className="space-y-1.5">
      <label htmlFor={id} className="block text-sm font-medium">
        {label}
      </label>
      <input
        id={id}
        className={fieldClass}
        type={secret ? 'password' : 'text'}
        value={value}
        onChange={(event) => change(event.currentTarget.value)}
        autoComplete="off"
        spellCheck={false}
        aria-describedby={hint ? `${id}-hint` : undefined}
      />
      {hint && (
        <p id={`${id}-hint`} className="text-xs" style={{ color: 'var(--lumen-text-secondary)' }}>
          {hint}
        </p>
      )}
    </div>
  );

  return (
    <section
      aria-labelledby="personal-ai-title"
      className="glass space-y-4 rounded-xl p-4"
      style={{ color: 'var(--lumen-text-primary)' }}
    >
      <div>
        <h3 id="personal-ai-title" className="text-base font-semibold">
          Personal AI
        </h3>
        <p className="mt-1 text-sm" style={{ color: 'var(--lumen-text-secondary)' }}>
          Choose who receives meeting text for summaries and assistant answers. Speech transcription
          has its own provider in Transcription settings. Lumen never switches AI providers on
          failure.
        </p>
      </div>
      <div className="space-y-1.5">
        <label htmlFor="personal-ai-provider" className="block text-sm font-medium">
          Summary and assistant provider
        </label>
        <select
          id="personal-ai-provider"
          className={fieldClass}
          value={provider}
          onChange={(event) =>
            onChange('personalAiProvider', event.currentTarget.value as PersonalAiProvider)
          }
        >
          {!supported && <option value={provider}>Unsupported saved provider</option>}
          {providers.map((item) => (
            <option key={item.id} value={item.id}>
              {item.label}
            </option>
          ))}
        </select>
      </div>
      {!supported && (
        <p role="alert" className="text-sm" style={{ color: 'var(--lumen-text-secondary)' }}>
          Choose a supported provider before requesting AI output.
        </p>
      )}
      {provider === 'assemblyai' && (
        <>
          {field(
            'personal-ai-assembly-key',
            'AssemblyAI API key',
            settings.assemblyAiApiKey ?? '',
            (value) => onChange('assemblyAiApiKey', value || null),
            true
          )}
          {field(
            'personal-ai-assembly-summary',
            'AssemblyAI summary model',
            settings.assemblyAiLlmGatewayModel,
            (value) => onChange('assemblyAiLlmGatewayModel', value)
          )}
          {field(
            'personal-ai-assembly-chat',
            'AssemblyAI assistant model',
            settings.chatModel,
            (value) => onChange('chatModel', value)
          )}
          <div className="space-y-1.5">
            <label htmlFor="personal-ai-assembly-region" className="block text-sm font-medium">
              AssemblyAI Gateway region
            </label>
            <select
              id="personal-ai-assembly-region"
              className={fieldClass}
              value={settings.assemblyAiLlmGatewayRegion}
              onChange={(event) =>
                onChange('assemblyAiLlmGatewayRegion', event.currentTarget.value)
              }
            >
              <option value="us">United States</option>
              <option value="eu">Europe</option>
            </select>
          </div>
        </>
      )}
      {provider === 'openai' && (
        <>
          {field(
            'personal-ai-openai-key',
            'OpenAI API key',
            settings.openaiApiKey ?? '',
            (value) => onChange('openaiApiKey', value || null),
            true
          )}
          {field(
            'personal-ai-openai-model',
            'OpenAI model ID',
            settings.openaiModel ?? '',
            (value) => onChange('openaiModel', value),
            false,
            'Use a text model available to your API project that supports Chat Completions and JSON output. Used for summaries and assistant answers.'
          )}
        </>
      )}
      {provider === 'anthropic' && (
        <>
          {field(
            'personal-ai-anthropic-key',
            'Anthropic API key',
            settings.anthropicApiKey ?? '',
            (value) => onChange('anthropicApiKey', value || null),
            true
          )}
          {field(
            'personal-ai-anthropic-model',
            'Anthropic model ID',
            settings.anthropicModel ?? '',
            (value) => onChange('anthropicModel', value),
            false,
            'Use a model available to your Claude API account. Used for summaries and assistant answers.'
          )}
          {field(
            'personal-ai-anthropic-workspace',
            'Anthropic workspace ID (if required)',
            settings.anthropicWorkspaceId ?? '',
            (value) => onChange('anthropicWorkspaceId', value),
            false,
            'Leave empty for a key scoped to one workspace. Unscoped keys may require a workspace ID.'
          )}
        </>
      )}
      {isCli && (
        <>
          <p className="text-sm" style={{ color: 'var(--lumen-text-secondary)' }}>
            Install the official Claude Code CLI and sign in there yourself. Lumen uses that
            unmodified executable and never reads or copies its login tokens. Your CLI account may
            use a subscription or API billing; its own plan limits and data policies apply. This is
            separate from the Claude Desktop chat app. Lumen disables model tools and user/project
            customizations. Organization-managed hooks and settings still apply and may process
            meeting text; this is not a confidentiality sandbox.
          </p>
          {field(
            'personal-ai-claude-path',
            'Claude Code executable',
            settings.claudeCodePath ?? 'claude',
            (value) => onChange('claudeCodePath', value),
            false,
            'Use claude when it is on the app’s PATH, or the full path to the native executable. Do not enter command arguments.'
          )}
          <label className="flex items-start gap-3 text-sm" htmlFor="personal-ai-claude-consent">
            <input
              id="personal-ai-claude-consent"
              type="checkbox"
              className="mt-1"
              checked={settings.claudeCodeEnabled ?? false}
              onChange={(event) => onChange('claudeCodeEnabled', event.currentTarget.checked)}
            />
            <span>
              Allow sending meeting text to my trusted Claude Code installation, vendor, and
              organization-managed hooks and settings for summaries and assistant answers.
            </span>
          </label>
          <output className="block text-xs" style={{ color: 'var(--lumen-text-secondary)' }}>
            {settings.claudeCodeEnabled
              ? 'Enabled. Before each request, Lumen checks for required privacy controls. Model tools, user/project customizations and saved CLI sessions are disabled; organization-managed policies remain active. Unsupported versions are refused.'
              : 'Disabled. No meeting text is sent to Claude Code until you enable this option.'}
          </output>
        </>
      )}
      {supported && !isCli && (
        <p className="text-xs" style={{ color: 'var(--lumen-text-secondary)' }}>
          API requests are billed by the selected provider. A chat subscription is not an API key.
          Keys are stored in Lumen settings on this device and excluded from synced preferences and
          personal backups. Lumen does not encrypt these settings; protect access to your computer.
        </p>
      )}
    </section>
  );
}
