#!/usr/bin/env node
// Move GitHub Project status for issues linked from a PR.
// Dry-run by default. Use --live to mutate GitHub.
import { readFileSync } from 'node:fs';
import {
  extractLumIds,
  extractLumIdsFromPullRequest,
  loadPullRequestEvent,
  normalizeStatus,
  statusForPullRequestEvent,
  updateLinkedTicketStatuses,
} from './lib/pr-status.mjs';

function parseArgs(argv) {
  const args = {
    dryRun: true,
    json: false,
    status: null,
    text: '',
    textFile: null,
    eventPath: null,
    ticketIds: [],
  };

  for (let i = 2; i < argv.length; i += 1) {
    const a = argv[i];
    if (a === '--') continue;
    if (a === '--live') args.dryRun = false;
    else if (a === '--dry-run') args.dryRun = true;
    else if (a === '--json') args.json = true;
    else if (a === '--status') args.status = argv[++i];
    else if (a === '--text') args.text += `\n${argv[++i] ?? ''}`;
    else if (a === '--text-file') args.textFile = argv[++i];
    else if (a === '--from-pr-event') args.eventPath = argv[++i];
    else if (a === '--ticket') args.ticketIds.push(argv[++i]);
  }

  return args;
}

function buildPlan(args) {
  const tickets = new Set(args.ticketIds.filter(Boolean));
  let status = normalizeStatus(args.status);

  if (args.textFile) {
    args.text += `\n${readFileSync(args.textFile, 'utf8')}`;
  }

  for (const ticketId of extractLumIds(args.text)) tickets.add(ticketId);

  if (args.eventPath) {
    const event = loadPullRequestEvent(args.eventPath);
    if (!status) status = statusForPullRequestEvent(event);
    for (const ticketId of extractLumIdsFromPullRequest(event.pull_request)) tickets.add(ticketId);
  }

  return {
    dryRun: args.dryRun,
    status,
    ticketIds: [...tickets].sort(),
  };
}

const args = parseArgs(process.argv);
const plan = buildPlan(args);

if (!plan.status) {
  console.log('No status transition for this PR event; leaving the project unchanged.');
  process.exit(0);
}

if (plan.ticketIds.length === 0) {
  console.log('No LUM-#### ticket ids found; leaving the project unchanged.');
  process.exit(0);
}

const results = updateLinkedTicketStatuses(plan);

if (args.json) {
  console.log(JSON.stringify({ ...plan, results }, null, 2));
} else {
  console.log(`# GitHub PR status sync (${plan.dryRun ? 'dry-run' : 'live'})`);
  console.log(`Status: ${plan.status}`);
  for (const row of results) {
    console.log(
      `- ${row.ticket}: issue=${row.issue?.action ?? 'unknown'} item=${
        row.item?.action ?? 'unknown'
      } field=${row.field?.action ?? 'unknown'}`
    );
  }
}
