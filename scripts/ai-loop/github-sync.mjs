#!/usr/bin/env node
// Sync repo-local Lumen tickets to GitHub Issues + Projects v2.
// Dry-run by default. Use --live to mutate GitHub.
import { syncTickets } from './lib/gh-sync.mjs';

function parseArgs(argv) {
  const args = { dryRun: true, limit: null, ticketId: null, json: false };
  for (let i = 2; i < argv.length; i += 1) {
    const a = argv[i];
    if (a === '--') continue;
    if (a === '--live') args.dryRun = false;
    else if (a === '--dry-run') args.dryRun = true;
    else if (a === '--json') args.json = true;
    else if (a === '--limit') args.limit = Number(argv[++i]);
    else if (a === '--ticket') args.ticketId = argv[++i];
  }
  return args;
}

const args = parseArgs(process.argv);
const result = syncTickets(args);

if (args.json) {
  console.log(JSON.stringify(result, null, 2));
} else {
  console.log(`# GitHub ticket sync (${args.dryRun ? 'dry-run' : 'live'})`);
  console.log(`Project: ${result.project.title ?? result.project.action}`);
  console.log(`Tickets: ${result.results.length}`);
  for (const row of result.results) {
    console.log(
      `- ${row.ticket}: ${row.issue.action} → ${row.item.action}; fields: ${row.fields
        .map((f) => `${f.field ?? 'field'}=${f.value ?? f.action}`)
        .join(', ')}`
    );
  }
}
