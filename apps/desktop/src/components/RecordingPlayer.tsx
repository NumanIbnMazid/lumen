import { convertFileSrc, invoke } from '@tauri-apps/api/core';
import { useEffect, useState } from 'react';

interface Props {
  meetingId: string;
  encryptedPath: string;
}

export function RecordingPlayer({ meetingId, encryptedPath }: Props) {
  const [audioSrc, setAudioSrc] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let cancelled = false;
    invoke<string>('prepare_playback', { meetingId, encryptedPath })
      .then((tmpPath) => {
        if (!cancelled) setAudioSrc(convertFileSrc(tmpPath));
      })
      .catch((e) => {
        if (!cancelled) setError(String(e));
      });
    return () => {
      cancelled = true;
    };
  }, [meetingId, encryptedPath]);

  return (
    <div className="flex flex-col gap-3">
      <div className="flex items-center gap-2 text-xs font-medium uppercase tracking-[0.18em] text-white/50">
        <span className="inline-block h-1.5 w-1.5 rounded-full bg-emerald-400" />
        Recording ready
      </div>

      {error && <p className="text-sm text-rose-300">{error}</p>}

      {audioSrc ? (
        <audio
          src={audioSrc}
          controls
          preload="metadata"
          className="w-full rounded-xl"
          style={{ colorScheme: 'dark' }}
        >
          <track kind="captions" />
        </audio>
      ) : (
        !error && (
          <div className="flex h-12 items-center justify-center rounded-xl bg-white/[0.04] text-xs text-white/40">
            Preparing playback…
          </div>
        )
      )}
    </div>
  );
}
