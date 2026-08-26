import assert from 'node:assert/strict';
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import test from 'node:test';

import { renderIssueBody } from './render-issue-body.mjs';

test('renders a wrapped user story and an owner decision as readable sections', () => {
  const root = mkdtempSync(join(tmpdir(), 'lumen-render-issue-'));
  const file = join(root, 'LUM-9999-readable-ticket.md');

  try {
    writeFileSync(
      file,
      `# LUM-9999 — Readable ticket

**Status:** In Progress
**Track:** operations
**Priority:** P1
**Owner:** Numan
**Updated:** 2026-07-30
**Related:** LUM-0181

## Problem

The owner cannot tell what the update means without decoding technical jargon.

## Goals

- Explain the outcome before the implementation detail.

## User stories

- As the owner, I want wrapped sentences to remain complete,
  so the issue is easy to understand.

## Scope

### In scope

- Improve issue wording.

### Out of scope

- Change product behavior.

## Acceptance criteria

- [ ] The whole story is visible.

## Verification

- [ ] Read the rendered issue.

## Owner review / decision

Choose whether this should ship now. Recommended: yes, because it only changes documentation.
`
    );

    const body = renderIssueBody(file, 'test-branch');

    assert.match(body, /## Why this matters/);
    assert.match(
      body,
      /As the owner, I want wrapped sentences to remain complete, so the issue is easy to understand\./
    );
    assert.match(body, /## Owner review \/ decision/);
    assert.match(body, /Recommended: yes/);
    assert.match(body, /\*\*Status:\*\* In Progress/);
    assert.doesNotMatch(body, /Generated|AI[- ]generated/i);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});
