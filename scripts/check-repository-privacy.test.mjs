import assert from 'node:assert/strict';
import test from 'node:test';
import {
  scanCommitMessages,
  scanRepositoryPaths,
  scanRepositoryText,
} from './check-repository-privacy.mjs';

test('rejects an absolute owner path without echoing its content', () => {
  assert.deepEqual(
    scanRepositoryText('docs/project/tickets/example.md', 'path: /Users/example/private/file'),
    [{ path: 'docs/project/tickets/example.md', rule: 'absolute-user-path' }]
  );
});

test('rejects application session UUIDs in project documents', () => {
  assert.deepEqual(
    scanRepositoryText(
      'docs/project/testing/result.md',
      'session 123e4567-e89b-42d3-a456-426614174000'
    ),
    [{ path: 'docs/project/testing/result.md', rule: 'application-session-uuid' }]
  );
});

test('allows UUID-shaped values outside publishable project documents', () => {
  assert.deepEqual(
    scanRepositoryText(
      'apps/api/src/example.test.ts',
      'const id = "123e4567-e89b-42d3-a456-426614174000";'
    ),
    []
  );
});

test('rejects private meeting fixture markers and provenance language', () => {
  assert.deepEqual(
    scanRepositoryText(
      'docs/project/testing/ownerMeetingSpeakerShape.json',
      "projection of the owner's real meeting"
    ),
    [
      {
        path: 'docs/project/testing/ownerMeetingSpeakerShape.json',
        rule: 'private-meeting-fixture-marker',
      },
      {
        path: 'docs/project/testing/ownerMeetingSpeakerShape.json',
        rule: 'private-meeting-provenance',
      },
    ]
  );
});

test('rejects broader private runtime provenance', () => {
  assert.deepEqual(
    scanRepositoryText(
      'docs/project/tickets/example.md',
      "The owner's DB contained the affected rows."
    ),
    [{ path: 'docs/project/tickets/example.md', rule: 'private-meeting-provenance' }]
  );
});

test('allows one exact managed policy sentence without creating a provenance bypass', () => {
  assert.deepEqual(
    scanRepositoryText(
      '.plumbline/WORKFLOW.md',
      "Installing a background service changes the owner's machine."
    ),
    []
  );
  assert.deepEqual(
    scanRepositoryText(
      '.plumbline/WORKFLOW.md',
      'Never resume from /tmp/lumen-core-hardening-clean-a1B2c3.'
    ),
    [
      {
        path: '.plumbline/WORKFLOW.md',
        rule: 'ephemeral-machine-local-worktree',
      },
    ]
  );
  assert.deepEqual(
    scanRepositoryText(
      '.plumbline/WORKFLOW.md',
      "The owner's private meeting is the source of this fixture."
    ),
    [{ path: '.plumbline/WORKFLOW.md', rule: 'private-meeting-provenance' }]
  );
  assert.deepEqual(
    scanRepositoryText(
      '.plumbline/core/example.md',
      "The owner's private meeting is the source of this fixture."
    ),
    [{ path: '.plumbline/core/example.md', rule: 'private-meeting-provenance' }]
  );
  assert.deepEqual(
    scanRepositoryText(
      '.plumbline/commands/example.md',
      "The owner's private meeting is the source of this fixture."
    ),
    [{ path: '.plumbline/commands/example.md', rule: 'private-meeting-provenance' }]
  );
  assert.deepEqual(
    scanRepositoryText(
      '.cursor/commands/example.md',
      "The owner's private meeting is the source of this fixture."
    ),
    [{ path: '.cursor/commands/example.md', rule: 'private-meeting-provenance' }]
  );
});

test('rejects private provenance in source comments, not only project docs', () => {
  assert.deepEqual(
    scanRepositoryText('apps/desktop/src/example.ts', "// Measured on the owner's corpus."),
    [
      { path: 'apps/desktop/src/example.ts', rule: 'private-meeting-provenance' },
      { path: 'apps/desktop/src/example.ts', rule: 'private-runtime-measurement' },
    ]
  );
});

test('rejects owner-runtime measurements even without a meeting qualifier', () => {
  assert.deepEqual(
    scanRepositoryText(
      'apps/desktop/src/example.ts',
      "Measured across the owner's 57 affected action items."
    ),
    [{ path: 'apps/desktop/src/example.ts', rule: 'private-runtime-measurement' }]
  );
});

test('rejects private owner measurements and shortened application ids', () => {
  assert.deepEqual(
    scanRepositoryText(
      'docs/project/testing/result.md',
      "The owner's live backlog reached 44.4 s in session `1234abcd…`."
    ),
    [
      { path: 'docs/project/testing/result.md', rule: 'private-owner-measurement' },
      { path: 'docs/project/testing/result.md', rule: 'private-incident-fingerprint' },
      { path: 'docs/project/testing/result.md', rule: 'short-application-session-id' },
    ]
  );
});

test('rejects generic private-runtime provenance and direct short ids in source', () => {
  assert.deepEqual(
    scanRepositoryText(
      'apps/desktop/src/example.test.ts',
      '// Measured over 12 real sessions. Session shape: 1234abcd.'
    ),
    [
      { path: 'apps/desktop/src/example.test.ts', rule: 'private-runtime-provenance' },
      { path: 'apps/desktop/src/example.test.ts', rule: 'short-application-session-id' },
    ]
  );
  assert.deepEqual(
    scanRepositoryText(
      'apps/desktop/src/example.tsx',
      'A whole real recording used to expose no live region.'
    ),
    [{ path: 'apps/desktop/src/example.tsx', rule: 'private-runtime-provenance' }]
  );
});

test('short-id scanner excludes explicit git ids and synthetic non-hex identifiers', () => {
  assert.deepEqual(
    scanRepositoryText(
      'docs/project/tickets/example.md',
      'decision 9b2ff08e; SHA abcdef0123456789abcdef0123456789abcdef01; 20260728; #aabbccdd; task_b4d8fb37; ES2004a; meeting-test-001'
    ),
    []
  );
});

test('rejects private run screenshots and local backup fingerprints', () => {
  assert.deepEqual(
    scanRepositoryText(
      'docs/project/tickets/example.md',
      'Evidence: `w3/shots/05-result.png`; backups/local-20260520T180145Z/lumen.db'
    ),
    [
      { path: 'docs/project/tickets/example.md', rule: 'private-run-screenshot' },
      {
        path: 'docs/project/tickets/example.md',
        rule: 'private-local-backup-fingerprint',
      },
    ]
  );
});

test('rejects explicit ephemeral machine-local worktree paths', () => {
  assert.deepEqual(
    scanRepositoryText(
      'docs/project/testing/handoff.md',
      'Resume in /tmp/lumen-core-hardening-clean-a1B2c3.'
    ),
    [
      {
        path: 'docs/project/testing/handoff.md',
        rule: 'ephemeral-machine-local-worktree',
      },
    ]
  );
  assert.deepEqual(
    scanRepositoryText(
      'docs/project/testing/handoff.md',
      'Create an isolated replay root with /tmp/lumen-live-replay.XXXXXX.'
    ),
    []
  );
});

test('rejects private owner and real-runtime statements', () => {
  assert.deepEqual(
    scanRepositoryText(
      'apps/desktop/src/example.ts',
      'The owner re-asked the question. A real decrypted meeting was on record.'
    ),
    [
      { path: 'apps/desktop/src/example.ts', rule: 'private-runtime-provenance' },
      { path: 'apps/desktop/src/example.ts', rule: 'private-owner-runtime' },
      { path: 'apps/desktop/src/example.ts', rule: 'private-real-runtime' },
    ]
  );
});

test('rejects private incident fingerprints without provenance wording', () => {
  for (const fingerprint of [
    '44.4 seconds',
    '7.1 s / 17.1 s / 98.4 s',
    '37.2 minute',
    '95.5 announcements',
    '2,232 events',
    '65,793 ms',
    '67,451 ms',
    'normal 263-session library',
    '123 plaintext WAVs',
    '7.9 GiB across 73 meetings',
    'oldest 9 days',
  ]) {
    assert.deepEqual(scanRepositoryText('docs/project/testing/result.md', fingerprint), [
      { path: 'docs/project/testing/result.md', rule: 'private-incident-fingerprint' },
    ]);
  }
});

test('rejects harnesses that read a local application database', () => {
  assert.deepEqual(
    scanRepositoryText(
      'apps/desktop/src-tauri/src/example.rs',
      'let path = std::env::var("LUMEN_EVAL_PROFILE_DB")?;'
    ),
    [{ path: 'apps/desktop/src-tauri/src/example.rs', rule: 'private-runtime-harness' }]
  );
  assert.deepEqual(
    scanRepositoryText('scripts/transcription-qa/extract-native-meeting.mjs', 'export {}'),
    [
      {
        path: 'scripts/transcription-qa/extract-native-meeting.mjs',
        rule: 'private-runtime-harness',
      },
    ]
  );
});

test('allows synthetic home paths in focused redaction tests', () => {
  assert.deepEqual(
    scanRepositoryText(
      'apps/desktop/src/redaction.test.ts',
      "expect(redact('/Users/alice/private/file')).toBe('[folder]')"
    ),
    []
  );
});

test('rejects private meeting aliases and participant identities', () => {
  assert.deepEqual(
    scanRepositoryText(
      'docs/project/status-board.md',
      'Private meeting B included participant Everett.'
    ),
    [
      { path: 'docs/project/status-board.md', rule: 'private-meeting-title' },
      { path: 'docs/project/status-board.md', rule: 'private-participant-identity' },
    ]
  );
});

test('allows the handoff policy index and rejects raw repository handoffs', () => {
  assert.deepEqual(
    scanRepositoryPaths([
      'docs/project/handoffs/README.md',
      'docs/project/handoffs/raw-agent-output.md',
    ]),
    [
      {
        path: 'docs/project/handoffs/raw-agent-output.md',
        rule: 'raw-repository-handoff',
      },
    ]
  );
});

test('rejects prohibited coauthor trailers but allows product AI wording', () => {
  assert.deepEqual(
    scanCommitMessages(
      'fix(desktop): harden AI Assistant\n\nCo-Authored-By: Claude <noreply@example.test>'
    ),
    [{ path: '<branch-history>', rule: 'prohibited-ai-attribution' }]
  );
  assert.deepEqual(scanCommitMessages('fix(desktop): harden AI Assistant'), []);
});
