#!/usr/bin/env node

import { execFileSync, spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import {
  existsSync,
  mkdirSync,
  readFileSync,
  readdirSync,
  renameSync,
  rmSync,
  statSync,
  writeFileSync,
} from 'node:fs';
import { basename, dirname, relative, resolve, sep } from 'node:path';
import { fileURLToPath } from 'node:url';

const REPO_ROOT = resolve(fileURLToPath(new URL('../..', import.meta.url)));
const TICKET_ROOT = resolve(REPO_ROOT, 'docs/project/tickets');
const REQUIRED_CHECKPOINT_HEADINGS = [
  'Goal',
  'Done',
  'In flight',
  'Not started',
  'Assumptions',
  'Resume here',
];
const MODEL_ROUTING = {
  planningReview: 'frontier',
  implementation: 'mid',
  mechanical: 'cheap',
  deterministic: 'no-model',
};
const EMPTY_STATE = /^\((?:nothing(?: yet)?|none)\)$/i;
const PUBLIC_DATA_RISK =
  /(?:\/Users\/|\/home\/|[0-9a-f]{8}-[0-9a-f]{4}-[1-5][0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}|(?:api[_-]?key|password|secret|token)\s*[:=]\s*\S+|AKIA[0-9A-Z]{16}|gh[pousr]_[A-Za-z0-9_]{20,})/i;

class ContractError extends Error {}

function parseOptions(args) {
  const options = {};
  for (let index = 0; index < args.length; index += 1) {
    const key = args[index];
    if (!key.startsWith('--')) throw new ContractError(`unexpected argument: ${key}`);
    const value = args[index + 1];
    if (value === undefined) throw new ContractError(`missing value for ${key}`);
    index += 1;
    const name = key.slice(2);
    if (options[name] !== undefined) throw new ContractError(`duplicate option: ${key}`);
    options[name] = value;
  }
  return options;
}

function requireOption(options, name) {
  const value = options[name];
  if (typeof value !== 'string' || value.trim() === '') {
    throw new ContractError(`--${name} is required`);
  }
  return value.trim();
}

function parsePositiveNumber(value, name, { integer = false, optional = false } = {}) {
  if (optional && (value === undefined || value === '')) return null;
  const parsed = Number(value);
  if (!Number.isFinite(parsed) || parsed <= 0 || (integer && !Number.isInteger(parsed))) {
    throw new ContractError(`${name} must be a positive ${integer ? 'integer' : 'number'}`);
  }
  return parsed;
}

function parseRequiredVerification(value) {
  let commands;
  try {
    commands = JSON.parse(value);
  } catch (error) {
    throw new ContractError(`--required-verification-json is invalid JSON: ${error.message}`);
  }
  if (
    !Array.isArray(commands) ||
    commands.length === 0 ||
    commands.some(
      (command) =>
        !Array.isArray(command) ||
        command.length === 0 ||
        command.some((part) => typeof part !== 'string' || part === '')
    )
  ) {
    throw new ContractError(
      '--required-verification-json must be a non-empty array of non-empty command arrays'
    );
  }
  const unique = new Set(commands.map((command) => JSON.stringify(command)));
  if (unique.size !== commands.length) {
    throw new ContractError('--required-verification-json contains duplicate commands');
  }
  for (const command of commands) assertDirectCommand(command, 'required verification');
  return commands;
}

function assertDirectCommand(command, label) {
  const executable = basename(command[0]);
  if (['sh', 'bash', 'zsh', 'fish', 'env'].includes(executable)) {
    throw new ContractError(`${label} must invoke the executable directly, not through a wrapper`);
  }
}

function observation(status, summary, nextActions = [], artifacts = [], extra = {}) {
  return {
    status,
    summary,
    next_actions: nextActions,
    artifacts,
    ...extra,
  };
}

function emit(value) {
  process.stdout.write(`${JSON.stringify(value, null, 2)}\n`);
}

function artifactPath(path) {
  const rel = relative(REPO_ROOT, path);
  return rel && !rel.startsWith(`..${sep}`) && rel !== '..' ? rel : path;
}

function walkMarkdown(directory) {
  const results = [];
  for (const entry of readdirSync(directory, { withFileTypes: true })) {
    const path = resolve(directory, entry.name);
    if (entry.isDirectory()) results.push(...walkMarkdown(path));
    else if (entry.isFile() && entry.name.endsWith('.md')) results.push(path);
  }
  return results;
}

function findTicket(ticketId) {
  const matches = walkMarkdown(TICKET_ROOT).filter((path) =>
    basename(path).startsWith(`${ticketId}-`)
  );
  if (matches.length !== 1) {
    throw new ContractError(
      `${ticketId} must resolve to exactly one local ticket; found ${matches.length}`
    );
  }
  const text = readFileSync(matches[0], 'utf8');
  const issueMatch = text.match(/^\*\*Issue:\*\* #(\d+)\s*$/m);
  if (!issueMatch) throw new ContractError(`${ticketId} does not name a synchronized GitHub issue`);
  const statusMatch = text.match(/^\*\*Status:\*\* (.+)\s*$/m);
  if (!statusMatch) throw new ContractError(`${ticketId} does not name a canonical ticket status`);
  return {
    path: matches[0],
    issueNumber: Number(issueMatch[1]),
    status: statusMatch[1].trim(),
  };
}

function repositorySlug() {
  let remote;
  try {
    remote = execFileSync('git', ['-C', REPO_ROOT, 'config', '--get', 'remote.origin.url'], {
      encoding: 'utf8',
      stdio: ['ignore', 'pipe', 'ignore'],
    }).trim();
  } catch {
    throw new ContractError('cannot read remote.origin.url for GitHub attention routing');
  }
  const match = remote.match(/github\.com(?::|\/)([^/]+\/[^/]+?)(?:\.git)?$/);
  if (!match) throw new ContractError('remote.origin.url is not a GitHub repository');
  return match[1];
}

function repositoryBranch() {
  try {
    const branch = execFileSync('git', ['-C', REPO_ROOT, 'branch', '--show-current'], {
      encoding: 'utf8',
      stdio: ['ignore', 'pipe', 'ignore'],
    }).trim();
    if (!/^[A-Za-z0-9][A-Za-z0-9._/-]*$/.test(branch)) {
      throw new Error('detached or invalid branch');
    }
    return branch;
  } catch {
    throw new ContractError('cannot resolve the current source branch');
  }
}

function repositoryHead(reference = 'HEAD') {
  try {
    const head = execFileSync(
      'git',
      ['-C', REPO_ROOT, 'rev-parse', '--verify', `${reference}^{commit}`],
      {
        encoding: 'utf8',
        stdio: ['ignore', 'pipe', 'ignore'],
      }
    ).trim();
    if (!/^[0-9a-f]{40}$/.test(head)) throw new Error('invalid commit object');
    return head;
  } catch {
    throw new ContractError(`cannot resolve repository commit: ${reference}`);
  }
}

function manifestDigest(manifest) {
  return createHash('sha256').update(JSON.stringify(manifest)).digest('hex');
}

function receiptPath(runId) {
  let gitDirectory;
  try {
    const commonDirectory = execFileSync(
      'git',
      ['-C', REPO_ROOT, 'rev-parse', '--git-common-dir'],
      {
        encoding: 'utf8',
        stdio: ['ignore', 'pipe', 'ignore'],
      }
    ).trim();
    gitDirectory = resolve(REPO_ROOT, commonDirectory);
  } catch {
    throw new ContractError('cannot resolve git metadata for the sealed run receipt');
  }
  return resolve(gitDirectory, 'lumen-agent-run-receipts', `${runId}.json`);
}

function writeRunReceipt(manifest) {
  const path = receiptPath(manifest.runId);
  mkdirSync(dirname(path), { recursive: true, mode: 0o700 });
  writeFileSync(
    path,
    `${JSON.stringify(
      {
        schemaVersion: 1,
        runId: manifest.runId,
        createdAt: new Date().toISOString(),
        manifestSha256: manifestDigest(manifest),
        sourceBranch: manifest.sourceBranch,
        startedHead: manifest.startedHead,
      },
      null,
      2
    )}\n`,
    { flag: 'wx', mode: 0o400 }
  );
  return path;
}

function validateRunReceipt(manifest) {
  const path = receiptPath(manifest.runId);
  let receipt;
  try {
    receipt = JSON.parse(readFileSync(path, 'utf8'));
  } catch (error) {
    throw new ContractError(`sealed run receipt is missing or invalid: ${error.message}`);
  }
  if (
    receipt.schemaVersion !== 1 ||
    receipt.runId !== manifest.runId ||
    receipt.manifestSha256 !== manifestDigest(manifest) ||
    receipt.sourceBranch !== manifest.sourceBranch ||
    receipt.startedHead !== manifest.startedHead
  ) {
    throw new ContractError('manifest no longer matches its sealed run receipt');
  }
  return path;
}

function assertCommitRange(startedHead, deliveredHead, label) {
  if (startedHead === deliveredHead) {
    throw new ContractError(`${label} does not contain a commit created after this run started`);
  }
  const descendant = spawnSync('git', [
    '-C',
    REPO_ROOT,
    'merge-base',
    '--is-ancestor',
    startedHead,
    deliveredHead,
  ]);
  if (descendant.status !== 0) {
    throw new ContractError(`${label} is not descended from manifest.startedHead`);
  }
}

function validateManifest(manifest) {
  if (!manifest || typeof manifest !== 'object')
    throw new ContractError('manifest must be an object');
  if (manifest.schemaVersion !== 1) throw new ContractError('manifest.schemaVersion must be 1');
  if (!/^\d{8}-[a-z0-9]+(?:-[a-z0-9]+)*$/.test(manifest.runId ?? '')) {
    throw new ContractError('manifest.runId is invalid');
  }
  if (!['M0', 'M1', 'M2'].includes(manifest.mode)) {
    throw new ContractError('manifest.mode must be M0, M1, or M2');
  }
  if (!/^LUM-\d{4}$/.test(manifest.ticket ?? '')) {
    throw new ContractError('manifest.ticket must be a LUM-#### id');
  }
  if (typeof manifest.goal !== 'string' || manifest.goal.trim() === '') {
    throw new ContractError('manifest.goal must be non-empty');
  }
  if (Number.isNaN(Date.parse(manifest.startedAt))) {
    throw new ContractError('manifest.startedAt must be an ISO-8601 timestamp');
  }
  if (manifest.windDownAtPct !== 80) throw new ContractError('manifest.windDownAtPct must be 80');
  const ceilings = manifest.ceilings;
  if (!ceilings || typeof ceilings !== 'object')
    throw new ContractError('manifest.ceilings is missing');
  for (const [name, value] of [
    ['maxHours', ceilings.maxHours],
    ['maxIterations', ceilings.maxIterations],
  ]) {
    if (!Number.isFinite(value) || value <= 0) {
      throw new ContractError(`manifest.ceilings.${name} must be positive`);
    }
  }
  if (!Number.isInteger(ceilings.maxIterations)) {
    throw new ContractError('manifest.ceilings.maxIterations must be an integer');
  }
  for (const [name, value] of [
    ['maxCostUsd', ceilings.maxCostUsd],
    ['maxTokens', ceilings.maxTokens],
  ]) {
    if (value !== null && (!Number.isFinite(value) || value <= 0)) {
      throw new ContractError(`manifest.ceilings.${name} must be positive or null`);
    }
  }
  if (ceilings.maxCostUsd === null && ceilings.maxTokens === null) {
    throw new ContractError('manifest requires a cost or token ceiling');
  }
  if (
    !manifest.issue ||
    !/^[A-Za-z0-9_.-]+\/[A-Za-z0-9_.-]+$/.test(manifest.issue.repository ?? '') ||
    !Number.isInteger(manifest.issue.number) ||
    manifest.issue.number <= 0
  ) {
    throw new ContractError(
      'manifest.issue must name a GitHub repository and positive issue number'
    );
  }
  if (
    !manifest.modelRouting ||
    Object.keys(MODEL_ROUTING).some((key) => manifest.modelRouting[key] !== MODEL_ROUTING[key]) ||
    Object.keys(manifest.modelRouting).length !== Object.keys(MODEL_ROUTING).length
  ) {
    throw new ContractError('manifest.modelRouting does not satisfy the routing contract');
  }
  if (!/^[A-Za-z0-9][A-Za-z0-9._/-]*$/.test(manifest.sourceBranch ?? '')) {
    throw new ContractError('manifest.sourceBranch is invalid');
  }
  if (!/^[0-9a-f]{40}$/.test(manifest.startedHead ?? '')) {
    throw new ContractError('manifest.startedHead must be a full commit id');
  }
  parseRequiredVerification(JSON.stringify(manifest.requiredVerification));
  return manifest;
}

function readManifest(directory) {
  let parsed;
  try {
    parsed = JSON.parse(readFileSync(resolve(directory, 'manifest.json'), 'utf8'));
  } catch (error) {
    throw new ContractError(`manifest.json is missing or invalid: ${error.message}`);
  }
  return validateManifest(parsed);
}

function validateCompletion(directory, manifest) {
  const path = resolve(directory, 'completion.json');
  if (!existsSync(path)) return null;
  let completion;
  try {
    completion = JSON.parse(readFileSync(path, 'utf8'));
  } catch (error) {
    throw new ContractError(`completion.json is invalid: ${error.message}`);
  }
  if (
    completion.schemaVersion !== 1 ||
    completion.runId !== manifest.runId ||
    typeof completion.summary !== 'string' ||
    completion.summary.trim() === '' ||
    !Array.isArray(completion.verification) ||
    completion.verification.length === 0 ||
    completion.verification.some(
      (item) =>
        !item ||
        !Array.isArray(item.command) ||
        item.command.length === 0 ||
        item.command.some((part) => typeof part !== 'string' || part === '') ||
        item.exitCode !== 0 ||
        Number.isNaN(Date.parse(item.finishedAt)) ||
        typeof item.log !== 'string' ||
        item.log === ''
    ) ||
    !completion.projectSync ||
    completion.projectSync.ticket !== manifest.ticket ||
    completion.projectSync.issue !== manifest.issue.number ||
    typeof completion.projectSync.status !== 'string' ||
    completion.projectSync.status === '' ||
    typeof completion.projectSync.itemId !== 'string' ||
    completion.projectSync.itemId === '' ||
    !/^[0-9a-f]{64}$/.test(completion.projectSync.issueBodySha256 ?? '') ||
    !Array.isArray(completion.deliveryArtifacts) ||
    completion.deliveryArtifacts.length === 0 ||
    Number.isNaN(Date.parse(completion.projectSync.checkedAt)) ||
    Number.isNaN(Date.parse(completion.completedAt)) ||
    Date.parse(completion.projectSync.checkedAt) > Date.parse(completion.completedAt)
  ) {
    throw new ContractError('completion.json does not satisfy the completion contract');
  }
  return completion;
}

function validateHistoricalCompletion(directory, manifest, completion) {
  const completedAt = Date.parse(completion.completedAt);
  const ledger = verificationEntries(directory);
  const latestByCommand = new Map();
  for (const [index, entry] of ledger.entries()) {
    if (
      entry.schemaVersion !== 1 ||
      entry.runId !== manifest.runId ||
      !Number.isInteger(entry.exitCode) ||
      Number.isNaN(Date.parse(entry.finishedAt)) ||
      Date.parse(entry.finishedAt) < Date.parse(manifest.startedAt) ||
      Date.parse(entry.finishedAt) > completedAt ||
      !Array.isArray(entry.command) ||
      entry.command.length === 0 ||
      entry.command.some((part) => typeof part !== 'string' || part === '') ||
      !existsSync(resolve(REPO_ROOT, entry.log ?? '')) ||
      !/^[0-9a-f]{40}$/.test(entry.repository?.head ?? '') ||
      !/^[0-9a-f]{64}$/.test(entry.repository?.worktreeSha256 ?? '')
    ) {
      throw new ContractError(
        `verification.jsonl line ${index + 1} does not satisfy historical evidence`
      );
    }
    latestByCommand.set(JSON.stringify(entry.command), entry);
  }
  const recorded = manifest.requiredVerification.map((command) => {
    const entry = latestByCommand.get(JSON.stringify(command));
    if (!entry) {
      throw new ContractError(
        `historical completion is missing verification: ${command
          .map((part) => JSON.stringify(part))
          .join(' ')}`
      );
    }
    if (entry.exitCode !== 0) {
      throw new ContractError('historical completion records a failed required verification');
    }
    return entry;
  });
  if (JSON.stringify(completion.verification) !== JSON.stringify(recorded)) {
    throw new ContractError('completion verification no longer matches its immutable ledger');
  }
  for (const artifact of completion.deliveryArtifacts) {
    const commit =
      artifact?.type === 'commit'
        ? artifact.value
        : ['branch', 'pull-request'].includes(artifact?.type)
          ? artifact.head
          : null;
    if (!/^[0-9a-f]{40}$/.test(commit ?? '')) {
      throw new ContractError('historical completion contains malformed delivery evidence');
    }
    repositoryHead(commit);
    assertCommitRange(manifest.startedHead, commit, `historical ${artifact.type} artifact`);
    if (artifact.type === 'branch' && artifact.value !== manifest.sourceBranch) {
      throw new ContractError('historical completion names the wrong source branch');
    }
  }
}

function parseCheckpoint(checkpoint) {
  const headings = [...checkpoint.matchAll(/^## ([^\n]+)$/gm)];
  const names = headings.map((match) => match[1]);
  if (
    names.length !== REQUIRED_CHECKPOINT_HEADINGS.length ||
    names.some((name, index) => name !== REQUIRED_CHECKPOINT_HEADINGS[index])
  ) {
    throw new ContractError(
      `checkpoint.md must contain each exact heading once and in order: ${REQUIRED_CHECKPOINT_HEADINGS.join(
        ', '
      )}`
    );
  }
  const sections = {};
  for (const [index, match] of headings.entries()) {
    const start = match.index + match[0].length;
    const end = headings[index + 1]?.index ?? checkpoint.length;
    sections[match[1]] = checkpoint.slice(start, end).trim();
  }
  return sections;
}

function validateRun(directory) {
  if (!existsSync(directory) || !statSync(directory).isDirectory()) {
    throw new ContractError(`run directory does not exist: ${directory}`);
  }
  const manifest = readManifest(directory);
  if (basename(directory) !== manifest.runId) {
    throw new ContractError('run directory name must match manifest.runId');
  }
  const ticket = findTicket(manifest.ticket);
  if (ticket.issueNumber !== manifest.issue.number) {
    throw new ContractError('manifest issue number no longer matches the canonical ticket');
  }
  if (repositorySlug() !== manifest.issue.repository) {
    throw new ContractError('manifest repository no longer matches remote.origin.url');
  }
  if (repositoryBranch() !== manifest.sourceBranch) {
    throw new ContractError(
      `current branch no longer matches manifest.sourceBranch (${manifest.sourceBranch})`
    );
  }
  repositoryHead(manifest.startedHead);
  validateRunReceipt(manifest);
  const checkpointPath = resolve(directory, 'checkpoint.md');
  let checkpoint;
  try {
    checkpoint = readFileSync(checkpointPath, 'utf8');
  } catch (error) {
    throw new ContractError(`checkpoint.md is missing or unreadable: ${error.message}`);
  }
  const sections = parseCheckpoint(checkpoint);
  for (const required of [
    'journal.md',
    'budget.jsonl',
    'verification.jsonl',
    'initial-prompt.md',
  ]) {
    const path = resolve(directory, required);
    if (!existsSync(path) || !statSync(path).isFile()) {
      throw new ContractError(`${required} is missing`);
    }
  }
  const attention = existsSync(resolve(directory, 'ATTENTION.md'));
  const pendingStatusSync = existsSync(resolve(directory, 'status-sync-pending.json'));
  const completion = validateCompletion(directory, manifest);
  if (completion && (attention || pendingStatusSync)) {
    throw new ContractError(
      'completion cannot coexist with owner attention or pending status sync'
    );
  }
  if (completion) {
    validateHistoricalCompletion(directory, manifest, completion);
  }
  return {
    manifest,
    checkpoint,
    sections,
    completion,
    attention,
    pendingStatusSync,
    ticketStatus: ticket.status,
  };
}

function parseBudgetEntries(directory) {
  const text = readFileSync(resolve(directory, 'budget.jsonl'), 'utf8');
  const entries = [];
  for (const [index, rawLine] of text.split('\n').entries()) {
    const line = rawLine.trim();
    if (!line) continue;
    let entry;
    try {
      entry = JSON.parse(line);
    } catch (error) {
      throw new ContractError(`budget.jsonl line ${index + 1} is invalid JSON: ${error.message}`);
    }
    if (
      Number.isNaN(Date.parse(entry.timestamp)) ||
      typeof entry.unit !== 'string' ||
      entry.unit.trim() === '' ||
      typeof entry.model !== 'string' ||
      entry.model.trim() === '' ||
      !Number.isInteger(entry.approxTokens) ||
      entry.approxTokens < 0 ||
      !Number.isFinite(entry.costUsd) ||
      entry.costUsd < 0
    ) {
      throw new ContractError(`budget.jsonl line ${index + 1} does not satisfy the ledger schema`);
    }
    entries.push(entry);
  }
  return entries;
}

function budgetStatus(directory) {
  const { manifest } = validateRun(directory);
  const entries = parseBudgetEntries(directory);
  const costUsd = entries.reduce((sum, entry) => sum + entry.costUsd, 0);
  const tokens = entries.reduce((sum, entry) => sum + entry.approxTokens, 0);
  const elapsedMs = Math.max(0, Date.now() - Date.parse(manifest.startedAt));
  const ratios = {
    wallClock: elapsedMs / (manifest.ceilings.maxHours * 60 * 60 * 1000),
    iterations: entries.length / manifest.ceilings.maxIterations,
    cost: manifest.ceilings.maxCostUsd === null ? 0 : costUsd / manifest.ceilings.maxCostUsd,
    tokens: manifest.ceilings.maxTokens === null ? 0 : tokens / manifest.ceilings.maxTokens,
  };
  const usedPercent = Math.max(...Object.values(ratios)) * 100;
  const level =
    usedPercent >= 100 ? 'error' : usedPercent >= manifest.windDownAtPct ? 'warning' : 'success';
  const remainingWallSeconds = Math.max(
    0,
    Math.floor(manifest.ceilings.maxHours * 60 * 60 - elapsedMs / 1000)
  );
  return {
    level,
    manifest,
    entries,
    budget: {
      usedPercent: Number(usedPercent.toFixed(2)),
      costUsd: Number(costUsd.toFixed(6)),
      tokens,
      iterations: entries.length,
      elapsedHours: Number((elapsedMs / (60 * 60 * 1000)).toFixed(4)),
      remainingWallSeconds,
      ratios: Object.fromEntries(
        Object.entries(ratios).map(([key, value]) => [key, Number((value * 100).toFixed(2))])
      ),
    },
  };
}

function initialPrompt(runPath, mode, ticket, goal, requiredVerification) {
  return `# Initial run brief

GOAL: ${goal}
TICKET: ${ticket}
MODE: ${mode}
RUN: ${runPath}

Read \`.agent-mode\`, the complete \`.rules/README.md\` reading chain,
\`AGENTIC-WORKFLOW.md\`, the ticket, this file, and \`checkpoint.md\` before
implementation. Refine this goal into the repository's structured prompt form
and record the result and assumptions in the ticket and journal.

Maintain \`checkpoint.md\`, \`journal.md\`, and \`budget.jsonl\` as work
finishes. Stop starting new work at the 80% wind-down threshold.

Do not treat a clean CLI exit as completion. Before exiting successfully:

1. leave no in-flight or not-started work in \`checkpoint.md\`;
2. resolve and remove \`ATTENTION.md\` if it exists;
3. synchronize the ticket, issue, and Project item;
4. execute every \`manifest.requiredVerification\` command through the
   verification ledger, then create
   durable completion evidence with:

\`\`\`bash
${requiredVerification
  .map(
    (command) =>
      `node scripts/agents/run-state.mjs verify "${runPath}" -- ${command
        .map((part) => JSON.stringify(part))
        .join(' ')}`
  )
  .join('\n')}
\`\`\`
\`node scripts/agents/run-state.mjs complete "${runPath}" --summary "owner-facing outcome"\`

If completion is unsafe or impossible, record the blocker and leave an
owner-attention entry instead of creating \`completion.json\`.
`;
}

function initializeRun(options) {
  const directory = resolve(requireOption(options, 'directory'));
  const runsRoot = resolve(requireOption(options, 'runs-root'));
  const runId = requireOption(options, 'run-id');
  const mode = requireOption(options, 'mode');
  const ticket = requireOption(options, 'ticket');
  const goal = requireOption(options, 'goal');
  if (!/^\d{8}-[a-z0-9]+(?:-[a-z0-9]+)*$/.test(runId)) {
    throw new ContractError('--run-id must be YYYYMMDD-lowercase-kebab-case');
  }
  if (basename(directory) !== runId || dirname(directory) !== runsRoot) {
    throw new ContractError('--directory must be the direct --runs-root child named by --run-id');
  }
  if (!['M0', 'M1', 'M2'].includes(mode)) throw new ContractError('--mode must be M0, M1, or M2');
  if (!/^LUM-\d{4}$/.test(ticket)) throw new ContractError('--ticket must be LUM-####');
  const ticketRecord = findTicket(ticket);
  const maxCostUsd = parsePositiveNumber(options['max-cost-usd'], '--max-cost-usd', {
    optional: true,
  });
  const maxTokens = parsePositiveNumber(options['max-tokens'], '--max-tokens', {
    integer: true,
    optional: true,
  });
  if (maxCostUsd === null && maxTokens === null) {
    throw new ContractError('provide --max-cost-usd or --max-tokens');
  }
  const maxHours = parsePositiveNumber(options['max-hours'], '--max-hours');
  const maxIterations = parsePositiveNumber(options['max-iterations'], '--max-iterations', {
    integer: true,
  });
  const requiredVerification = parseRequiredVerification(
    requireOption(options, 'required-verification-json')
  );
  if (existsSync(directory)) throw new ContractError(`run directory already exists: ${directory}`);

  mkdirSync(runsRoot, { recursive: true });
  const temporary = resolve(runsRoot, `.tmp-${runId}-${process.pid}-${Date.now()}`);
  mkdirSync(temporary, { mode: 0o700 });
  const startedAt = new Date().toISOString();
  const manifest = {
    schemaVersion: 1,
    runId,
    mode,
    ticket,
    goal,
    startedAt,
    issue: {
      repository: repositorySlug(),
      number: ticketRecord.issueNumber,
    },
    sourceBranch: repositoryBranch(),
    startedHead: repositoryHead(),
    ceilings: {
      maxCostUsd,
      maxTokens,
      maxHours,
      maxIterations,
    },
    windDownAtPct: 80,
    modelRouting: MODEL_ROUTING,
    requiredVerification,
  };
  validateManifest(manifest);
  const runPath = artifactPath(directory);
  let sealedReceipt = null;
  try {
    writeFileSync(resolve(temporary, 'manifest.json'), `${JSON.stringify(manifest, null, 2)}\n`);
    writeFileSync(
      resolve(temporary, 'checkpoint.md'),
      `## Goal
${goal} (${ticket})

## Done
(nothing yet)

## In flight
(nothing yet)

## Not started
1. Refine the initial brief and create the ordered implementation backlog.

## Assumptions
(none recorded)

## Resume here
Read the mandatory rule chain, ${ticket}, initial-prompt.md, and this
checkpoint. Reconcile the repository state, then refine and plan the goal.
`
    );
    writeFileSync(
      resolve(temporary, 'journal.md'),
      `# Run journal — ${runId}\n\n${startedAt} — run created (mode ${mode}, ticket ${ticket}).\n`
    );
    writeFileSync(resolve(temporary, 'budget.jsonl'), '');
    writeFileSync(resolve(temporary, 'verification.jsonl'), '');
    writeFileSync(
      resolve(temporary, 'initial-prompt.md'),
      initialPrompt(runPath, mode, ticket, goal, requiredVerification)
    );
    sealedReceipt = writeRunReceipt(manifest);
    renameSync(temporary, directory);
  } catch (error) {
    rmSync(temporary, { recursive: true, force: true });
    if (sealedReceipt) rmSync(sealedReceipt, { force: true });
    throw error;
  }
  return observation(
    'success',
    `Created validated run ${runId}`,
    ['Refine initial-prompt.md, then launch through the watchdog when M2 requires it.'],
    [
      artifactPath(resolve(directory, 'manifest.json')),
      artifactPath(resolve(directory, 'checkpoint.md')),
      artifactPath(resolve(directory, 'initial-prompt.md')),
      artifactPath(sealedReceipt),
    ],
    { run: { id: runId, directory: runPath } }
  );
}

function repositoryFingerprint() {
  let head;
  let status;
  let diff;
  let untracked;
  try {
    head = execFileSync('git', ['-C', REPO_ROOT, 'rev-parse', 'HEAD'], {
      encoding: 'utf8',
      stdio: ['ignore', 'pipe', 'ignore'],
    }).trim();
    status = execFileSync(
      'git',
      ['-C', REPO_ROOT, 'status', '--porcelain=v1', '--untracked-files=all'],
      { encoding: 'utf8', stdio: ['ignore', 'pipe', 'ignore'] }
    );
    diff = execFileSync('git', ['-C', REPO_ROOT, 'diff', '--no-ext-diff', '--binary', 'HEAD'], {
      encoding: 'utf8',
      maxBuffer: 20 * 1024 * 1024,
      stdio: ['ignore', 'pipe', 'ignore'],
    });
    untracked = execFileSync(
      'git',
      ['-C', REPO_ROOT, 'ls-files', '--others', '--exclude-standard', '-z'],
      { encoding: 'utf8', stdio: ['ignore', 'pipe', 'ignore'] }
    )
      .split('\0')
      .filter(Boolean);
  } catch {
    throw new ContractError('cannot fingerprint the repository for verification evidence');
  }
  const worktree = createHash('sha256').update(status).update('\0').update(diff);
  for (const path of untracked) {
    const absolutePath = resolve(REPO_ROOT, path);
    worktree.update('\0').update(path).update('\0');
    try {
      if (!statSync(absolutePath).isFile()) {
        throw new Error('not a regular file');
      }
      worktree.update(readFileSync(absolutePath));
    } catch {
      throw new ContractError(`cannot fingerprint untracked repository file: ${path}`);
    }
  }
  return {
    head,
    worktreeSha256: worktree.digest('hex'),
  };
}

function verificationEntries(directory) {
  const path = resolve(directory, 'verification.jsonl');
  const entries = [];
  for (const [index, rawLine] of readFileSync(path, 'utf8').split('\n').entries()) {
    const line = rawLine.trim();
    if (!line) continue;
    try {
      entries.push(JSON.parse(line));
    } catch (error) {
      throw new ContractError(
        `verification.jsonl line ${index + 1} is invalid JSON: ${error.message}`
      );
    }
  }
  return entries;
}

function verifyRun(directory, command) {
  const { manifest, completion, attention, pendingStatusSync } = validateRun(directory);
  if (completion) throw new ContractError('the run is already complete');
  if (attention || pendingStatusSync) {
    throw new ContractError('resolve owner attention and pending status sync before verification');
  }
  if (command.length === 0 || command.some((part) => typeof part !== 'string' || part === '')) {
    throw new ContractError('a command is required after --');
  }
  assertDirectCommand(command, 'verification command');
  const verificationDirectory = resolve(directory, 'verification');
  mkdirSync(verificationDirectory, { recursive: true, mode: 0o700 });
  const sequence = verificationEntries(directory).length + 1;
  const logPath = resolve(verificationDirectory, `check-${String(sequence).padStart(4, '0')}.log`);
  const startedAt = new Date().toISOString();
  const result = spawnSync(command[0], command.slice(1), {
    cwd: REPO_ROOT,
    encoding: 'utf8',
    env: process.env,
    maxBuffer: 20 * 1024 * 1024,
  });
  const exitCode = Number.isInteger(result.status) ? result.status : 1;
  writeFileSync(
    logPath,
    `COMMAND: ${JSON.stringify(command)}
STARTED: ${startedAt}
FINISHED: ${new Date().toISOString()}
EXIT: ${exitCode}

===== STDOUT =====
${result.stdout ?? ''}

===== STDERR =====
${result.stderr ?? result.error?.message ?? ''}
`,
    { mode: 0o600 }
  );
  const entry = {
    schemaVersion: 1,
    runId: manifest.runId,
    startedAt,
    finishedAt: new Date().toISOString(),
    command,
    exitCode,
    signal: result.signal ?? null,
    log: artifactPath(logPath),
    repository: repositoryFingerprint(),
  };
  writeFileSync(resolve(directory, 'verification.jsonl'), `${JSON.stringify(entry)}\n`, {
    flag: 'a',
  });
  if (exitCode !== 0) {
    throw new ContractError(
      `verification command failed with exit ${exitCode}; inspect ${artifactPath(logPath)}`
    );
  }
  return observation(
    'success',
    `Verification command passed for ${manifest.runId}`,
    [],
    [artifactPath(logPath), artifactPath(resolve(directory, 'verification.jsonl'))],
    { verification: entry }
  );
}

const PROJECT_ITEMS_QUERY = `query($login: String!, $number: Int!, $cursor: String) {
  user(login: $login) {
    projectV2(number: $number) {
      items(first: 100, after: $cursor) {
        nodes {
          id
          isArchived
          content {
            ... on Issue {
              number
              repository { nameWithOwner }
            }
          }
          fieldValues(first: 50) {
            nodes {
              ... on ProjectV2ItemFieldSingleSelectValue {
                name
                field { ... on ProjectV2FieldCommon { name } }
              }
              ... on ProjectV2ItemFieldTextValue {
                text
                field { ... on ProjectV2FieldCommon { name } }
              }
            }
          }
        }
        pageInfo { hasNextPage endCursor }
      }
    }
  }
}`;

function statusBoardStatus(ticketId) {
  const board = readFileSync(resolve(REPO_ROOT, 'docs/project/status-board.md'), 'utf8');
  const lines = board.split('\n');
  const matches = lines
    .map((line, index) => ({ line, index }))
    .filter(({ line }) => line.includes(`[${ticketId}](`));
  if (matches.length !== 1) {
    throw new ContractError(
      `${ticketId} must resolve to exactly one status-board row; found ${matches.length}`
    );
  }
  for (let index = matches[0].index; index >= 0; index -= 1) {
    const heading = lines[index].match(/^## (.+)$/)?.[1];
    if (heading) return heading;
  }
  throw new ContractError(`${ticketId} is not under a status-board section`);
}

function projectItems(owner, projectNumber) {
  const items = [];
  let cursor = null;
  do {
    const args = [
      'api',
      'graphql',
      '-f',
      `query=${PROJECT_ITEMS_QUERY}`,
      '-F',
      `login=${owner}`,
      '-F',
      `number=${projectNumber}`,
    ];
    if (cursor) args.push('-F', `cursor=${cursor}`);
    let response;
    try {
      response = JSON.parse(
        execFileSync('gh', args, {
          cwd: REPO_ROOT,
          encoding: 'utf8',
          maxBuffer: 20 * 1024 * 1024,
          stdio: ['ignore', 'pipe', 'pipe'],
        })
      );
    } catch (error) {
      throw new ContractError(
        `cannot read active and archived Project items: ${error.stderr?.trim() || error.message}`
      );
    }
    const connection = response.data?.user?.projectV2?.items;
    if (!connection) throw new ContractError('Project GraphQL response is missing its item list');
    items.push(...(connection.nodes ?? []));
    cursor = connection.pageInfo?.hasNextPage ? connection.pageInfo.endCursor : null;
  } while (cursor);
  return items;
}

function checkProjectSync(manifest) {
  const ticket = findTicket(manifest.ticket);
  const owner = manifest.issue.repository.split('/')[0];
  const projectNumber = Number(process.env.AGENT_STATE_PROJECT_NUMBER ?? '2');
  const matches = projectItems(owner, projectNumber).filter(
    (item) =>
      item.content?.number === manifest.issue.number &&
      item.content?.repository?.nameWithOwner === manifest.issue.repository
  );
  if (matches.length !== 1) {
    throw new ContractError(
      `issue #${manifest.issue.number} must resolve to exactly one active-or-archived Project item; found ${matches.length}`
    );
  }
  const item = matches[0];
  const fields = Object.fromEntries(
    (item.fieldValues?.nodes ?? [])
      .filter((value) => value.field?.name)
      .map((value) => [value.field.name, value.name ?? value.text ?? ''])
  );
  const expectedProjectStatus = ticket.status === 'Ready' ? 'Todo' : ticket.status;
  if (
    fields.Status !== expectedProjectStatus ||
    fields['Lumen Status'] !== ticket.status ||
    fields['Ticket ID'] !== manifest.ticket
  ) {
    throw new ContractError(
      `Project fields are stale (expected Status=${expectedProjectStatus}, Lumen Status=${ticket.status}, Ticket ID=${manifest.ticket})`
    );
  }
  if (item.isArchived === true && !['Done', 'Deferred'].includes(ticket.status)) {
    throw new ContractError('a nonterminal Project item must not be archived');
  }
  const boardStatus = statusBoardStatus(manifest.ticket);
  if (boardStatus !== ticket.status) {
    throw new ContractError(
      `status board is stale (expected ${ticket.status}, found ${boardStatus})`
    );
  }

  let issue;
  let expectedBody;
  try {
    issue = JSON.parse(
      execFileSync(
        'gh',
        [
          'issue',
          'view',
          String(manifest.issue.number),
          '--repo',
          manifest.issue.repository,
          '--json',
          'body,state',
        ],
        { cwd: REPO_ROOT, encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'] }
      )
    );
    expectedBody = execFileSync(
      process.execPath,
      [resolve(REPO_ROOT, 'scripts/render-issue-body.mjs'), ticket.path, manifest.sourceBranch],
      { cwd: REPO_ROOT, encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'] }
    ).trimEnd();
  } catch (error) {
    throw new ContractError(
      `cannot verify the synchronized issue body: ${error.stderr?.trim() || error.message}`
    );
  }
  if ((issue.body ?? '').trimEnd() !== expectedBody) {
    const received = (issue.body ?? '').trimEnd();
    throw new ContractError(
      `remote issue body is stale relative to the canonical ticket (expected ${createHash('sha256')
        .update(expectedBody)
        .digest('hex')}, received ${createHash('sha256').update(received).digest('hex')})`
    );
  }
  const expectedIssueState = ticket.status === 'Done' ? 'CLOSED' : 'OPEN';
  if (issue.state !== expectedIssueState) {
    throw new ContractError(
      `issue state is stale (expected ${expectedIssueState}, found ${issue.state})`
    );
  }
  return {
    checkedAt: new Date().toISOString(),
    projectNumber,
    itemId: item.id,
    itemArchived: item.isArchived === true,
    ticket: manifest.ticket,
    issue: manifest.issue.number,
    status: ticket.status,
    projectStatus: fields.Status,
    statusBoard: boardStatus,
    issueBodySha256: createHash('sha256').update(expectedBody).digest('hex'),
  };
}

function validateDoneArtifacts(done, manifest) {
  const deliveryLines = done
    .split('\n')
    .map((line) => line.trim())
    .filter((line) => /^[-*]\s+(?:commit|branch|PR|pull request)\b/i.test(line));
  if (deliveryLines.length === 0) {
    throw new ContractError('checkpoint Done must list a commit, branch, or PR artifact');
  }
  const artifacts = [];
  for (const line of deliveryLines) {
    let match = line.match(/^[-*]\s+commit\s+([0-9a-f]{7,40})\b/i);
    if (match) {
      let commit;
      try {
        commit = repositoryHead(match[1]);
      } catch {
        throw new ContractError(`checkpoint Done names a nonexistent commit: ${match[1]}`);
      }
      assertCommitRange(manifest.startedHead, commit, `checkpoint Done commit ${match[1]}`);
      const sourceRef = `refs/heads/${manifest.sourceBranch}`;
      const reachable = spawnSync('git', [
        '-C',
        REPO_ROOT,
        'merge-base',
        '--is-ancestor',
        commit,
        sourceRef,
      ]);
      if (reachable.status !== 0) {
        throw new ContractError(
          `checkpoint Done commit ${match[1]} is not reachable from ${manifest.sourceBranch}`
        );
      }
      artifacts.push({ type: 'commit', value: commit });
      continue;
    }
    match = line.match(/^[-*]\s+branch\s+[`'"]?([A-Za-z0-9][A-Za-z0-9._/-]*)/i);
    if (match) {
      const branch = match[1];
      if (branch !== manifest.sourceBranch) {
        throw new ContractError(
          `checkpoint Done branch must match manifest.sourceBranch (${manifest.sourceBranch})`
        );
      }
      const branchHead = repositoryHead(`refs/heads/${branch}`);
      assertCommitRange(manifest.startedHead, branchHead, `checkpoint Done branch ${branch}`);
      artifacts.push({ type: 'branch', value: branch, head: branchHead });
      continue;
    }
    match = line.match(/^[-*]\s+(?:PR|pull request)\s+#(\d+)\b/i);
    if (match) {
      let pullRequest;
      try {
        pullRequest = JSON.parse(
          execFileSync(
            'gh',
            [
              'pr',
              'view',
              match[1],
              '--repo',
              manifest.issue.repository,
              '--json',
              'number,headRefName,headRefOid',
            ],
            { cwd: REPO_ROOT, encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'] }
          )
        );
      } catch {
        throw new ContractError(`checkpoint Done names a nonexistent PR: #${match[1]}`);
      }
      if (
        pullRequest.number !== Number(match[1]) ||
        pullRequest.headRefName !== manifest.sourceBranch
      ) {
        throw new ContractError(
          `checkpoint Done PR #${match[1]} does not use ${manifest.sourceBranch} as its head`
        );
      }
      const sourceHead = repositoryHead(`refs/heads/${manifest.sourceBranch}`);
      if (pullRequest.headRefOid !== sourceHead) {
        throw new ContractError(
          `checkpoint Done PR #${match[1]} head does not match ${manifest.sourceBranch}`
        );
      }
      assertCommitRange(manifest.startedHead, sourceHead, `checkpoint Done PR #${match[1]}`);
      artifacts.push({
        type: 'pull-request',
        value: Number(match[1]),
        head: sourceHead,
      });
      continue;
    }
    throw new ContractError(`checkpoint Done has malformed delivery evidence: ${line}`);
  }
  return artifacts;
}

function requiredVerificationEvidence(directory, manifest) {
  const fingerprint = repositoryFingerprint();
  const ledger = verificationEntries(directory);
  if (ledger.length === 0) {
    throw new ContractError('run every manifest-required command through run-state.mjs verify');
  }
  const latestByCommand = new Map();
  for (const [index, entry] of ledger.entries()) {
    if (
      entry.schemaVersion !== 1 ||
      entry.runId !== manifest.runId ||
      !Number.isInteger(entry.exitCode) ||
      Number.isNaN(Date.parse(entry.finishedAt)) ||
      Date.parse(entry.finishedAt) < Date.parse(manifest.startedAt) ||
      !Array.isArray(entry.command) ||
      entry.command.length === 0 ||
      entry.command.some((part) => typeof part !== 'string' || part === '') ||
      !existsSync(resolve(REPO_ROOT, entry.log ?? '')) ||
      typeof entry.repository?.head !== 'string' ||
      !/^[0-9a-f]{64}$/.test(entry.repository?.worktreeSha256 ?? '')
    ) {
      throw new ContractError(
        `verification.jsonl line ${index + 1} does not satisfy the evidence contract`
      );
    }
    latestByCommand.set(JSON.stringify(entry.command), entry);
  }
  const verification = manifest.requiredVerification.map((command) => {
    const entry = latestByCommand.get(JSON.stringify(command));
    if (!entry) {
      throw new ContractError(
        `required verification has not run: ${command.map((part) => JSON.stringify(part)).join(' ')}`
      );
    }
    if (entry.exitCode !== 0) {
      throw new ContractError(
        `required verification is not green: ${command.map((part) => JSON.stringify(part)).join(' ')}`
      );
    }
    if (
      entry.repository.head !== fingerprint.head ||
      entry.repository.worktreeSha256 !== fingerprint.worktreeSha256
    ) {
      throw new ContractError(
        `repository changed after required verification: ${command
          .map((part) => JSON.stringify(part))
          .join(' ')}`
      );
    }
    return entry;
  });
  return verification;
}

function completeRun(directory, options) {
  const { manifest, sections, attention, pendingStatusSync } = validateRun(directory);
  if (existsSync(resolve(directory, 'completion.json'))) {
    throw new ContractError('completion.json already exists');
  }
  if (attention || pendingStatusSync) {
    throw new ContractError('resolve owner attention and pending status sync before completion');
  }
  if (!EMPTY_STATE.test(sections['In flight']) || !EMPTY_STATE.test(sections['Not started'])) {
    throw new ContractError('checkpoint still contains in-flight or not-started work');
  }
  if (EMPTY_STATE.test(sections.Done)) throw new ContractError('checkpoint Done is empty');
  const deliveryArtifacts = validateDoneArtifacts(sections.Done, manifest);
  const summary = requireOption(options, 'summary');
  const unknownOptions = Object.keys(options).filter((name) => name !== 'summary');
  if (unknownOptions.length > 0) {
    throw new ContractError(`unsupported completion option: --${unknownOptions[0]}`);
  }
  const verification = requiredVerificationEvidence(directory, manifest);
  const budget = budgetStatus(directory);
  if (budget.level === 'error')
    throw new ContractError('cannot complete after a hard budget ceiling');
  const projectSync = checkProjectSync(manifest);
  const completion = {
    schemaVersion: 1,
    runId: manifest.runId,
    completedAt: new Date().toISOString(),
    summary,
    verification,
    deliveryArtifacts,
    projectSync,
    budgetAtCompletion: budget.budget,
  };
  const path = resolve(directory, 'completion.json');
  const temporary = `${path}.tmp-${process.pid}`;
  writeFileSync(temporary, `${JSON.stringify(completion, null, 2)}\n`, { flag: 'wx' });
  renameSync(temporary, path);
  return observation(
    'success',
    `Recorded durable completion for ${manifest.runId}`,
    ['The watchdog may now accept a clean agent exit.'],
    [artifactPath(path)]
  );
}

function appendAttention(directory, options) {
  const { manifest } = validateRun(directory);
  const level = requireOption(options, 'level');
  if (!['A1', 'A2'].includes(level)) throw new ContractError('--level must be A1 or A2');
  const notify = options.notify ?? 'none';
  if (!['none', 'issue'].includes(notify)) {
    throw new ContractError('--notify must be none or issue');
  }
  const scrubbed = options.scrubbed ?? 'no';
  if (!['yes', 'no'].includes(scrubbed)) throw new ContractError('--scrubbed must be yes or no');
  const ticketBlocked = options['ticket-blocked'] ?? 'no';
  if (!['yes', 'no'].includes(ticketBlocked)) {
    throw new ContractError('--ticket-blocked must be yes or no');
  }
  const fields = {
    question: requireOption(options, 'question'),
    why: requireOption(options, 'why'),
    recommendation: requireOption(options, 'recommendation'),
    alternatives: requireOption(options, 'alternatives'),
    needed: requireOption(options, 'needed'),
    parked: requireOption(options, 'parked'),
    continuing: requireOption(options, 'continuing'),
  };
  if (notify === 'issue') {
    if (scrubbed !== 'yes') {
      throw new ContractError('issue notification requires --scrubbed yes');
    }
    for (const [name, value] of Object.entries(fields)) {
      if (PUBLIC_DATA_RISK.test(value)) {
        throw new ContractError(`--${name} contains data that is unsafe for a public issue`);
      }
    }
  }
  const timestamp = new Date().toISOString();
  const entry = `
## [${level}] ${fields.question}   ${timestamp}
WHY IT MATTERS: ${fields.why}
RECOMMENDATION: ${fields.recommendation}
ALTERNATIVES: ${fields.alternatives}
NEEDED FROM YOU: ${fields.needed}
PARKED: ${fields.parked}
CONTINUING: ${fields.continuing}
`;
  const path = resolve(directory, 'ATTENTION.md');
  writeFileSync(path, entry, { flag: 'a' });

  let pendingPath = null;
  if (ticketBlocked === 'yes') {
    pendingPath = resolve(directory, 'status-sync-pending.json');
    const pending = {
      schemaVersion: 1,
      runId: manifest.runId,
      ticket: manifest.ticket,
      issue: manifest.issue.number,
      level,
      detectedAt: timestamp,
      requestedStatus: 'Blocked',
      reason: fields.why,
    };
    const temporary = `${pendingPath}.tmp-${process.pid}`;
    writeFileSync(temporary, `${JSON.stringify(pending, null, 2)}\n`, { flag: 'wx' });
    renameSync(temporary, pendingPath);
  }

  let notification = 'disabled';
  if (
    notify === 'issue' &&
    manifest.mode === 'M2' &&
    process.env.AGENT_ATTENTION_NOTIFY !== 'off'
  ) {
    const publicEntry = `### ${manifest.runId} — ${level}: ${fields.question}

**Why it matters:** ${fields.why}

**Recommendation:** ${fields.recommendation}

**Alternatives:** ${fields.alternatives}

**Needed from you:** ${fields.needed}

**Parked:** ${fields.parked}

Local details are in \`reports/agent-runs/${manifest.runId}/ATTENTION.md\`.
`;
    try {
      execFileSync(
        'gh',
        [
          'issue',
          'comment',
          String(manifest.issue.number),
          '--repo',
          manifest.issue.repository,
          '--body',
          publicEntry,
        ],
        { cwd: REPO_ROOT, encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'] }
      );
      notification = 'posted';
    } catch (error) {
      notification = `failed: ${error.stderr?.trim() || error.message}`;
    }
  }
  return observation(
    notification.startsWith('failed') ? 'warning' : 'success',
    `Recorded ${level} owner attention for ${manifest.runId}`,
    notification.startsWith('failed')
      ? ['Post the ATTENTION.md summary to the synchronized GitHub issue when auth returns.']
      : [],
    [artifactPath(path), ...(pendingPath ? [artifactPath(pendingPath)] : [])],
    { notification, statusSyncPending: pendingPath !== null }
  );
}

function reconcileAttention(directory) {
  const { manifest, attention, pendingStatusSync } = validateRun(directory);
  if (!attention || !pendingStatusSync) {
    throw new ContractError('terminal attention and status-sync debt are both required');
  }
  const projectSync = checkProjectSync(manifest);
  if (projectSync.status !== 'Blocked') {
    throw new ContractError('synchronize the ticket, board, issue, and Project to Blocked first');
  }
  const pendingPath = resolve(directory, 'status-sync-pending.json');
  let pending;
  try {
    pending = JSON.parse(readFileSync(pendingPath, 'utf8'));
  } catch (error) {
    throw new ContractError(`status-sync-pending.json is invalid: ${error.message}`);
  }
  const updated = {
    ...pending,
    blockedSyncAt: new Date().toISOString(),
    blockedSync: projectSync,
  };
  const temporary = `${pendingPath}.tmp-${process.pid}`;
  writeFileSync(temporary, `${JSON.stringify(updated, null, 2)}\n`, { flag: 'wx' });
  renameSync(temporary, pendingPath);
  return observation(
    'success',
    `Reconciled Blocked status for ${manifest.runId}`,
    ['Keep ATTENTION.md open until the owner decides whether to resume or defer.'],
    [artifactPath(pendingPath)],
    { projectSync }
  );
}

function resolveAttention(directory, options) {
  const { manifest, attention, pendingStatusSync } = validateRun(directory);
  if (!attention && !pendingStatusSync) {
    throw new ContractError('the run has no owner attention or pending status sync');
  }
  if (requireOption(options, 'owner-approved') !== 'yes') {
    throw new ContractError('--owner-approved must be yes');
  }
  if (pendingStatusSync) {
    let pending;
    try {
      pending = JSON.parse(readFileSync(resolve(directory, 'status-sync-pending.json'), 'utf8'));
    } catch (error) {
      throw new ContractError(`status-sync-pending.json is invalid: ${error.message}`);
    }
    if (!pending.blockedSync || Number.isNaN(Date.parse(pending.blockedSyncAt))) {
      throw new ContractError('run reconcile-attention while every record is Blocked first');
    }
  }
  const decision = requireOption(options, 'decision');
  const projectSync = checkProjectSync(manifest);
  if (!['In Progress', 'Deferred'].includes(projectSync.status)) {
    throw new ContractError(
      'owner attention stays open until the synchronized status is In Progress or Deferred'
    );
  }
  const archive = resolve(directory, 'attention-resolutions');
  mkdirSync(archive, { recursive: true, mode: 0o700 });
  const suffix = new Date().toISOString().replace(/[:.]/g, '-');
  const artifacts = [];
  for (const name of ['ATTENTION.md', 'status-sync-pending.json']) {
    const source = resolve(directory, name);
    if (!existsSync(source)) continue;
    const destination = resolve(archive, `${suffix}-${name}`);
    renameSync(source, destination);
    artifacts.push(artifactPath(destination));
  }
  writeFileSync(
    resolve(directory, 'journal.md'),
    `${new Date().toISOString()} — owner attention resolved (${projectSync.status}): ${decision}\n`,
    { flag: 'a' }
  );
  return observation(
    'success',
    `Resolved owner attention for ${manifest.runId}`,
    projectSync.status === 'In Progress'
      ? ['The explicitly approved run may resume within its remaining ceilings.']
      : ['The run is deferred and must not relaunch.'],
    artifacts,
    { projectSync }
  );
}

function emergencyAttention(directory, options) {
  const runId = requireOption(options, 'run-id');
  const ticket = requireOption(options, 'ticket');
  const repository = requireOption(options, 'repository');
  const issue = Number(requireOption(options, 'issue'));
  if (
    basename(directory) !== runId ||
    !/^\d{8}-[a-z0-9]+(?:-[a-z0-9]+)*$/.test(runId) ||
    !/^LUM-\d{4}$/.test(ticket) ||
    !/^[A-Za-z0-9_.-]+\/[A-Za-z0-9_.-]+$/.test(repository) ||
    !Number.isInteger(issue) ||
    issue <= 0
  ) {
    throw new ContractError('emergency-attention identity is invalid');
  }
  const timestamp = new Date().toISOString();
  const question = 'How should this corrupted unattended run be recovered?';
  const reason =
    'The latest attempt damaged required run-contract evidence, so normal validation and retry are unsafe.';
  writeFileSync(
    resolve(directory, 'ATTENTION.md'),
    `
## [A2] ${question}   ${timestamp}
WHY IT MATTERS: ${reason}
RECOMMENDATION: Inspect the latest attempt and restore or replace the run from its last trustworthy checkpoint.
ALTERNATIVES: Repair from verified evidence, or defer the work without relaunching this run.
NEEDED FROM YOU: Approve a recovery path after the ticket and Project are synchronized.
PARKED: This corrupted unattended run and dependent work.
CONTINUING: Nothing in this watchdog.
`,
    { flag: 'a' }
  );
  const pendingPath = resolve(directory, 'status-sync-pending.json');
  const temporary = `${pendingPath}.tmp-${process.pid}`;
  writeFileSync(
    temporary,
    `${JSON.stringify(
      {
        schemaVersion: 1,
        runId,
        ticket,
        issue,
        level: 'A2',
        detectedAt: timestamp,
        requestedStatus: 'Blocked',
        reason,
        contractInvalid: true,
      },
      null,
      2
    )}\n`,
    { flag: 'wx' }
  );
  renameSync(temporary, pendingPath);

  let notification = 'disabled';
  if (process.env.AGENT_ATTENTION_NOTIFY !== 'off') {
    try {
      execFileSync(
        'gh',
        [
          'issue',
          'comment',
          String(issue),
          '--repo',
          repository,
          '--body',
          `### ${runId} — A2: ${question}

${reason}

The run is parked. Its local status-sync debt must be reconciled before any recovery.
`,
        ],
        { cwd: REPO_ROOT, stdio: ['ignore', 'pipe', 'pipe'] }
      );
      notification = 'posted';
    } catch (error) {
      notification = `failed: ${error.stderr?.trim() || error.message}`;
    }
  }
  return observation(
    notification.startsWith('failed') ? 'warning' : 'success',
    `Recorded emergency attention for invalid run ${runId}`,
    ['Do not relaunch until the contract and synchronized status are recovered.'],
    [artifactPath(resolve(directory, 'ATTENTION.md')), artifactPath(pendingPath)],
    { notification, statusSyncPending: true }
  );
}

function usage() {
  return `usage:
  run-state.mjs init --directory DIR --runs-root DIR --run-id ID --mode M2 --ticket LUM-#### --goal TEXT --max-cost-usd N [--max-tokens N] --max-hours N --max-iterations N --required-verification-json JSON
  run-state.mjs validate DIR
  run-state.mjs sync-check DIR
  run-state.mjs budget DIR
  run-state.mjs verify DIR -- COMMAND [ARG...]
  run-state.mjs complete DIR --summary TEXT
  run-state.mjs attention DIR --level A1|A2 --question TEXT --why TEXT --recommendation TEXT --alternatives TEXT --needed TEXT --parked TEXT --continuing TEXT [--notify issue --scrubbed yes --ticket-blocked yes]
  run-state.mjs emergency-attention DIR --run-id ID --ticket LUM-#### --repository OWNER/REPO --issue N
  run-state.mjs reconcile-attention DIR
  run-state.mjs resolve-attention DIR --owner-approved yes --decision TEXT`;
}

function main() {
  const [command, directoryArg, ...rest] = process.argv.slice(2);
  try {
    if (command === 'init') {
      emit(
        initializeRun(parseOptions([directoryArg, ...rest].filter((value) => value !== undefined)))
      );
      return;
    }
    if (!directoryArg) throw new ContractError(usage());
    const directory = resolve(directoryArg);
    if (command === 'validate') {
      const { manifest, completion, attention, pendingStatusSync, ticketStatus } =
        validateRun(directory);
      emit(
        observation(
          'success',
          `Run contract is valid for ${manifest.runId}`,
          completion
            ? []
            : attention || pendingStatusSync
              ? ['Reconcile owner attention before any launch or completion.']
              : ['Keep checkpoint and budget state current until completion.'],
          [artifactPath(resolve(directory, 'manifest.json'))],
          {
            run: {
              id: manifest.runId,
              complete: completion !== null,
              attention,
              pendingStatusSync,
              ticketStatus,
            },
          }
        )
      );
      return;
    }
    if (command === 'sync-check') {
      const { manifest } = validateRun(directory);
      const ticket = findTicket(manifest.ticket);
      const projectSync = checkProjectSync(manifest);
      emit(
        observation(
          'success',
          `Visibility records are synchronized for ${manifest.ticket}`,
          [],
          [artifactPath(ticket.path), 'docs/project/status-board.md'],
          { projectSync }
        )
      );
      return;
    }
    if (command === 'budget') {
      const result = budgetStatus(directory);
      emit(
        observation(
          result.level,
          `Run budget is ${result.budget.usedPercent}% consumed`,
          result.level === 'success'
            ? []
            : result.level === 'warning'
              ? ['Do not launch a new unit; checkpoint and wind down in-flight work.']
              : ['Stop the run and record owner attention.'],
          [artifactPath(resolve(directory, 'budget.jsonl'))],
          { budget: result.budget }
        )
      );
      if (result.level === 'warning') process.exitCode = 10;
      if (result.level === 'error') process.exitCode = 11;
      return;
    }
    if (command === 'complete') {
      emit(completeRun(directory, parseOptions(rest)));
      return;
    }
    if (command === 'verify') {
      if (rest[0] !== '--' || rest.length < 2) throw new ContractError(usage());
      emit(verifyRun(directory, rest.slice(1)));
      return;
    }
    if (command === 'attention') {
      emit(appendAttention(directory, parseOptions(rest)));
      return;
    }
    if (command === 'emergency-attention') {
      emit(emergencyAttention(directory, parseOptions(rest)));
      return;
    }
    if (command === 'reconcile-attention') {
      if (rest.length > 0) throw new ContractError(usage());
      emit(reconcileAttention(directory));
      return;
    }
    if (command === 'resolve-attention') {
      emit(resolveAttention(directory, parseOptions(rest)));
      return;
    }
    throw new ContractError(usage());
  } catch (error) {
    const summary =
      error instanceof ContractError ? error.message : `unexpected failure: ${error.message}`;
    emit(observation('error', summary, ['Fix the contract error; do not retry unchanged.']));
    process.exitCode = 1;
  }
}

main();
