import { readFileSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';

function parseThemeBlocks(css: string): Map<string, Set<string>> {
  const blocks = new Map<string, Set<string>>();
  const re = /:root\[data-theme="([^"]+)"\]\s*\{([\s\S]*?)\}/g;
  let match: RegExpExecArray | null = re.exec(css);
  while (match) {
    const theme = match[1] ?? '';
    const body = match[2] ?? '';
    const vars = new Set<string>();
    const varRe = /--([a-z0-9-]+)\s*:/gi;
    let varMatch: RegExpExecArray | null = varRe.exec(body);
    while (varMatch) {
      const name = varMatch[1];
      if (name) vars.add(`--${name}`);
      varMatch = varRe.exec(body);
    }
    if (theme) blocks.set(theme, vars);
    match = re.exec(css);
  }
  return blocks;
}

describe('theme token coverage', () => {
  it('ensures each theme defines the full token contract', () => {
    const here = dirname(fileURLToPath(import.meta.url));
    const path = resolve(here, 'themes.css');
    const css = readFileSync(path, 'utf8');
    const blocks = parseThemeBlocks(css);
    expect(blocks.size).toBeGreaterThan(0);

    const allTokens = new Set<string>();
    for (const vars of blocks.values()) {
      for (const v of vars) allTokens.add(v);
    }

    const missingByTheme: Record<string, string[]> = {};
    for (const [theme, vars] of blocks.entries()) {
      const missing = [...allTokens].filter((v) => !vars.has(v)).sort();
      if (missing.length) missingByTheme[theme] = missing;
    }

    expect(missingByTheme).toEqual({});
  });
});

// Accent presets (`data-accent`) are a second, independent token axis layered on
// top of the theme. Each preset re-declares the accent ramp; a light (`daybreak`)
// canvas needs deeper stops, so every preset also ships a paired daybreak
// override. A preset that omits a token — or ships a base block with no daybreak
// pair — silently breaks that accent on one canvas with no error. This guards
// both, mirroring the theme-completeness contract above.
function parseAccentBlocks(css: string, re: RegExp): Map<string, Set<string>> {
  const blocks = new Map<string, Set<string>>();
  let match: RegExpExecArray | null = re.exec(css);
  while (match) {
    const name = match[1] ?? '';
    const body = match[2] ?? '';
    const vars = new Set<string>();
    const varRe = /--([a-z0-9-]+)\s*:/gi;
    let v: RegExpExecArray | null = varRe.exec(body);
    while (v) {
      if (v[1]) vars.add(`--${v[1]}`);
      v = varRe.exec(body);
    }
    if (name) blocks.set(name, vars);
    match = re.exec(css);
  }
  return blocks;
}

describe('accent preset coverage', () => {
  const here = dirname(fileURLToPath(import.meta.url));
  const css = readFileSync(resolve(here, 'themes.css'), 'utf8');
  // Base preset block: `:root[data-accent="x"]` (data-accent is the FIRST attr,
  // so the daybreak variant `:root[data-theme="daybreak"][data-accent=...]` is
  // excluded by the `:root\[data-accent` anchor).
  const base = parseAccentBlocks(css, /:root\[data-accent="([^"]+)"\]\s*\{([\s\S]*?)\}/g);
  const light = parseAccentBlocks(
    css,
    /:root\[data-theme="daybreak"\]\[data-accent="([^"]+)"\]\s*\{([\s\S]*?)\}/g
  );

  it('defines multiple accent presets with paired daybreak variants', () => {
    expect(base.size).toBeGreaterThan(1);
    // Every base preset has a daybreak light override, and vice versa (no orphans).
    expect([...base.keys()].sort()).toEqual([...light.keys()].sort());
  });

  it('every base accent preset declares the full accent-token contract', () => {
    const all = new Set<string>();
    for (const vars of base.values()) for (const v of vars) all.add(v);
    const missing: Record<string, string[]> = {};
    for (const [name, vars] of base.entries()) {
      const gap = [...all].filter((v) => !vars.has(v)).sort();
      if (gap.length) missing[name] = gap;
    }
    expect(missing).toEqual({});
  });

  it('every daybreak accent variant declares the same token set', () => {
    const all = new Set<string>();
    for (const vars of light.values()) for (const v of vars) all.add(v);
    const missing: Record<string, string[]> = {};
    for (const [name, vars] of light.entries()) {
      const gap = [...all].filter((v) => !vars.has(v)).sort();
      if (gap.length) missing[name] = gap;
    }
    expect(missing).toEqual({});
  });
});
