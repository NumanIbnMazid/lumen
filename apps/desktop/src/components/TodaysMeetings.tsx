import { invoke } from '@tauri-apps/api/core';
import { useCallback, useEffect, useState } from 'react';

/**
 * Today's calendar, on the home screen (LUM-0259).
 *
 * The point is not the list. It is that a meeting you are about to record
 * already has a name and a roster attached to it — and a roster turns "who is
 * this, out of everyone alive?" into "which of these four?", which is the
 * problem the speaker engine has been fighting for forty tickets.
 *
 * Renders nothing at all when no calendar is subscribed. A home screen that
 * shows an empty "Today" card to everyone who never set one up is worse than
 * one that says nothing.
 */

export interface CalendarEvent {
  uid: string;
  title: string;
  startMs: number | null;
  endMs: number | null;
  attendees: string[];
}

function timeLabel(startMs: number | null): string {
  if (startMs == null) return 'All day';
  const d = new Date(startMs);
  return d.toLocaleTimeString(undefined, { hour: '2-digit', minute: '2-digit' });
}

interface Props {
  /** Start a recording pre-titled with the event, and pre-rostered from it. */
  onRecord?: (event: CalendarEvent) => void;
}

export function TodaysMeetings({ onRecord }: Props) {
  const [events, setEvents] = useState<CalendarEvent[]>([]);
  const [error, setError] = useState<string | null>(null);
  const [loaded, setLoaded] = useState(false);

  const load = useCallback(async () => {
    try {
      setEvents((await invoke<CalendarEvent[]>('list_todays_events')) ?? []);
      setError(null);
    } catch (e) {
      // A calendar that cannot be reached is worth saying once, quietly. It is
      // never a reason for the home screen to fail.
      setError(typeof e === 'string' ? e : 'Could not read your calendar.');
    } finally {
      setLoaded(true);
    }
  }, []);

  useEffect(() => {
    void load();
  }, [load]);

  // Nothing subscribed, or nothing today: say nothing.
  if (!loaded || (events.length === 0 && !error)) return null;

  return (
    <section
      className="glass rounded-2xl px-5 py-4"
      aria-label="Today's meetings"
      style={{ borderColor: 'var(--lumen-glass-border)' }}
    >
      <h2 className="text-sm font-semibold" style={{ color: 'var(--lumen-text-primary)' }}>
        Today
      </h2>
      {error ? (
        <p className="mt-2 text-xs" style={{ color: 'var(--lumen-text-muted)' }}>
          {error}
        </p>
      ) : (
        <ul className="mt-3 space-y-2">
          {events.map((event) => (
            <li key={event.uid} className="flex items-center justify-between gap-3 text-sm">
              <span className="min-w-0">
                <span
                  className="lumen-tabular-nums mr-2 text-xs"
                  style={{ color: 'var(--lumen-text-tertiary)' }}
                >
                  {timeLabel(event.startMs)}
                </span>
                <span style={{ color: 'var(--lumen-text-primary)' }}>{event.title}</span>
                {event.attendees.length > 0 ? (
                  <span className="ml-2 text-xs" style={{ color: 'var(--lumen-text-muted)' }}>
                    {event.attendees.length === 1
                      ? event.attendees[0]
                      : `${event.attendees.length} people`}
                  </span>
                ) : null}
              </span>
              {onRecord ? (
                <button
                  type="button"
                  onClick={() => onRecord(event)}
                  aria-label={`Record ${event.title}`}
                  className="shrink-0 rounded-lg px-2 py-1 text-xs font-medium lumen-interactive-hover"
                  style={{ color: 'var(--lumen-text-secondary)' }}
                >
                  Record
                </button>
              ) : null}
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}
