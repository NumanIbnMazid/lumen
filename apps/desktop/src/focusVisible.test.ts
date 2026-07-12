import { readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';

// WCAG 2.4.7 (Focus Visible) regression gate (LUM-0042 / LUM-0034). The app's
// accent focus ring used to be OPT-IN — only elements carrying a utility class got
// it, so bare native controls (`<select>`, `<a>`, plain `<button>`, `[tabindex]`
// regions) had NO visible keyboard-focus indicator (iter-11 fix). This locks in the
// baseline: index.css must keep a `:focus-visible` rule that gives every native
// interactive element a real `outline` (not `outline: none`). Structural parse (rule
// blocks, not exact text) so it survives reformatting.

const CSS = readFileSync(join(dirname(fileURLToPath(import.meta.url)), 'index.css'), 'utf8');

// Each top-level rule: `<selector-list> { <body> }`. Good enough for this flat CSS
// (no nesting in index.css); we only inspect selector + whether the body sets a real
// outline.
const RULE = /([^{}]+)\{([^{}]*)\}/g;

function selectorsWithRealFocusOutline(rawCss: string): Set<string> {
  // Strip comments first: they sit in the "selector" span between rules and can
  // contain commas / the literal ":focus-visible", which would corrupt the parse.
  const css = rawCss.replace(/\/\*[\s\S]*?\*\//g, '');
  const found = new Set<string>();
  for (const m of css.matchAll(RULE)) {
    const selectorList = (m[1] ?? '').trim();
    const body = m[2] ?? '';
    if (!selectorList.includes(':focus-visible')) continue;
    // A real outline: `outline:` set to something other than `none` (a width/style/
    // colour or the shorthand). `outline-offset` alone doesn't count.
    const outline = body.match(/(?:^|[;{\s])outline\s*:\s*([^;]+)/i);
    if (!outline) continue;
    if (/^\s*none\b/i.test(outline[1] ?? '')) continue;
    for (const sel of selectorList.split(',')) found.add(sel.trim());
  }
  return found;
}

describe('WCAG 2.4.7 focus-visible baseline (LUM-0034)', () => {
  const withOutline = selectorsWithRealFocusOutline(CSS);

  it('parses a meaningful number of focus-visible rules', () => {
    // Guard against a broken parse silently passing the assertions below.
    expect(withOutline.size).toBeGreaterThan(3);
  });

  it('gives every bare native interactive element a keyboard focus outline', () => {
    // These are the exact controls the opt-in system missed. Each must appear as a
    // standalone `<element>:focus-visible` selector carrying a real outline.
    for (const el of ['a', 'button', 'select', 'input', 'textarea']) {
      expect(
        withOutline.has(`${el}:focus-visible`),
        `${el}:focus-visible must have a visible outline (WCAG 2.4.7 baseline)`
      ).toBe(true);
    }
  });

  it('covers generic [tabindex] focusable regions too', () => {
    expect(withOutline.has('[tabindex]:focus-visible')).toBe(true);
  });
});
