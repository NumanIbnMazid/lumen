import { useState } from 'react';
import { invoke } from '@tauri-apps/api/core';

interface HealthResponse {
  status: string;
}

export default function App() {
  const [health, setHealth] = useState<HealthResponse | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [loading, setLoading] = useState(false);

  async function checkHealth() {
    setLoading(true);
    setError(null);
    setHealth(null);
    try {
      const result = await invoke<HealthResponse>('check_sidecar_health');
      setHealth(result);
    } catch (e) {
      setError(String(e));
    } finally {
      setLoading(false);
    }
  }

  return (
    <main className="flex min-h-screen flex-col items-center justify-center gap-6 p-8">
      <h1 className="text-4xl font-bold tracking-tight">Hello, Lumen</h1>
      <p className="text-sm text-gray-500">
        Three-layer stack validation: React → Tauri IPC → Rust → Python sidecar
      </p>
      <button
        onClick={checkHealth}
        disabled={loading}
        className="rounded-lg bg-sky-500 px-6 py-3 font-medium text-white hover:bg-sky-600 disabled:opacity-50 transition-colors"
      >
        {loading ? 'Checking…' : 'Check sidecar health'}
      </button>
      {health && (
        <p className="font-mono text-green-600">
          Sidecar: {JSON.stringify(health)}
        </p>
      )}
      {error && (
        <p className="max-w-md font-mono text-sm text-red-600 break-all">
          Error: {error}
        </p>
      )}
    </main>
  );
}
