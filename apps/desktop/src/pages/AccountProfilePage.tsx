// `convertFileSrc` is used elsewhere when resolving local asset paths; the avatar
// itself is now resolved through the shared `useProfileAvatar` hook, which both
// the sidebar and this page subscribe to.
import { invoke } from '@tauri-apps/api/core';
import { open } from '@tauri-apps/plugin-dialog';
import { type KeyboardEvent, useCallback, useEffect, useRef, useState } from 'react';
import DatePicker from 'react-datepicker';
import { createPortal } from 'react-dom';
import { Link, useNavigate } from 'react-router-dom';
import { actionErrorMessage } from '../lib/actionErrorMessage.js';

import 'react-datepicker/dist/react-datepicker.css';

import { PlanUsagePanel } from '../components/PlanUsagePanel.js';
import { PageHeader } from '../components/ui/index.js';
import { useProfileAvatar } from '../hooks/useProfileAvatar.js';
import { type CloudAccountProfile, useSettings } from '../hooks/useSettings.js';
import type { SupabaseAuthStatus } from '../lib/diagnosticsTypes.js';

const EMAIL_PATTERN = /^[^\s@]+@[^\s@]+\.[^\s@]+$/;

function emptyProfile(): CloudAccountProfile {
  return {
    displayName: '',
    dateOfBirth: '',
    profession: '',
    organization: '',
    jobTitle: '',
    avatarFileName: null,
  };
}

export function AccountProfilePage() {
  const navigate = useNavigate();
  const { settings, save } = useSettings();
  const [auth, setAuth] = useState<SupabaseAuthStatus | undefined>(undefined);
  const [form, setForm] = useState<CloudAccountProfile>(emptyProfile());
  const [busy, setBusy] = useState(false);
  const [err, setErr] = useState<string | null>(null);
  const [okMsg, setOkMsg] = useState<string | null>(null);
  const [showDelete, setShowDelete] = useState(false);
  const [deleteBusy, setDeleteBusy] = useState(false);
  const [showReset, setShowReset] = useState(false);
  const [resetEmail, setResetEmail] = useState('');
  const [resetBusy, setResetBusy] = useState(false);

  // Modal focus management (basic — no focus-trap dependency). Captures the
  // previously-focused element on open and restores it on close; modal
  // container is `tabIndex={-1}` so we can focus it programmatically.
  const resetModalRef = useRef<HTMLDivElement>(null);
  const deleteModalRef = useRef<HTMLDivElement>(null);
  const previouslyFocusedRef = useRef<HTMLElement | null>(null);

  useEffect(() => {
    if (!showReset) return;
    previouslyFocusedRef.current = (document.activeElement as HTMLElement | null) ?? null;
    resetModalRef.current?.focus();
    return () => {
      const el = previouslyFocusedRef.current;
      if (el && typeof el.focus === 'function') el.focus();
    };
  }, [showReset]);

  useEffect(() => {
    if (!showDelete) return;
    previouslyFocusedRef.current = (document.activeElement as HTMLElement | null) ?? null;
    deleteModalRef.current?.focus();
    return () => {
      const el = previouslyFocusedRef.current;
      if (el && typeof el.focus === 'function') el.focus();
    };
  }, [showDelete]);

  const onResetKeyDown = useCallback((e: KeyboardEvent<HTMLDivElement>) => {
    if (e.key === 'Escape') {
      e.preventDefault();
      setShowReset(false);
    }
  }, []);

  const onDeleteKeyDown = useCallback((e: KeyboardEvent<HTMLDivElement>) => {
    if (e.key === 'Escape') {
      e.preventDefault();
      setShowDelete(false);
    }
  }, []);

  // Avatar lives in its own slice (shared cache via `useProfileAvatar`). The
  // form changes per keystroke for other fields; isolating the avatar prevents
  // a re-fetch every time the user types in the display-name input.
  const { src: avatarSrc, reload: reloadAvatar } = useProfileAvatar(form.avatarFileName);

  const loadAuth = useCallback(async () => {
    try {
      const s = await invoke<SupabaseAuthStatus>('get_supabase_auth_status');
      setAuth(s);
    } catch {
      setAuth({ signedIn: false, userId: null, userEmail: null, supabaseUrlConfigured: false });
    }
  }, []);

  useEffect(() => {
    void loadAuth();
  }, [loadAuth]);

  // Adopt the profile from settings into the editable form ONLY when the profile
  // itself changes (first load or an external update from another window) — keyed
  // on its content, not the `settings` object identity. Without this, ANY settings
  // change (a theme toggle, a `settings-changed` broadcast from Pulse, or our own
  // save echo) re-ran `setForm` and silently discarded in-progress edits.
  const syncedProfileKeyRef = useRef<string | null>(null);
  useEffect(() => {
    if (!settings) return;
    const incoming = settings.cloudAccountProfile ?? emptyProfile();
    const key = JSON.stringify(incoming);
    if (key === syncedProfileKeyRef.current) return;
    syncedProfileKeyRef.current = key;
    setForm(incoming);
  }, [settings]);

  const persistProfile = useCallback(
    async (next: CloudAccountProfile) => {
      if (!settings) return;
      setBusy(true);
      setErr(null);
      setOkMsg(null);
      try {
        await save({ ...settings, cloudAccountProfile: next });
        // Mark this profile as already-synced so the settings echo it triggers
        // doesn't reset the form and clobber edits made after the save started.
        syncedProfileKeyRef.current = JSON.stringify(next);
        setOkMsg('Saved.');
      } catch (e) {
        setErr(actionErrorMessage(e, 'save_settings'));
      } finally {
        setBusy(false);
      }
    },
    [save, settings]
  );

  const onPickAvatar = useCallback(async () => {
    setErr(null);
    try {
      const sel = await open({
        multiple: false,
        filters: [{ name: 'Images', extensions: ['png', 'jpg', 'jpeg', 'webp', 'gif'] }],
      });
      if (typeof sel !== 'string' || !sel.trim()) return;
      const fileName = await invoke<string>('import_profile_avatar', { sourcePath: sel.trim() });
      const next = { ...form, avatarFileName: fileName };
      setForm(next);
      await persistProfile(next);
      // Drop any cached entry so the sidebar's `useProfileAvatar` re-resolves
      // (the file on disk just changed even if the name re-used an old cache key).
      reloadAvatar();
    } catch (e) {
      setErr(actionErrorMessage(e, 'import_profile_avatar'));
    }
  }, [form, persistProfile, reloadAvatar]);

  const onRemoveAvatar = useCallback(async () => {
    const next = { ...form, avatarFileName: null };
    setForm(next);
    await persistProfile(next);
    reloadAvatar();
  }, [form, persistProfile, reloadAvatar]);

  const dobDate = (() => {
    const t = form.dateOfBirth.trim();
    if (!/^\d{4}-\d{2}-\d{2}$/.test(t)) return null;
    const parts = t.split('-').map((x) => Number.parseInt(x, 10));
    if (parts.length !== 3 || parts.some((n) => !Number.isFinite(n))) return null;
    const y = parts[0];
    const mo = parts[1];
    const da = parts[2];
    if (y === undefined || mo === undefined || da === undefined) return null;
    const dt = new Date(y, mo - 1, da);
    return Number.isNaN(dt.getTime()) ? null : dt;
  })();
  // True when the user has typed something into DOB but it does not parse to a
  // real calendar date (e.g. Feb 30) so we can surface the failure inline.
  const dobInvalid = dobDate === null && form.dateOfBirth.trim() !== '';

  if (auth === undefined || !settings) {
    return (
      <div
        className="mx-auto max-w-lg px-6 py-12 text-sm"
        style={{ color: 'var(--lumen-text-muted)' }}
      >
        Loading…
      </div>
    );
  }

  if (!auth.supabaseUrlConfigured) {
    return (
      <div className="mx-auto max-w-lg space-y-4 px-6 py-12">
        <p className="text-sm" style={{ color: 'var(--lumen-text-secondary)' }}>
          Cloud account features are not enabled for this build.
        </p>
        <Link
          to="/"
          className="text-sm font-medium underline-offset-2 hover:underline"
          style={{ color: 'var(--lumen-text-tertiary)' }}
        >
          ← Home
        </Link>
      </div>
    );
  }

  if (!auth.signedIn) {
    return (
      <div className="mx-auto max-w-lg space-y-4 px-6 py-12">
        <p className="text-sm leading-relaxed" style={{ color: 'var(--lumen-text-secondary)' }}>
          Sign in to manage your profile and security settings.
        </p>
        <Link
          to="/sign-in"
          className="inline-flex rounded-xl border px-4 py-2.5 text-sm font-medium lumen-interactive-hover"
          style={{ borderColor: 'var(--lumen-glass-border)', color: 'var(--lumen-text-primary)' }}
        >
          Sign in
        </Link>
      </div>
    );
  }

  return (
    <div className="mx-auto max-w-lg space-y-8 px-6 py-10">
      <PageHeader
        title="Profile & security"
        subtitle="These details are stored on this device in your settings file. They are not uploaded to Supabase automatically."
      />

      <PlanUsagePanel />

      <div className="glass rounded-2xl p-6 space-y-5">
        <div className="flex flex-wrap items-center gap-4">
          <div
            className="flex h-20 w-20 shrink-0 items-center justify-center overflow-hidden rounded-2xl border text-xs font-medium"
            style={{
              borderColor: 'var(--lumen-glass-border)',
              backgroundColor: 'var(--lumen-input-fill)',
              color: 'var(--lumen-text-muted)',
            }}
          >
            {avatarSrc ? (
              <img src={avatarSrc} alt="" className="h-full w-full object-cover" />
            ) : (
              <span>Photo</span>
            )}
          </div>
          <div className="flex flex-wrap gap-2">
            <button
              type="button"
              disabled={busy}
              onClick={() => void onPickAvatar()}
              className="rounded-xl border px-3 py-2 text-sm font-medium lumen-interactive-hover disabled:opacity-50"
              style={{
                borderColor: 'var(--lumen-glass-border)',
                color: 'var(--lumen-text-primary)',
              }}
            >
              Change photo
            </button>
            {form.avatarFileName ? (
              <button
                type="button"
                disabled={busy}
                onClick={() => void onRemoveAvatar()}
                className="rounded-xl px-3 py-2 text-sm font-medium lumen-danger-hover disabled:opacity-50"
                style={{ color: 'var(--lumen-text-secondary)' }}
              >
                Remove photo
              </button>
            ) : null}
          </div>
        </div>

        <label className="flex flex-col gap-1.5">
          <span
            className="text-xs font-medium uppercase tracking-wider"
            style={{ color: 'var(--lumen-text-secondary)' }}
          >
            Display name
          </span>
          <input
            type="text"
            className="glass-input w-full rounded-xl px-3.5 py-2.5 text-sm outline-none focus:glass-input-focus"
            style={{ color: 'var(--lumen-text-primary)' }}
            value={form.displayName}
            onChange={(e) => setForm((f) => ({ ...f, displayName: e.target.value }))}
          />
        </label>

        <div className="flex flex-col gap-1.5">
          <span
            className="text-xs font-medium uppercase tracking-wider"
            style={{ color: 'var(--lumen-text-secondary)' }}
          >
            Date of birth
          </span>
          <div
            className="glass-input flex w-full items-center gap-2 rounded-xl px-3 py-2 focus-within:glass-input-focus text-sm"
            style={{ color: 'var(--lumen-text-primary)' }}
          >
            <DatePicker
              selected={dobDate}
              onChange={
                ((date: Date | null) => {
                  if (!date) {
                    setForm((f) => ({ ...f, dateOfBirth: '' }));
                    return;
                  }
                  const y = date.getFullYear();
                  const m = String(date.getMonth() + 1).padStart(2, '0');
                  const d = String(date.getDate()).padStart(2, '0');
                  setForm((f) => ({ ...f, dateOfBirth: `${y}-${m}-${d}` }));
                }) as (date: Date[] | null) => void
              }
              dateFormat="dd/MM/yyyy"
              placeholderText="dd/mm/yyyy"
              isClearable
              showMonthDropdown
              showYearDropdown
              dropdownMode="select"
              yearDropdownItemNumber={90}
              scrollableYearDropdown
              className="w-full bg-transparent text-sm outline-none"
              popperClassName="lumen-datepicker-popper"
              calendarClassName="lumen-datepicker"
              popperProps={{ strategy: 'fixed' }}
              popperContainer={({ children }) => createPortal(children, document.body)}
            />
          </div>
          {dobInvalid ? (
            <p className="text-xs" style={{ color: 'var(--lumen-status-warn-text)' }}>
              That date is not valid on the calendar. Pick a real day or clear the field.
            </p>
          ) : null}
        </div>

        <label className="flex flex-col gap-1.5">
          <span
            className="text-xs font-medium uppercase tracking-wider"
            style={{ color: 'var(--lumen-text-secondary)' }}
          >
            Profession
          </span>
          <input
            type="text"
            className="glass-input w-full rounded-xl px-3.5 py-2.5 text-sm outline-none focus:glass-input-focus"
            style={{ color: 'var(--lumen-text-primary)' }}
            value={form.profession}
            onChange={(e) => setForm((f) => ({ ...f, profession: e.target.value }))}
          />
        </label>

        <label className="flex flex-col gap-1.5">
          <span
            className="text-xs font-medium uppercase tracking-wider"
            style={{ color: 'var(--lumen-text-secondary)' }}
          >
            Organization
          </span>
          <input
            type="text"
            className="glass-input w-full rounded-xl px-3.5 py-2.5 text-sm outline-none focus:glass-input-focus"
            style={{ color: 'var(--lumen-text-primary)' }}
            value={form.organization}
            onChange={(e) => setForm((f) => ({ ...f, organization: e.target.value }))}
          />
        </label>

        <label className="flex flex-col gap-1.5">
          <span
            className="text-xs font-medium uppercase tracking-wider"
            style={{ color: 'var(--lumen-text-secondary)' }}
          >
            Job title
          </span>
          <input
            type="text"
            className="glass-input w-full rounded-xl px-3.5 py-2.5 text-sm outline-none focus:glass-input-focus"
            style={{ color: 'var(--lumen-text-primary)' }}
            value={form.jobTitle}
            onChange={(e) => setForm((f) => ({ ...f, jobTitle: e.target.value }))}
          />
        </label>

        <div className="flex flex-wrap gap-2 pt-1">
          <button
            type="button"
            disabled={busy}
            onClick={() => void persistProfile(form)}
            className="rounded-xl px-4 py-2.5 text-sm font-semibold text-white transition-opacity hover:opacity-95 disabled:opacity-40"
            style={{
              background:
                'linear-gradient(135deg, var(--lumen-accent-from), var(--lumen-accent-via) 52%, var(--lumen-accent-to))',
              boxShadow: '0 8px 22px -10px var(--lumen-accent-glow)',
            }}
          >
            {busy ? 'Saving…' : 'Save profile'}
          </button>
        </div>

        {okMsg ? (
          <p className="text-sm" style={{ color: 'var(--lumen-status-success-text)' }}>
            {okMsg}
          </p>
        ) : null}
        {err ? (
          <p className="text-sm" style={{ color: 'var(--lumen-status-live-text)' }}>
            {err}
          </p>
        ) : null}
      </div>

      <div className="glass rounded-2xl p-6 space-y-4">
        <h2 className="text-sm font-semibold" style={{ color: 'var(--lumen-text-primary)' }}>
          Password
        </h2>
        <p className="text-xs leading-relaxed" style={{ color: 'var(--lumen-text-muted)' }}>
          Reset link is sent by email (check spam). Use the email you sign in with.
        </p>
        <button
          type="button"
          className="rounded-xl border px-4 py-2.5 text-sm font-medium lumen-interactive-hover"
          style={{ borderColor: 'var(--lumen-glass-border)', color: 'var(--lumen-text-primary)' }}
          onClick={() => {
            setShowReset(true);
            setResetEmail(auth.userEmail ?? '');
          }}
        >
          Forgot password — email reset link
        </button>
      </div>

      {showReset ? (
        <div
          ref={resetModalRef}
          tabIndex={-1}
          role="alertdialog"
          aria-modal="true"
          aria-labelledby="lumen-reset-modal-title"
          onKeyDown={onResetKeyDown}
          className="lumen-modal-panel fixed inset-0 z-50 flex items-center justify-center px-4 outline-none"
          style={{ backgroundColor: 'var(--lumen-modal-scrim)' }}
        >
          <div
            className="glass w-full max-w-md rounded-2xl p-6 space-y-4"
            style={{ borderColor: 'var(--lumen-glass-border)' }}
          >
            <h3
              id="lumen-reset-modal-title"
              className="text-base font-semibold"
              style={{ color: 'var(--lumen-text-primary)' }}
            >
              Email reset link
            </h3>
            <input
              type="email"
              pattern="[^\s@]+@[^\s@]+\.[^\s@]+"
              className="glass-input w-full rounded-xl px-3.5 py-2.5 text-sm outline-none focus:glass-input-focus"
              style={{ color: 'var(--lumen-text-primary)' }}
              value={resetEmail}
              onChange={(e) => setResetEmail(e.target.value)}
              placeholder="you@company.com"
            />
            <div className="flex justify-end gap-2">
              <button
                type="button"
                className="rounded-xl px-3 py-2 text-sm lumen-interactive-hover"
                style={{ color: 'var(--lumen-text-secondary)' }}
                onClick={() => setShowReset(false)}
              >
                Cancel
              </button>
              <button
                type="button"
                disabled={resetBusy || !resetEmail.trim() || !EMAIL_PATTERN.test(resetEmail.trim())}
                className="rounded-xl px-4 py-2 text-sm font-medium text-white disabled:opacity-40"
                style={{
                  background:
                    'linear-gradient(135deg, var(--lumen-accent-from), var(--lumen-accent-via) 52%, var(--lumen-accent-to))',
                }}
                onClick={async () => {
                  const candidate = resetEmail.trim();
                  if (!EMAIL_PATTERN.test(candidate)) {
                    setErr('Enter a valid email address.');
                    return;
                  }
                  setResetBusy(true);
                  setErr(null);
                  try {
                    await invoke('supabase_request_password_reset', { email: candidate });
                    setShowReset(false);
                    setOkMsg(
                      'If that address has an account, a reset email is on its way — check your inbox and spam folder.'
                    );
                  } catch (e) {
                    setErr(actionErrorMessage(e, 'supabase_request_password_reset'));
                  } finally {
                    setResetBusy(false);
                  }
                }}
              >
                {resetBusy ? 'Sending…' : 'Send link'}
              </button>
            </div>
          </div>
        </div>
      ) : null}

      <div
        className="glass rounded-2xl border p-6 space-y-3"
        style={{ borderColor: 'var(--lumen-status-live-border)' }}
      >
        <h2 className="text-sm font-semibold" style={{ color: 'var(--lumen-status-live-text)' }}>
          Delete cloud account
        </h2>
        <p className="text-xs leading-relaxed" style={{ color: 'var(--lumen-text-secondary)' }}>
          Permanently deletes your Supabase login for this app. Turso rows already stored for your
          user id may still exist until your administrator runs cleanup. Local recordings stay on
          this computer until you delete them in the app.
        </p>
        <button
          type="button"
          className="rounded-xl px-4 py-2.5 text-sm font-medium lumen-btn-danger"
          onClick={() => setShowDelete(true)}
        >
          Delete my account…
        </button>
      </div>

      {showDelete ? (
        <div
          ref={deleteModalRef}
          tabIndex={-1}
          role="alertdialog"
          aria-modal="true"
          onKeyDown={onDeleteKeyDown}
          className="lumen-modal-panel fixed inset-0 z-50 flex items-center justify-center px-4 outline-none"
          style={{ backgroundColor: 'var(--lumen-modal-scrim)' }}
        >
          <div
            className="glass w-full max-w-md rounded-2xl p-6 space-y-4"
            style={{ borderColor: 'var(--lumen-glass-border)' }}
          >
            <p className="text-sm leading-relaxed" style={{ color: 'var(--lumen-text-primary)' }}>
              Delete your cloud account? You will be signed out and must register again to sync.
            </p>
            <div className="flex justify-end gap-2">
              <button
                type="button"
                className="rounded-xl px-3 py-2 text-sm lumen-interactive-hover"
                style={{ color: 'var(--lumen-text-secondary)' }}
                onClick={() => setShowDelete(false)}
              >
                Cancel
              </button>
              <button
                type="button"
                disabled={deleteBusy}
                className="rounded-xl px-4 py-2 text-sm font-medium lumen-btn-danger disabled:opacity-50"
                onClick={async () => {
                  setDeleteBusy(true);
                  setErr(null);
                  let accountDeleted = false;
                  try {
                    await invoke('supabase_delete_my_account');
                    accountDeleted = true;
                    const cleared = emptyProfile();
                    await save({ ...settings, cloudAccountProfile: cleared });
                    setShowDelete(false);
                    navigate('/sign-in', { replace: true });
                  } catch (e) {
                    if (accountDeleted) {
                      setShowDelete(false);
                      setErr(
                        `Your account was deleted, but the profile on this device could not be cleared. ${actionErrorMessage(e, 'save_settings')}`
                      );
                    } else setErr(actionErrorMessage(e, 'supabase_delete_my_account'));
                  } finally {
                    setDeleteBusy(false);
                  }
                }}
              >
                {deleteBusy ? 'Deleting…' : 'Delete account'}
              </button>
            </div>
          </div>
        </div>
      ) : null}

      <Link
        to="/"
        className="inline-block text-sm font-medium underline-offset-2 hover:underline"
        style={{ color: 'var(--lumen-text-tertiary)' }}
      >
        ← Home
      </Link>
    </div>
  );
}
