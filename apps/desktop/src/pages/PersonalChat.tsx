import { invoke } from '@tauri-apps/api/core';
import { useEffect, useLayoutEffect, useRef, useState } from 'react';
import { Link } from 'react-router-dom';
import { AiConnectionSummary } from '../components/AiConnectionSummary.js';
import { useChatgptPlan } from '../hooks/useChatgptPlan.js';
import { useCloudEntitlements } from '../hooks/useCloudEntitlements.js';
import { useSettings } from '../hooks/useSettings.js';
import { actionErrorMessage } from '../lib/actionErrorMessage.js';
import { selectedAi } from '../lib/personalAiModels.js';

type Turn = { role: 'user' | 'assistant'; content: string };
type Meeting = { id: string; title: string | null };

export function PersonalChat() {
  const { settings, saving, autosavePending } = useSettings();
  const settingsPending = saving || autosavePending;
  const { status, loading } = useCloudEntitlements();
  const [turns, setTurns] = useState<Turn[]>([]);
  const [input, setInput] = useState('');
  const [context, setContext] = useState('');
  const [meetings, setMeetings] = useState<Meeting[]>([]);
  const [showMeetings, setShowMeetings] = useState(false);
  const [meetingLoading, setMeetingLoading] = useState(false);
  const [meetingLoadFailed, setMeetingLoadFailed] = useState(false);
  const [error, setError] = useState('');
  const [busy, setBusy] = useState(false);
  const [stopping, setStopping] = useState(false);
  const conversation = useRef<HTMLElement | null>(null);
  const [followingLatest, setFollowingLatest] = useState(true);
  // biome-ignore lint/correctness/useExhaustiveDependencies: turns and the waiting indicator change the measured scroll height.
  useLayoutEffect(() => {
    const element = conversation.current;
    if (element && followingLatest)
      element.scrollTop = Math.max(0, element.scrollHeight - element.clientHeight);
  }, [turns, busy, followingLatest]);
  const active = useRef<string | null>(null);
  const mounted = useRef(true);
  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
      if (active.current)
        void invoke('cancel_personal_chat', { requestId: active.current }).catch(() => {});
    };
  }, []);
  const managed =
    status.managedMode ||
    !!status.apiBase ||
    ['true', '1'].includes(import.meta.env.VITE_LUMEN_MANAGED_RELEASE ?? '');
  const plan = useChatgptPlan(
    !managed && !loading && settings?.personalAiProvider === 'chatgpt-plan'
  );
  const configured = settings && selectedAi(settings, plan.connected).configured;
  const conversationGeneration = useRef(0);
  const previousAccount = useRef<string | null>(null);
  const activeAccount = plan.status?.activeAccountId ?? null;
  useEffect(() => {
    if (previousAccount.current && previousAccount.current !== activeAccount) {
      conversationGeneration.current++;
      if (active.current)
        void invoke('cancel_personal_chat', { requestId: active.current }).catch(() => {});
      setTurns([]);
      setContext('');
      setError('ChatGPT account changed. Start a new conversation with this account.');
    }
    previousAccount.current = activeAccount;
  }, [activeAccount]);
  const chooseMeetings = async () => {
    setShowMeetings(true);
    setMeetingLoading(true);
    setMeetingLoadFailed(false);
    setError('');
    try {
      const page = await invoke<{ items: Meeting[] }>('search_meetings_page', {
        query: null,
        fromMs: null,
        toMs: null,
        language: null,
        sort: 'newest',
        folderId: null,
        tagId: null,
        page: 1,
        pageSize: 100,
      });
      if (mounted.current) setMeetings(page.items);
    } catch (error) {
      if (mounted.current) {
        setMeetingLoadFailed(true);
        setError(
          `Could not load recordings. Your current context selection is unchanged. ${actionErrorMessage(error, 'search_meetings_page')}`
        );
      }
    } finally {
      if (mounted.current) setMeetingLoading(false);
    }
  };
  const send = async () => {
    if (busy || settingsPending || !input.trim() || !configured || managed) return;
    const requestId = crypto.randomUUID();
    const generation = conversationGeneration.current;
    active.current = requestId;
    setBusy(true);
    setStopping(false);
    setError('');
    const question = input.trim();
    const prior = turns;
    setTurns([...prior, { role: 'user', content: question }]);
    setInput('');
    try {
      const content = await invoke<string>('send_personal_chat', {
        requestId,
        content: question,
        history: prior,
        meetingId: context || null,
        expectedChatgptAccountId:
          settings?.personalAiProvider === 'chatgpt-plan' ? activeAccount : null,
      });
      if (generation !== conversationGeneration.current) return;
      if (mounted.current && active.current !== requestId) {
        setTurns(prior);
        setInput(question);
        setError('Response stopped. Your question is ready to edit or retry.');
      } else if (mounted.current)
        setTurns([...prior, { role: 'user', content: question }, { role: 'assistant', content }]);
    } catch (error) {
      if (generation !== conversationGeneration.current) return;
      if (mounted.current) {
        setTurns(prior);
        setInput(question);
        setError(
          active.current === null
            ? 'Response stopped. Your question is ready to edit or retry.'
            : actionErrorMessage(error, 'send_personal_chat')
        );
      }
    } finally {
      if (mounted.current) {
        setBusy(false);
        setStopping(false);
      }
      active.current = null;
    }
  };
  const stop = async () => {
    const requestId = active.current;
    if (!requestId) return;
    active.current = null;
    setStopping(true);
    try {
      await invoke('cancel_personal_chat', { requestId });
    } catch (error) {
      setError(
        `Could not confirm provider cancellation. The reply will still be discarded. ${actionErrorMessage(error, 'cancel_personal_chat')}`
      );
    }
  };
  if (loading || !settings) return <p className="p-8">Loading AI chat…</p>;
  if (managed)
    return (
      <div className="p-8 space-y-3">
        <h1>AI chat</h1>
        <p>
          Standalone chat is available in the personal edition. Use a recording’s Assistant for
          managed meeting questions.
        </p>
        <Link to="/sessions">Open meetings</Link>
      </div>
    );
  return (
    <main
      className="mx-auto flex h-full w-full max-w-4xl flex-col gap-5 p-5 sm:p-8"
      style={{ color: 'var(--lumen-text-primary)' }}
    >
      <header className="space-y-2">
        <h1 className="text-2xl font-semibold">AI chat</h1>
        <p className="text-sm" style={{ color: 'var(--lumen-text-secondary)' }}>
          Ask a general question, or explicitly include one recording. This conversation stays in
          this view and is cleared when you leave.
        </p>
      </header>
      <section className="glass rounded-2xl p-4 space-y-3" aria-label="Chat context">
        {turns.length > 0 ? (
          <div className="space-y-1 text-xs">
            <p className="font-medium">
              {context
                ? meetings.find((meeting) => meeting.id === context)?.title || 'Selected recording'
                : 'No meetings · general chat'}
            </p>
            <p style={{ color: 'var(--lumen-text-secondary)' }}>
              {context
                ? 'Only this recording’s transcript and this chat are included.'
                : 'Only this chat is included. No library context.'}{' '}
              Context is locked; New chat changes it.
            </p>
          </div>
        ) : (
          <>
            <label className="block text-sm" htmlFor="chat-context">
              Meeting context
            </label>
            <select
              id="chat-context"
              className="glass-input w-full rounded-lg p-2"
              value={context}
              disabled={busy || turns.length > 0}
              onChange={(event) => setContext(event.currentTarget.value)}
            >
              <option value="">No meetings · general chat</option>
              {meetings.map((meeting) => (
                <option key={meeting.id} value={meeting.id}>
                  {meeting.title || 'Untitled recording'}
                </option>
              ))}
            </select>
            {(!showMeetings || meetingLoadFailed) && (
              <button
                className="rounded px-3 py-2 text-sm underline lumen-interactive-hover"
                type="button"
                disabled={busy || meetingLoading || turns.length > 0}
                onClick={() => void chooseMeetings()}
              >
                {meetingLoadFailed ? 'Retry loading recordings' : 'Choose a recording to include'}
              </button>
            )}
            {meetingLoading && <output className="text-xs">Loading recordings…</output>}
            {showMeetings && meetings.length > 0 && (
              <p className="text-xs">
                Showing up to 100 recent recordings. For other recordings, open their meeting
                Assistant.
              </p>
            )}
            {showMeetings && !meetingLoading && !meetingLoadFailed && meetings.length === 0 && (
              <p className="text-xs">No recordings available.</p>
            )}
            <p className="text-xs" style={{ color: 'var(--lumen-text-secondary)' }}>
              {context
                ? 'Only this recording’s transcript and this chat are sent. Answers use the existing meeting evidence checks.'
                : 'Only your messages in this conversation are sent. No recordings, transcripts or library search are included.'}{' '}
              Start a new chat to change context.
            </p>
          </>
        )}
      </section>
      <section
        ref={conversation}
        onScroll={(event) => {
          const element = event.currentTarget;
          setFollowingLatest(element.scrollHeight - element.scrollTop - element.clientHeight <= 32);
        }}
        className="min-h-24 flex-1 space-y-4 overflow-auto"
        aria-label="Conversation"
        aria-live="polite"
      >
        {!turns.length && (
          <p style={{ color: 'var(--lumen-text-muted)' }}>
            Your next question starts the conversation.
          </p>
        )}
        {turns.map((turn, index) => (
          <article key={`${index}-${turn.role}`} className="glass rounded-xl p-4">
            <h2 className="mb-2 text-xs font-semibold">
              {turn.role === 'user' ? 'You' : 'Assistant'}
            </h2>
            <p className="whitespace-pre-wrap break-words text-sm leading-relaxed">
              {turn.content}
            </p>
          </article>
        ))}
        {busy && (
          <output>
            {stopping
              ? 'Stopping delivery… Waiting for the provider request to finish.'
              : 'Waiting for your provider…'}
          </output>
        )}
      </section>
      {!followingLatest && (
        <button
          type="button"
          className="self-center rounded px-3 py-2 text-xs underline lumen-interactive-hover"
          onClick={() => setFollowingLatest(true)}
        >
          Jump to latest reply
        </button>
      )}
      <footer className="space-y-3">
        <AiConnectionSummary />
        {error && (
          <p role="alert" className="text-sm" style={{ color: 'var(--lumen-status-warn-text)' }}>
            {error}
          </p>
        )}
        <label className="sr-only" htmlFor="personal-chat-message">
          Message
        </label>
        <textarea
          id="personal-chat-message"
          className="glass-input w-full resize-y rounded-xl p-3 text-sm"
          rows={3}
          maxLength={16000}
          value={input}
          disabled={busy || settingsPending}
          placeholder={
            configured ? 'Message your selected AI…' : 'Configure AI in Settings to start'
          }
          onChange={(event) => setInput(event.currentTarget.value)}
          onKeyDown={(event) => {
            if (event.key === 'Enter' && !event.shiftKey && !event.nativeEvent.isComposing) {
              event.preventDefault();
              void send();
            }
          }}
        />
        <div className="flex gap-3">
          <button
            className="rounded-lg border px-4 py-2 text-sm lumen-interactive-hover disabled:opacity-40"
            style={{ borderColor: 'var(--lumen-glass-border)' }}
            type="button"
            disabled={busy || settingsPending || !configured || !input.trim()}
            onClick={() => void send()}
          >
            Send
          </button>
          {busy && (
            <button
              className="rounded-lg px-4 py-2 text-sm lumen-interactive-hover"
              type="button"
              disabled={stopping}
              onClick={() => void stop()}
            >
              Stop response
            </button>
          )}
          <button
            className="rounded-lg px-4 py-2 text-sm lumen-interactive-hover disabled:opacity-40"
            type="button"
            disabled={busy}
            onClick={() => {
              setFollowingLatest(true);
              setTurns([]);
              setInput('');
              setContext('');
              setError('');
            }}
          >
            New chat
          </button>
        </div>
        <p className="text-xs" style={{ color: 'var(--lumen-text-muted)' }}>
          {settings?.personalAiProvider === 'chatgpt-plan'
            ? 'Your ChatGPT plan usage limits and credits apply. Stopping discards the reply, but work already sent may still use your quota.'
            : settings?.personalAiProvider === 'claude-code'
              ? 'Your Claude Code account usage limits apply. Stopping discards the reply, but work already sent may still use your quota.'
              : 'Provider usage may be billed. Stopping discards the reply; a request already sent may finish and still be charged.'}{' '}
          No tools or library access are granted to the model.
        </p>
      </footer>
    </main>
  );
}
