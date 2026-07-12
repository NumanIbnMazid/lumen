import type { ReactNode } from 'react';

/**
 * The single main-content landmark for every landing page, and the skip-link
 * target. Carries `id="main"` (what SiteHeader's "Skip to content" link jumps to)
 * and `tabIndex={-1}` so activating the skip link moves keyboard focus into the
 * content instead of just scrolling — the WCAG 2.4.1 (Bypass Blocks) contract.
 * Centralised here so a new page gets a working skip target for free and can't
 * silently ship a page that keyboard/screen-reader users must tab the nav to reach.
 */
export function PageMain({
  className,
  children,
}: {
  className?: string;
  children: ReactNode;
}) {
  return (
    <main id="main" tabIndex={-1} className={`focus:outline-none ${className ?? ''}`.trim()}>
      {children}
    </main>
  );
}
