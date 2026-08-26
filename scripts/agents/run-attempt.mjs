#!/usr/bin/env node

import { spawn } from 'node:child_process';
import { closeSync, openSync, writeFileSync } from 'node:fs';
import { constants as osConstants } from 'node:os';

function fail(message) {
  process.stderr.write(`${message}\n`);
  process.exit(4);
}

const args = process.argv.slice(2);
const separator = args.indexOf('--');
if (separator < 0 || separator === args.length - 1) {
  fail(
    'usage: run-attempt.mjs --timeout-seconds N --stdin PATH --stdout PATH --stderr PATH --status PATH -- COMMAND [ARG...]'
  );
}

const optionArgs = args.slice(0, separator);
const command = args.slice(separator + 1);
const options = {};
for (let index = 0; index < optionArgs.length; index += 2) {
  const key = optionArgs[index];
  const value = optionArgs[index + 1];
  if (!key?.startsWith('--') || value === undefined || options[key] !== undefined) {
    fail('run-attempt options must be unique --name value pairs');
  }
  options[key] = value;
}

const timeoutSeconds = Number(options['--timeout-seconds']);
if (!Number.isInteger(timeoutSeconds) || timeoutSeconds <= 0) {
  fail('--timeout-seconds must be a positive integer');
}
if (!options['--stdin'] || !options['--stdout'] || !options['--stderr'] || !options['--status']) {
  fail('--stdin, --stdout, --stderr, and --status are required');
}

const stdin = openSync(options['--stdin'], 'r');
const stdout = openSync(options['--stdout'], 'w', 0o600);
const stderr = openSync(options['--stderr'], 'w', 0o600);
let child;
let settled = false;
let timedOut = false;
let interruptedExitCode = null;
let killTimer;

function signalGroup(signal) {
  if (!child?.pid) return;
  try {
    process.kill(-child.pid, signal);
  } catch (error) {
    if (error.code !== 'ESRCH') throw error;
  }
}

function stopGroup() {
  signalGroup('SIGTERM');
  clearTimeout(killTimer);
  killTimer = setTimeout(() => {
    signalGroup('SIGKILL');
  }, 500);
  killTimer.unref();
}

function finish(code) {
  if (settled) return;
  settled = true;
  clearTimeout(timeoutTimer);
  stopGroup();
  setTimeout(() => {
    signalGroup('SIGKILL');
    closeSync(stdin);
    closeSync(stdout);
    closeSync(stderr);
    writeFileSync(
      options['--status'],
      `${JSON.stringify({
        schemaVersion: 1,
        timedOut,
        interrupted: interruptedExitCode !== null,
        exitCode: code,
      })}\n`,
      { mode: 0o600 }
    );
    process.exit(code);
  }, 550);
}

function interrupt(exitCode) {
  if (settled) return;
  interruptedExitCode = exitCode;
  stopGroup();
}

process.on('SIGINT', () => interrupt(130));
process.on('SIGTERM', () => interrupt(143));

try {
  child = spawn(command[0], command.slice(1), {
    cwd: process.cwd(),
    detached: true,
    env: process.env,
    stdio: [stdin, stdout, stderr],
  });
} catch (error) {
  closeSync(stdin);
  closeSync(stdout);
  closeSync(stderr);
  fail(`cannot launch agent command: ${error.message}`);
}

child.on('error', (error) => {
  process.stderr.write(`cannot launch agent command: ${error.message}\n`);
  finish(127);
});

child.on('exit', (code, signal) => {
  if (interruptedExitCode !== null) {
    finish(interruptedExitCode);
    return;
  }
  if (timedOut) {
    finish(124);
    return;
  }
  if (Number.isInteger(code)) {
    finish(code);
    return;
  }
  const signalNumber = signal ? osConstants.signals[signal] : null;
  finish(signalNumber ? 128 + signalNumber : 1);
});

const timeoutTimer = setTimeout(() => {
  timedOut = true;
  stopGroup();
}, timeoutSeconds * 1000);
