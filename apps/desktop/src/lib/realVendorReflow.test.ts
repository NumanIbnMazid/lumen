import { describeVendorReflow } from './realVendorReflow.js';

/**
 * Soniox and ElevenLabs, replayed from their own captures. Speechmatics has its
 * own file because it was proven first and the report was about it; the suite
 * body is shared, so the three cannot drift apart.
 *
 * Each skips unless `.qa-fixtures/live-sequence/<vendor>-rows.json` exists,
 * which a paid capture leg writes.
 */
describeVendorReflow('soniox');
describeVendorReflow('elevenlabs');
