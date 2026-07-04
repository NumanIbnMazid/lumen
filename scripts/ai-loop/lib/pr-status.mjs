import { readFileSync } from 'node:fs';
import { STATUS_OPTIONS, setTicketProjectStatus } from './gh-sync.mjs';

export function extractLumIds(text) {
  return [...new Set(String(text ?? '').match(/LUM-\d{4}/g) ?? [])].sort();
}

export function normalizeStatus(input) {
  const normalized = String(input ?? '')
    .trim()
    .toLowerCase()
    .replace(/[_-]+/g, ' ');
  return STATUS_OPTIONS.find((status) => status.toLowerCase() === normalized) ?? null;
}

export function statusForPullRequestEvent(event) {
  const pr = event?.pull_request;
  if (!pr) return null;
  if (event.action === 'closed') return pr.merged ? 'Done' : null;
  if (pr.draft) return 'In Progress';
  return 'In Review';
}

export function extractLumIdsFromPullRequest(pr) {
  return extractLumIds([pr?.title, pr?.body, pr?.head?.ref].filter(Boolean).join('\n'));
}

export function loadPullRequestEvent(path) {
  return JSON.parse(readFileSync(path, 'utf8'));
}

export function updateLinkedTicketStatuses({ ticketIds, status, dryRun = true }) {
  const resolvedStatus = normalizeStatus(status);
  if (!resolvedStatus) {
    throw new Error(`Unsupported Lumen Status: ${status}`);
  }

  return ticketIds.map((ticketId) =>
    setTicketProjectStatus(ticketId, resolvedStatus, {
      dryRun,
    })
  );
}
