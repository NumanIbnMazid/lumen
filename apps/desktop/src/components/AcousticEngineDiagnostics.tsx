import { invoke } from '@tauri-apps/api/core';
import { useEffect, useState } from 'react';

/** Mirror of Rust `AcousticDiagnostics` (LUM-0073c). */
interface AcousticDiagnostics {
  workerStarted: boolean;
  embedderLoaded: boolean;
  segmenterLoaded: boolean;
  turnsEmbedded: number;
  extractMisses: number;
  /** Live caption lag (ms): tap stream position − latest vendor final end. -1 = none yet. */
  lastStreamLagMs: number;
  /** Worst caption lag this session (ms). Sustained high = Soniox relay clock desync. -1 = none yet. */
  maxStreamLagMs: number;
  /** Tap-at-commit − vendor-final-end (ms), independent of the on-device worker. -1 = none yet. */
  lastArrivalLagMs: number;
  /** Worst arrival lag this session (ms). Climbing-then-plateaued = vendor-finalization deficit. -1 = none yet. */
  maxArrivalLagMs: number;
  voicesLoaded: number;
}

/** Caption lag over ~1.5s reads as sluggish; the owner reported 8-9s on Soniox. */
const LAG_WARN_MS = 1500;

/**
 * Live readout of whether on-device speaker identification is actually running.
 * Answers "why aren't speakers detected?" without reading logs: if the embedder
 * never loads here, no threshold or logic fix can help — the model isn't alive.
 * `get_acoustic_diagnostics` returns null when nothing is recording.
 */
export function AcousticEngineDiagnostics() {
  const [diag, setDiag] = useState<AcousticDiagnostics | null | undefined>(undefined);

  useEffect(() => {
    let alive = true;
    const poll = () =>
      invoke<AcousticDiagnostics | null>('get_acoustic_diagnostics')
        .then((d) => alive && setDiag(d))
        .catch(() => alive && setDiag(null));
    poll();
    const id = setInterval(poll, 2000);
    return () => {
      alive = false;
      clearInterval(id);
    };
  }, []);

  if (diag === undefined) return null;

  if (diag === null) {
    return (
      <p className="mt-3 text-[11px]" style={{ color: 'var(--lumen-text-muted)' }}>
        Acoustic engine: idle — start a recording to see live speaker-ID status.
      </p>
    );
  }

  const active = diag.embedderLoaded;
  return (
    <div className="mt-3 flex flex-wrap items-center gap-1.5">
      <span
        className="text-[10px] font-semibold uppercase tracking-wider"
        style={{ color: 'var(--lumen-text-muted)' }}
      >
        Acoustic engine
      </span>
      <span
        className={`lumen-pill px-2 py-0.5 text-[10px] ${active ? 'lumen-pill-success' : 'lumen-pill-warn'}`}
      >
        {active ? 'Active' : diag.workerStarted ? 'Model not loaded' : 'Not started'}
      </span>
      {active ? (
        <>
          <span className="lumen-pill lumen-pill-neutral px-2 py-0.5 text-[10px]">
            {diag.segmenterLoaded ? 'Segmentation on' : 'Whole-turn (no seg)'}
          </span>
          <span
            className="lumen-pill lumen-pill-neutral px-2 py-0.5 text-[10px] lumen-tabular-nums"
            title="Turns successfully embedded this session"
          >
            {diag.turnsEmbedded} embedded
          </span>
          {diag.extractMisses > 0 ? (
            <span
              className="lumen-pill lumen-pill-warn px-2 py-0.5 text-[10px] lumen-tabular-nums"
              title="Turns the engine could not embed because the tap had no audio for the vendor's timestamps. High vs embedded = the engine is starved (tap/vendor clock mismatch) and identity falls back to vendor labels."
            >
              {diag.extractMisses} missed
            </span>
          ) : null}
          {diag.lastStreamLagMs >= 0 ? (
            <span
              className={`lumen-pill px-2 py-0.5 text-[10px] lumen-tabular-nums ${
                diag.maxStreamLagMs >= LAG_WARN_MS ? 'lumen-pill-warn' : 'lumen-pill-neutral'
              }`}
              title="Caption lag: how far behind live the captions are (tap stream position − latest vendor final). A sustained high peak is the Soniox relay clock desync behind cross-vendor identity gaps + turn mislabels (LUM-0089/0090/0091)."
            >
              {(diag.lastStreamLagMs / 1000).toFixed(1)}s lag
              {diag.maxStreamLagMs >= LAG_WARN_MS
                ? ` · peak ${(diag.maxStreamLagMs / 1000).toFixed(1)}s`
                : ''}
            </span>
          ) : null}
        </>
      ) : null}
      {diag.lastArrivalLagMs >= 0 ? (
        <span
          className={`lumen-pill px-2 py-0.5 text-[10px] lumen-tabular-nums ${
            diag.maxArrivalLagMs >= LAG_WARN_MS ? 'lumen-pill-warn' : 'lumen-pill-neutral'
          }`}
          title="Arrival lag: tap stream position at final commit − vendor final end, measured BEFORE the on-device engine (every vendor: Speechmatics, Soniox, ElevenLabs, managed relay). If this is high, the delay is upstream — vendor/relay/uplink finalization, not the acoustic engine (LUM-0090)."
        >
          {(diag.lastArrivalLagMs / 1000).toFixed(1)}s arrival
          {diag.maxArrivalLagMs >= LAG_WARN_MS
            ? ` · peak ${(diag.maxArrivalLagMs / 1000).toFixed(1)}s`
            : ''}
        </span>
      ) : null}
      <span
        className="lumen-pill lumen-pill-neutral px-2 py-0.5 text-[10px] lumen-tabular-nums"
        title="Enrolled voices loaded for cross-session recognition"
      >
        {diag.voicesLoaded} {diag.voicesLoaded === 1 ? 'voice' : 'voices'} loaded
      </span>
    </div>
  );
}
