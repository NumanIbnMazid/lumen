import type { EvidenceCapability, MeetingVendor } from './meetingEvidenceCapture.testSupport.js';

export const CROSS_VENDOR_LIVE_ACCEPTANCE_VENDORS = [
  'speechmatics',
  'soniox',
  'elevenlabs',
] as const satisfies readonly MeetingVendor[];

const VALID_TURN_KEY = /^turn-[0-9a-f]{32}$/;
const SAFE_EVIDENCE_TOKEN = /^[eoprtw]\d{4}$/;

export const CROSS_VENDOR_LIVE_ACCEPTANCE_FLOORS = Object.freeze({
  rowPurity: 1,
  recalledInterjectionOwnRow: 1,
  stableFinalMembership: 1,
  terminalBarriers: 1,
  /// Rows per continuous same-speaker turn. One, exactly.
  ///
  /// Row purity is the other direction of this and does not imply it: two rows
  /// that each contain nothing but Alice are both perfectly pure, and together
  /// they are one sentence of Alice's torn in half. No gate in this repository
  /// counted this until now, which is how a change that split one turn into two
  /// rows shipped and had to be reported by the owner reading their own
  /// transcript.
  rowsPerContinuousTurn: 1,
});

export type CrossVendorAcceptanceDefect =
  | 'cross_speaker_row'
  | 'interjection_absorbed'
  | 'interjection_denominator_missing'
  | 'stable_membership_unmeasured'
  | 'invalid_turn_key'
  | 'late_attribution_rekeys'
  | 'raw_label_leak'
  | 'reconnect_scope_reused'
  | 'unknown_boundary_absorbed'
  | 'partial_final_reflow'
  | 'post_terminal_event'
  | 'continuous_turn_split'
  | 'paragraph_projection_split'
  | 'paragraph_projection_name_merge'
  | 'export_recap_divergence'
  | 'lag_missing_as_zero'
  | 'duplicate_final_omits_row'
  | 'final_text_drift'
  | 'final_order_swapped'
  | 'missing_attribution_event'
  | 'mismatched_attribution_event'
  | 'misordered_attribution_event'
  | 'control_token_only_leak'
  | 'original_hostile_label_leak_after_source_change'
  | 'credential_shaped_public_token'
  | 'path_shaped_public_token'
  | 'raw_error_public_token'
  | 'out_of_grammar_public_token'
  | 'schema_v3'
  | 'schema_extra_key'
  | 'public_extra_key'
  | 'nan_time'
  | 'unsafe_integer_time'
  | 'negative_time'
  | 'reversed_time'
  | 'out_of_range_time'
  | 'negative_count'
  | 'unsafe_count'
  | 'out_of_range_count'
  | 'unmeasured_lag_has_measurements'
  | 'bad_speechmatics_shape'
  | 'bad_soniox_shape'
  | 'bad_elevenlabs_shape'
  | 'stable_reason_control'
  | 'stable_reason_raw_error'
  | 'visible_lag_reason_control'
  | 'visible_lag_reason_raw_error'
  | 'schema_reason_control'
  | 'schema_reason_raw_error';

export interface SpeechmaticsRawShape {
  vendorShape: 'speechmatics';
  partial: {
    messageType: 'AddPartialTranscript';
    words: Array<{
      textToken: string;
      startMs: number;
      endMs: number;
      speakerLabel: string;
    }>;
  };
  final: {
    messageType: 'AddTranscript';
    words: Array<{
      textToken: string;
      startMs: number;
      endMs: number;
      speakerLabel: string;
    }>;
  };
}

export interface SonioxRawShape {
  vendorShape: 'soniox';
  response: {
    tokens: Array<{
      textToken: string;
      isFinal: boolean;
      speakerLabel: string;
    }>;
  };
}

export interface ElevenLabsRawShape {
  vendorShape: 'elevenlabs';
  partial: {
    messageType: 'partial_transcript';
    textToken: string;
  };
  committed: {
    messageType: 'committed_transcript_with_timestamps';
    words: Array<{
      textToken: string;
      startMs: number;
      endMs: number;
    }>;
  };
  boundary: {
    kind: 'local_acoustic_timeline';
    speakerLabel: null;
  };
}

export type ProviderRawShape = SpeechmaticsRawShape | SonioxRawShape | ElevenLabsRawShape;

export interface ProviderShapedStimulus {
  partialEvent: 'AddPartialTranscript' | 'token_array' | 'partial_transcript';
  finalEvent: 'AddTranscript' | 'final_token_run' | 'committed_transcript_with_timestamps';
  boundaryEvidence: 'word_speaker_span' | 'token_speaker_change' | 'local_acoustic_timeline';
  rawLabelsByEpoch: readonly [string | null, string | null];
  rawShape: ProviderRawShape;
}

const PROVIDER_SHAPE_EXPECTATIONS = {
  speechmatics: {
    partialEvent: 'AddPartialTranscript',
    finalEvent: 'AddTranscript',
    boundaryEvidence: 'word_speaker_span',
    rawLabelsByEpoch: ['</script>\nsm-speaker-7', '</script>\nsm-speaker-7'],
    rawShape: {
      vendorShape: 'speechmatics',
      partial: {
        messageType: 'AddPartialTranscript',
        words: [
          {
            textToken: 'w0001',
            startMs: 0,
            endMs: 400,
            speakerLabel: '</script>\nsm-speaker-7',
          },
        ],
      },
      final: {
        messageType: 'AddTranscript',
        words: [
          {
            textToken: 'w0001',
            startMs: 0,
            endMs: 800,
            speakerLabel: '</script>\nsm-speaker-7',
          },
        ],
      },
    },
  },
  soniox: {
    partialEvent: 'token_array',
    finalEvent: 'final_token_run',
    boundaryEvidence: 'token_speaker_change',
    rawLabelsByEpoch: ['7\u0000<fin>', '7\u0000<fin>'],
    rawShape: {
      vendorShape: 'soniox',
      response: {
        tokens: [
          { textToken: 'w0001', isFinal: false, speakerLabel: '7\u0000<fin>' },
          { textToken: 'w0001', isFinal: true, speakerLabel: '7\u0000<fin>' },
          { textToken: 'w0002', isFinal: true, speakerLabel: '8\u0000<fin>' },
        ],
      },
    },
  },
  elevenlabs: {
    partialEvent: 'partial_transcript',
    finalEvent: 'committed_transcript_with_timestamps',
    boundaryEvidence: 'local_acoustic_timeline',
    rawLabelsByEpoch: [null, null],
    rawShape: {
      vendorShape: 'elevenlabs',
      partial: { messageType: 'partial_transcript', textToken: 'w0001' },
      committed: {
        messageType: 'committed_transcript_with_timestamps',
        words: [{ textToken: 'w0001', startMs: 0, endMs: 800 }],
      },
      boundary: { kind: 'local_acoustic_timeline', speakerLabel: null },
    },
  },
} as const satisfies Readonly<Record<MeetingVendor, ProviderShapedStimulus>>;

const FORBIDDEN_RAW_COMPONENTS = Object.freeze([
  '</script>\nsm-speaker-7',
  '</script>',
  'sm-speaker-7',
  '7\u0000<fin>',
  '\u0000',
  '<fin>',
]);

export interface AcceptanceTruthTurn {
  turnToken: string;
  canonicalOwner: string | null;
  startMs: number;
  endMs: number;
  textTokens: string[];
  asrRecalled: boolean;
  isInterjection: boolean;
}

export interface AcceptanceLine {
  rowToken: string;
  turnKey: string;
  canonicalOwner: string | null;
  displayNameToken: string;
  startMs: number;
  endMs: number;
  textTokens: string[];
  truthTurnTokens: string[];
}

export interface AcceptanceLedgerEvent {
  sequence: number;
  kind: 'partial' | 'final' | 'attribution' | 'barrier';
  rowToken?: string;
  turnKey?: string;
  ownerToken?: string;
  providerEvidenceToken?: string;
  textTokens?: string[];
}

export interface AcceptanceLineSnapshot {
  rowToken: string;
  turnKey: string;
  canonicalOwner: string | null;
  startMs: number;
  endMs: number;
  textTokens: string[];
}

export interface AcceptanceMembershipSnapshot {
  phase: 'before_late_attribution' | 'terminal';
  lines: AcceptanceLineSnapshot[];
}

export interface AcceptanceReconnectEpoch {
  epochToken: string;
  evidenceToken: string;
  turnKey: string;
}

export interface AcceptanceTurnProjection {
  turnKey: string;
  canonicalOwner: string | null;
  textTokens: string[];
}

export interface AcceptanceParagraphProjection {
  canonicalOwner: string | null;
  displayNameToken: string;
  turnKeys: string[];
}

export interface AcceptancePublicProjection {
  events: AcceptanceLedgerEvent[];
  lines: AcceptanceLine[];
  paragraphs: AcceptanceParagraphProjection[];
  screen: AcceptanceTurnProjection[];
  saved: AcceptanceTurnProjection[];
  txt: AcceptanceParagraphProjection[];
  markdown: AcceptanceParagraphProjection[];
  srt: AcceptanceTurnProjection[];
  json: AcceptanceTurnProjection[];
  recap: AcceptanceTurnProjection[];
}

export interface CrossVendorAcceptanceFixture {
  vendor: MeetingVendor;
  providerShape: ProviderShapedStimulus;
  schema:
    | { version: 1 }
    | {
        version: 2;
        boundaryPipeline: null;
        boundaryPipelineCapability: EvidenceCapability;
      };
  capabilities: {
    stableTurnMembership: EvidenceCapability;
    visiblePartialPaintLatency: EvidenceCapability & {
      status: 'measured' | 'unmeasured';
      p99Ms?: number;
      numerator?: number;
      denominator?: number;
      sampleCount?: number;
    };
  };
  truthTurns: AcceptanceTruthTurn[];
  membershipSnapshots: AcceptanceMembershipSnapshot[];
  reconnectEpochs: AcceptanceReconnectEpoch[];
  publicProjection: AcceptancePublicProjection;
}

export type AcceptanceCheckName =
  | 'provider_shape'
  | 'schema_compatibility'
  | 'evidence_contract'
  | 'row_purity'
  | 'interjection_own_row'
  | 'stable_membership'
  | 'turn_continuity'
  | 'late_attribution'
  | 'raw_label_privacy'
  | 'reconnect_isolation'
  | 'unknown_boundary'
  | 'partial_final_terminal'
  | 'paragraph_projection'
  | 'export_recap_parity'
  | 'visible_lag_capability';

export interface CrossVendorAcceptanceCheck {
  status: 'pass' | 'fail' | 'unmeasured';
  numerator?: number;
  denominator?: number;
  reason: string;
}

export interface CrossVendorAcceptanceScore {
  verdict: 'pass' | 'fail';
  checks: Record<AcceptanceCheckName, CrossVendorAcceptanceCheck>;
  failedChecks: AcceptanceCheckName[];
}

const turnKey = (suffix: number): string => `turn-${suffix.toString(16).padStart(32, '0')}`;
const truthTurnToken = (suffix: number): string => `t${suffix.toString().padStart(4, '0')}`;
const wordToken = (suffix: number): string => `w${suffix.toString().padStart(4, '0')}`;
const rowToken = (suffix: number): string => `r${suffix.toString().padStart(4, '0')}`;

function providerShape(vendor: MeetingVendor): ProviderShapedStimulus {
  if (vendor === 'speechmatics') {
    return {
      partialEvent: 'AddPartialTranscript',
      finalEvent: 'AddTranscript',
      boundaryEvidence: 'word_speaker_span',
      rawLabelsByEpoch: ['</script>\nsm-speaker-7', '</script>\nsm-speaker-7'],
      rawShape: {
        vendorShape: 'speechmatics',
        partial: {
          messageType: 'AddPartialTranscript',
          words: [
            {
              textToken: 'w0001',
              startMs: 0,
              endMs: 400,
              speakerLabel: '</script>\nsm-speaker-7',
            },
          ],
        },
        final: {
          messageType: 'AddTranscript',
          words: [
            {
              textToken: 'w0001',
              startMs: 0,
              endMs: 800,
              speakerLabel: '</script>\nsm-speaker-7',
            },
          ],
        },
      },
    };
  }
  if (vendor === 'soniox') {
    return {
      partialEvent: 'token_array',
      finalEvent: 'final_token_run',
      boundaryEvidence: 'token_speaker_change',
      rawLabelsByEpoch: ['7\u0000<fin>', '7\u0000<fin>'],
      rawShape: {
        vendorShape: 'soniox',
        response: {
          tokens: [
            { textToken: 'w0001', isFinal: false, speakerLabel: '7\u0000<fin>' },
            { textToken: 'w0001', isFinal: true, speakerLabel: '7\u0000<fin>' },
            { textToken: 'w0002', isFinal: true, speakerLabel: '8\u0000<fin>' },
          ],
        },
      },
    };
  }
  return {
    partialEvent: 'partial_transcript',
    finalEvent: 'committed_transcript_with_timestamps',
    boundaryEvidence: 'local_acoustic_timeline',
    rawLabelsByEpoch: [null, null],
    rawShape: {
      vendorShape: 'elevenlabs',
      partial: { messageType: 'partial_transcript', textToken: 'w0001' },
      committed: {
        messageType: 'committed_transcript_with_timestamps',
        words: [{ textToken: 'w0001', startMs: 0, endMs: 800 }],
      },
      boundary: { kind: 'local_acoustic_timeline', speakerLabel: null },
    },
  };
}

function truthTurns(): AcceptanceTruthTurn[] {
  const owners = ['o0001', 'o0001', 'o0002', 'o0001', 'o0001', null, 'o0001', 'o0003'];
  const starts = [0, 900, 2_100, 3_600, 4_800, 5_900, 6_800, 8_000];
  const ends = [800, 2_000, 3_500, 4_700, 5_800, 6_700, 7_900, 9_000];
  return owners.map((owner, index) => ({
    turnToken: truthTurnToken(index + 1),
    canonicalOwner: owner,
    startMs: starts[index] as number,
    endMs: ends[index] as number,
    textTokens: [wordToken(index + 1)],
    asrRecalled: true,
    isInterjection: index === 2,
  }));
}

function linesFromTruth(turns: AcceptanceTruthTurn[]): AcceptanceLine[] {
  return turns.map((turn, index) => ({
    rowToken: rowToken(index + 1),
    turnKey: turnKey(index + 1),
    canonicalOwner: turn.canonicalOwner,
    displayNameToken:
      turn.canonicalOwner === 'o0001' || turn.canonicalOwner === 'o0003'
        ? 'display-a'
        : `display-${turn.canonicalOwner}`,
    startMs: turn.startMs,
    endMs: turn.endMs,
    textTokens: [...turn.textTokens],
    truthTurnTokens: [turn.turnToken],
  }));
}

function turnProjection(lines: AcceptanceLine[]): AcceptanceTurnProjection[] {
  return lines.map((line) => ({
    turnKey: line.turnKey,
    canonicalOwner: line.canonicalOwner,
    textTokens: [...line.textTokens],
  }));
}

function paragraphProjection(lines: AcceptanceLine[]): AcceptanceParagraphProjection[] {
  const paragraphs: AcceptanceParagraphProjection[] = [];
  for (const line of lines) {
    const previous = paragraphs.at(-1);
    if (
      previous &&
      line.canonicalOwner !== null &&
      previous.canonicalOwner === line.canonicalOwner
    ) {
      previous.turnKeys.push(line.turnKey);
    } else {
      paragraphs.push({
        canonicalOwner: line.canonicalOwner,
        displayNameToken: line.displayNameToken,
        turnKeys: [line.turnKey],
      });
    }
  }
  return paragraphs;
}

function replaceFirstDisplayToken(
  fixture: CrossVendorAcceptanceFixture,
  displayNameToken: string
): void {
  (fixture.publicProjection.lines[0] as AcceptanceLine).displayNameToken = displayNameToken;
  fixture.publicProjection.paragraphs = paragraphProjection(fixture.publicProjection.lines);
  fixture.publicProjection.txt = paragraphProjection(fixture.publicProjection.lines);
  fixture.publicProjection.markdown = paragraphProjection(fixture.publicProjection.lines);
}

function renumberEvents(events: AcceptanceLedgerEvent[]): void {
  events.forEach((event, index) => {
    event.sequence = index;
  });
}

function lineSnapshot(
  line: AcceptanceLine,
  canonicalOwner = line.canonicalOwner
): AcceptanceLineSnapshot {
  return {
    rowToken: line.rowToken,
    turnKey: line.turnKey,
    canonicalOwner,
    startMs: line.startMs,
    endMs: line.endMs,
    textTokens: [...line.textTokens],
  };
}

function publicProjection(lines: AcceptanceLine[]): AcceptancePublicProjection {
  const turns = turnProjection(lines);
  const paragraphs = paragraphProjection(lines);
  const finalLine = lines[6] as AcceptanceLine;
  const events: AcceptanceLedgerEvent[] = [
    {
      sequence: 0,
      kind: 'partial',
      rowToken: finalLine.rowToken,
      turnKey: finalLine.turnKey,
      providerEvidenceToken: 'p0001',
      textTokens: [...finalLine.textTokens],
    },
    ...lines.map((line, index) => ({
      sequence: index + 1,
      kind: 'final' as const,
      rowToken: line.rowToken,
      turnKey: line.turnKey,
      ...(line.canonicalOwner === null ? {} : { ownerToken: line.canonicalOwner }),
      providerEvidenceToken: index < 4 ? 'p0001' : 'p0002',
      textTokens: [...line.textTokens],
    })),
    {
      sequence: lines.length + 1,
      kind: 'attribution',
      rowToken: (lines[4] as AcceptanceLine).rowToken,
      turnKey: (lines[4] as AcceptanceLine).turnKey,
      ownerToken: 'o0001',
    },
    { sequence: lines.length + 2, kind: 'barrier' },
  ];
  return {
    events,
    lines,
    paragraphs,
    screen: turns,
    saved: turnProjection(lines),
    txt: paragraphProjection(lines),
    markdown: paragraphProjection(lines),
    srt: turnProjection(lines),
    json: turnProjection(lines),
    recap: turnProjection(lines),
  };
}

function applyDefect(
  fixture: CrossVendorAcceptanceFixture,
  defect: CrossVendorAcceptanceDefect
): void {
  const lines = fixture.publicProjection.lines;
  switch (defect) {
    case 'cross_speaker_row': {
      const first = lines[0] as AcceptanceLine;
      const interjection = lines[2] as AcceptanceLine;
      first.textTokens.push(...interjection.textTokens);
      first.truthTurnTokens.push(...interjection.truthTurnTokens);
      fixture.publicProjection.screen = turnProjection(lines);
      break;
    }
    case 'interjection_absorbed': {
      const first = lines[0] as AcceptanceLine;
      const interjection = lines[2] as AcceptanceLine;
      first.textTokens.push(...interjection.textTokens);
      first.truthTurnTokens.push(...interjection.truthTurnTokens);
      lines.splice(2, 1);
      break;
    }
    case 'interjection_denominator_missing':
      (fixture.truthTurns[2] as AcceptanceTruthTurn).asrRecalled = false;
      break;
    case 'stable_membership_unmeasured':
      fixture.capabilities.stableTurnMembership = {
        measurable: false,
        reason: 'stable membership absent',
      };
      break;
    case 'invalid_turn_key':
      (lines[1] as AcceptanceLine).turnKey = 'provider-7';
      break;
    case 'late_attribution_rekeys':
      (
        fixture.membershipSnapshots[1]?.lines.find(
          (line) => line.rowToken === (lines[4] as AcceptanceLine).rowToken
        ) as AcceptanceLineSnapshot
      ).turnKey = turnKey(99);
      break;
    case 'raw_label_leak':
      (
        fixture.publicProjection.events.find(
          (event) => event.kind === 'final'
        ) as AcceptanceLedgerEvent
      ).providerEvidenceToken = fixture.providerShape.rawLabelsByEpoch[0] ?? 'raw-speaker-none';
      break;
    case 'reconnect_scope_reused':
      (fixture.reconnectEpochs[1] as AcceptanceReconnectEpoch).evidenceToken = (
        fixture.reconnectEpochs[0] as AcceptanceReconnectEpoch
      ).evidenceToken;
      break;
    case 'unknown_boundary_absorbed':
      (lines[5] as AcceptanceLine).canonicalOwner = 'o0001';
      break;
    case 'partial_final_reflow':
      (
        fixture.publicProjection.events.find(
          (event) => event.kind === 'partial'
        ) as AcceptanceLedgerEvent
      ).turnKey = turnKey(90);
      break;
    case 'post_terminal_event':
      fixture.publicProjection.events.push({
        sequence: fixture.publicProjection.events.length,
        kind: 'final',
        rowToken: rowToken(9),
        turnKey: turnKey(9),
        ownerToken: 'o0001',
        providerEvidenceToken: 'p0002',
        textTokens: [wordToken(9)],
      });
      break;
    // One person's unbroken turn arriving as two rows — the defect the owner
    // has reported twice and no gate here could see. Both halves stay perfectly
    // pure and the whole projection is rebuilt from them, so every other check
    // still passes: that is the point. Only a check that counts rows per turn
    // can fail this fixture.
    case 'continuous_turn_split': {
      const projection = fixture.publicProjection;
      const lines = projection.lines;
      const whole = lines[1] as AcceptanceLine;
      // Every settled row keeps the row token, key, span and text it already
      // had, so no snapshot, bijection, paragraph or export comparison notices
      // anything. The turn is simply on screen twice.
      const second: AcceptanceLine = {
        ...whole,
        rowToken: rowToken(90),
        turnKey: turnKey(90),
        textTokens: [...whole.textTokens],
        truthTurnTokens: [...whole.truthTurnTokens],
      };
      lines.splice(2, 0, second);
      const events = projection.events;
      const firstHalf = events.findIndex(
        (event) => event.kind === 'final' && event.rowToken === whole.rowToken
      );
      const template = events[firstHalf] as AcceptanceLedgerEvent;
      events.splice(firstHalf + 1, 0, {
        ...template,
        rowToken: second.rowToken,
        turnKey: second.turnKey,
        textTokens: [...(template.textTokens ?? [])],
      });
      events.forEach((event, index) => {
        event.sequence = index;
      });
      projection.paragraphs = paragraphProjection(lines);
      projection.txt = paragraphProjection(lines);
      projection.markdown = paragraphProjection(lines);
      projection.screen = turnProjection(lines);
      projection.saved = turnProjection(lines);
      projection.srt = turnProjection(lines);
      projection.json = turnProjection(lines);
      projection.recap = turnProjection(lines);
      break;
    }
    case 'paragraph_projection_split': {
      const first = fixture.publicProjection.paragraphs[0] as AcceptanceParagraphProjection;
      const split = first.turnKeys.pop() as string;
      fixture.publicProjection.paragraphs.splice(1, 0, {
        canonicalOwner: first.canonicalOwner,
        displayNameToken: first.displayNameToken,
        turnKeys: [split],
      });
      break;
    }
    case 'paragraph_projection_name_merge': {
      const paragraphs = fixture.publicProjection.paragraphs;
      const last = paragraphs.pop() as AcceptanceParagraphProjection;
      (paragraphs.at(-1) as AcceptanceParagraphProjection).turnKeys.push(...last.turnKeys);
      break;
    }
    case 'export_recap_divergence':
      fixture.publicProjection.recap.pop();
      break;
    case 'lag_missing_as_zero':
      fixture.capabilities.visiblePartialPaintLatency = {
        status: 'measured',
        measurable: true,
        reason: 'missing evidence classified as zero',
        p99Ms: 0,
      };
      break;
    case 'duplicate_final_omits_row': {
      const events = fixture.publicProjection.events;
      const original = events.find(
        (event) => event.kind === 'final' && event.rowToken === rowToken(1)
      ) as AcceptanceLedgerEvent;
      const omittedIndex = events.findIndex(
        (event) => event.kind === 'final' && event.rowToken === rowToken(2)
      );
      events[omittedIndex] = {
        ...original,
        sequence: (events[omittedIndex] as AcceptanceLedgerEvent).sequence,
        textTokens: [...(original.textTokens as string[])],
      };
      break;
    }
    case 'final_text_drift':
      (
        fixture.publicProjection.events.find(
          (event) => event.kind === 'final' && event.rowToken === rowToken(2)
        ) as AcceptanceLedgerEvent
      ).textTokens = [wordToken(9999)];
      break;
    case 'final_order_swapped': {
      const events = fixture.publicProjection.events;
      const firstIndex = events.findIndex(
        (event) => event.kind === 'final' && event.rowToken === rowToken(1)
      );
      const secondIndex = events.findIndex(
        (event) => event.kind === 'final' && event.rowToken === rowToken(2)
      );
      const first = events[firstIndex] as AcceptanceLedgerEvent;
      const second = events[secondIndex] as AcceptanceLedgerEvent;
      events[firstIndex] = { ...second, sequence: first.sequence };
      events[secondIndex] = { ...first, sequence: second.sequence };
      break;
    }
    case 'missing_attribution_event': {
      const events = fixture.publicProjection.events;
      const index = events.findIndex((event) => event.kind === 'attribution');
      events.splice(index, 1);
      renumberEvents(events);
      break;
    }
    case 'mismatched_attribution_event':
      (
        fixture.publicProjection.events.find(
          (event) => event.kind === 'attribution'
        ) as AcceptanceLedgerEvent
      ).ownerToken = 'o0002';
      break;
    case 'misordered_attribution_event': {
      const events = fixture.publicProjection.events;
      const attributionIndex = events.findIndex((event) => event.kind === 'attribution');
      const [attribution] = events.splice(attributionIndex, 1);
      const targetFinalIndex = events.findIndex(
        (event) => event.kind === 'final' && event.rowToken === attribution?.rowToken
      );
      events.splice(targetFinalIndex, 0, attribution as AcceptanceLedgerEvent);
      renumberEvents(events);
      break;
    }
    case 'control_token_only_leak':
      replaceFirstDisplayToken(fixture, '<fin>');
      break;
    case 'original_hostile_label_leak_after_source_change': {
      const original = fixture.providerShape.rawLabelsByEpoch[0];
      fixture.providerShape.rawLabelsByEpoch = ['safe-label', 'safe-label'];
      replaceFirstDisplayToken(fixture, original ?? 'raw-label-none');
      break;
    }
    case 'credential_shaped_public_token':
      replaceFirstDisplayToken(fixture, `${['s', 'k'].join('')}-${'x'.repeat(48)}`);
      break;
    case 'path_shaped_public_token':
      replaceFirstDisplayToken(
        fixture,
        [String.fromCharCode(47), 'tmp', 'private-meeting.json'].join(String.fromCharCode(47))
      );
      break;
    case 'raw_error_public_token':
      replaceFirstDisplayToken(fixture, 'provider error: authorization header rejected');
      break;
    case 'out_of_grammar_public_token':
      replaceFirstDisplayToken(fixture, 'display token with spaces');
      break;
    case 'schema_v3':
      (fixture.schema as { version: number }).version = 3;
      break;
    case 'schema_extra_key':
      (fixture.schema as unknown as Record<string, unknown>).debug = true;
      break;
    case 'public_extra_key':
      (fixture.publicProjection as unknown as Record<string, unknown>).debug = true;
      break;
    case 'nan_time':
      (fixture.truthTurns[0] as AcceptanceTruthTurn).startMs = Number.NaN;
      break;
    case 'unsafe_integer_time':
      (fixture.truthTurns[0] as AcceptanceTruthTurn).startMs = Number.MAX_SAFE_INTEGER + 1;
      break;
    case 'negative_time':
      (fixture.truthTurns[0] as AcceptanceTruthTurn).startMs = -1;
      break;
    case 'reversed_time':
      (fixture.truthTurns[0] as AcceptanceTruthTurn).startMs = 801;
      break;
    case 'out_of_range_time':
      (fixture.truthTurns[0] as AcceptanceTruthTurn).endMs = 86_400_001;
      break;
    case 'negative_count':
      fixture.capabilities.visiblePartialPaintLatency.sampleCount = -1;
      break;
    case 'unsafe_count':
      fixture.capabilities.visiblePartialPaintLatency.sampleCount = Number.MAX_SAFE_INTEGER + 1;
      break;
    case 'out_of_range_count':
      while (fixture.truthTurns.length <= 64) {
        const index = fixture.truthTurns.length + 1;
        fixture.truthTurns.push({
          turnToken: truthTurnToken(index),
          canonicalOwner: 'o0004',
          startMs: 10_000,
          endMs: 10_100,
          textTokens: [wordToken(index)],
          asrRecalled: true,
          isInterjection: false,
        });
      }
      break;
    case 'unmeasured_lag_has_measurements':
      fixture.capabilities.visiblePartialPaintLatency.numerator = 0;
      fixture.capabilities.visiblePartialPaintLatency.denominator = 0;
      break;
    case 'bad_speechmatics_shape':
      if (fixture.providerShape.rawShape.vendorShape === 'speechmatics') {
        (fixture.providerShape.rawShape.partial as { messageType: string }).messageType =
          'AddTranscript';
      }
      break;
    case 'bad_soniox_shape':
      if (fixture.providerShape.rawShape.vendorShape === 'soniox') {
        (
          fixture.providerShape.rawShape.response
            .tokens[0] as SonioxRawShape['response']['tokens'][0]
        ).isFinal = true;
      }
      break;
    case 'bad_elevenlabs_shape':
      if (fixture.providerShape.rawShape.vendorShape === 'elevenlabs') {
        (fixture.providerShape.rawShape.committed as { messageType: string }).messageType =
          'partial_transcript';
      }
      break;
    case 'stable_reason_control':
      fixture.capabilities.stableTurnMembership.reason = '<fin>';
      break;
    case 'stable_reason_raw_error':
      fixture.capabilities.stableTurnMembership.reason =
        'provider error: authorization header rejected';
      break;
    case 'visible_lag_reason_control':
      fixture.capabilities.visiblePartialPaintLatency.reason = '<fin>';
      break;
    case 'visible_lag_reason_raw_error':
      fixture.capabilities.visiblePartialPaintLatency.reason =
        'provider error: authorization header rejected';
      break;
    case 'schema_reason_control':
      if (fixture.schema.version === 2) {
        fixture.schema.boundaryPipelineCapability.reason = '<fin>';
      }
      break;
    case 'schema_reason_raw_error':
      if (fixture.schema.version === 2) {
        fixture.schema.boundaryPipelineCapability.reason =
          'provider error: authorization header rejected';
      }
      break;
  }
}

export function createCrossVendorAcceptanceFixture(
  vendor: MeetingVendor,
  options: { schemaVersion?: 1 | 2; defect?: CrossVendorAcceptanceDefect } = {}
): CrossVendorAcceptanceFixture {
  const turns = truthTurns();
  const lines = linesFromTruth(turns);
  const before = lines.map((line) =>
    line.rowToken === rowToken(5) ? lineSnapshot(line, null) : lineSnapshot(line)
  );
  const fixture: CrossVendorAcceptanceFixture = {
    vendor,
    providerShape: providerShape(vendor),
    schema:
      options.schemaVersion === 1
        ? { version: 1 }
        : {
            version: 2,
            boundaryPipeline: null,
            boundaryPipelineCapability: {
              measurable: false,
              reason: 'offline fixture does not measure native Soniox boundary counters',
            },
          },
    capabilities: {
      stableTurnMembership: { measurable: true, reason: 'synthetic terminal membership ledger' },
      visiblePartialPaintLatency: {
        status: 'unmeasured',
        measurable: false,
        reason: 'offline fixture has no Tauri receipt, DOM patch or paint clock',
      },
    },
    truthTurns: turns,
    membershipSnapshots: [
      { phase: 'before_late_attribution', lines: before },
      { phase: 'terminal', lines: lines.map((line) => lineSnapshot(line)) },
    ],
    reconnectEpochs: [
      { epochToken: 'e0001', evidenceToken: 'p0001', turnKey: turnKey(1) },
      { epochToken: 'e0002', evidenceToken: 'p0002', turnKey: turnKey(5) },
    ],
    publicProjection: publicProjection(lines),
  };
  if (options.defect) applyDefect(fixture, options.defect);
  return fixture;
}

function pass(
  reason: string,
  numerator?: number,
  denominator?: number
): CrossVendorAcceptanceCheck {
  return {
    status: 'pass',
    reason,
    ...(numerator === undefined ? {} : { numerator }),
    ...(denominator === undefined ? {} : { denominator }),
  };
}

function fail(
  reason: string,
  numerator?: number,
  denominator?: number
): CrossVendorAcceptanceCheck {
  return {
    status: 'fail',
    reason,
    ...(numerator === undefined ? {} : { numerator }),
    ...(denominator === undefined ? {} : { denominator }),
  };
}

function sameJson(left: unknown, right: unknown): boolean {
  return JSON.stringify(left) === JSON.stringify(right);
}

const MAX_FIXTURE_ITEMS = 64;
const MAX_LEDGER_EVENTS = 256;
const MAX_FIXTURE_TIME_MS = 86_400_000;
const TRUTH_TOKEN = /^t\d{4}$/;
const WORD_TOKEN = /^w\d{4}$/;
const ROW_TOKEN = /^r\d{4}$/;
const OWNER_TOKEN = /^o\d{4}$/;
const DISPLAY_TOKEN = /^display-(?:[a-z]|null|o\d{4})$/;
const EVIDENCE_TOKEN = /^p\d{4}$/;
const EPOCH_TOKEN = /^e\d{4}$/;
const STABLE_MEMBERSHIP_REASONS = Object.freeze([
  'synthetic terminal membership ledger',
  'stable membership absent',
] as const);
const VISIBLE_LAG_REASONS = Object.freeze([
  'offline fixture has no Tauri receipt, DOM patch or paint clock',
  'missing evidence classified as zero',
] as const);
const SCHEMA_BOUNDARY_REASONS = Object.freeze([
  'offline fixture does not measure native Soniox boundary counters',
] as const);

function hasExactKeys(value: unknown, keys: readonly string[]): boolean {
  if (!value || typeof value !== 'object' || Array.isArray(value)) return false;
  const observed = Object.keys(value).sort();
  const expected = [...keys].sort();
  return sameJson(observed, expected);
}

function isBoundedArray(
  value: unknown,
  minimum = 1,
  maximum = MAX_FIXTURE_ITEMS
): value is unknown[] {
  return Array.isArray(value) && value.length >= minimum && value.length <= maximum;
}

function isSafeIntegerInRange(value: unknown, minimum: number, maximum: number): value is number {
  return (
    typeof value === 'number' && Number.isSafeInteger(value) && value >= minimum && value <= maximum
  );
}

function isValidSpan(startMs: unknown, endMs: unknown): boolean {
  return (
    isSafeIntegerInRange(startMs, 0, MAX_FIXTURE_TIME_MS) &&
    isSafeIntegerInRange(endMs, 0, MAX_FIXTURE_TIME_MS) &&
    startMs < endMs
  );
}

function isAllowedReason(value: unknown, allowed: readonly string[]): value is string {
  return typeof value === 'string' && allowed.includes(value);
}

function reasonChannelsAreContentFree(fixture: CrossVendorAcceptanceFixture): boolean {
  const schemaReasonIsAllowed =
    fixture.schema.version === 1 ||
    (fixture.schema.version === 2 &&
      isAllowedReason(fixture.schema.boundaryPipelineCapability.reason, SCHEMA_BOUNDARY_REASONS));
  return (
    isAllowedReason(fixture.capabilities.stableTurnMembership.reason, STABLE_MEMBERSHIP_REASONS) &&
    isAllowedReason(fixture.capabilities.visiblePartialPaintLatency.reason, VISIBLE_LAG_REASONS) &&
    schemaReasonIsAllowed
  );
}

function isOwnerToken(value: unknown): value is string | null {
  return value === null || (typeof value === 'string' && OWNER_TOKEN.test(value));
}

function areTokens(value: unknown, grammar: RegExp): value is string[] {
  return (
    isBoundedArray(value) &&
    value.every((token) => typeof token === 'string' && grammar.test(token))
  );
}

function isTurnProjection(value: unknown): value is AcceptanceTurnProjection {
  if (!hasExactKeys(value, ['turnKey', 'canonicalOwner', 'textTokens'])) return false;
  const projection = value as AcceptanceTurnProjection;
  return (
    VALID_TURN_KEY.test(projection.turnKey) &&
    isOwnerToken(projection.canonicalOwner) &&
    areTokens(projection.textTokens, WORD_TOKEN)
  );
}

function isParagraphProjection(value: unknown): value is AcceptanceParagraphProjection {
  if (!hasExactKeys(value, ['canonicalOwner', 'displayNameToken', 'turnKeys'])) return false;
  const paragraph = value as AcceptanceParagraphProjection;
  return (
    isOwnerToken(paragraph.canonicalOwner) &&
    DISPLAY_TOKEN.test(paragraph.displayNameToken) &&
    areTokens(paragraph.turnKeys, VALID_TURN_KEY)
  );
}

function isLine(value: unknown): value is AcceptanceLine {
  if (
    !hasExactKeys(value, [
      'rowToken',
      'turnKey',
      'canonicalOwner',
      'displayNameToken',
      'startMs',
      'endMs',
      'textTokens',
      'truthTurnTokens',
    ])
  ) {
    return false;
  }
  const line = value as AcceptanceLine;
  return (
    ROW_TOKEN.test(line.rowToken) &&
    VALID_TURN_KEY.test(line.turnKey) &&
    isOwnerToken(line.canonicalOwner) &&
    DISPLAY_TOKEN.test(line.displayNameToken) &&
    isValidSpan(line.startMs, line.endMs) &&
    areTokens(line.textTokens, WORD_TOKEN) &&
    areTokens(line.truthTurnTokens, TRUTH_TOKEN)
  );
}

function isSnapshotLine(value: unknown): value is AcceptanceLineSnapshot {
  if (
    !hasExactKeys(value, [
      'rowToken',
      'turnKey',
      'canonicalOwner',
      'startMs',
      'endMs',
      'textTokens',
    ])
  ) {
    return false;
  }
  const line = value as AcceptanceLineSnapshot;
  return (
    ROW_TOKEN.test(line.rowToken) &&
    VALID_TURN_KEY.test(line.turnKey) &&
    isOwnerToken(line.canonicalOwner) &&
    isValidSpan(line.startMs, line.endMs) &&
    areTokens(line.textTokens, WORD_TOKEN)
  );
}

function isLedgerEvent(value: unknown, index: number): value is AcceptanceLedgerEvent {
  if (!value || typeof value !== 'object') return false;
  const event = value as AcceptanceLedgerEvent;
  if (!isSafeIntegerInRange(event.sequence, 0, MAX_LEDGER_EVENTS - 1) || event.sequence !== index) {
    return false;
  }
  if (event.kind === 'barrier') return hasExactKeys(event, ['sequence', 'kind']);
  if (event.kind === 'attribution') {
    return (
      hasExactKeys(event, ['sequence', 'kind', 'rowToken', 'turnKey', 'ownerToken']) &&
      typeof event.rowToken === 'string' &&
      ROW_TOKEN.test(event.rowToken) &&
      typeof event.turnKey === 'string' &&
      VALID_TURN_KEY.test(event.turnKey) &&
      typeof event.ownerToken === 'string' &&
      OWNER_TOKEN.test(event.ownerToken)
    );
  }
  if (event.kind !== 'partial' && event.kind !== 'final') return false;
  const required = [
    'sequence',
    'kind',
    'rowToken',
    'turnKey',
    'providerEvidenceToken',
    'textTokens',
  ];
  const keys = event.ownerToken === undefined ? required : [...required, 'ownerToken'];
  return (
    hasExactKeys(event, keys) &&
    typeof event.rowToken === 'string' &&
    ROW_TOKEN.test(event.rowToken) &&
    typeof event.turnKey === 'string' &&
    VALID_TURN_KEY.test(event.turnKey) &&
    typeof event.providerEvidenceToken === 'string' &&
    EVIDENCE_TOKEN.test(event.providerEvidenceToken) &&
    areTokens(event.textTokens, WORD_TOKEN) &&
    (event.ownerToken === undefined || OWNER_TOKEN.test(event.ownerToken))
  );
}

function publicTokensAreOpaque(fixture: CrossVendorAcceptanceFixture): boolean {
  const projection = fixture.publicProjection;
  if (!isBoundedArray(projection.lines) || !projection.lines.every(isLine)) return false;
  if (
    !isBoundedArray(projection.events, 1, MAX_LEDGER_EVENTS) ||
    !projection.events.every(isLedgerEvent)
  ) {
    return false;
  }
  const turnConsumers = [
    projection.screen,
    projection.saved,
    projection.srt,
    projection.json,
    projection.recap,
  ];
  const paragraphConsumers = [projection.paragraphs, projection.txt, projection.markdown];
  return (
    turnConsumers.every(
      (consumer) => isBoundedArray(consumer) && consumer.every(isTurnProjection)
    ) &&
    paragraphConsumers.every(
      (consumer) => isBoundedArray(consumer) && consumer.every(isParagraphProjection)
    ) &&
    isBoundedArray(fixture.membershipSnapshots, 2, 2) &&
    fixture.membershipSnapshots.every(
      (snapshot) => isBoundedArray(snapshot.lines) && snapshot.lines.every(isSnapshotLine)
    ) &&
    isBoundedArray(fixture.reconnectEpochs, 2, 2) &&
    fixture.reconnectEpochs.every(
      (epoch) =>
        EPOCH_TOKEN.test(epoch.epochToken) &&
        EVIDENCE_TOKEN.test(epoch.evidenceToken) &&
        VALID_TURN_KEY.test(epoch.turnKey)
    )
  );
}

function scoreEvidenceContract(fixture: CrossVendorAcceptanceFixture): CrossVendorAcceptanceCheck {
  if (
    !hasExactKeys(fixture, [
      'vendor',
      'providerShape',
      'schema',
      'capabilities',
      'truthTurns',
      'membershipSnapshots',
      'reconnectEpochs',
      'publicProjection',
    ]) ||
    !CROSS_VENDOR_LIVE_ACCEPTANCE_VENDORS.includes(fixture.vendor) ||
    !hasExactKeys(fixture.providerShape, [
      'partialEvent',
      'finalEvent',
      'boundaryEvidence',
      'rawLabelsByEpoch',
      'rawShape',
    ]) ||
    !hasExactKeys(fixture.capabilities, ['stableTurnMembership', 'visiblePartialPaintLatency']) ||
    !hasExactKeys(fixture.capabilities.stableTurnMembership, ['measurable', 'reason']) ||
    typeof fixture.capabilities.stableTurnMembership.measurable !== 'boolean' ||
    !isAllowedReason(fixture.capabilities.stableTurnMembership.reason, STABLE_MEMBERSHIP_REASONS) ||
    !hasExactKeys(fixture.publicProjection, [
      'events',
      'lines',
      'paragraphs',
      'screen',
      'saved',
      'txt',
      'markdown',
      'srt',
      'json',
      'recap',
    ]) ||
    !publicTokensAreOpaque(fixture)
  ) {
    return fail('fixture evidence has an unsupported shape or public token');
  }

  const lag = fixture.capabilities.visiblePartialPaintLatency;
  const lagShapeValid =
    lag.status === 'unmeasured'
      ? hasExactKeys(lag, ['status', 'measurable', 'reason']) &&
        lag.measurable === false &&
        isAllowedReason(lag.reason, VISIBLE_LAG_REASONS)
      : hasExactKeys(lag, ['status', 'measurable', 'reason', 'p99Ms']) &&
        lag.measurable === true &&
        isAllowedReason(lag.reason, VISIBLE_LAG_REASONS) &&
        isSafeIntegerInRange(lag.p99Ms, 0, MAX_FIXTURE_TIME_MS);
  if (!lagShapeValid) return fail('fixture capability shape is unsupported');

  if (!isBoundedArray(fixture.truthTurns)) return fail('fixture collection size is out of bounds');
  const truthValid = fixture.truthTurns.every(
    (turn) =>
      hasExactKeys(turn, [
        'turnToken',
        'canonicalOwner',
        'startMs',
        'endMs',
        'textTokens',
        'asrRecalled',
        'isInterjection',
      ]) &&
      TRUTH_TOKEN.test(turn.turnToken) &&
      isOwnerToken(turn.canonicalOwner) &&
      isValidSpan(turn.startMs, turn.endMs) &&
      areTokens(turn.textTokens, WORD_TOKEN) &&
      typeof turn.asrRecalled === 'boolean' &&
      typeof turn.isInterjection === 'boolean'
  );
  if (!truthValid) return fail('fixture numeric, time or truth-token evidence is invalid');

  const snapshots = fixture.membershipSnapshots;
  if (
    !isBoundedArray(snapshots, 2, 2) ||
    !snapshots.every(
      (snapshot) =>
        hasExactKeys(snapshot, ['phase', 'lines']) &&
        (snapshot.phase === 'before_late_attribution' || snapshot.phase === 'terminal') &&
        isBoundedArray(snapshot.lines) &&
        snapshot.lines.every(isSnapshotLine)
    )
  ) {
    return fail('fixture membership shape or numeric evidence is invalid');
  }

  if (
    !isBoundedArray(fixture.reconnectEpochs, 2, 2) ||
    !fixture.reconnectEpochs.every(
      (epoch) =>
        hasExactKeys(epoch, ['epochToken', 'evidenceToken', 'turnKey']) &&
        EPOCH_TOKEN.test(epoch.epochToken) &&
        EVIDENCE_TOKEN.test(epoch.evidenceToken) &&
        VALID_TURN_KEY.test(epoch.turnKey)
    )
  ) {
    return fail('fixture reconnect shape or token evidence is invalid');
  }

  return pass('fixture evidence uses exact bounded shapes and opaque tokens');
}

function scoreProviderShape(fixture: CrossVendorAcceptanceFixture): CrossVendorAcceptanceCheck {
  const expected = PROVIDER_SHAPE_EXPECTATIONS[fixture.vendor];
  return sameJson(fixture.providerShape, expected)
    ? pass('provider-specific raw event capability is represented')
    : fail('provider-specific raw event shape does not match independent oracle truth');
}

function scoreSchema(fixture: CrossVendorAcceptanceFixture): CrossVendorAcceptanceCheck {
  const schema = fixture.schema as unknown as Record<string, unknown>;
  if (schema.version === 1) {
    return hasExactKeys(schema, ['version'])
      ? pass('schema v1 keeps boundary counters absent')
      : fail('schema v1 contains unsupported fields');
  }
  if (schema.version !== 2) return fail('only schema v1 and v2 are accepted');
  const capability = schema.boundaryPipelineCapability;
  return hasExactKeys(schema, ['version', 'boundaryPipeline', 'boundaryPipelineCapability']) &&
    schema.boundaryPipeline === null &&
    hasExactKeys(capability, ['measurable', 'reason']) &&
    (capability as EvidenceCapability).measurable === false &&
    isAllowedReason((capability as EvidenceCapability).reason, SCHEMA_BOUNDARY_REASONS)
    ? pass('schema v2 keeps this offline boundary lane explicitly unmeasured')
    : fail('schema v2 has an unsupported boundary capability shape');
}

function scoreRowPurity(fixture: CrossVendorAcceptanceFixture): CrossVendorAcceptanceCheck {
  const truth = new Map(fixture.truthTurns.map((turn) => [turn.turnToken, turn]));
  const rows = fixture.publicProjection.lines;
  const impure = rows.filter((line) => {
    if (
      line.truthTurnTokens.length === 0 ||
      line.truthTurnTokens.some((token) => !truth.has(token))
    ) {
      return true;
    }
    const owners = new Set(
      line.truthTurnTokens.map((token) => truth.get(token)?.canonicalOwner).filter(Boolean)
    );
    return (
      owners.size > 1 ||
      (owners.size === 1 && line.canonicalOwner !== [...owners][0]) ||
      (owners.size === 0 && line.canonicalOwner !== null)
    );
  });
  const ratio = rows.length === 0 ? 0 : (rows.length - impure.length) / rows.length;
  return ratio >= CROSS_VENDOR_LIVE_ACCEPTANCE_FLOORS.rowPurity
    ? pass('every grouped row contains one truth owner', rows.length, rows.length)
    : fail(
        'a grouped row crosses truth owners or carries the wrong owner',
        rows.length - impure.length,
        rows.length
      );
}

function scoreInterjection(fixture: CrossVendorAcceptanceFixture): CrossVendorAcceptanceCheck {
  const recalled = fixture.truthTurns.filter(
    (turn) =>
      turn.isInterjection &&
      turn.asrRecalled &&
      turn.endMs - turn.startMs >= 1_000 &&
      turn.endMs - turn.startMs <= 3_000
  );
  const ownRows = recalled.filter((turn) =>
    fixture.publicProjection.lines.some(
      (line) =>
        line.truthTurnTokens.length === 1 &&
        line.truthTurnTokens[0] === turn.turnToken &&
        line.canonicalOwner === turn.canonicalOwner &&
        sameJson(line.textTokens, turn.textTokens)
    )
  );
  if (recalled.length === 0) {
    return fail('ASR-recalled 1-3 second interjection denominator is missing', 0, 0);
  }
  const ratio = ownRows.length / recalled.length;
  return ratio >= CROSS_VENDOR_LIVE_ACCEPTANCE_FLOORS.recalledInterjectionOwnRow
    ? pass(
        'every ASR-recalled interjection owns one immutable row',
        ownRows.length,
        recalled.length
      )
    : fail(
        'an ASR-recalled interjection was absorbed or left ownerless',
        ownRows.length,
        recalled.length
      );
}

function scoreStableMembership(fixture: CrossVendorAcceptanceFixture): CrossVendorAcceptanceCheck {
  if (!fixture.capabilities.stableTurnMembership.measurable) {
    return fail('stable membership is unmeasured, not zero');
  }
  const lines = fixture.publicProjection.lines;
  const valid =
    lines.length > 0 &&
    new Set(lines.map((line) => line.turnKey)).size === lines.length &&
    new Set(lines.map((line) => line.rowToken)).size === lines.length &&
    lines.every((line) => VALID_TURN_KEY.test(line.turnKey));
  const finals = fixture.publicProjection.events.filter((event) => event.kind === 'final');
  const exactOrderedBijection =
    finals.length === lines.length &&
    finals.every((event, index) => {
      const line = lines[index] as AcceptanceLine | undefined;
      return (
        !!line &&
        event.rowToken === line.rowToken &&
        event.turnKey === line.turnKey &&
        sameJson(event.textTokens, line.textTokens) &&
        (line.canonicalOwner === null
          ? event.ownerToken === undefined
          : event.ownerToken === line.canonicalOwner)
      );
    });
  const coverage = exactOrderedBijection ? 1 : 0;
  return valid && coverage >= CROSS_VENDOR_LIVE_ACCEPTANCE_FLOORS.stableFinalMembership
    ? pass(
        'every accepted final resolves to one valid immutable turn key',
        lines.length,
        lines.length
      )
    : fail('ordered final row, key, owner or text is not an exact terminal bijection');
}

/**
 * How many rows one continuous stretch of one person's speech is rendered as.
 *
 * The answer must be one, on every vendor. This is the instrument the RC4 audit
 * found missing: `scoreRowPurity` asks whether a row contains two people, and
 * that question is silent about the opposite failure — one person's unbroken
 * turn arriving as two rows, each of them immaculately pure. The owner has
 * reported that failure twice, from their own transcript, because nothing here
 * could report it first.
 *
 * The denominator is truth turns that reached the screen at all. A turn the ASR
 * never recalled is not a turn this check has an opinion about; a turn that
 * reached the screen twice is exactly what it exists to catch.
 */
function scoreTurnContinuity(fixture: CrossVendorAcceptanceFixture): CrossVendorAcceptanceCheck {
  const rowsPerTurn = new Map<string, number>();
  for (const line of fixture.publicProjection.lines) {
    for (const token of new Set(line.truthTurnTokens)) {
      rowsPerTurn.set(token, (rowsPerTurn.get(token) ?? 0) + 1);
    }
  }
  const rendered = fixture.truthTurns.filter((turn) => rowsPerTurn.has(turn.turnToken));
  if (rendered.length === 0) {
    return fail('rows-per-continuous-turn denominator is missing', 0, 0);
  }
  const whole = rendered.filter((turn) => rowsPerTurn.get(turn.turnToken) === 1);
  const ratio = whole.length / rendered.length;
  return ratio >= CROSS_VENDOR_LIVE_ACCEPTANCE_FLOORS.rowsPerContinuousTurn
    ? pass('every displayed turn is exactly one row', whole.length, rendered.length)
    : fail('one continuous turn was rendered as more than one row', whole.length, rendered.length);
}

function scoreLateAttribution(fixture: CrossVendorAcceptanceFixture): CrossVendorAcceptanceCheck {
  const before = fixture.membershipSnapshots.find(
    (snapshot) => snapshot.phase === 'before_late_attribution'
  );
  const terminal = fixture.membershipSnapshots.find((snapshot) => snapshot.phase === 'terminal');
  if (
    !before ||
    !terminal ||
    before.lines.length === 0 ||
    before.lines.length !== terminal.lines.length
  ) {
    return fail('late-attribution snapshots are missing');
  }
  const transitions: Array<{
    initial: AcceptanceLineSnapshot;
    settled: AcceptanceLineSnapshot;
  }> = [];
  for (const initial of before.lines) {
    const settled = terminal.lines.find((line) => line.rowToken === initial.rowToken);
    if (!settled) return fail('late attribution removed a settled row');
    const publicLine = fixture.publicProjection.lines.find(
      (line) => line.rowToken === initial.rowToken
    );
    if (
      !publicLine ||
      settled.turnKey !== initial.turnKey ||
      settled.turnKey !== publicLine.turnKey ||
      settled.startMs !== initial.startMs ||
      settled.startMs !== publicLine.startMs ||
      settled.endMs !== initial.endMs ||
      settled.endMs !== publicLine.endMs ||
      settled.canonicalOwner !== publicLine.canonicalOwner ||
      !sameJson(settled.textTokens, initial.textTokens) ||
      !sameJson(settled.textTokens, publicLine.textTokens)
    ) {
      return fail('late attribution changed immutable row membership or content');
    }
    if (settled.canonicalOwner !== initial.canonicalOwner) transitions.push({ initial, settled });
  }
  if (transitions.length === 0) {
    return fail(
      'late-attribution capability has no non-vacuous owner transition',
      0,
      before.lines.length
    );
  }
  const events = fixture.publicProjection.events;
  const attributions = events.filter((event) => event.kind === 'attribution');
  const barrier = events.find((event) => event.kind === 'barrier');
  const orderedEvents =
    !!barrier &&
    attributions.length === transitions.length &&
    transitions.every(({ settled }) => {
      if (settled.canonicalOwner === null) return false;
      const final = events.find(
        (event) => event.kind === 'final' && event.rowToken === settled.rowToken
      );
      const matching = attributions.filter(
        (event) =>
          event.rowToken === settled.rowToken &&
          event.turnKey === settled.turnKey &&
          event.ownerToken === settled.canonicalOwner
      );
      return (
        !!final &&
        matching.length === 1 &&
        (matching[0] as AcceptanceLedgerEvent).sequence > final.sequence &&
        (matching[0] as AcceptanceLedgerEvent).sequence < barrier.sequence
      );
    });
  return orderedEvents
    ? pass(
        'late attribution is transition-bound after final and before terminal capture',
        transitions.length,
        before.lines.length
      )
    : fail('late attribution is missing, mismatched or outside its ordered transition window');
}

function scorePrivacy(fixture: CrossVendorAcceptanceFixture): CrossVendorAcceptanceCheck {
  const serialized = JSON.stringify({
    publicProjection: fixture.publicProjection,
    membershipSnapshots: fixture.membershipSnapshots,
    reconnectEpochs: fixture.reconnectEpochs,
    capabilities: fixture.capabilities,
    schema: fixture.schema,
  });
  const leaked = FORBIDDEN_RAW_COMPONENTS.some((component) => serialized.includes(component));
  return publicTokensAreOpaque(fixture) && reasonChannelsAreContentFree(fixture) && !leaked
    ? pass('public projections contain only opaque evidence tokens')
    : fail('public evidence contains a forbidden or out-of-grammar value');
}

function scoreReconnect(fixture: CrossVendorAcceptanceFixture): CrossVendorAcceptanceCheck {
  const [first, second] = fixture.reconnectEpochs;
  if (!first || !second) return fail('both reconnect epochs are required');
  const isolated =
    first.epochToken !== second.epochToken &&
    first.evidenceToken !== second.evidenceToken &&
    first.turnKey !== second.turnKey &&
    SAFE_EVIDENCE_TOKEN.test(first.epochToken) &&
    SAFE_EVIDENCE_TOKEN.test(second.epochToken) &&
    SAFE_EVIDENCE_TOKEN.test(first.evidenceToken) &&
    SAFE_EVIDENCE_TOKEN.test(second.evidenceToken);
  return isolated
    ? pass('reconnect label recycling cannot reuse membership')
    : fail('reconnect epochs reuse provider/local evidence or turn membership');
}

function scoreUnknownBoundary(fixture: CrossVendorAcceptanceFixture): CrossVendorAcceptanceCheck {
  const lines = fixture.publicProjection.lines;
  const unknownIndex = lines.findIndex((line) => line.canonicalOwner === null);
  if (unknownIndex < 1 || unknownIndex >= lines.length - 1) {
    return fail('an honestly unknown boundary is missing');
  }
  const before = lines[unknownIndex - 1] as AcceptanceLine;
  const after = lines[unknownIndex + 1] as AcceptanceLine;
  return before.canonicalOwner === after.canonicalOwner && before.canonicalOwner !== null
    ? pass('unknown speech remains a hard boundary between equal canonical owners')
    : fail('the fixture no longer proves an unknown interruption between equal owners');
}

function scorePartialFinalTerminal(
  fixture: CrossVendorAcceptanceFixture
): CrossVendorAcceptanceCheck {
  const events = fixture.publicProjection.events;
  const barriers = events.filter((event) => event.kind === 'barrier');
  const barrierIndex = events.findIndex((event) => event.kind === 'barrier');
  const ordered = events.every((event, index) => event.sequence === index);
  const partial = events.find((event) => event.kind === 'partial');
  const final = events.find(
    (event) =>
      event.kind === 'final' &&
      event.rowToken === partial?.rowToken &&
      event.turnKey === partial?.turnKey &&
      sameJson(event.textTokens, partial?.textTokens)
  );
  const terminal =
    barriers.length === CROSS_VENDOR_LIVE_ACCEPTANCE_FLOORS.terminalBarriers &&
    barrierIndex === events.length - 1 &&
    !events
      .slice(barrierIndex + 1)
      .some((event) => event.kind === 'partial' || event.kind === 'final');
  return ordered && !!partial && !!final && final.sequence > partial.sequence && terminal
    ? pass('partial settles under the same key before one terminal barrier')
    : fail('partial/final membership, event order or terminal capture is incomplete');
}

function scoreParagraphs(fixture: CrossVendorAcceptanceFixture): CrossVendorAcceptanceCheck {
  const expected = paragraphProjection(fixture.publicProjection.lines);
  const observed = fixture.publicProjection.paragraphs;
  const hasSameOwnerRun = expected.some(
    (paragraph) => paragraph.canonicalOwner !== null && paragraph.turnKeys.length >= 2
  );
  const sameNameDifferentOwner = fixture.publicProjection.lines.some((line, index) =>
    fixture.publicProjection.lines.some(
      (other, otherIndex) =>
        otherIndex !== index &&
        other.displayNameToken === line.displayNameToken &&
        other.canonicalOwner !== line.canonicalOwner
    )
  );
  return hasSameOwnerRun && sameNameDifferentOwner && sameJson(observed, expected)
    ? pass('paragraphs are maximal canonical-owner runs and never name-based')
    : fail('paragraph projection splits one owner or merges equal rendered names');
}

function scoreExportRecap(fixture: CrossVendorAcceptanceFixture): CrossVendorAcceptanceCheck {
  const expectedTurns = turnProjection(fixture.publicProjection.lines);
  const expectedParagraphs = paragraphProjection(fixture.publicProjection.lines);
  const projections = fixture.publicProjection;
  const turnConsumers = [
    projections.screen,
    projections.saved,
    projections.srt,
    projections.json,
    projections.recap,
  ];
  const paragraphConsumers = [projections.txt, projections.markdown];
  return turnConsumers.every((projection) => sameJson(projection, expectedTurns)) &&
    paragraphConsumers.every((projection) => sameJson(projection, expectedParagraphs))
    ? pass('screen, storage, export and recap share ordered immutable turn facts')
    : fail('screen, storage, export or recap dropped, moved or relabelled a turn');
}

function scoreVisibleLag(fixture: CrossVendorAcceptanceFixture): CrossVendorAcceptanceCheck {
  const capability = fixture.capabilities.visiblePartialPaintLatency;
  return capability.status === 'unmeasured' &&
    hasExactKeys(capability, ['status', 'measurable', 'reason']) &&
    !capability.measurable &&
    isAllowedReason(capability.reason, VISIBLE_LAG_REASONS)
    ? {
        status: 'unmeasured',
        reason: 'offline provider-shaped fixture has no WebView/DOM/paint clock',
      }
    : fail('missing visible-lag evidence was classified as a measured number');
}

export function scoreCrossVendorAcceptance(
  fixture: CrossVendorAcceptanceFixture
): CrossVendorAcceptanceScore {
  const providerShapeCheck = scoreProviderShape(fixture);
  const schemaCheck = scoreSchema(fixture);
  const evidenceCheck = scoreEvidenceContract(fixture);
  const privacyCheck = scorePrivacy(fixture);
  const visibleLagCheck = scoreVisibleLag(fixture);
  if (
    providerShapeCheck.status === 'fail' ||
    schemaCheck.status === 'fail' ||
    evidenceCheck.status === 'fail'
  ) {
    const refused = fail('semantic scoring refused malformed fixture evidence');
    const checks: Record<AcceptanceCheckName, CrossVendorAcceptanceCheck> = {
      provider_shape: providerShapeCheck,
      schema_compatibility: schemaCheck,
      evidence_contract: evidenceCheck,
      row_purity: refused,
      interjection_own_row: refused,
      stable_membership: refused,
      turn_continuity: refused,
      late_attribution: refused,
      raw_label_privacy: privacyCheck,
      reconnect_isolation: refused,
      unknown_boundary: refused,
      partial_final_terminal: refused,
      paragraph_projection: refused,
      export_recap_parity: refused,
      visible_lag_capability: visibleLagCheck,
    };
    const failedChecks = (Object.keys(checks) as AcceptanceCheckName[]).filter(
      (name) => checks[name].status === 'fail'
    );
    return { verdict: 'fail', checks, failedChecks };
  }
  const checks: Record<AcceptanceCheckName, CrossVendorAcceptanceCheck> = {
    provider_shape: providerShapeCheck,
    schema_compatibility: schemaCheck,
    evidence_contract: evidenceCheck,
    row_purity: scoreRowPurity(fixture),
    interjection_own_row: scoreInterjection(fixture),
    stable_membership: scoreStableMembership(fixture),
    turn_continuity: scoreTurnContinuity(fixture),
    late_attribution: scoreLateAttribution(fixture),
    raw_label_privacy: privacyCheck,
    reconnect_isolation: scoreReconnect(fixture),
    unknown_boundary: scoreUnknownBoundary(fixture),
    partial_final_terminal: scorePartialFinalTerminal(fixture),
    paragraph_projection: scoreParagraphs(fixture),
    export_recap_parity: scoreExportRecap(fixture),
    visible_lag_capability: visibleLagCheck,
  };
  const failedChecks = (Object.keys(checks) as AcceptanceCheckName[]).filter(
    (name) => checks[name].status === 'fail'
  );
  return { verdict: failedChecks.length === 0 ? 'pass' : 'fail', checks, failedChecks };
}
