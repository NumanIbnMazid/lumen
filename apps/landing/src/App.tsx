import { BrowserRouter, Route, Routes } from 'react-router-dom';
import { AccountPage } from './pages/AccountPage.js';
import { CheckoutPage } from './pages/CheckoutPage.js';
import { HomePage } from './pages/HomePage.js';
import { LegalPage } from './pages/LegalPage.js';
import { LoginPage } from './pages/LoginPage.js';

export function App() {
  return (
    <BrowserRouter>
      <Routes>
        <Route path="/" element={<HomePage />} />
        <Route path="/login" element={<LoginPage />} />
        <Route path="/account" element={<AccountPage />} />
        <Route path="/checkout" element={<CheckoutPage />} />
        <Route path="/legal/:slug" element={<LegalPage />} />
      </Routes>
    </BrowserRouter>
  );
}
