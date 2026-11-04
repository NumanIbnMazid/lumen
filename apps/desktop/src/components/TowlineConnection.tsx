import { useEffect, useRef, useState } from 'react';
import { type TowlineConnectionView, httpsOrigin, towline } from '../lib/towline.js';

export function TowlineConnection() {
  const [connection, setConnection] = useState<TowlineConnectionView | null>(null);
  const [origin, setOrigin] = useState('https://towline.nim23.com');
  const [appOrigin, setAppOrigin] = useState('');
  const [token, setToken] = useState('');
  const [busy, setBusy] = useState(true);
  const [error, setError] = useState('');
  const [loaded, setLoaded] = useState(false);
  const lock = useRef(false);
  const status = useRef<HTMLOutputElement>(null);

  useEffect(() => {
    let active = true;
    towline
      .connection()
      .then((value) => {
        if (active) {
          setConnection(value);
          setLoaded(true);
        }
      })
      .catch(() => {
        if (active) setError('Could not check Towline. Retry before connecting.');
      })
      .finally(() => {
        if (active) setBusy(false);
      });
    return () => {
      active = false;
    };
  }, []);

  async function run(action: 'connect' | 'disconnect' | 'check') {
    if (lock.current) return;
    lock.current = true;
    setBusy(true);
    setError('');
    try {
      if (action === 'connect') {
        let server: string;
        let app: string;
        try {
          server = httpsOrigin(origin);
          app = appOrigin.trim() ? httpsOrigin(appOrigin) : server;
        } catch {
          setError('Use HTTPS origins without credentials, a path, query or fragment.');
          return;
        }
        try {
          const result = await towline.connect(server, app, token);
          setConnection(result);
          setToken('');
        } catch {
          setError(
            'Could not connect. Check the token and native credential store. Linux is not supported yet.'
          );
          // Native setup can leave an unverified intent: reload it so Disconnect remains reachable.
          setLoaded(false);
          const intent = await towline.connection();
          setConnection(intent);
          setLoaded(true);
          if (intent) setToken('');
        }
      } else if (action === 'disconnect') {
        await towline.disconnect();
        setConnection(null);
        setToken('');
      } else {
        setConnection(await towline.connection());
        setLoaded(true);
      }
    } catch {
      setError(
        'Towline could not finish this action. Check your connection or unlock the native credential store, then retry.'
      );
    } finally {
      lock.current = false;
      setBusy(false);
      status.current?.focus();
    }
  }

  return (
    <section
      aria-label="Towline connection"
      aria-busy={busy}
      className="glass rounded-2xl p-4 space-y-3"
      style={{ color: 'var(--lumen-text-primary)' }}
    >
      <h3 className="text-sm font-semibold">Towline</h3>
      <p className="text-xs" style={{ color: 'var(--lumen-text-secondary)' }}>
        Send only the meeting actions you review to your personal Inbox. The token stays in your
        native credential store; it is never saved in browser settings.
      </p>
      <output ref={status} tabIndex={-1} className="block text-sm">
        {busy
          ? 'Working with Towline…'
          : connection
            ? connection.available
              ? 'Connected'
              : 'Unavailable — verify or disconnect to recover'
            : loaded
              ? 'Not connected'
              : 'Connection unknown'}
      </output>
      <p role="alert" className="text-sm" style={{ color: 'var(--lumen-status-warn-text)' }}>
        {error}
      </p>
      {connection ? (
        <>
          <p className="text-sm break-all">
            {connection.accountName || 'Unverified account'} · {connection.origin}
            <br />
            App: {connection.appOrigin}
          </p>
          <button
            type="button"
            className="glass-input px-3 py-2 rounded-lg disabled:opacity-50"
            disabled={busy}
            onClick={() => void run('check')}
          >
            Check connection
          </button>{' '}
          <button
            type="button"
            className="glass-input px-3 py-2 rounded-lg disabled:opacity-50"
            disabled={busy}
            onClick={() => void run('disconnect')}
          >
            Disconnect Towline
          </button>
          <p className="text-xs" style={{ color: 'var(--lumen-text-muted)' }}>
            Disconnecting keeps transfer history and existing tasks.
          </p>
        </>
      ) : loaded ? (
        <form
          className="space-y-3"
          onKeyDown={(event) => {
            if (
              event.key === 'Enter' &&
              (event.nativeEvent.isComposing || event.nativeEvent.keyCode === 229)
            ) {
              event.preventDefault();
              event.stopPropagation();
            }
          }}
          onSubmit={(event) => {
            event.preventDefault();
            void run('connect');
          }}
        >
          <label className="block text-sm">
            Towline server
            <input
              aria-label="Towline server"
              className="glass-input block w-full mt-1 rounded-lg p-2"
              value={origin}
              onChange={(event) => setOrigin(event.target.value)}
              disabled={busy}
              required
            />
          </label>
          <label className="block text-sm">
            Towline app origin (optional)
            <input
              aria-label="Towline app origin (optional)"
              className="glass-input block w-full mt-1 rounded-lg p-2"
              placeholder="Same as server"
              value={appOrigin}
              onChange={(event) => setAppOrigin(event.target.value)}
              disabled={busy}
            />
          </label>
          <label className="block text-sm">
            Towline token
            <input
              aria-label="Towline token"
              className="glass-input block w-full mt-1 rounded-lg p-2"
              type="password"
              autoComplete="off"
              value={token}
              onChange={(event) => setToken(event.target.value)}
              disabled={busy}
              required
            />
          </label>
          <p className="text-xs" style={{ color: 'var(--lumen-text-muted)' }}>
            Create a token in Towline → Account → Connect Lumen. Protected storage is currently
            available on macOS and Windows.
          </p>
          <button
            type="submit"
            className="glass-input px-3 py-2 rounded-lg disabled:opacity-50"
            disabled={busy || !token.trim()}
          >
            Connect Towline
          </button>
        </form>
      ) : (
        <button
          type="button"
          className="glass-input px-3 py-2 rounded-lg disabled:opacity-50"
          disabled={busy}
          onClick={() => void run('check')}
        >
          Retry connection check
        </button>
      )}
    </section>
  );
}
