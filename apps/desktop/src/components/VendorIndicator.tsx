import { useRecordingStable } from '../hooks/useRecording.js';

/** Display names for known transcription vendors; unknown ids are title-cased. */
const VENDOR_LABELS: Record<string, string> = {
  speechmatics: 'Speechmatics',
  soniox: 'Soniox',
  gladia: 'Gladia',
  elevenlabs: 'ElevenLabs',
  assemblyai: 'AssemblyAI',
  local: 'On-device (Local)',
  moonshine: 'On-device — Moonshine',
};

export function vendorLabel(id: string | null | undefined): string {
  if (!id) return 'Unknown';
  return VENDOR_LABELS[id] ?? `${id.charAt(0).toUpperCase()}${id.slice(1)}`;
}

/**
 * Shows which transcription vendor is running the live session, so the owner can
 * verify vendor switching from the dashboard. Reads the active backend the Rust
 * side reports (`get_active_transcription_backend`, kept fresh by useRecording).
 * Renders only while recording/paused.
 */
export function VendorIndicator({ className = '' }: { className?: string }) {
  const { status, transcriptionBackend } = useRecordingStable();
  const live = status === 'recording' || status === 'paused';
  if (!live) return null;

  return (
    <div
      className={`flex items-center gap-1.5 text-xs ${className}`.trim()}
      style={{ color: 'var(--lumen-text-tertiary)' }}
      title="Live transcription vendor (set by dashboard routing)"
      data-testid="vendor-indicator"
    >
      <span
        className="inline-block h-1.5 w-1.5 shrink-0 rounded-full"
        style={{ background: 'var(--lumen-accent-from)' }}
        aria-hidden="true"
      />
      <span>
        Vendor:{' '}
        <strong style={{ color: 'var(--lumen-text-secondary)' }}>
          {vendorLabel(transcriptionBackend)}
        </strong>
      </span>
    </div>
  );
}
