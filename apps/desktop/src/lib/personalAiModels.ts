import type { PersonalAiProvider, Settings } from '../hooks/useSettings.js';
import catalog from './personal-ai-models.json?raw';

export interface ModelChoice {
  provider: PersonalAiProvider;
  id: string;
  label: string;
  efforts: string[];
}
/** Official documentation reviewed 2026-11-03. Suggestions do not establish account access. */
export const suggestedModels: ModelChoice[] = JSON.parse(catalog);

export function selectedAi(settings: Settings, chatgptConnected = false) {
  const provider = settings.personalAiProvider ?? 'assemblyai';
  switch (provider) {
    case 'chatgpt-plan':
      return {
        provider,
        model: settings.chatgptPlanModel ?? '',
        effort: settings.chatgptPlanEffort ?? 'default',
        modelKey: 'chatgptPlanModel',
        effortKey: 'chatgptPlanEffort',
        configured: chatgptConnected && !!settings.chatgptPlanModel?.trim(),
      } as const;
    case 'openai':
      return {
        provider,
        model: settings.openaiModel ?? '',
        effort: settings.openaiEffort ?? '',
        modelKey: 'openaiModel',
        effortKey: 'openaiEffort',
        configured: !!settings.openaiApiKey?.trim() && !!settings.openaiModel?.trim(),
      } as const;
    case 'anthropic':
      return {
        provider,
        model: settings.anthropicModel ?? '',
        effort: settings.anthropicEffort ?? '',
        modelKey: 'anthropicModel',
        effortKey: 'anthropicEffort',
        configured: !!settings.anthropicApiKey?.trim() && !!settings.anthropicModel?.trim(),
      } as const;
    case 'claude-code':
      return {
        provider,
        model: settings.claudeCodeModel ?? '',
        effort: settings.claudeCodeEffort ?? '',
        modelKey: 'claudeCodeModel',
        effortKey: 'claudeCodeEffort',
        configured: !!settings.claudeCodeEnabled && !!(settings.claudeCodePath ?? 'claude').trim(),
      } as const;
    default:
      return {
        provider,
        model: settings.chatModel,
        effort: '',
        modelKey: 'chatModel',
        effortKey: null,
        configured: !!settings.assemblyAiApiKey?.trim(),
      } as const;
  }
}

export function supportedEfforts(provider: string, model: string): string[] {
  return (
    suggestedModels.find((choice) => choice.provider === provider && choice.id === model)
      ?.efforts ?? (legacyOpenAiEffort(provider, model) ? ['low'] : [])
  );
}

/** Preserve the pre-model-picker GPT-5 policy until the user explicitly changes it. */
export function legacyOpenAiEffort(provider: string, model: string): string | undefined {
  return provider === 'openai' &&
    /^gpt-5(?:-(?:mini|nano))?(?:-\d{4}-\d{2}-\d{2})?$/i.test(model.trim())
    ? 'low'
    : undefined;
}
