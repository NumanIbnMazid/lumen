import { readFileSync, readdirSync, statSync } from 'node:fs';
import { dirname, extname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';

// Design-system regression gate (LUM-0042). Our theming is entirely CSS custom
// properties (`--lumen-*`); a component that references a token which no theme
// defines renders an INVALID value — silently transparent text/background or a
// missing focus ring — with no compile error and no runtime throw. This locks
// the invariant: every hard `var(--lumen-*)` reference (one WITHOUT a `, fallback`)
// must resolve to a token some CSS file declares. A future typo'd or renamed
// token fails CI here instead of shipping an invisible visual regression.

const SRC = dirname(fileURLToPath(import.meta.url));

function walk(dir: string): string[] {
  const out: string[] = [];
  for (const entry of readdirSync(dir)) {
    if (entry === 'node_modules' || entry.startsWith('.')) continue;
    const full = join(dir, entry);
    if (statSync(full).isDirectory()) {
      out.push(...walk(full));
    } else if (['.css', '.ts', '.tsx'].includes(extname(entry)) && !entry.includes('.test.')) {
      out.push(full);
    }
  }
  return out;
}

// A token DECLARATION: `--lumen-name:` (the colon makes it a definition, not a use).
const DECL = /--lumen-[a-z0-9-]+(?=\s*:)/gi;
// A HARD reference: `var(--lumen-name)` with the paren closing immediately after
// the name — so `var(--x, #fallback)` (has a comma) and `var(--x-${id})`
// (interpolated, non-literal) are both intentionally excluded: the former is
// self-healing, the latter is composed at runtime.
const HARD_REF = /var\(\s*(--lumen-[a-z0-9-]+)\s*\)/gi;

// A FALLBACK reference: `var(--lumen-name, <fallback>)`. The fallback keeps this
// from rendering an INVALID value, so the HARD_REF guard skips it — but that same
// fallback MASKS drift: if the token is undefined AND the fallback is a hardcoded
// COLOUR literal (#hex / rgb() / hsl()), the element always paints that off-palette
// colour, silently bypassing the theme/accent system. That is exactly the
// "zero hardcoded brand colours" violation. Fallbacks to another `var(...)` token
// (a genuine self-healing chain) and non-colour fallbacks (`ease-out`, numbers)
// are fine. Fix a hit by using the right token, or by DECLARING the intended one.
const FALLBACK_REF = /var\(\s*(--lumen-[a-z0-9-]+)\s*,\s*([^)]*)\)/gi;
const COLOUR_LITERAL = /#[0-9a-f]{3,8}\b|\b(?:rgb|rgba|hsl|hsla)\s*\(/i;

describe('design token references (LUM-0042)', () => {
  const files = walk(SRC);

  it('scans a meaningful number of source files', () => {
    // Guards against a broken walk silently passing the assertion below.
    expect(files.length).toBeGreaterThan(20);
  });

  it('every hard var(--lumen-*) reference resolves to a declared token', () => {
    const declared = new Set<string>();
    for (const file of files) {
      if (extname(file) !== '.css') continue;
      const css = readFileSync(file, 'utf8');
      for (const m of css.matchAll(DECL)) declared.add(m[0].toLowerCase());
    }
    expect(declared.size).toBeGreaterThan(50); // sanity: the token layer was read

    const dangling: Record<string, string[]> = {};
    for (const file of files) {
      const text = readFileSync(file, 'utf8');
      for (const m of text.matchAll(HARD_REF)) {
        const token = (m[1] ?? '').toLowerCase();
        if (!declared.has(token)) {
          const where = dangling[token] ?? [];
          where.push(resolve(file).slice(SRC.length + 1));
          dangling[token] = where;
        }
      }
    }
    // Empty = no component references an undefined token. A failure prints the
    // exact token + the file(s) so the fix (define it, or use the right token) is obvious.
    expect(dangling).toEqual({});
  });

  it('no var(--lumen-*, <colour literal>) fallback masks an undefined token', () => {
    const declared = new Set<string>();
    for (const file of files) {
      if (extname(file) !== '.css') continue;
      const css = readFileSync(file, 'utf8');
      for (const m of css.matchAll(DECL)) declared.add(m[0].toLowerCase());
    }
    expect(declared.size).toBeGreaterThan(50);

    const masked: Record<string, string[]> = {};
    for (const file of files) {
      const text = readFileSync(file, 'utf8');
      for (const m of text.matchAll(FALLBACK_REF)) {
        const token = (m[1] ?? '').toLowerCase();
        const fallback = m[2] ?? '';
        // Only a hardcoded colour fallback on an UNDEFINED token is drift: the
        // token never resolves, so the off-palette literal always wins.
        if (!declared.has(token) && COLOUR_LITERAL.test(fallback)) {
          const where = masked[token] ?? [];
          where.push(resolve(file).slice(SRC.length + 1));
          masked[token] = where;
        }
      }
    }
    expect(masked).toEqual({});
  });
});
