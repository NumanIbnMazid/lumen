/**
 * When a "your recap is ready" notification is worth sending (LUM-0260).
 *
 * `useDesktopNotificationWarmup` has asked for notification permission at
 * startup since it shipped, with a comment promising exactly this toast, and
 * `sendNotification` appeared **zero times** in the repository. Asking someone
 * for a permission and never using it is a small dishonesty in the product.
 *
 * The rules below are the whole feature. Getting them wrong turns a useful
 * signal into the kind of notification people disable.
 */

export interface NotifyContext {
  /** The OS has granted permission. Without it there is nothing to send. */
  permissionGranted: boolean;
  /** The Lumen window is focused, i.e. the reader is already looking. */
  windowFocused: boolean;
  /** Whether the recap actually succeeded. */
  succeeded: boolean;
}

/**
 * Notify only when the reader would otherwise miss it.
 *
 * Sending while the window is focused is noise: the recap tab is already on
 * screen and updates itself. The whole point of the permission was
 * "while the app is in the background".
 */
export function shouldNotifyRecapReady({
  permissionGranted,
  windowFocused,
  succeeded,
}: NotifyContext): boolean {
  if (!permissionGranted) return false;
  if (!succeeded) return false;
  return !windowFocused;
}

/**
 * A title long enough to identify the meeting, short enough that the OS does
 * not truncate it into something ambiguous.
 */
const MAX_TITLE_CHARS = 60;

export function recapNotificationBody(meetingTitle: string | null | undefined): string {
  const trimmed = (meetingTitle ?? '').trim().replace(/\s+/g, ' ');
  if (!trimmed) return 'Your recap is ready.';
  // Cut with the spread operator rather than slice: slice splits UTF-16 code
  // units and would orphan a combining mark in Bengali or an emoji half
  // (LUM-0253).
  const characters = [...trimmed];
  const shortened =
    characters.length > MAX_TITLE_CHARS
      ? `${characters.slice(0, MAX_TITLE_CHARS).join('')}…`
      : trimmed;
  return `Your recap for “${shortened}” is ready.`;
}
