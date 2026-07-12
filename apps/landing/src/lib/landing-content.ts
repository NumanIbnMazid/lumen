// Landing copy for the decided positioning: correction-trained MULTILINGUAL
// meeting memory. Owner direction (2026-07-05): support the most popular
// languages with auto-detection + manual selection; Bengali is a required
// first-class language, NOT the product identity; "code-switching" means
// speakers mixing ANY languages in one session. Single source of truth —
// index.html mirrors LANDING_META for crawlers, HomePage renders at runtime.

export interface CtaLink {
  label: string;
  href: string;
}

/**
 * BCP-47 tags surfaced to crawlers (JSON-LD `inLanguage`). A representative
 * sample of the most popular supported languages — not the exhaustive vendor
 * list. Bengali is deliberately present as a first-class member, not the headline.
 */
export const SUPPORTED_LANGUAGE_TAGS = [
  'en',
  'es',
  'hi',
  'ar',
  'pt',
  'fr',
  'de',
  'bn',
  'ja',
  'ko',
] as const;

export const LANDING_HERO = {
  eyebrow: 'Correction-trained · Multilingual',
  headline: "The meeting memory that learns who's talking — in any language you speak.",
  subhead:
    'Lumen auto-detects the language, keeps up when speakers switch languages mid-meeting, ' +
    'and every time you correct a speaker it remembers — across devices, across meetings.',
  primaryCta: { label: 'Start free — 60 minutes', href: '/checkout?plan=trial' } as CtaLink,
  secondaryCta: { label: 'See pricing', href: '#pricing' } as CtaLink,
} as const;

export interface ValueProp {
  title: string;
  body: string;
}

export const LANDING_VALUE_PROPS: ValueProp[] = [
  {
    title: 'Learns your speakers',
    body: 'Rename a speaker once and Lumen keeps it. Corrections sync to every device, so your team’s names are never lost to a reinstall.',
  },
  {
    title: 'Speaks your languages',
    body: 'High-accuracy transcription in the world’s most popular languages — including first-class Bengali. Pick the language yourself or let Lumen detect it automatically.',
  },
  {
    title: 'Handles mixed-language meetings',
    body: 'Real meetings switch languages mid-sentence. Lumen follows code-switched speech instead of forcing every session into one language.',
  },
  {
    title: 'Your memory, everywhere',
    body: 'Meetings, transcripts, and speaker corrections sync to the cloud with conflict-safe merges. Reinstall and pick up exactly where you left off.',
  },
  {
    title: 'Managed and private',
    body: 'No API keys to wrangle. Managed high-accuracy speech-to-text, and your recordings stay yours.',
  },
];

export interface LandingMeta {
  title: string;
  description: string;
  ogTitle: string;
  ogDescription: string;
  ogType: string;
  url: string;
  /** Absolute URL of the social share image (1200×630). */
  ogImage: string;
  /** Accessible description of the share image. */
  ogImageAlt: string;
  /** OpenGraph locale of the default content (language_TERRITORY). */
  locale: string;
  /** Crawl directive. Auth/checkout pages set `noindex, nofollow`. */
  robots?: string;
}

/** Absolute site origin (no trailing slash) — one place to change the domain. */
export const SITE_ORIGIN = 'https://lumen.app';

export const LANDING_META: LandingMeta = {
  title: 'Lumen — correction-trained multilingual meeting memory',
  description:
    'Lumen transcribes meetings in the world’s most popular languages — auto-detected or ' +
    'manually chosen, seamless when speakers mix languages — and learns your speaker ' +
    'corrections across devices.',
  ogTitle: 'Lumen — meeting memory that learns who’s talking',
  ogDescription:
    'Multilingual transcription with automatic language detection and code-switching support, ' +
    'that remembers your speaker corrections across devices and meetings.',
  ogType: 'website',
  url: `${SITE_ORIGIN}/`,
  // Must be a raster (PNG): Facebook / X / LinkedIn / Slack do NOT render SVG
  // og:images, so an SVG here means every share shows a blank preview card. The PNG
  // is rasterized 1:1 from og-image.svg at the declared 1200×630.
  ogImage: `${SITE_ORIGIN}/og-image.png`,
  ogImageAlt: 'Lumen — multilingual meeting memory that learns who’s talking',
  locale: 'en_US',
};

/**
 * Per-route metadata derived from {@link LANDING_META} (LUM-0038). Each route
 * gets its own title + description + canonical so pages are indexed distinctly;
 * auth/checkout pages are `noindex` (thin/private, must never rank). `path` is
 * an absolute path beginning with `/`.
 */
export function makeRouteMeta(
  overrides: Partial<LandingMeta> & { path: string; title: string; description: string }
): LandingMeta {
  const { path, ...rest } = overrides;
  return {
    ...LANDING_META,
    url: `${SITE_ORIGIN}${path}`,
    ogTitle: overrides.title,
    ogDescription: overrides.description,
    ...rest,
  };
}

const NOINDEX = 'noindex, nofollow';

export const LOGIN_META = makeRouteMeta({
  path: '/login',
  title: 'Sign in · Lumen',
  description: 'Sign in to your Lumen account.',
  robots: NOINDEX,
});

export const ACCOUNT_META = makeRouteMeta({
  path: '/account',
  title: 'Your account · Lumen',
  description: 'Manage your Lumen subscription and billing.',
  robots: NOINDEX,
});

export const CHECKOUT_META = makeRouteMeta({
  path: '/checkout',
  title: 'Checkout · Lumen',
  description: 'Complete your Lumen subscription.',
  robots: NOINDEX,
});

/** Indexable per-slug metadata for a legal page (title comes from LEGAL_PAGES). */
export function legalMeta(slug: string, title: string): LandingMeta {
  return makeRouteMeta({
    path: `/legal/${slug}`,
    title: `${title} · Lumen`,
    description: `${title} for Lumen — the multilingual meeting-memory app.`,
  });
}
