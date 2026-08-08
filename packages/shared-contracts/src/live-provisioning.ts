import { z } from 'zod';
import { EpochMs } from './primitives.js';

/**
 * How the desktop connects a live STT session, decided server-side from the
 * routed vendor's `authMode` (LUM-0062). The client never receives a vendor
 * master key in either arm:
 *
 * - `direct`  — server minted a SHORT-LIVED, scoped vendor token; the desktop
 *   connects straight to the vendor WSS with it (Speechmatics, ElevenLabs).
 * - `relay`   — no client-safe vendor token exists; the desktop connects to
 *   Lumen's own relay WSS with a single-use `relayTicket`, and the server holds
 *   the vendor key and forwards audio (any future server-proxy vendor, plus
 *   Soniox as an operational fallback). The ticket only opens a Lumen relay socket — it is not a vendor
 *   credential.
 * - `local`   — on-device STT (local zipformer / moonshine). No network grant,
 *   no token/ticket — audio never leaves the device. Exists so a managed
 *   routing policy can route `stt.live` to `local`/`moonshine` without the
 *   `/session/token` seam treating it as a provisioning failure (LUM-0210/0211).
 */
export const LiveGrant = z.discriminatedUnion('mode', [
  z.object({
    mode: z.literal('direct'),
    vendor: z.string().min(1),
    token: z.string().min(1),
    wssUrl: z.string().min(1),
    expiresAtMs: EpochMs,
  }),
  z.object({
    mode: z.literal('relay'),
    vendor: z.string().min(1),
    relayWssUrl: z.string().min(1),
    relayTicket: z.string().min(1),
    expiresAtMs: EpochMs,
  }),
  z.object({
    mode: z.literal('local'),
    vendor: z.string().min(1),
    expiresAtMs: EpochMs,
  }),
]);
export type LiveGrant = z.infer<typeof LiveGrant>;
