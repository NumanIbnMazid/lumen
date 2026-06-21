import type { ReactNode } from 'react';
import { Navigate, useLocation } from 'react-router-dom';
import { useAuth } from '../lib/auth.js';

export function AuthGate({ children }: { children: ReactNode }) {
  const { session, loading, configured } = useAuth();
  const location = useLocation();

  if (!configured) {
    return (
      <main className="mx-auto max-w-lg px-6 py-16 text-center text-sm text-gray-600">
        <p>
          Sign-in requires Supabase. Add VITE_LUMEN_SUPABASE_URL and VITE_LUMEN_SUPABASE_ANON_KEY.
        </p>
      </main>
    );
  }

  if (loading) {
    return (
      <main className="mx-auto max-w-lg px-6 py-16 text-center text-sm text-gray-500">
        Loading…
      </main>
    );
  }

  if (!session) {
    return <Navigate to="/login" replace state={{ from: location.pathname }} />;
  }

  return children;
}
