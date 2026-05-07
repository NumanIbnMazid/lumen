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
