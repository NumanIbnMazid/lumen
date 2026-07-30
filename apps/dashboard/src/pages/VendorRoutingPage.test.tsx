import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import {
  RoutingPrimaryVendorSelect,
  RoutingProblemsAlert,
  visibleRoutingProblems,
} from './VendorRoutingPage.js';

describe('VendorRoutingPage malformed-policy accessibility', () => {
  it('renders local chain errors and links the invalid capability control to them', () => {
    const localProblem = "stt.live fallback: primary vendor 'soniox' cannot also be a fallback";
    const problems = visibleRoutingProblems([localProblem], null);
    const html = renderToStaticMarkup(
      <>
        <RoutingProblemsAlert problems={problems} />
        <RoutingPrimaryVendorSelect
          capability="stt.live"
          current="soniox"
          options={[{ id: 'soniox', displayName: 'Soniox' }]}
          problems={problems}
          onChange={() => {}}
        />
        <span id="routing-help-stt.live">Live transcription routing help</span>
      </>
    );

    expect(html).toContain('id="routing-errors"');
    expect(html).toContain('role="alert"');
    expect(html).toContain('aria-invalid="true"');
    expect(html).toContain('aria-describedby="routing-help-stt.live routing-errors"');
    expect(html).toContain(localProblem.replaceAll("'", '&#x27;'));
  });

  it('deduplicates the same local and server problem', () => {
    expect(visibleRoutingProblems(['stt.live: broken'], ['stt.live: broken'])).toEqual([
      'stt.live: broken',
    ]);
  });
});
