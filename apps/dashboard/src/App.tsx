import { useState } from 'react';
import { BrowserRouter, Navigate, Route, Routes } from 'react-router-dom';
import { AuthGate } from './components/AuthGate.js';
import { DashboardLayout } from './components/layout/DashboardLayout.js';
import { ErrorBanner } from './components/ui/Feedback.js';
import { Spinner } from './components/ui/Spinner.js';
import { AdminDataProvider, useAdminData } from './hooks/useAdminData.js';
import { AuthProvider } from './lib/auth.js';
import { ApiLogsPage } from './pages/ApiLogsPage.js';
import { AuditPage } from './pages/AuditPage.js';
import { ConfigPage } from './pages/ConfigPage.js';
import { ConfigRolloutsPage } from './pages/ConfigRolloutsPage.js';
import { FinancePage } from './pages/FinancePage.js';
import { OverviewPage } from './pages/OverviewPage.js';
import { PlanStudioPage } from './pages/PlanStudioPage.js';
import { PlansPage } from './pages/PlansPage.js';
import { PricingPage } from './pages/PricingPage.js';
import { RateCardsPage } from './pages/RateCardsPage.js';
import { RevenuePage } from './pages/RevenuePage.js';
import { TransactionsPage } from './pages/TransactionsPage.js';
import { UsersPage } from './pages/UsersPage.js';
import { VendorOpsPage } from './pages/VendorOpsPage.js';
import { VendorRoutingPage } from './pages/VendorRoutingPage.js';

function DashboardShell() {
  const [lastRefresh, setLastRefresh] = useState<number | null>(null);
  const [refreshing, setRefreshing] = useState(false);
  const { data, error, loading, reload } = useAdminData();

  const handleRefresh = async () => {
    setRefreshing(true);
    try {
      await reload();
      setLastRefresh(Date.now());
    } finally {
      setRefreshing(false);
    }
  };

  const pendingAlerts = data?.overview.pricing.pendingAlerts ?? 0;

  return (
    <DashboardLayout
      pendingAlerts={pendingAlerts}
      storeBackend={data?.overview.storeBackend ?? 'unknown'}
      lastRefresh={lastRefresh}
      onRefresh={handleRefresh}
      refreshing={refreshing}
    >
      {error ? <ErrorBanner message={error} onRetry={handleRefresh} /> : null}
      {loading && !data ? (
        <div className="flex justify-center py-24">
          <Spinner label="Connecting to control plane…" />
        </div>
      ) : (
        <div className={error ? 'mt-4' : ''}>
          <Routes>
            <Route path="/" element={<OverviewPage />} />
            <Route path="/plans" element={<PlansPage />} />
            <Route path="/plan-studio" element={<PlanStudioPage />} />
            <Route path="/users" element={<UsersPage />} />
            <Route path="/transactions" element={<TransactionsPage />} />
            <Route path="/revenue" element={<RevenuePage />} />
            <Route path="/finance" element={<FinancePage />} />
            <Route path="/rate-cards" element={<RateCardsPage />} />
            <Route path="/pricing" element={<PricingPage />} />
            <Route path="/config" element={<ConfigPage />} />
            <Route path="/vendor-ops" element={<VendorOpsPage />} />
            <Route path="/vendor-routing" element={<VendorRoutingPage />} />
            <Route path="/api-logs" element={<ApiLogsPage />} />
            <Route path="/config-rollouts" element={<ConfigRolloutsPage />} />
            <Route path="/audit" element={<AuditPage />} />
            <Route path="*" element={<Navigate to="/" replace />} />
          </Routes>
        </div>
      )}
    </DashboardLayout>
  );
}

export function App() {
  return (
    <AuthProvider>
      <AuthGate>
        <AdminDataProvider>
          <BrowserRouter>
            <DashboardShell />
          </BrowserRouter>
        </AdminDataProvider>
      </AuthGate>
    </AuthProvider>
  );
}
