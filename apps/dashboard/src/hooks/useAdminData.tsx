import {
  type ReactNode,
  createContext,
  useCallback,
  useContext,
  useEffect,
  useRef,
  useState,
} from 'react';
import {
  type AdminDashboardData,
  approvePricingAlert,
  dismissPricingAlert,
  fetchAdminDashboard,
  runPricingMonitorNow,
} from '../lib/admin-api.js';

interface AdminDataContextValue {
  data: AdminDashboardData | null;
  error: string | null;
  loading: boolean;
  reload: () => Promise<void>;
  runMonitor: () => Promise<void>;
  resolveAlert: (id: string, action: 'approve' | 'dismiss') => Promise<void>;
  runningMonitor: boolean;
  busyAlertId: string | null;
}

const AdminDataContext = createContext<AdminDataContextValue | null>(null);

export function AdminDataProvider({ children }: { children: ReactNode }) {
  const [data, setData] = useState<AdminDashboardData | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [loading, setLoading] = useState(true);
  const [runningMonitor, setRunningMonitor] = useState(false);
  const [busyAlertId, setBusyAlertId] = useState<string | null>(null);
  const reloadAbortRef = useRef<AbortController | null>(null);
  const reloadSeqRef = useRef(0);

  const reload = useCallback(async () => {
    reloadAbortRef.current?.abort();
    const controller = new AbortController();
    reloadAbortRef.current = controller;
    const seq = ++reloadSeqRef.current;
    setLoading(true);
    setError(null);
    try {
      const next = await fetchAdminDashboard(controller.signal);
      if (seq === reloadSeqRef.current) setData(next);
    } catch (e) {
      if (e instanceof DOMException && e.name === 'AbortError') return;
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      if (seq === reloadSeqRef.current) {
        setLoading(false);
        reloadAbortRef.current = null;
      }
    }
  }, []);

  useEffect(() => {
    reload().catch(console.error);
    const timer = setInterval(() => reload().catch(console.error), 60_000);
    return () => {
      clearInterval(timer);
      reloadAbortRef.current?.abort();
    };
  }, [reload]);

  const runMonitor = async () => {
    setRunningMonitor(true);
    setError(null);
    try {
      await runPricingMonitorNow();
      await reload();
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setRunningMonitor(false);
    }
  };

  const resolveAlert = async (id: string, action: 'approve' | 'dismiss') => {
    setBusyAlertId(id);
    setError(null);
    try {
      if (action === 'approve') await approvePricingAlert(id);
      else await dismissPricingAlert(id);
      await reload();
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setBusyAlertId(null);
    }
  };

  return (
    <AdminDataContext.Provider
      value={{
        data,
        error,
        loading,
        reload,
        runMonitor,
        resolveAlert,
        runningMonitor,
        busyAlertId,
      }}
    >
      {children}
    </AdminDataContext.Provider>
  );
}

export function useAdminData(): AdminDataContextValue {
  const ctx = useContext(AdminDataContext);
  if (!ctx) throw new Error('useAdminData must be used within AdminDataProvider');
  return ctx;
}
