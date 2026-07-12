import { Link, NavLink, useLocation } from 'react-router-dom';
import { useAuth } from '../lib/auth.js';

function navClass(isActive: boolean): string {
  return isActive
    ? 'rounded-lg bg-indigo-50 px-3 py-1.5 font-medium text-indigo-700'
    : 'rounded-lg px-3 py-1.5 text-gray-600 hover:bg-gray-100 hover:text-gray-900';
}

export function SiteHeader() {
  const { session, loading, signOut } = useAuth();
  const location = useLocation();

  const homeActive = location.pathname === '/';
  const pricingActive =
    (location.pathname === '/' && location.hash === '#pricing') ||
    location.pathname === '/checkout';
  const accountActive = location.pathname.startsWith('/account');
  const loginActive = location.pathname === '/login';

  return (
    <>
      {/* WCAG 2.4.1 Bypass Blocks: first focusable element, off-screen until
          focused, then jumps keyboard/screen-reader users past the nav to
          <PageMain id="main">. */}
      <a
        href="#main"
        className="absolute -top-16 left-4 z-50 rounded-lg bg-indigo-600 px-4 py-2 text-sm font-semibold text-white transition-all focus:top-4"
      >
        Skip to content
      </a>
      <header className="border-b border-gray-200 bg-white">
        <div className="mx-auto flex max-w-6xl items-center justify-between gap-4 px-6 py-4">
          <Link to="/" className="text-lg font-bold text-gray-900">
            Lumen
          </Link>
          <nav className="flex items-center gap-1 text-sm" aria-label="Main">
            <NavLink to="/" end className={() => navClass(homeActive && !pricingActive)}>
              Home
            </NavLink>
            <Link
              to={{ pathname: '/', hash: 'pricing' }}
              className={navClass(pricingActive)}
              onClick={(e) => {
                if (location.pathname === '/' && location.hash !== '#pricing') return;
                if (location.pathname === '/') {
                  e.preventDefault();
                  document.getElementById('pricing')?.scrollIntoView({ behavior: 'smooth' });
                  window.history.replaceState(null, '', '/#pricing');
                }
              }}
            >
              Pricing
            </Link>
            {loading ? (
              <span className="px-3 py-1.5 text-gray-400">…</span>
            ) : session ? (
              <>
                <NavLink to="/account" className={() => navClass(accountActive)}>
                  Account
                </NavLink>
                <button
                  type="button"
                  onClick={() => void signOut()}
                  className="rounded-lg px-3 py-1.5 text-gray-600 hover:bg-gray-100 hover:text-gray-900"
                >
                  Sign out
                </button>
              </>
            ) : (
              <NavLink to="/login" className={() => navClass(loginActive)}>
                Sign in
              </NavLink>
            )}
          </nav>
        </div>
      </header>
    </>
  );
}
