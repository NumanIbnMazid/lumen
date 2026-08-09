export const MEETING_TITLE_MAX_SCALARS = 160;
export const MEETING_QUERY_MAX_SCALARS = 256;
export const MEETING_TITLE_SORT_KEY_MAX_SCALARS = 16;

const LATIN_FOLD = new Map<string, string>();
for (const [folded, variants] of [
  ['a', 'ÀÁÂÃÄÅàáâãäåĀāĂăĄąǍǎÆæ'],
  ['c', 'ÇçĆćĈĉĊċČč'],
  ['d', 'ÐðĎďĐđ'],
  ['e', 'ÈÉÊËèéêëĒēĔĕĖėĘęĚě'],
  ['g', 'ĜĝĞğĠġĢģ'],
  ['h', 'Ĥĥ'],
  ['i', 'ÌÍÎÏìíîïĨĩĪīĬĭĮįİı'],
  ['j', 'Ĵĵ'],
  ['k', 'Ķķ'],
  ['l', 'ĹĺĻļĽľŁł'],
  ['n', 'ÑñŃńŅņŇň'],
  ['o', 'ÒÓÔÕÖØòóôõöøŌōŎŏŐőǑǒŒœ'],
  ['r', 'ŔŕŖŗŘř'],
  ['s', 'ŚśŜŝŞşŠš'],
  ['t', 'ŢţŤťÞþ'],
  ['u', 'ÙÚÛÜùúûüŨũŪūŬŭŮůŰűŲų'],
  ['y', 'ÝýÿŶŷŸ'],
  ['z', 'ŹźŻżŽž'],
] as const) {
  for (const variant of Array.from(variants)) LATIN_FOLD.set(variant, folded);
}

function boundedUnicodeScalars(value: string, limit: number): string {
  return Array.from(value).slice(0, limit).join('');
}

export function boundedMeetingTitleInput(value: string): string {
  return boundedUnicodeScalars(value, MEETING_TITLE_MAX_SCALARS);
}

export function boundedMeetingQueryInput(value: string): string {
  return boundedUnicodeScalars(value, MEETING_QUERY_MAX_SCALARS);
}

/**
 * Stable cross-runtime meeting-title key used before server pagination.
 *
 * Common Latin accents fold beside their base letter without Unicode
 * decomposition, which can expand a valid title many times over. Every input
 * scalar produces exactly one output scalar and only the first 16 participate,
 * so sorting 10k rows has a strict CPU/allocation ceiling. The remaining
 * Unicode scalars compare directly, independent of the machine locale.
 */
export function sessionNameSortKey(value: string): string {
  return Array.from(value)
    .slice(0, MEETING_TITLE_SORT_KEY_MAX_SCALARS)
    .map((scalar) => LATIN_FOLD.get(scalar) ?? Array.from(scalar.toLowerCase())[0] ?? scalar)
    .join('');
}

/** Compare strings by Unicode scalar value, matching SQLite's UTF-8 BINARY order. */
export function compareSessionOrdinalText(left: string, right: string): number {
  const leftScalars = Array.from(left);
  const rightScalars = Array.from(right);
  const sharedLength = Math.min(leftScalars.length, rightScalars.length);
  for (let index = 0; index < sharedLength; index += 1) {
    const leftScalar = leftScalars[index]?.codePointAt(0) ?? 0;
    const rightScalar = rightScalars[index]?.codePointAt(0) ?? 0;
    if (leftScalar !== rightScalar) return leftScalar - rightScalar;
  }
  return leftScalars.length - rightScalars.length;
}

/** Compare normalised meeting titles by the shared ordinal contract. */
export function compareSessionNameText(left: string, right: string): number {
  return compareSessionOrdinalText(sessionNameSortKey(left), sessionNameSortKey(right));
}
