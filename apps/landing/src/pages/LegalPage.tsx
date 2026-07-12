import { useEffect } from 'react';
import { Link, useParams } from 'react-router-dom';
import { PageMain } from '../components/PageMain.js';
import { applyDocumentHead } from '../lib/document-head.js';
import { legalMeta, makeRouteMeta } from '../lib/landing-content.js';
import { LEGAL_PAGES, type LegalSlug } from '../lib/legal-content.js';

export function LegalPage() {
  const { slug } = useParams<{ slug: LegalSlug }>();
  const page = slug ? LEGAL_PAGES[slug] : null;
  useEffect(() => {
    applyDocumentHead(
      page
        ? legalMeta(slug ?? '', page.title)
        : makeRouteMeta({
            path: '/legal',
            title: 'Not found · Lumen',
            description: 'This page could not be found.',
            robots: 'noindex, nofollow',
          })
    );
  }, [slug, page]);
  if (!page) {
    return (
      <PageMain className="mx-auto max-w-3xl px-6 py-16">
        <p>Legal page not found.</p>
        <Link to="/">Home</Link>
      </PageMain>
    );
  }
  return (
    <PageMain className="mx-auto max-w-3xl px-6 py-16 prose prose-slate">
      <Link to="/" className="text-sm text-indigo-600 no-underline hover:underline">
        ← Home
      </Link>
      <h1 className="mt-4">{page.title}</h1>
      {page.body.split('\n\n').map((para) => (
        <p key={para.slice(0, 24)}>{para}</p>
      ))}
    </PageMain>
  );
}
