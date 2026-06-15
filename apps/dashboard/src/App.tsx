import { useState } from 'react';
import { AuthGate } from './components/AuthGate.js';
import { DashboardLayout } from './components/layout/DashboardLayout.js';
import { ErrorBanner } from './components/ui/Feedback.js';
import { Spinner } from './components/ui/Spinner.js';
import { AdminDataProvider, useAdminData } from './hooks/useAdminData.js';
import { AuthProvider } from './lib/auth.js';
import type { NavId } from './lib/nav.js';
import { AuditPage } from './pages/AuditPage.js';
import { ConfigPage } from './pages/ConfigPage.js';
import { FinancePage } from './pages/FinancePage.js';
import { OverviewPage } from './pages/OverviewPage.js';
import { PlanStudioPage } from './pages/PlanStudioPage.js';
import { PlansPage } from './pages/PlansPage.js';
import { PricingPage } from './pages/PricingPage.js';
import { RateCardsPage } from './pages/RateCardsPage.js';
import { UsersPage } from './pages/UsersPage.js';

function DashboardShell() {
  const [nav, setNav] = useState<NavId>('overview');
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

  let page: React.ReactNode;
  switch (nav) {
    case 'overview':
      page = <OverviewPage />;
      break;
    case 'plans':
      page = <PlansPage />;
      break;
    case 'plan-studio':
      page = <PlanStudioPage onGoPlans={() => setNav('plans')} />;
      break;
    case 'users':
      page = <UsersPage />;
      break;
    case 'finance':
      page = <FinancePage />;
      break;
    case 'rate-cards':
      page = <RateCardsPage />;
      break;
    case 'pricing':
      page = <PricingPage />;
      break;
    case 'config':
      page = <ConfigPage />;
      break;
    case 'audit':
      page = <AuditPage />;
      break;
  }

  return (
    <DashboardLayout
      activeNav={nav}
      onNavigate={setNav}
      pendingAlerts={pendingAlerts}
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
        <div className={error ? 'mt-4' : ''}>{page}</div>
      )}
    </DashboardLayout>
  );
}

export function App() {
  return (
    <AuthProvider>
      <AuthGate>
        <AdminDataProvider>
          <DashboardShell />
        </AdminDataProvider>
      </AuthGate>
    </AuthProvider>
  );
}
