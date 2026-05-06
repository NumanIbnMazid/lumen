import { invoke } from '@tauri-apps/api/core';
import { type UnlistenFn, listen } from '@tauri-apps/api/event';
import { useCallback, useEffect, useRef, useState } from 'react';

export type ModelName = 'tiny' | 'base' | 'small' | 'medium' | 'large-v3';

/** Static catalog. Sizes are the quantized GGML binary (q5_1 for tiny/base/small,
 *  q5_0 for medium/large-v3) downloaded from ggerganov/whisper.cpp on HuggingFace.
 *  `goodLangs: 'all'` means no realistic quality warning for any supported language. */
export interface ModelInfo {
  name: ModelName;
  diskSize: string;
  speed: 'fastest' | 'fast' | 'medium' | 'slow' | 'slowest';
  accuracy: 'low' | 'fair' | 'good' | 'great' | 'best';
  goodLangs: readonly string[] | 'all';
  blurb: string;
}

export const WHISPER_MODELS: readonly ModelInfo[] = [
  {
    name: 'tiny',
    diskSize: '31 MB',
    speed: 'fastest',
    accuracy: 'low',
    goodLangs: ['en'],
    blurb: 'Fastest. English-only realistically; non-English is unreliable.',
  },
  {
    name: 'base',
    diskSize: '57 MB',
    speed: 'fast',
    accuracy: 'fair',
    goodLangs: ['en'],
    blurb: 'Fast. English ok; non-English has noticeable errors.',
  },
  {
    name: 'small',
    diskSize: '181 MB',
    speed: 'medium',
    accuracy: 'good',
    goodLangs: ['en', 'es', 'fr', 'de', 'pt', 'it', 'nl', 'ja', 'zh', 'ru'],
    blurb: 'Balanced default. Good across major European + East Asian languages.',
  },
  {
    name: 'medium',
    diskSize: '514 MB',
    speed: 'slow',
    accuracy: 'great',
    goodLangs: 'all',
    blurb: 'Strong multilingual including Bengali, Hindi, Arabic. Slower.',
  },
  {
    name: 'large-v3',
    diskSize: '1.0 GB',
    speed: 'slowest',
    accuracy: 'best',
    goodLangs: 'all',
    blurb: 'Best Bengali / accented-English / South-Asian quality. Slowest on CPU.',
  },
] as const;

interface DownloadProgress {
  model: string;
  file: string;
  downloaded: number;
  total: number;
  bytesPerSec: number;
  state: 'downloading' | 'complete' | 'error' | 'cancelled';
}

interface DownloadingState {
  model: ModelName;
  file: string;
  downloaded: number;
  total: number;
  /** EMA-smoothed throughput in bytes/sec. 0 before first chunk arrives. */
  bytesPerSec: number;
}

interface UseModelsReturn {
  installed: ModelName[];
  isInstalled: (name: ModelName) => boolean;
  /** Currently-active download, or null. */
  downloading: DownloadingState | null;
  /** Trigger a download. Resolves when invoke returns (almost immediately —
   *  the actual transfer runs in a Rust thread). UI is event-driven. */
  download: (name: ModelName) => Promise<void>;
  /** Signal the in-flight download to stop. The .partial file is kept on
   *  disk so the next download() resumes via HTTP Range. */
  cancel: () => Promise<void>;
  refresh: () => Promise<void>;
}

export function useModels(): UseModelsReturn {
  const [installed, setInstalled] = useState<ModelName[]>([]);
  const [downloading, setDownloading] = useState<UseModelsReturn['downloading']>(null);
  const unlistenRef = useRef<UnlistenFn | null>(null);

  const refresh = useCallback(async () => {
    const list = await invoke<string[]>('installed_whisper_models').catch(() => []);
    setInstalled(list as ModelName[]);
  }, []);

  useEffect(() => {
    void refresh();
    listen<DownloadProgress>('model-download-progress', ({ payload }) => {
      if (payload.state === 'downloading') {
        setDownloading({
          model: payload.model as ModelName,
          file: payload.file,
          downloaded: payload.downloaded,
          total: payload.total,
          bytesPerSec: payload.bytesPerSec,
        });
      } else {
        // complete | error | cancelled → clear current; refresh either way
        setDownloading(null);
        void refresh();
      }
    }).then((fn) => {
      unlistenRef.current = fn;
    });
    return () => {
      unlistenRef.current?.();
      unlistenRef.current = null;
    };
  }, [refresh]);

  const isInstalled = useCallback((name: ModelName) => installed.includes(name), [installed]);

  const download = useCallback(async (name: ModelName) => {
    // Optimistic UI: show the indeterminate bar immediately. The Rust IPC
    // returns ~instantly now (it spawns the actual work onto a thread); we
    // drive the rest of the UI off the `model-download-progress` events,
    // which clear `downloading` on terminal `complete` / `error` /
    // `cancelled` states.
    setDownloading({
      model: name,
      file: '',
      downloaded: 0,
      total: 0,
      bytesPerSec: 0,
    });
    try {
      await invoke('download_whisper_model', { name });
    } catch (e) {
      // The invoke itself failed (validation error, lock contention, etc.)
      // — no events will arrive, so we clean up here.
      setDownloading(null);
      throw e;
    }
  }, []);

  const cancel = useCallback(async () => {
    await invoke('cancel_whisper_download').catch(() => {});
  }, []);

  return { installed, isInstalled, downloading, download, cancel, refresh };
}
