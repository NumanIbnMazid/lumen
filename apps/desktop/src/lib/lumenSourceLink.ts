/** Deep links navigate to a meeting; they never carry content or trigger a write. */
export function lumenSourceRoute(value: unknown): string | null {
  if (typeof value !== 'string') return null;
  const match =
    /^lumen:\/\/meeting\/([0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12})(?:\?t=(0|[1-9][0-9]{0,8}))?$/.exec(
      value
    );
  const meetingId = match?.[1];
  if (
    !match ||
    !meetingId ||
    match[0] !== value ||
    (match[2] !== undefined && Number(match[2]) > 604_800_000)
  )
    return null;
  const base = `/sessions/${meetingId.toLowerCase()}`;
  return match[2] === undefined ? base : `${base}/echo?t=${match[2]}`;
}
