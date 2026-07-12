import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import { PageMain } from './PageMain.js';

describe('PageMain (skip-link target)', () => {
  it('renders the #main landmark that SiteHeader "Skip to content" targets', () => {
    const html = renderToStaticMarkup(<PageMain className="mx-auto max-w-lg">body</PageMain>);
    // id="main" is the skip-link anchor; tabindex=-1 makes activating the link
    // move keyboard focus INTO the content, not merely scroll (WCAG 2.4.1).
    expect(html).toContain('id="main"');
    expect(html).toContain('tabindex="-1"');
    expect(html).toMatch(/<main[^>]*>body<\/main>/);
    // caller styling is preserved alongside the base focus reset.
    expect(html).toContain('mx-auto max-w-lg');
    expect(html).toContain('focus:outline-none');
  });

  it('is a single main landmark (no duplicate/nested main)', () => {
    const html = renderToStaticMarkup(<PageMain>x</PageMain>);
    expect(html.match(/<main/g)?.length).toBe(1);
  });
});
