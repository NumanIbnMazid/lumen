/** Only application-owned labels may reach a shareable report. Never include IPC args. */
const ACTIONS: Readonly<Record<string, string>> = {
  get_chatgpt_plan_status: 'Check ChatGPT connection',
  start_chatgpt_plan_sign_in: 'Connect ChatGPT account',
  cancel_chatgpt_plan_sign_in: 'Cancel ChatGPT sign-in',
  select_chatgpt_plan_account: 'Switch ChatGPT account',
  disconnect_chatgpt_plan_account: 'Sign out of ChatGPT connection',
  list_chatgpt_plan_models: 'Load ChatGPT account models',
  start_recording: 'Start recording',
  stop_recording: 'Stop recording',
  pause_recording: 'Pause recording',
  resume_recording: 'Resume recording',
  start_transcription: 'Start live captions',
  stop_transcription: 'Stop live captions',
  get_active_transcription_backend: 'Check live caption setup',
  get_active_meeting_id: 'Find active recording',
  is_recording_active: 'Check recording status',
  mute_audio: 'Change microphone mute',
  check_screen_recording_permission: 'Check system audio permission',
  request_screen_recording_permission: 'Request system audio permission',
  get_settings: 'Load settings',
  get_custom_vocabulary: 'Load vocabulary',
  save_custom_vocabulary: 'Save vocabulary',
  get_calendar_url: 'Load calendar settings',
  set_calendar_url: 'Save calendar settings',
  list_todays_events: 'Check calendar connection',
  resolve_meeting_conflict: 'Resolve sync conflict',
  list_unresolved_sync_conflicts: 'Load sync conflicts',
  set_sync_pause_state: 'Change sync pause setting',
  import_profile_avatar: 'Import profile photo',
  supabase_delete_my_account: 'Delete account',
  generate_summary: 'Generate recap',
  get_summary: 'Load recap',
  list_summary_versions: 'Load recap history',
  restore_summary_version: 'Restore recap version',
  update_summary: 'Save recap',
  sync_summary_document: 'Save recap document',
  get_speaker_snippet: 'Play speaker sample',
  cancel_personal_chat: 'Stop AI response',
  cancel_chat_response: 'Stop chat response',
  finalize_recording: 'Save recording',
  save_settings: 'Save settings',
  update_settings: 'Save settings',
  render_app: 'Display application',
  render_settings: 'Display settings',
  render_recap: 'Display recap',
  uncaught_error: 'Run application',
  unhandled_promise: 'Complete background action',
  choose_recordings_folder: 'Choose recording folder',
  choose_export_location: 'Choose export location',
  choose_backup_folder: 'Choose backup folder',
  copy_diagnostics: 'Copy diagnostic report',
  get_diagnostic_info: 'Load diagnostics',
  ask_across_meetings: 'Ask library',
  open_folder: 'Choose a folder',
  open_export_folder: 'Open export folder',
  export_meeting: 'Export session',
  export_transcript: 'Export transcript',
  export_audio: 'Export audio',
  export_meeting_bundle: 'Export session bundle',
  export_meeting_markdown: 'Export session notes',
  set_personal_backup_config: 'Save backup settings',
  run_personal_backup: 'Back up library',
  open_personal_backup_folder: 'Open backup folder',
  preview_personal_backup: 'Preview backup restore',
  restore_personal_backup: 'Restore backup',
  export_summary: 'Export summary',
  get_settings_boot: 'Load startup settings',
  trigger_personal_backup: 'Back up session',
  backup_meeting: 'Back up session',
  get_personal_backup_status: 'Check personal backup',
  get_personal_backup_storage: 'Measure storage usage',
  preview_personal_backup_cleanup: 'Review older backup copies',
  cleanup_personal_backups: 'Remove older backup copies',
  save_personal_backup_settings: 'Save backup settings',
  trigger_cloud_sync_now: 'Sync library',
  get_meeting: 'Load session',
  search_meetings_page: 'Load sessions',
  list_trashed_meetings: 'Load trash',
  delete_meeting: 'Move session to trash',
  permanently_delete_meeting: 'Delete session permanently',
  restore_meeting: 'Restore session',
  rename_meeting: 'Rename session',
  empty_trash: 'Empty trash',
  get_meeting_playback_path: 'Play recording',
  get_transcript_segments: 'Load transcript',
  get_transcript_segments_since: 'Refresh transcript',
  meeting_recovery_status: 'Check recording recovery',
  send_chat_message: 'Send session chat message',
  send_personal_chat: 'Send AI chat message',
  ask_library: 'Ask library',
  send_library_chat: 'Ask library',
  list_chat_messages: 'Load chat',
  clear_chat_messages: 'Clear chat',
  run_meeting_followup: 'Generate session recap',
  regenerate_recap: 'Generate session recap',
  list_voice_library_profiles: 'Load voice profiles',
  rename_voice_profile: 'Rename voice profile',
  delete_voice_profile: 'Delete voice profile',
  merge_voice_profiles: 'Merge voice profiles',
  unlink_speaker_from_voice_profile: 'Unlink speaker from voice profile',
  create_voice_profile: 'Create voice profile',
  link_speaker_to_voice_profile: 'Link speaker to voice profile',
  list_notes: 'Load notes',
  create_note: 'Add note',
  update_note: 'Save note',
  delete_note: 'Delete note',
  list_folders: 'Load folders',
  create_folder: 'Create folder',
  delete_folder: 'Delete folder',
  list_tags: 'Load tags',
  delete_tag: 'Delete tag',
  tags_for_meeting: 'Load session tags',
  tag_meeting: 'Tag session',
  untag_meeting: 'Remove session tag',
  set_meeting_folder: 'Move session to folder',
  open_pulse_window: 'Open recording controls',
  hide_pulse_window: 'Hide recording controls',
  open_overlay_window: 'Open captions window',
  close_overlay_window: 'Close captions window',
  focus_main_window: 'Open main window',
  open_cloud_sync_settings: 'Open storage settings',
  supabase_sign_in_with_password: 'Sign in',
  supabase_sign_in_with_oauth: 'Sign in with Google',
  get_supabase_auth_status: 'Check sign-in',
  supabase_sign_out: 'Sign out',
  supabase_request_password_reset: 'Request password reset',
  remove_device: 'Remove device',
};

export type ErrorContext = { command?: string };

export function safeAction(context?: ErrorContext): { action: string; command?: string } {
  const command = context && ownValue(context, 'command');
  const action =
    typeof command === 'string' && Object.hasOwn(ACTIONS, command) ? ACTIONS[command] : undefined;
  if (action && typeof command === 'string') {
    return { action, command };
  }
  return { action: 'Complete action' };
}

function ownValue(value: object, field: string): unknown {
  try {
    return Object.getOwnPropertyDescriptor(value, field)?.value;
  } catch {
    return undefined;
  }
}

/** Bounded, known-field inspection for classification only. Never return this text to users/logs. */
export function errorEvidence(reason: unknown): string {
  const fragments: string[] = [];
  const seen = new Set<object>();
  let remaining = 8192;
  function visit(value: unknown, depth: number, field?: string): void {
    if (depth > 5 || remaining <= 0 || seen.size >= 24) return;
    if (typeof value === 'string') {
      if ((field === 'status' || field === 'statusCode') && /^[45]\d{2}$/.test(value)) {
        fragments.push(`HTTP ${value}`);
        return;
      }
      const part = value.slice(0, Math.min(remaining, 4096));
      remaining -= part.length;
      fragments.push(part);
      if (part.startsWith('{') && value.length <= 4096) {
        try {
          visit(JSON.parse(part), depth + 1);
        } catch {
          /* Non-JSON backend message. */
        }
      }
      return;
    }
    if (
      typeof value === 'number' &&
      (field === 'status' || field === 'statusCode') &&
      Number.isInteger(value) &&
      value >= 400 &&
      value <= 599
    ) {
      fragments.push(`HTTP ${value}`);
      return;
    }
    if (!value || typeof value !== 'object' || seen.has(value)) return;
    seen.add(value);
    for (const key of [
      'code',
      'name',
      'message',
      'status',
      'statusCode',
      'error',
      'cause',
      'response',
      'reason',
      'details',
    ]) {
      visit(ownValue(value, key), depth + 1, key);
    }
    // Error.name normally lives on its prototype; do not call getters or toString.
    try {
      const prototype = Object.getPrototypeOf(value) as object | null;
      if (prototype) visit(ownValue(prototype, 'name'), depth + 1);
    } catch {
      /* A hostile proxy must not break error reporting. */
    }
  }
  visit(reason, 0);
  return fragments.join('\n');
}

export function safeTechnicalSignature(evidence: string): string {
  const signatures = new Set<string>();
  for (const token of evidence.match(
    /\b(?:TypeError|ReferenceError|RangeError|SyntaxError|AbortError|NotAllowedError|NotFoundError|NotReadableError|SecurityError|SQLITE_BUSY|SQLITE_LOCKED|SQLITE_CORRUPT|SQLITE_CONSTRAINT|ENOENT|EACCES|EPERM|ENOSPC|ECONNREFUSED|ECONNRESET|ETIMEDOUT|LIVE_CAPTIONS_NOT_CONFIGURED|INVALID_AI_RESPONSE)\b/g
  ) ?? []) {
    signatures.add(token);
  }
  for (const match of evidence.matchAll(
    /\b(?:http(?:\s+status)?|status(?:\s+code)?)\s*[:=]?\s*([45]\d{2})\b/gi
  )) {
    signatures.add(`HTTP ${match[1]}`);
  }
  return [...signatures].slice(0, 6).join(', ') || 'No recognized technical signature';
}
