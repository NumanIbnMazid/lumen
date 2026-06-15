export const LEGAL_PAGES = {
  terms: {
    title: 'Terms of Service',
    body: `These Terms govern your use of Lumen and its cloud services. By creating an account, starting a trial, or purchasing a plan you agree to these Terms.

Paid plans include monthly transcription minutes and AI credits as described at purchase. Usage beyond the allowance is billed as overage or blocked until you upgrade.

Payments are processed by Paddle as Merchant of Record. Subscriptions renew automatically until cancelled. Prices may change for new subscription terms; existing subscriptions retain their plan revision for the current term.

You retain ownership of your recordings and transcripts. You grant us a limited licence to process content solely to provide the Service.`,
  },
  privacy: {
    title: 'Privacy Policy',
    body: `We collect account information, usage metering events, and content you choose to sync to our cloud. Vendor API keys you previously supplied locally are not required for managed plans.

We use sub-processors for speech-to-text and language models as listed in our sub-processors page. We do not sell personal data.

Contact privacy@lumen.app for data subject requests.`,
  },
  refund: {
    title: 'Refund Policy',
    body: `Because Paddle is the Merchant of Record, refund requests are handled according to Paddle's buyer support process and applicable consumer laws.

If you believe you were billed in error, contact support within 14 days of the charge with your Paddle receipt.`,
  },
  'acceptable-use': {
    title: 'Acceptable Use Policy',
    body: `You may not share credentials, resell the Service, automate abuse of trials, or use Lumen to transcribe content you lack rights to record.

One trial per identity and device. Circumventing usage limits may result in suspension.`,
  },
} as const;

export type LegalSlug = keyof typeof LEGAL_PAGES;
