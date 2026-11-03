const guidance: Record<string, [string, string]> = {
  ACCOUNT: [
    'ChatGPT account changed',
    'Review the account in AI settings and start a new chat. Lumen did not send this request using a different account.',
  ],
  AUTH: [
    'Reconnect ChatGPT',
    'Reconnect the selected account in Settings → AI & summaries → ChatGPT plan, then retry.',
  ],
  INVALID: [
    'ChatGPT sign-in could not be verified',
    'Start Continue with ChatGPT again. Lumen did not accept the unverified sign-in.',
  ],
  STORAGE: [
    'Protected storage is unavailable',
    'Unlock your system credential store and retry. ChatGPT plan access requires protected storage; Lumen does not save these tokens as plain text.',
  ],
  CONSENT: [
    'ChatGPT plan permission is needed',
    'Use Continue with ChatGPT in AI & summaries and review permission to use your plan. Signing in alone may not grant plan usage.',
  ],
  POLICY: [
    'ChatGPT account restriction',
    'Review your ChatGPT account, workspace and app permissions. Repeating sign-in may not resolve a policy restriction.',
  ],
  USAGE: [
    'ChatGPT usage limit reached',
    'Review ChatGPT Settings → Usage and the app’s limits, then try again when usage is available.',
  ],
  UNAVAILABLE: [
    'ChatGPT plan is temporarily unavailable',
    'Try again later. Your saved connection has been kept.',
  ],
  MODEL: [
    'Check the ChatGPT model and effort',
    'Refresh account models in AI & summaries. Choose a listed model and Provider default or a supported reasoning effort.',
  ],
  CAPABILITY: [
    'ChatGPT plan option is unsupported',
    'Choose Provider default effort or another listed model. Update Lumen if the same request still fails.',
  ],
  CATALOG: [
    'Could not load ChatGPT models',
    'Refresh account models in AI & summaries. Check your connection or reconnect the selected account if needed.',
  ],
  TRANSPORT: [
    'ChatGPT connection failed',
    'Check your connection and retry when ready. Lumen has not switched to another provider or billing connection.',
  ],
  RESPONSE: [
    'ChatGPT answer did not complete',
    'Retry when ready. No partial answer was saved, and plan usage may already have occurred.',
  ],
  LIMIT: [
    'ChatGPT response was too large',
    'Use a shorter request or transcript. No partial answer was saved.',
  ],
  INPUT: [
    'Check the ChatGPT request',
    'Enter a question or use a shorter transcript or conversation, then retry.',
  ],
  TIMEOUT: [
    'ChatGPT request timed out',
    'Try again with a shorter request or lower reasoning effort. Plan usage may already have occurred.',
  ],
  CANCELLED: [
    'ChatGPT request cancelled',
    'The request or sign-in was cancelled or replaced. Start again when ready.',
  ],
  BUSY: [
    'ChatGPT connection is being updated',
    'Wait for the other Lumen window to finish, then retry.',
  ],
  BROWSER: [
    'Could not open ChatGPT sign-in',
    'Check your system’s default browser, then select Continue with ChatGPT again.',
  ],
  MANAGED: [
    'Personal ChatGPT connection unavailable',
    'This connection is available in a personal workspace. Use the configured managed AI service in this edition.',
  ],
};

/** Classify fixed native codes, never account values or vendor error bodies. */
export function classifyChatgptPlanError(lower: string) {
  const match = /\bchatgpt_plan_([a-z_]+):/.exec(lower);
  if (!match) return null;
  const key = match[1]?.toUpperCase() ?? '';
  const [title, userMessage] = guidance[key] ?? [
    'ChatGPT connection failed',
    'Review the ChatGPT plan connection in Settings → AI & summaries, then retry.',
  ];
  return {
    title,
    userMessage,
    code: `AI_PLAN_${guidance[key] ? key : 'CONNECTION'}`,
    summary: title,
  };
}
