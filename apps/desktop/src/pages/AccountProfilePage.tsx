import { convertFileSrc, invoke } from '@tauri-apps/api/core';
import { open } from '@tauri-apps/plugin-dialog';
import { useCallback, useEffect, useState } from 'react';
import DatePicker from 'react-datepicker';
import { createPortal } from 'react-dom';
import { Link, useNavigate } from 'react-router-dom';

import 'react-datepicker/dist/react-datepicker.css';

import { type CloudAccountProfile, useSettings } from '../hooks/useSettings.js';
import type { SupabaseAuthStatus } from '../lib/diagnosticsTypes.js';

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
  const [avatarSrc, setAvatarSrc] = useState<string | null>(null);
  const [err, setErr] = useState<string | null>(null);
  const [okMsg, setOkMsg] = useState<string | null>(null);
  const [showDelete, setShowDelete] = useState(false);
  const [deleteBusy, setDeleteBusy] = useState(false);
  const [showReset, setShowReset] = useState(false);
  const [resetEmail, setResetEmail] = useState('');
  const [resetBusy, setResetBusy] = useState(false);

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

  useEffect(() => {
    if (!settings) return;
    setForm(settings.cloudAccountProfile ?? emptyProfile());
  }, [settings]);

  useEffect(() => {
    let cancelled = false;
    const run = async () => {
      const name = form.avatarFileName?.trim();
      if (!name) {
        if (!cancelled) setAvatarSrc(null);
        return;
      }
      try {
        const p = await invoke<string | null>('resolve_profile_avatar_path', {
          avatarFileName: name,
        });
        if (!cancelled) setAvatarSrc(p ? convertFileSrc(p) : null);
      } catch {
        if (!cancelled) setAvatarSrc(null);
      }
    };
    void run();
    return () => {
      cancelled = true;
    };
  }, [form.avatarFileName]);

  const persistProfile = useCallback(
    async (next: CloudAccountProfile) => {
      if (!settings) return;
      setBusy(true);
      setErr(null);
      setOkMsg(null);
      try {
        await save({ ...settings, cloudAccountProfile: next });
        setOkMsg('Saved.');
      } catch (e) {
        setErr(e instanceof Error ? e.message : String(e));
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
    } catch (e) {
      setErr(e instanceof Error ? e.message : String(e));
    }
  }, [form, persistProfile]);

  const onRemoveAvatar = useCallback(async () => {
    const next = { ...form, avatarFileName: null };
    setForm(next);
    await persistProfile(next);
  }, [form, persistProfile]);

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
      <div>
        <h1
          className="text-2xl font-semibold tracking-tight"
          style={{ color: 'var(--lumen-text-primary)' }}
        >
          Profile &amp; security
        </h1>
        <p
          className="mt-2 text-sm leading-relaxed"
          style={{ color: 'var(--lumen-text-secondary)' }}
        >
          These details are stored on this device in your settings file. They are not uploaded to
          Supabase automatically.
        </p>
      </div>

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
          className="lumen-modal-panel fixed inset-0 z-50 flex items-center justify-center px-4"
          style={{ backgroundColor: 'var(--lumen-modal-scrim)' }}
        >
          <div
            className="glass w-full max-w-md rounded-2xl p-6 space-y-4"
            style={{ borderColor: 'var(--lumen-glass-border)' }}
          >
            <h3 className="text-base font-semibold" style={{ color: 'var(--lumen-text-primary)' }}>
              Email reset link
            </h3>
            <input
              type="email"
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
                disabled={resetBusy || !resetEmail.trim()}
                className="rounded-xl px-4 py-2 text-sm font-medium text-white disabled:opacity-40"
                style={{
                  background:
                    'linear-gradient(135deg, var(--lumen-accent-from), var(--lumen-accent-via) 52%, var(--lumen-accent-to))',
                }}
                onClick={async () => {
                  setResetBusy(true);
                  setErr(null);
                  try {
                    await invoke('supabase_request_password_reset', { email: resetEmail.trim() });
                    setShowReset(false);
                    setOkMsg('If that address has an account, a reset email is on its way.');
                  } catch (e) {
                    setErr(e instanceof Error ? e.message : String(e));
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
          className="lumen-modal-panel fixed inset-0 z-50 flex items-center justify-center px-4"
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
                  try {
                    await invoke('supabase_delete_my_account');
                    const cleared = emptyProfile();
                    await save({ ...settings, cloudAccountProfile: cleared });
                    setShowDelete(false);
                    navigate('/sign-in', { replace: true });
                  } catch (e) {
                    setErr(e instanceof Error ? e.message : String(e));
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
