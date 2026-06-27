/** Stable key for when the plan revision modal should (re)initialize its draft. */
export function planRevisionModalInitKey(args: {
  open: boolean;
  mode: 'create' | 'edit';
  editRevisionId?: string | null | undefined;
  initialBaseId?: string | undefined;
  suggestedPriceUsd?: number | undefined;
}): string {
  if (!args.open) return '';
  return `${args.mode}:${args.editRevisionId ?? ''}:${args.initialBaseId ?? ''}:${args.suggestedPriceUsd ?? ''}`;
}

/** Returns true when a new init key should replace the user's in-progress draft. */
export function shouldInitializePlanRevisionDraft(
  open: boolean,
  lastInitKey: string,
  initKey: string
): boolean {
  if (!open) return false;
  return lastInitKey !== initKey;
}
