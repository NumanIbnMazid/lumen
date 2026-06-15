import path from 'node:path';
import tailwindcss from '@tailwindcss/vite';
import react from '@vitejs/plugin-react';
import { defineConfig } from 'vite';

export default defineConfig({
  plugins: [react(), tailwindcss()],
  resolve: {
    alias: { '@': path.resolve(__dirname, './src') },
    dedupe: ['react', 'react-dom'],
  },
  server: {
    port: 1440,
    strictPort: true,
    // Bind IPv4 explicitly — default "localhost" can be IPv6-only ([::1]), which
    // breaks http://127.0.0.1:1440/ (ERR_CONNECTION_REFUSED).
    host: '127.0.0.1',
  },
});
