import { describeVendorReflow } from './realVendorReflow.js';

/**
 * LUM-0202 against the vendor the owner reported it on. The suite body lives in
 * `realVendorReflow.ts` and is shared with the other vendors, so no vendor can
 * quietly get a weaker check than the one that found the defect.
 *
 * Skips unless `.qa-fixtures/live-sequence/speechmatics-rows.json` exists, which
 * `transcription::live_vendor_session::speechmatics_row_sequence_never_rewrites_a_committed_row`
 * writes on a real paid session.
 */
describeVendorReflow('speechmatics');
