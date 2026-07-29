#!/usr/bin/env node
// LUM-0137 — extract one terminal native meeting into a scorer-friendly report.
//
// The desktop keeps its live transcript in memory and materialises it into
// SQLite at Stop. This tool reads that real product artifact rather than a
// vendor-probe response. It is read-only and never opens the database through
// application code, so it cannot mutate speaker or transcript state.

import { execFileSync } from 'node:child_process';
import { existsSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { gunzipSync } from 'node:zlib';

export function parseSqliteJson(stdout) {
  const text = String(stdout ?? '').trim();
  return text ? JSON.parse(text) : [];
}

function sortedSegments(segments) {
  return [...segments].sort(
    (a, b) =>
      Number(a.start_ms) - Number(b.start_ms) ||
      Number(a.end_ms) - Number(b.end_ms) ||
      String(a.id).localeCompare(String(b.id))
  );
}

export function buildNativeMeetingReport({ meeting, segments, speakers, transcriptDocument }) {
  if (!meeting?.id) throw new Error('meeting is required');
  const documentSegmentById = new Map(
    (Array.isArray(transcriptDocument?.segments) ? transcriptDocument.segments : [])
      .filter((segment) => segment?.id)
      .map((segment) => [segment.id, segment])
  );
  const ordered = sortedSegments(segments ?? []).map((segment) => {
    const evidence = documentSegmentById.get(segment.id)?.lexical_evidence;
    return Array.isArray(evidence) ? { ...segment, lexical_evidence: evidence } : segment;
  });
  const speakerById = new Map((speakers ?? []).map((speaker) => [speaker.id, speaker]));
  const usedIds = new Set();
  const visibleIds = new Set();
  let nullSpeakerRows = 0;
  let provisionalSpeakerRows = 0;
  let danglingSpeakerRows = 0;

  for (const segment of ordered) {
    const id = typeof segment.speaker_id === 'string' ? segment.speaker_id.trim() : '';
    if (!id) {
      nullSpeakerRows += 1;
      continue;
    }
    usedIds.add(id);
    const speaker = speakerById.get(id);
    if (!speaker) {
      danglingSpeakerRows += 1;
      visibleIds.add(id);
    } else if (String(speaker.match_source ?? '').toLowerCase() === 'provisional') {
      provisionalSpeakerRows += 1;
    } else {
      visibleIds.add(id);
    }
  }

  const streamEvidence =
    transcriptDocument?.metadata?.stream_evidence ??
    transcriptDocument?.stream_evidence ??
    transcriptDocument?.streamEvidence ??
    {};
  const completionState =
    streamEvidence.completion_state ?? streamEvidence.completionState ?? 'unknown';
  const completionReason =
    streamEvidence.completion_barrier ??
    streamEvidence.completion_reason ??
    streamEvidence.completionReason ??
    null;

  return {
    schemaVersion: 1,
    meeting,
    counts: {
      persistedRows: ordered.length,
      usedSpeakerIds: usedIds.size,
      nullSpeakerRows,
      provisionalSpeakerRows,
      danglingSpeakerRows,
      terminalVisibleSpeakerCount: visibleIds.size,
    },
    coverage: {
      startMs: ordered.length > 0 ? Math.min(...ordered.map((segment) => segment.start_ms)) : null,
      endMs: ordered.length > 0 ? Math.max(...ordered.map((segment) => segment.end_ms)) : null,
    },
    completion: {
      state: completionState,
      reason: completionReason,
      sentAudioMs: streamEvidence.sent_audio_ms ?? streamEvidence.sentAudioMs ?? null,
      providerFinalAudioMs:
        streamEvidence.provider_final_audio_ms ?? streamEvidence.providerFinalAudioMs ?? null,
      providerTotalAudioMs:
        streamEvidence.provider_total_audio_ms ?? streamEvidence.providerTotalAudioMs ?? null,
      droppedAudioMs: streamEvidence.dropped_audio_ms ?? streamEvidence.droppedAudioMs ?? 0,
      degradationSignals:
        streamEvidence.degradation_signals ?? streamEvidence.degradationSignals ?? [],
    },
    speakers: speakers ?? [],
    segments: ordered,
    hypothesis: ordered
      .map((segment) => String(segment.text ?? '').trim())
      .filter(Boolean)
      .join(' '),
  };
}

function sqliteJson(db, sql) {
  return parseSqliteJson(
    execFileSync('sqlite3', ['-readonly', '-json', db, sql], {
      encoding: 'utf8',
      maxBuffer: 64 * 1024 * 1024,
    })
  );
}

function sqlString(value) {
  return `'${String(value).replaceAll("'", "''")}'`;
}

function decodeTranscriptDocument(row) {
  const hex = row?.content_hex;
  if (!hex) return null;
  const json = gunzipSync(Buffer.from(hex, 'hex'));
  return JSON.parse(json.toString('utf8'));
}

export function extractNativeMeeting(db, meetingId) {
  const meetingWhere = meetingId ? `WHERE id = ${sqlString(meetingId)}` : '';
  const meeting = sqliteJson(
    db,
    `SELECT id, title, status, created_at, started_at, ended_at, duration_ms,
            declared_language, detected_language
       FROM meeting ${meetingWhere}
      ORDER BY created_at DESC LIMIT 1`
  )[0];
  if (!meeting)
    throw new Error(meetingId ? `meeting not found: ${meetingId}` : 'meeting is required');
  const id = meeting.id;
  const segments = sqliteJson(
    db,
    `SELECT id, start_ms, end_ms, text, language, confidence, speaker_id,
            speaker_updated_at, speaker_update_reason, created_at
       FROM transcript_segment
      WHERE meeting_id = ${sqlString(id)} AND deleted_at IS NULL
      ORDER BY start_ms, end_ms, id`
  );
  const speakers = sqliteJson(
    db,
    `SELECT id, label, name, voice_profile_id, match_source, aliases, created_at, updated_at
       FROM speaker
      WHERE meeting_id = ${sqlString(id)} AND deleted_at IS NULL
      ORDER BY created_at, id`
  );
  const docRow = sqliteJson(
    db,
    `SELECT hex(content) AS content_hex
       FROM transcript_document
      WHERE meeting_id = ${sqlString(id)} AND deleted_at IS NULL
      LIMIT 1`
  )[0];
  return buildNativeMeetingReport({
    meeting,
    segments,
    speakers,
    transcriptDocument: decodeTranscriptDocument(docRow),
  });
}

function parseArgs(argv) {
  const args = {};
  for (let index = 2; index < argv.length; index += 1) {
    const arg = argv[index];
    if (arg === '--db') args.db = argv[++index];
    else if (arg === '--meeting') args.meeting = argv[++index];
    else if (arg === '--out') args.out = argv[++index];
    else if (arg === '--help' || arg === '-h') args.help = true;
    else throw new Error(`unknown argument: ${arg}`);
  }
  return args;
}

const USAGE =
  'usage: extract-native-meeting.mjs --db <lumen.db> [--meeting <id>] [--out report.json]';

if (import.meta.url === `file://${process.argv[1]}`) {
  try {
    const args = parseArgs(process.argv);
    if (args.help) {
      console.log(USAGE);
      process.exit(0);
    }
    if (!args.db) throw new Error(USAGE);
    const db = resolve(args.db);
    if (!existsSync(db)) throw new Error(`database not found: ${db}`);
    const report = extractNativeMeeting(db, args.meeting);
    const rendered = `${JSON.stringify(report, null, 2)}\n`;
    if (args.out) {
      const out = resolve(args.out);
      writeFileSync(out, rendered, 'utf8');
      console.log(`wrote ${out}`);
    } else {
      process.stdout.write(rendered);
    }
  } catch (error) {
    console.error(error instanceof Error ? error.message : String(error));
    process.exit(2);
  }
}
