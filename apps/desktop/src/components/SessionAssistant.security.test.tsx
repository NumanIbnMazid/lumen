// @vitest-environment happy-dom
import { describe, expect, it } from 'vitest';
import { sanitizeAssistantHtml } from './SessionAssistant.js';

describe('sanitizeAssistantHtml', () => {
  it('keeps local transcript evidence links', () => {
    const html = sanitizeAssistantHtml(
      '<p>Decision <a href="#lumen-evidence-42000">[00:42]</a></p>'
    );

    expect(html).toContain('href="#lumen-evidence-42000"');
    expect(html).toContain('Decision');
  });

  it('removes active content and non-evidence URL protocols', () => {
    const html = sanitizeAssistantHtml(
      '<p><a href="javascript:alert(1)" onclick="alert(2)">unsafe link</a>' +
        '<img src="javascript:alert(3)"><strong style="color:red">safe text</strong></p>'
    );

    expect(html).toContain('unsafe link');
    expect(html).toContain('<strong>safe text</strong>');
    expect(html).not.toContain('javascript:');
    expect(html).not.toContain('onclick');
    expect(html).not.toContain('<img');
    expect(html).not.toContain('style=');
  });
});
