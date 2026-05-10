/** Spoken language for live Speechmatics + batch ASR — kept in sync with Settings → Transcription. */
export const TRANSCRIPTION_LANGUAGE_OPTIONS: { value: string; label: string }[] = [
  { value: 'auto', label: 'Auto (experimental)' },
  { value: 'en', label: 'English' },
  { value: 'bn', label: 'Bengali (বাংলা)' },
  { value: 'hi', label: 'Hindi (हिन्दी)' },
  { value: 'es', label: 'Spanish' },
  { value: 'fr', label: 'French' },
  { value: 'de', label: 'German' },
  { value: 'ja', label: 'Japanese' },
  { value: 'zh', label: 'Chinese (Mandarin)' },
  { value: 'ar', label: 'Arabic' },
  { value: 'pt', label: 'Portuguese' },
  { value: 'ru', label: 'Russian' },
];

/** Shown near language controls when “auto” is selected. */
export const TRANSCRIPTION_LANGUAGE_AUTO_HINT =
  'Automatic language detection is experimental. Choose a specific language when you can for better transcription quality.';
