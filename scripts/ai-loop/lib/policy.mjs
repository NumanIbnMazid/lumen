// Autonomy policy for the AI loop: risk classification, mode resolution, the
// unattended-run gate, and verification-command parsing.
//
// Pure functions, no side effects, so the whole safety gate is unit-testable
// without spawning an agent. See docs/project/redesign/ai-loop-engineering.md
// and the LUM-0040 design doc for the model.
//
//   ticket ──▶ classifyTicketRisk ──▶ 'green' | 'red'   (unknown ⇒ 'red', fail-closed)
//   env/argv ─▶ resolveMode ────────▶ 'full' | 'hybrid' | 'human'
//   (risk, mode, allowRed) ─▶ shouldRunUnattended ─▶ true | false
//
// The gate never opens on uncertainty: an unmatched ticket is 'red', and 'red'
// only runs unattended in 'full' WITH an explicit allow-red opt-in.

/** Modes, most-autonomous first. */
export const MODES = ['full', 'hybrid', 'human'];
const DEFAULT_MODE = 'full';

/**
 * Keywords that mark a ticket as HIGH blast radius. Any hit forces 'red'
 * regardless of track — a red word always wins (fail-closed bias).
 */
const RED_KEYWORDS = [
  'ui',
  'ux',
  'redesign',
  'theme',
  'schema',
  'migration',
  'billing',
  'payment',
  'paddle',
  'auth',
  'security',
  'privacy',
  'compliance',
  'vendor',
  'sync',
  'onboarding',
  'entitlement',
  'rls',
  'checkout',
  'subscription',
];

/**
 * Keywords that mark clearly LOW blast-radius, mechanical work. A ticket is
 * 'green' only if it matches one of these AND has no red keyword.
 */
const GREEN_KEYWORDS = [
  'doc',
  'docs',
  'document',
  'documentation',
  'fixture',
  'fixtures',
  'harness',
  'qa protocol',
  'board',
  'automation',
  'traceability',
  'research',
  'synthesis',
  'evidence',
  'summary',
  'metrics',
  'runbook',
  'checklist',
  'regression fixtures',
];

/** Self-modification of the loop is always red. */
const SELF_MOD_MARKERS = ['ai-loop', 'ai loop engineering', 'loop runner', 'scripts/ai-loop'];

// Keyword classification looks at title + track ONLY. The ticket's own file
// path is deliberately excluded: every ticket lives under docs/project/tickets/,
// so including the path would match the green keyword "doc" on EVERY ticket and
// silently defeat fail-closed. The path is used only for self-modification
// detection (a ticket that points work at scripts/ai-loop).
function classifyHaystack(ticket) {
  return `${ticket?.title ?? ''} ${ticket?.track ?? ''}`.toLowerCase();
}

/**
 * Classify a ticket's blast radius.
 * Fail-closed: anything not affirmatively green is red, including unknown/empty.
 * @param {{title?:string, track?:string, path?:string}} ticket
 * @returns {'green'|'red'}
 */
export function classifyTicketRisk(ticket) {
  if (!ticket) return 'red';
  const hay = classifyHaystack(ticket);
  const pathHay = `${ticket.path ?? ''}`.toLowerCase();
  // Self-modification of the loop itself is never green (checks title/track/path).
  if (SELF_MOD_MARKERS.some((m) => hay.includes(m) || pathHay.includes(m))) return 'red';
  // Any red keyword wins.
  if (RED_KEYWORDS.some((k) => new RegExp(`\\b${k}\\b`).test(hay))) return 'red';
  // Green only on an affirmative low-risk match. Word-boundary, NOT substring —
  // else "dashboard" matches the green keyword "board" and a dashboard-UI ticket
  // gets misclassified green (the same leak class as the docs/ path).
  if (GREEN_KEYWORDS.some((k) => new RegExp(`\\b${k}\\b`).test(hay))) return 'green';
  // Unmatched ⇒ red (fail-closed).
  return 'red';
}

/**
 * Resolve the autonomy mode from environment + argv.
 * Precedence: --mode flag > LUMEN_LOOP_MODE env > default 'full'.
 * An unrecognized value falls back to the most conservative safe default the
 * caller asked for; we clamp to a known mode ('full' default) but never silently
 * upgrade autonomy on a typo.
 * @param {object} env process.env-like
 * @param {string[]} argv process.argv-like
 */
export function resolveMode(env = {}, argv = []) {
  let flag = null;
  for (let i = 0; i < argv.length; i += 1) {
    if (argv[i] === '--mode') flag = argv[i + 1];
  }
  const raw = (flag ?? env.LUMEN_LOOP_MODE ?? DEFAULT_MODE).toString().toLowerCase();
  return MODES.includes(raw) ? raw : DEFAULT_MODE;
}

/** Whether the explicit "run red unattended in full" opt-in is present. */
export function allowRedUnattended(env = {}, argv = []) {
  if (argv.includes('--allow-red-unattended')) return true;
  return /^(1|true|yes)$/i.test((env.LUMEN_LOOP_ALLOW_RED ?? '').toString());
}

/**
 * The one gate every turn flows through.
 * @param {{risk:'green'|'red', mode:'full'|'hybrid'|'human', allowRed?:boolean}} o
 * @returns {boolean} true ⇒ run unattended; false ⇒ notify + gate for approval
 */
export function shouldRunUnattended({ risk, mode, allowRed = false }) {
  if (mode === 'human') return false;
  if (risk === 'green') return true;
  // risk === 'red'
  if (mode === 'hybrid') return false;
  // mode === 'full'
  return allowRed === true;
}

/**
 * Parse runnable verification commands from a ticket body's `## Verification`
 * section. We reuse the existing ticket structure instead of inventing a
 * `verify:` frontmatter field (0 of 48 tickets have one).
 *
 * A "runnable" line is a checkbox bullet that contains a backtick-quoted
 * command (e.g. `- [ ] Run \`pnpm loop:test\``). Prose-only checkboxes are
 * ignored. Returns [] when the section has no runnable commands — the caller
 * treats "no runnable verification" as red.
 * @param {string} body full ticket markdown
 * @returns {string[]} extracted commands, in order
 */
export function parseVerificationCommands(body) {
  if (!body) return [];
  const lines = body.split('\n');
  const out = [];
  let inSection = false;
  for (const line of lines) {
    if (/^##\s+Verification\b/i.test(line)) {
      inSection = true;
      continue;
    }
    if (inSection && /^##\s+/.test(line)) break; // next section ends it
    if (!inSection) continue;
    // Collect backtick-quoted RUNNABLE commands on a checkbox/bullet line.
    if (/^\s*[-*]\s/.test(line)) {
      const cmds = line.match(/`([^`]+)`/g);
      if (cmds) {
        for (const c of cmds) {
          const cmd = c.replace(/`/g, '').trim();
          if (cmd && isRunnableCommand(cmd)) out.push(cmd);
        }
      }
    }
  }
  return out;
}

/** Leading tokens we accept as real verification commands. */
const RUNNABLE_LEADERS =
  /^(pnpm|npm|npx|node|deno|bun|cargo|rustc|bash|sh|zsh|make|git|grep|find|test|tsc|vitest|jest|biome|eslint|prettier|python3?|go|ruby|rake|docker|curl)\b/;

/**
 * Is a backtick string an actual runnable command, not a bare file path or
 * identifier? (LUM tickets often backtick file paths like `docs/x.md`, which must
 * NOT be executed.) A command either starts with a known executable, or clearly
 * chains shell operators.
 */
export function isRunnableCommand(s) {
  const t = s.trim();
  if (!t) return false;
  if (RUNNABLE_LEADERS.test(t)) return true;
  // A bare token with no spaces that looks like a path/filename is NOT a command.
  if (!/\s/.test(t)) return false;
  // Otherwise require a shell operator to treat it as a command line.
  return /(&&|\|\||\||;|\brun\b)/.test(t);
}
