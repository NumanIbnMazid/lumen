import { BrowserRouter, Route, Routes } from 'react-router-dom';
import { CheckoutPage } from './pages/CheckoutPage.js';
import { HomePage } from './pages/HomePage.js';
import { LegalPage } from './pages/LegalPage.js';

export function App() {
  return (
    <BrowserRouter>
      <Routes>
        <Route path="/" element={<HomePage />} />
        <Route path="/checkout" element={<CheckoutPage />} />
        <Route path="/legal/:slug" element={<LegalPage />} />
      </Routes>
    </BrowserRouter>
  );
}
