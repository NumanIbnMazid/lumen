import type { PricingCardVM } from '@lumen/pricing-presentation';
import { useEffect, useState } from 'react';
import { Link, useLocation } from 'react-router-dom';
import { PageMain } from '../components/PageMain.js';
import { SiteHeader } from '../components/SiteHeader.js';
import { fetchPublicPlans, toPricingCards } from '../lib/api.js';
import { applyDocumentHead } from '../lib/document-head.js';
import { LANDING_HERO, LANDING_META, LANDING_VALUE_PROPS } from '../lib/landing-content.js';
import { injectJsonLd, softwareApplicationJsonLd } from '../lib/structured-data.js';

function Check({ ok }: { ok: boolean }) {
  return <span className={ok ? 'text-emerald-600' : 'text-gray-300'}>{ok ? '✓' : '—'}</span>;
}

function PricingCard({ card }: { card: PricingCardVM }) {
  return (
    <div
      className={`flex flex-col rounded-2xl border p-6 shadow-sm ${
        card.highlighted ? 'border-indigo-500 ring-2 ring-indigo-200' : 'border-gray-200'
      } bg-white`}
    >
      {card.highlighted ? (
        <span className="mb-2 inline-block w-fit rounded-full bg-indigo-100 px-3 py-1 text-xs font-semibold text-indigo-700">
          Most popular
        </span>
      ) : null}
      <h3 className="text-lg font-semibold text-gray-900">{card.name}</h3>
      <div className="mt-2 flex items-baseline gap-1">
        <span className="text-3xl font-bold text-gray-900">{card.priceLabel}</span>
        <span className="text-sm text-gray-500">{card.intervalLabel}</span>
      </div>
      <p className="mt-1 text-sm text-gray-600">{card.includedLabel}</p>
      <p className="text-sm text-gray-600">{card.aiCreditsLabel}</p>
      {card.overageLabel ? <p className="text-xs text-gray-400">{card.overageLabel}</p> : null}
      <ul className="mt-4 space-y-2 text-sm text-gray-700">
        {card.features.map((f) => (
          <li key={f.label} className="flex items-center gap-2">
            <Check ok={f.included} />
            <span className={f.included ? '' : 'text-gray-400'}>{f.label}</span>
          </li>
        ))}
      </ul>
      <Link
        to={`/checkout?plan=${encodeURIComponent(card.slug)}`}
        className={`mt-6 rounded-lg px-4 py-2 text-center text-sm font-semibold ${
          card.highlighted
            ? 'bg-indigo-600 text-white hover:bg-indigo-500'
            : 'bg-gray-900 text-white hover:bg-gray-700'
        }`}
      >
        Choose {card.name}
      </Link>
    </div>
  );
}

export function HomePage() {
  const location = useLocation();
  const [cards, setCards] = useState<PricingCardVM[]>([]);

  useEffect(() => {
    applyDocumentHead(LANDING_META);
    injectJsonLd(softwareApplicationJsonLd(LANDING_META));
  }, []);

  useEffect(() => {
    fetchPublicPlans()
      .then((plans) => setCards(toPricingCards(plans)))
      .catch(console.error);
  }, []);

  useEffect(() => {
    if (location.hash !== '#pricing') return;
    document.getElementById('pricing')?.scrollIntoView({ behavior: 'smooth' });
  }, [location.hash]);

  return (
    <div className="min-h-screen bg-gray-50 text-gray-900">
      <SiteHeader />
      <PageMain className="min-h-screen">
        <header className="mx-auto max-w-5xl px-6 py-16 text-center">
          <p className="text-sm font-semibold uppercase tracking-wide text-indigo-600">
            {LANDING_HERO.eyebrow}
          </p>
          <h1 className="mt-3 text-4xl font-bold tracking-tight sm:text-5xl">
            {LANDING_HERO.headline}
          </h1>
          <p className="mx-auto mt-4 max-w-2xl text-lg text-gray-600">{LANDING_HERO.subhead}</p>
          <div className="mt-8 flex justify-center gap-3">
            <Link
              to={LANDING_HERO.primaryCta.href}
              className="rounded-lg bg-indigo-600 px-5 py-3 font-semibold text-white hover:bg-indigo-500"
            >
              {LANDING_HERO.primaryCta.label}
            </Link>
            <a
              href={LANDING_HERO.secondaryCta.href}
              className="rounded-lg border border-gray-300 px-5 py-3 font-semibold text-gray-700 hover:bg-gray-100"
            >
              {LANDING_HERO.secondaryCta.label}
            </a>
          </div>
        </header>

        <section className="mx-auto max-w-6xl px-6 pb-4">
          <h2 className="mb-8 text-center text-2xl font-bold">Why Lumen</h2>
          <div className="grid gap-6 sm:grid-cols-2">
            {LANDING_VALUE_PROPS.map((prop) => (
              <div key={prop.title} className="rounded-2xl border border-gray-200 bg-white p-6">
                <h3 className="text-lg font-semibold text-gray-900">{prop.title}</h3>
                <p className="mt-2 text-sm text-gray-600">{prop.body}</p>
              </div>
            ))}
          </div>
        </section>

        <section id="pricing" className="mx-auto max-w-6xl px-6 py-20">
          <h2 className="mb-8 text-center text-2xl font-bold">Simple, usage-based plans</h2>
          <div className="grid gap-6 sm:grid-cols-2 lg:grid-cols-3">
            {cards.map((card) => (
              <PricingCard key={card.slug} card={card} />
            ))}
          </div>
        </section>

        <footer className="border-t border-gray-200 bg-white">
          <div className="mx-auto flex max-w-6xl flex-wrap items-center justify-between gap-4 px-6 py-8 text-sm text-gray-500">
            <span>© {new Date().getFullYear()} Lumen</span>
            <nav className="flex gap-4">
              <Link to="/legal/terms" className="hover:text-gray-900">
                Terms
              </Link>
              <Link to="/legal/privacy" className="hover:text-gray-900">
                Privacy
              </Link>
              <Link to="/legal/refund" className="hover:text-gray-900">
                Refunds
              </Link>
              <Link to="/legal/acceptable-use" className="hover:text-gray-900">
                Acceptable use
              </Link>
            </nav>
          </div>
        </footer>
      </PageMain>
    </div>
  );
}
