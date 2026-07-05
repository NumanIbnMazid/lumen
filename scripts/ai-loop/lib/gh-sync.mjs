// GitHub Issues + Projects v2 mirror for repo-local Lumen tickets.
// Default mode is dry-run. Live mode requires an authenticated `gh` CLI with
// repo + project scopes. No secrets are read from or written to this repo.
import { execFileSync } from 'node:child_process';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, relative } from 'node:path';
import { REPO_ROOT, loadTickets } from './board.mjs';
import { ticketType } from './skill-router.mjs';

export const PROJECT_TITLE = 'Lumen Redesign';
export const PROJECT_OWNER = 'NumanIbnMazid';
export const REPO = 'NumanIbnMazid/lumen';
export const STATUS_OPTIONS = [
  'Todo',
  'Ready',
  'In Progress',
  'Blocked',
  'In Review',
  'Done',
  'Deferred',
];
export const PRIORITY_OPTIONS = ['P0', 'P1', 'P2', 'P3'];
// Capitalized to match the board's Type single-select options.
export const TYPE_OPTIONS = ['Bug', 'Feature', 'Chore', 'Docs', 'Test', 'Research'];
/** Ticket → board Type option (capitalized). */
export function ticketTypeOption(ticket) {
  const t = ticketType(ticket); // 'bug' | 'feature' | ...
  return t.charAt(0).toUpperCase() + t.slice(1);
}
export const TRACK_OPTIONS = [
  'cloud-platform',
  'desktop-quality',
  'dashboard-landing',
  'operations',
];

export function gh(args, opts = {}) {
  const out = execFileSync('gh', args, {
    cwd: REPO_ROOT,
    encoding: 'utf8',
    stdio: opts.stdio ?? ['ignore', 'pipe', 'pipe'],
  });
  return out.trim();
}

function sleep(ms) {
  // Synchronous sleep so the sync stays a simple sequential script.
  Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, ms);
}

// Retry wrapper for transient GitHub rate limits / abuse limits.
export function ghRetry(args, { retries = 5, baseMs = 20000 } = {}) {
  let attempt = 0;
  for (;;) {
    try {
      return gh(args);
    } catch (err) {
      const msg = String(err?.stderr ?? err?.message ?? '');
      const isRate = /rate limit|abuse|secondary rate|was submitted too quickly/i.test(msg);
      if (!isRate || attempt >= retries) throw err;
      const wait = baseMs * 2 ** attempt;
      console.warn(
        `[gh-sync] rate limited; backing off ${Math.round(wait / 1000)}s (attempt ${attempt + 1}/${retries})`
      );
      sleep(wait);
      attempt += 1;
    }
  }
}

export function ghJsonRetry(args, opts) {
  const text = ghRetry(args, opts);
  return text ? JSON.parse(text) : null;
}

function keyByLumId(issues) {
  const map = new Map();
  for (const issue of issues ?? []) {
    const id = issue.title?.match(/LUM-\d{4}/)?.[0];
    if (id) map.set(id, issue);
  }
  return map;
}

function listAllMirroredIssues() {
  const data = ghJsonRetry([
    'issue',
    'list',
    '--repo',
    REPO,
    '--state',
    'all',
    '--search',
    `LUM- in:title repo:${REPO}`,
    '--json',
    'number,title,url,state,id',
    '--limit',
    '200',
  ]);
  return data ?? [];
}

export function ticketIssueTitle(ticket) {
  return `${ticket.id} — ${ticket.title}`;
}

function section(body, name) {
  const re = new RegExp(`^## ${name}\\n([\\s\\S]*?)(?=\\n## |\\n$)`, 'm');
  return body.match(re)?.[1]?.trim() ?? '';
}

export function buildIssueBody(ticket) {
  const relPath = relative(REPO_ROOT, ticket.path);
  const body = readFileSync(ticket.path, 'utf8');
  const problem = section(body, 'Problem');
  const acceptance = section(body, 'Acceptance criteria');
  const notes = section(body, 'Notes / updates');
  return [
    `<!-- lumen-ticket-id: ${ticket.id} -->`,
    '',
    `Mirrored from repo-local ticket: \`${relPath}\``,
    '',
    '| Field | Value |',
    '|---|---|',
    `| Status | ${ticket.status ?? ''} |`,
    `| Track | ${ticket.track ?? ''} |`,
    `| Priority | ${ticket.priority ?? ''} |`,
    '',
    '## Problem',
    problem || '_See repo-local ticket._',
    '',
    '## Acceptance criteria',
    acceptance || '_See repo-local ticket._',
    '',
    '## Latest repo-local notes',
    notes ? notes.split('\n').slice(-12).join('\n') : '_No notes yet._',
    '',
    '---',
    '',
    'Canonical source of truth remains the repo-local ticket. Re-run:',
    '',
    '```bash',
    'pnpm loop:github-sync -- --live',
    '```',
  ].join('\n');
}

function tempFile(content) {
  const dir = mkdtempSync(join(tmpdir(), 'lumen-gh-sync-'));
  const file = join(dir, 'body.md');
  writeFileSync(file, content);
  return { dir, file };
}

function findExistingIssue(ticket, issueCache) {
  if (issueCache?.has(ticket.id)) return issueCache.get(ticket.id);
  const data = ghJsonRetry([
    'issue',
    'list',
    '--repo',
    REPO,
    '--state',
    'all',
    '--search',
    `${ticket.id} in:title repo:${REPO}`,
    '--json',
    'number,title,url,state,id',
    '--limit',
    '20',
  ]);
  return (data ?? []).find((issue) => issue.title.includes(ticket.id)) ?? null;
}

function ensureIssue(ticket, { dryRun, issueCache }) {
  const title = ticketIssueTitle(ticket);
  const body = buildIssueBody(ticket);
  const existing = dryRun ? null : findExistingIssue(ticket, issueCache);
  if (dryRun) return { action: 'would-create-or-update-issue', title, url: null, number: null };

  const { dir, file } = tempFile(body);
  try {
    if (existing) {
      ghRetry([
        'issue',
        'edit',
        String(existing.number),
        '--repo',
        REPO,
        '--title',
        title,
        '--body-file',
        file,
      ]);
      return {
        action: 'updated-issue',
        title,
        url: existing.url,
        number: existing.number,
        id: existing.id,
      };
    }
    const url = ghRetry(['issue', 'create', '--repo', REPO, '--title', title, '--body-file', file]);
    const created = findExistingIssue(ticket, issueCache);
    if (created) issueCache?.set(ticket.id, created);
    return {
      action: 'created-issue',
      title,
      url: created?.url ?? url,
      number: created?.number ?? null,
      id: created?.id,
    };
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

function findProject() {
  const data = ghJsonRetry(['project', 'list', '--owner', PROJECT_OWNER, '--format', 'json']);
  return data.projects.find((project) => project.title === PROJECT_TITLE) ?? null;
}

function ensureProject({ dryRun }) {
  const existing = dryRun ? null : findProject();
  if (dryRun)
    return {
      action: 'would-create-or-reuse-project',
      title: PROJECT_TITLE,
      number: null,
      id: null,
    };
  if (existing) return { action: 'reused-project', ...existing };
  const created = ghJsonRetry([
    'project',
    'create',
    '--owner',
    PROJECT_OWNER,
    '--title',
    PROJECT_TITLE,
    '--format',
    'json',
  ]);
  return { action: 'created-project', ...created };
}

function linkProjectToRepo(projectNumber, { dryRun }) {
  if (dryRun || !projectNumber) return { action: 'would-link-project-to-repo' };
  try {
    ghRetry(['project', 'link', String(projectNumber), '--owner', PROJECT_OWNER, '--repo', REPO]);
    return { action: 'linked-project-to-repo' };
  } catch (err) {
    const msg = String(err?.stderr ?? err?.message ?? '');
    if (/already|exists|linked/i.test(msg)) return { action: 'project-already-linked' };
    throw err;
  }
}

function fieldList(projectNumber) {
  const data = ghJsonRetry([
    'project',
    'field-list',
    String(projectNumber),
    '--owner',
    PROJECT_OWNER,
    '--format',
    'json',
  ]);
  return data.fields ?? [];
}

function ensureSingleSelectField(projectNumber, name, options, { dryRun }) {
  if (dryRun) return { action: 'would-create-or-reuse-field', name, id: null, options: [] };
  const fields = fieldList(projectNumber);
  const existing = fields.find((field) => field.name === name);
  if (existing) return { action: 'reused-field', ...existing };
  ghRetry([
    'project',
    'field-create',
    String(projectNumber),
    '--owner',
    PROJECT_OWNER,
    '--name',
    name,
    '--data-type',
    'SINGLE_SELECT',
    '--single-select-options',
    options.join(','),
  ]);
  const refreshed = fieldList(projectNumber).find((field) => field.name === name);
  return { action: 'created-field', ...refreshed };
}

function ensureTextField(projectNumber, name, { dryRun }) {
  if (dryRun) return { action: 'would-create-or-reuse-field', name, id: null };
  const fields = fieldList(projectNumber);
  const existing = fields.find((field) => field.name === name);
  if (existing) return { action: 'reused-field', ...existing };
  ghRetry([
    'project',
    'field-create',
    String(projectNumber),
    '--owner',
    PROJECT_OWNER,
    '--name',
    name,
    '--data-type',
    'TEXT',
  ]);
  const refreshed = fieldList(projectNumber).find((field) => field.name === name);
  return { action: 'created-field', ...refreshed };
}

function projectItems(projectNumber) {
  const data = ghJsonRetry([
    'project',
    'item-list',
    String(projectNumber),
    '--owner',
    PROJECT_OWNER,
    '--format',
    'json',
    '--limit',
    '200',
  ]);
  return data.items ?? [];
}

function findProjectItemByIssueUrl(projectNumber, issueUrl, itemCache) {
  if (itemCache?.has(issueUrl)) return itemCache.get(issueUrl);
  return projectItems(projectNumber).find((item) => item.content?.url === issueUrl) ?? null;
}

function addIssueToProject(projectNumber, issue, { dryRun, itemCache }) {
  if (dryRun) return { action: 'would-add-item', id: null };
  const existing = findProjectItemByIssueUrl(projectNumber, issue.url, itemCache);
  if (existing) return { action: 'reused-item', ...existing };
  const added = ghJsonRetry([
    'project',
    'item-add',
    String(projectNumber),
    '--owner',
    PROJECT_OWNER,
    '--url',
    issue.url,
    '--format',
    'json',
  ]);
  const item = { action: 'added-item', ...added };
  if (item.id) itemCache?.set(issue.url, item);
  return item;
}

function optionId(field, name) {
  return field.options?.find((option) => option.name === name)?.id ?? null;
}

function setSingleSelect(project, item, field, value, { dryRun }) {
  const id = optionId(field, value);
  if (dryRun) return { action: 'would-set-field', field: field.name, value };
  if (!id) return { action: 'missing-option', field: field.name, value };
  ghRetry([
    'project',
    'item-edit',
    '--id',
    item.id,
    '--project-id',
    project.id,
    '--field-id',
    field.id,
    '--single-select-option-id',
    id,
  ]);
  return { action: 'set-field', field: field.name, value };
}

export function setTicketProjectStatus(ticketId, status, { dryRun = true } = {}) {
  if (!STATUS_OPTIONS.includes(status)) {
    throw new Error(`Unsupported Lumen Status: ${status}`);
  }

  if (dryRun) {
    return {
      ticket: ticketId,
      status,
      issue: { action: 'would-find-issue', ticket: ticketId },
      item: { action: 'would-find-project-item', ticket: ticketId },
      field: { action: 'would-set-field', field: 'Lumen Status', value: status },
    };
  }

  const project = ensureProject({ dryRun });
  const statusField = ensureSingleSelectField(project.number, 'Lumen Status', STATUS_OPTIONS, {
    dryRun,
  });
  const issueCache = keyByLumId(listAllMirroredIssues());
  const issue = findExistingIssue({ id: ticketId }, issueCache);
  if (!issue) {
    return {
      ticket: ticketId,
      status,
      issue: { action: 'missing-issue', ticket: ticketId },
      item: null,
      field: null,
    };
  }

  const itemCache = new Map(
    projectItems(project.number)
      .map((projectItem) => [projectItem.content?.url, projectItem])
      .filter(([url]) => url)
  );
  const item = addIssueToProject(project.number, issue, { dryRun, itemCache });
  const field = setSingleSelect(project, item, statusField, status, { dryRun });
  return { ticket: ticketId, status, issue, item, field };
}

function setText(project, item, field, value, { dryRun }) {
  if (dryRun) return { action: 'would-set-field', field: field.name, value };
  ghRetry([
    'project',
    'item-edit',
    '--id',
    item.id,
    '--project-id',
    project.id,
    '--field-id',
    field.id,
    '--text',
    value ?? '',
  ]);
  return { action: 'set-field', field: field.name, value };
}

export function syncTickets({ dryRun = true, limit = null, ticketId = null } = {}) {
  const tickets = loadTickets()
    .filter((ticket) => !ticketId || ticket.id === ticketId)
    .sort((a, b) => a.id.localeCompare(b.id));
  const selected = limit ? tickets.slice(0, limit) : tickets;
  const project = ensureProject({ dryRun });
  const projectLink = linkProjectToRepo(project.number, { dryRun });
  const statusField = ensureSingleSelectField(project.number, 'Lumen Status', STATUS_OPTIONS, {
    dryRun,
  });
  const priorityField = ensureSingleSelectField(project.number, 'Priority', PRIORITY_OPTIONS, {
    dryRun,
  });
  const trackField = ensureSingleSelectField(project.number, 'Track', TRACK_OPTIONS, { dryRun });
  const typeField = ensureSingleSelectField(project.number, 'Type', TYPE_OPTIONS, { dryRun });
  const ticketField = ensureTextField(project.number, 'Ticket ID', { dryRun });
  const issueCache = dryRun ? new Map() : keyByLumId(listAllMirroredIssues());
  const itemCache = dryRun
    ? new Map()
    : new Map(
        projectItems(project.number)
          .map((item) => [item.content?.url, item])
          .filter(([url]) => url)
      );

  const results = [];
  for (const [index, ticket] of selected.entries()) {
    if (!dryRun) console.warn(`[gh-sync] ${index + 1}/${selected.length} ${ticket.id}`);
    const issue = ensureIssue(ticket, { dryRun, issueCache });
    const item = addIssueToProject(project.number, issue, { dryRun, itemCache });
    const fieldResults = [
      setSingleSelect(project, item, statusField, ticket.status, { dryRun }),
      setSingleSelect(project, item, priorityField, ticket.priority, { dryRun }),
      setSingleSelect(project, item, trackField, ticket.track, { dryRun }),
      setSingleSelect(project, item, typeField, ticketTypeOption(ticket), { dryRun }),
      setText(project, item, ticketField, ticket.id, { dryRun }),
    ];
    results.push({ ticket: ticket.id, title: ticket.title, issue, item, fields: fieldResults });
  }
  return {
    dryRun,
    project,
    projectLink,
    fields: { statusField, priorityField, trackField, typeField, ticketField },
    results,
  };
}
