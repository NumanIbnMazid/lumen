#!/usr/bin/env node

import { execFileSync } from 'node:child_process';
import { existsSync, readFileSync } from 'node:fs';
import { extname, relative, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const ROOT = resolve(fileURLToPath(new URL('..', import.meta.url)));
const DOCUMENT_EXTENSIONS = new Set([
  '.cjs',
  '.css',
  '.html',
  '.js',
  '.json',
  '.md',
  '.mjs',
  '.rs',
  '.sh',
  '.toml',
  '.ts',
  '.tsx',
  '.txt',
  '.yaml',
  '.yml',
]);
const SCAN_EXEMPT_PATHS = new Set([
  'scripts/check-repository-privacy.mjs',
  'scripts/check-repository-privacy.test.mjs',
]);
const SESSION_UUID = /\b[0-9a-f]{8}-[0-9a-f]{4}-[1-5][0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}\b/i;
const ABSOLUTE_USER_PATH = /\/Users\/[A-Za-z0-9._-]+\//;
const PRIVATE_FIXTURE_MARKER = /ownerMeeting(?:SpeakerShape|UnknownSpeaker)/i;
const PRIVATE_EVIDENCE_LANGUAGE =
  /\bowner(?:['’]s)?[ \t]+(?:(?:two|three|\d+)[ \t]+)?(?:(?:(?:own|real|private|live|local|encrypted|complete)[ \t]+)?(?:machine|install|session|sessions|meeting|meetings|database|db|audio|chat|transcript|recordings?|corpus|recaps?|logs?|data[ \t]+root)|(?:(?:real|private|live|local|encrypted)[ \t]+(?:data|files?|failure)))\b/i;
const PRIVATE_MEASUREMENT_LANGUAGE =
  /\bmeasured[ \t]+(?:on|against|from|across)[ \t]+the[ \t]+owner(?:['’]s)?\b/i;
const PRIVATE_OWNER_MEASUREMENT =
  /\b(?:owner(?:['’]s)?[ \t]+(?:(?:own|measured|reported|observed|worst|live)[ \t]+)?(?:incident|failure|session|meeting|video|store|backlog|lag)|owner[ \t]+(?:reported|hit|observed))[^\n]{0,120}\b\d+(?:\.\d+)?[ \t]*(?:ms|s|sec(?:ond)?s?|min(?:ute)?s?|hours?|bytes?|kib|mib|gib|kb|mb|gb|files?|rows?|segments?|recaps?|meetings?|sessions?|%)\b/i;
const PRIVATE_RUNTIME_HARNESS =
  /\b(?:LUMEN_EVAL_PROFILE_DB|LUM\d+_DB|W20_DB|extract-native-meeting)\b/i;
const SHORT_MIXED_HEX_ID =
  /(?<![#\w])(?=[0-9a-f]{8}(?![0-9a-f]))(?=[0-9a-f]{0,7}[a-f])(?=[0-9a-f]{0,7}\d)[0-9a-f]{8}(?:…)?/i;
const PRIVATE_RUNTIME_PROVENANCE =
  /\b(?:measured[ \t]+over[ \t]+\d+[ \t]+real[ \t]+sessions?|real[ \t]+decrypted[ \t]+meetings?|owner(?:['’]s)?[ \t]+exact[ \t]+shape|whole[ \t]+real[ \t]+recording|reproduced[ \t]+live[ \t]+in[ \t]+session)\b/i;
const PRIVATE_OWNER_RUNTIME =
  /\bowner(?:['’]s)?\b[^\n]{0,120}\b(?:exact shape|re-asked|really asked|(?:\d+\/\d+[ \t]+)?refusals?|dated[ \t]+report)\b/i;
const PRIVATE_REAL_RUNTIME =
  /\breal[ \t]+decrypted[ \t]+meetings?\b[^\n]{0,120}\bon[ \t]+record\b/i;
const PRIVATE_RUN_SCREENSHOT = /(?:^|[`\s])w\d+\/shots\/[^`\s)]+/im;
const EPHEMERAL_LOCAL_WORKTREE_PATH =
  /\/(?:private\/)?tmp\/[^\s`"')]*?(?:worktree|core-hardening-clean)[^\s`"')]*/i;
const PRIVATE_LOCAL_BACKUP_FINGERPRINT =
  /\b(?:lumen\.db\.bak-\d{8}-\d{6}(?:-[^`\s"]+)?|backups\/local-\d{8}T\d{6}Z)\b/i;
const PRIVATE_INCIDENT_FINGERPRINT =
  /(?:44\.4[ \t-]*(?:s|second)|7\.1[ \t]*s[^\n]{0,80}17\.1[ \t]*s[^\n]{0,80}98\.4[ \t]*s|37\.2[ \t]*(?:min|minute)|95\.5[ \t]+announcements|2,232[ \t]+(?:events?|times)|65,793[ \t]*ms|67,451[ \t]*ms|normal[ \t]+263-session[ \t]+library|123[ \t]+plaintext[ \t]+WAVs|7\.9[ \t]+GiB[^\n]{0,80}73[ \t]+meetings|oldest[ \t]+9[ \t]+days)/i;
const PRIVATE_TITLE_MARKER =
  /\b(?:Private meeting [A-Z]|AI Assistant Demo Review|Sentrana(?:\s*[-/]\s*\d{2}\/\d{2})?|Savance\s*-\s*Mobile\s*-\s*Discussion)\b/i;
const PRIVATE_PARTICIPANT_MARKER = /\b(?:Everett|Ariful|Zawad)\b/i;
const PROHIBITED_ATTRIBUTION =
  /(?:^|\n)\s*(?:Co-Authored-By|Generated-By|AI-Tool|Assistant):[^\n]*(?:Claude|OpenAI|GPT|Gemini|Cursor|Codex|AI)\b/i;

function finding(path, rule) {
  return { path, rule };
}

export function scanRepositoryText(path, text) {
  const findings = [];
  const normalized = path.replaceAll('\\', '/');
  const isManagedGovernancePolicy =
    normalized === '.plumbline/WORKFLOW.md' ||
    normalized.startsWith('.plumbline/core/') ||
    normalized.startsWith('.plumbline/commands/') ||
    normalized.startsWith('.cursor/commands/');

  const containsSyntheticPathOnly =
    /\/Users\/(?:alice|someone|me|example|private)\//i.test(text) &&
    !/\/Users\/(?!(?:alice|someone|me|example|private)\/)[A-Za-z0-9._-]+\//i.test(text);
  const allowSyntheticSourcePath =
    containsSyntheticPathOnly &&
    !normalized.startsWith('docs/') &&
    !normalized.startsWith('briefs/');
  if (ABSOLUTE_USER_PATH.test(text) && !allowSyntheticSourcePath) {
    findings.push(finding(path, 'absolute-user-path'));
  }
  if (PRIVATE_FIXTURE_MARKER.test(normalized) || PRIVATE_FIXTURE_MARKER.test(text)) {
    findings.push(finding(path, 'private-meeting-fixture-marker'));
  }

  if (PRIVATE_EVIDENCE_LANGUAGE.test(text) && !isManagedGovernancePolicy) {
    findings.push(finding(path, 'private-meeting-provenance'));
  }
  if (PRIVATE_MEASUREMENT_LANGUAGE.test(text)) {
    findings.push(finding(path, 'private-runtime-measurement'));
  }
  if (PRIVATE_OWNER_MEASUREMENT.test(text)) {
    findings.push(finding(path, 'private-owner-measurement'));
  }
  if (PRIVATE_RUNTIME_PROVENANCE.test(text)) {
    findings.push(finding(path, 'private-runtime-provenance'));
  }
  if (PRIVATE_OWNER_RUNTIME.test(text)) {
    findings.push(finding(path, 'private-owner-runtime'));
  }
  if (PRIVATE_REAL_RUNTIME.test(text)) {
    findings.push(finding(path, 'private-real-runtime'));
  }
  if (PRIVATE_RUN_SCREENSHOT.test(text)) {
    findings.push(finding(path, 'private-run-screenshot'));
  }
  if (EPHEMERAL_LOCAL_WORKTREE_PATH.test(text)) {
    findings.push(finding(path, 'ephemeral-machine-local-worktree'));
  }
  if (PRIVATE_LOCAL_BACKUP_FINGERPRINT.test(text)) {
    findings.push(finding(path, 'private-local-backup-fingerprint'));
  }
  if (PRIVATE_INCIDENT_FINGERPRINT.test(text)) {
    findings.push(finding(path, 'private-incident-fingerprint'));
  }
  if (PRIVATE_RUNTIME_HARNESS.test(normalized) || PRIVATE_RUNTIME_HARNESS.test(text)) {
    findings.push(finding(path, 'private-runtime-harness'));
  }
  if (PRIVATE_TITLE_MARKER.test(text)) {
    findings.push(finding(path, 'private-meeting-title'));
  }
  if (PRIVATE_PARTICIPANT_MARKER.test(text)) {
    findings.push(finding(path, 'private-participant-identity'));
  }

  if (normalized.startsWith('docs/project/')) {
    if (SESSION_UUID.test(text)) {
      findings.push(finding(path, 'application-session-uuid'));
    }
  }
  const textWithoutExplicitGitIds = text
    .replace(/\b(?:commit|decision|sha|revision|HEAD)\b[^\n]{0,16}`?[0-9a-f]{7,40}`?/gi, '')
    .replace(SESSION_UUID, '')
    .replace(/#[0-9a-f]{8}\b/gi, '')
    .replace(/\b(?:task|job|run)_[0-9a-f]{8}\b/gi, '')
    .replace(/\b(?:tick|trace|request)[=:\[]+[0-9a-f]{8}\]?\b/gi, '');
  const textEligibleForShortIds =
    normalized.startsWith('docs/') || normalized.startsWith('briefs/')
      ? textWithoutExplicitGitIds
      : textWithoutExplicitGitIds
          .split('\n')
          .filter((line) => /\/\/|\/\*|\*/.test(line))
          .join('\n');
  if (SHORT_MIXED_HEX_ID.test(textEligibleForShortIds)) {
    findings.push(finding(path, 'short-application-session-id'));
  }

  return findings;
}

export function scanRepositoryPaths(paths) {
  return paths
    .filter(
      (path) =>
        path.startsWith('docs/project/handoffs/') && path !== 'docs/project/handoffs/README.md'
    )
    .map((path) => finding(path, 'raw-repository-handoff'));
}

export function scanCommitMessages(messages) {
  return PROHIBITED_ATTRIBUTION.test(messages)
    ? [finding('<branch-history>', 'prohibited-ai-attribution')]
    : [];
}

function git(args, { allowFailure = false } = {}) {
  try {
    return execFileSync('git', args, {
      cwd: ROOT,
      encoding: 'utf8',
      stdio: ['ignore', 'pipe', allowFailure ? 'ignore' : 'pipe'],
    });
  } catch (error) {
    if (allowFailure) return '';
    throw error;
  }
}

function resolveBase() {
  const explicitIndex = process.argv.indexOf('--base');
  const candidates = [
    explicitIndex >= 0 ? process.argv[explicitIndex + 1] : null,
    process.env.GITHUB_BASE_REF ? `origin/${process.env.GITHUB_BASE_REF}` : null,
    'origin/main',
    'main',
  ].filter(Boolean);

  for (const candidate of candidates) {
    if (git(['rev-parse', '--verify', `${candidate}^{commit}`], { allowFailure: true }).trim()) {
      return candidate;
    }
  }
  return null;
}

function resolveCommit() {
  const index = process.argv.indexOf('--commit');
  if (index < 0) return null;
  const requested = process.argv[index + 1];
  if (!requested) throw new Error('--commit requires a revision');
  const resolved = git(['rev-parse', '--verify', `${requested}^{commit}`], {
    allowFailure: true,
  }).trim();
  if (!resolved) throw new Error(`cannot resolve commit: ${requested}`);
  return resolved;
}

function trackedAndUntrackedPaths() {
  const output = execFileSync(
    'git',
    ['ls-files', '--cached', '--others', '--exclude-standard', '-z'],
    { cwd: ROOT }
  );
  return output
    .toString('utf8')
    .split('\0')
    .filter((path) => path && existsSync(resolve(ROOT, path)));
}

export function checkRepositoryPrivacy() {
  const commit = resolveCommit();
  const paths = commit
    ? git(['ls-tree', '-r', '-z', '--name-only', commit]).split('\0').filter(Boolean)
    : trackedAndUntrackedPaths();
  const findings = [...scanRepositoryPaths(paths)];

  for (const path of paths) {
    if (SCAN_EXEMPT_PATHS.has(path)) continue;
    const extension = extname(path);
    if (!DOCUMENT_EXTENSIONS.has(extension)) continue;

    let text;
    if (commit) {
      text = git(['show', `${commit}:${path}`], { allowFailure: true });
    } else {
      try {
        text = readFileSync(resolve(ROOT, path), 'utf8');
      } catch {
        // Deleted working-tree files remain in the index until staged. They cannot
        // enter the next commit, so content scanning has nothing to inspect.
        continue;
      }
    }
    findings.push(...scanRepositoryText(relative(ROOT, resolve(ROOT, path)), text));
  }

  const base = resolveBase();
  if (base) {
    const messages = git(['log', '--format=%B%x00', `${base}..${commit ?? 'HEAD'}`], {
      allowFailure: true,
    });
    findings.push(...scanCommitMessages(messages));
  }

  return findings.sort(
    (left, right) => left.path.localeCompare(right.path) || left.rule.localeCompare(right.rule)
  );
}

function main() {
  const findings = checkRepositoryPrivacy();
  if (findings.length === 0) {
    console.log('repository-privacy: OK — no prohibited repository artifacts found.');
    return;
  }

  console.error(`repository-privacy: FAILED — ${findings.length} finding(s).`);
  for (const item of findings) {
    // Never echo the matching line: a privacy guard must not republish the
    // content it is trying to contain.
    console.error(`${item.path}: ${item.rule}`);
  }
  process.exitCode = 1;
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  main();
}
