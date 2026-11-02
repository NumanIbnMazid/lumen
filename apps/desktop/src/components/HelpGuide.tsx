import { Link } from 'react-router-dom';

const guides = [
  {
    title: 'Get started with recording',
    text: 'Choose recording only during setup if you do not need captions yet. Check your microphone and capture options before recording. Grant microphone and system-audio access in your operating system when prompted. Lumen’s mute is separate from your meeting app’s mute.',
    tab: 'transcription',
    action: 'Set up transcription',
  },
  {
    title: 'Add live captions',
    text: 'Choose a transcription provider and enter your own API key. Audio is sent to that provider when you use cloud captions. Speech services have separate billing. Check the key, region and available quota if captions cannot connect. Recording only needs no provider account.',
    tab: 'transcription',
    action: 'Choose a captions provider',
  },
  {
    title: 'Use AI and choose a model',
    text: 'In a personal build, connect your own AI API key or a supported installed assistant. A chat subscription is not an API key. Model access and reasoning options depend on the connection and your account. AI sends your prompt and the selected meeting context to that provider. Managed builds use their configured service and account limits.',
    tab: 'recap',
    action: 'Open AI & summaries',
  },
  {
    title: 'Take a transcript to another assistant',
    text: 'Open a finished recording and export its transcript, then attach it in the assistant you already use. Review the file before sharing it. This handoff is controlled by you; Lumen does not read another app’s login tokens.',
    tab: 'recap',
    action: 'Review AI settings',
  },
  {
    title: 'Keep your data and backups safe',
    text: 'Your library stays on this device unless you choose a provider or backup destination. Recordings are encrypted, but database text and saved API keys are not protected by whole-library encryption. Use disk encryption. Personal backups exclude credentials, but portable exports are readable by anyone with access to the destination. Account sync is a separate managed service. A successful backup means the export was written locally; your storage client confirms remote upload. Never put the working database in a synced folder. Restores create independent recordings.',
    tab: 'cloudSync',
    action: 'Open Storage & backup',
  },
] as const;

export function HelpGuide() {
  return (
    <section aria-labelledby="getting-started-title" className="space-y-4">
      <div>
        <h2
          id="getting-started-title"
          className="text-base font-semibold"
          style={{ color: 'var(--lumen-text-primary)' }}
        >
          Getting started
        </h2>
        <p className="mt-1 text-sm" style={{ color: 'var(--lumen-text-secondary)' }}>
          This guide is available offline. Configure only the services you want to use.
        </p>
      </div>
      {guides.map((guide) => (
        <article key={guide.title} className="glass rounded-2xl p-5 space-y-3">
          <h3 className="text-sm font-semibold" style={{ color: 'var(--lumen-text-primary)' }}>
            {guide.title}
          </h3>
          <p className="text-sm leading-relaxed" style={{ color: 'var(--lumen-text-secondary)' }}>
            {guide.text}
          </p>
          <Link
            to={`/settings?tab=${guide.tab}`}
            className="inline-block rounded-lg px-3 py-2 text-sm underline lumen-interactive-hover"
            style={{ color: 'var(--lumen-text-primary)' }}
          >
            {guide.action}
          </Link>
        </article>
      ))}
      <p className="text-sm leading-relaxed" style={{ color: 'var(--lumen-text-secondary)' }}>
        Permission denied? Open your operating system’s privacy settings. Missing backup folder?
        Reconnect the drive or choose an available folder in Storage &amp; backup. For a source
        build, run <code>pnpm run doctor</code> to check prerequisites without changing anything.
        Review diagnostic reports for private details before sharing them.
      </p>
    </section>
  );
}
