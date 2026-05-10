import { describe, expect, it } from 'vitest';

import { accentColors, defaultAccent, glass } from './tokens.js';

describe('glass tokens', () => {
  it('includes backdrop blur strings', () => {
    expect(glass.backdropFilter).toContain('blur');
    expect(glass.border).toContain('solid');
  });
});

describe('accentColors', () => {
  it('covers expected accent keys', () => {
    expect(accentColors.sky).toMatch(/^#/);
    expect(Object.keys(accentColors).sort()).toContain(defaultAccent);
  });
});
