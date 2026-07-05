// Landing copy for the decided positioning: correction-trained multilingual
// meeting memory, with Bengali/code-switching as the proof point (scope decision
// 2026-07-05). Single source of truth — index.html mirrors LANDING_META for
// crawlers, and HomePage renders the hero + value props at runtime.

export interface CtaLink {
  label: string;
  href: string;
}

export const LANDING_HERO = {
  eyebrow: 'Correction-trained · Multilingual',
  headline: "The meeting memory that learns who's talking — in Bangla, English, or both.",
  subhead:
    'Lumen transcribes code-switched Bengali-English meetings, and every time you correct a ' +
    'speaker it remembers — across devices, across meetings.',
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
    title: 'Built for Bangla + code-switching',
    body: 'First-class Bengali and mixed Bangla-English transcription, benchmarked on real code-switched speech — not an afterthought bolted onto an English model.',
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
}

export const LANDING_META: LandingMeta = {
  title: 'Lumen — correction-trained multilingual meeting memory',
  description:
    'Lumen transcribes Bengali and code-switched meetings and learns your speaker corrections ' +
    'across devices. Managed, private, and accurate.',
  ogTitle: 'Lumen — meeting memory that learns who’s talking',
  ogDescription:
    'Code-switched Bengali-English transcription that remembers your speaker corrections across ' +
    'devices and meetings.',
  ogType: 'website',
  url: 'https://lumen.app/',
};
