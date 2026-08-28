#!/usr/bin/env node
/**
 * Put an issue on the "Lumen Redesign" project board and set its Status.
 *
 * The board's Status options are exactly the ticket statuses this repository
 * already uses (Todo / In Progress / In Review / Blocked / Done / Deferred), so
 * a ticket's status and its board column can be kept identical rather than
 * drifting apart — which is the failure this exists to prevent. A board that
 * disagrees with the tickets is worse than no board, because people trust it.
 *
 * Usage:
 *   node scripts/project-board.mjs sync <issue-number> "<Status>"
 *   node scripts/project-board.mjs status <issue-number>
 *
 * Adding an issue already on the board is a no-op that returns its existing
 * item id, so this is safe to re-run.
 *
 * Requires `gh` authenticated with project scope.
 */

import { execFileSync } from 'node:child_process';

const PROJECT_ID = 'PVT_kwHOAlEYuc4BcfbA';
const STATUS_FIELD_ID = 'PVTSSF_lAHOAlEYuc4BcfbAzhXH0QY';
const STATUS_OPTIONS = {
  Todo: 'e3767e86',
  'In Progress': '6a922ce5',
  'In Review': 'd9742dba',
  Blocked: '2b4d2723',
  Done: 'f0345b24',
  Deferred: '64a58222',
};
const REPO_OWNER = 'NumanIbnMazid';
const REPO_NAME = 'lumen';

function gh(args) {
  return execFileSync('gh', args, { encoding: 'utf8', maxBuffer: 8 * 1024 * 1024 });
}

function issueNodeId(number) {
  const raw = JSON.parse(
    gh([
      'api',
      'graphql',
      '-f',
      'query=query($owner:String!,$name:String!,$number:Int!){ repository(owner:$owner,name:$name){ issue(number:$number){ id title } } }',
      '-f',
      `owner=${REPO_OWNER}`,
      '-f',
      `name=${REPO_NAME}`,
      // -F, not -f: the issue number must reach GraphQL as an Int, not a String.
      '-F',
      `number=${number}`,
    ])
  );
  const issue = raw?.data?.repository?.issue;
  if (!issue) throw new Error(`issue #${number} not found`);
  return issue;
}

function addToBoard(contentId) {
  const raw = JSON.parse(
    gh([
      'api',
      'graphql',
      '-f',
      'query=mutation($project:ID!,$content:ID!){ addProjectV2ItemById(input:{projectId:$project,contentId:$content}){ item{ id } } }',
      '-f',
      `project=${PROJECT_ID}`,
      '-f',
      `content=${contentId}`,
    ])
  );
  return raw?.data?.addProjectV2ItemById?.item?.id;
}

function setStatus(itemId, status) {
  const optionId = STATUS_OPTIONS[status];
  if (!optionId) {
    throw new Error(
      `unknown status "${status}" — expected one of ${Object.keys(STATUS_OPTIONS).join(', ')}`
    );
  }
  gh([
    'api',
    'graphql',
    '-f',
    'query=mutation($project:ID!,$item:ID!,$field:ID!,$option:String!){ updateProjectV2ItemFieldValue(input:{projectId:$project,itemId:$item,fieldId:$field,value:{singleSelectOptionId:$option}}){ projectV2Item{ id } } }',
    '-f',
    `project=${PROJECT_ID}`,
    '-f',
    `item=${itemId}`,
    '-f',
    `field=${STATUS_FIELD_ID}`,
    '-f',
    `option=${optionId}`,
  ]);
}

function main(argv) {
  const [command, numberArg, status] = argv;
  if (command !== 'sync' || !numberArg) {
    console.error('usage: node scripts/project-board.mjs sync <issue-number> "<Status>"');
    console.error(`statuses: ${Object.keys(STATUS_OPTIONS).join(' | ')}`);
    return 1;
  }
  const number = Number(numberArg);
  if (!Number.isInteger(number) || number <= 0) {
    console.error(`"${numberArg}" is not an issue number`);
    return 1;
  }
  const issue = issueNodeId(number);
  const itemId = addToBoard(issue.id);
  if (!itemId) {
    console.error(`could not place #${number} on the board`);
    return 1;
  }
  if (status) setStatus(itemId, status);
  console.log(`#${number} on board${status ? ` as "${status}"` : ''} — ${issue.title}`);
  return 0;
}

process.exit(main(process.argv.slice(2)));
