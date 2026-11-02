import path from 'node:path';
import tailwindcss from '@tailwindcss/vite';
import react from '@vitejs/plugin-react';
import { defineConfig } from 'vite';

const host = process.env.TAURI_DEV_HOST;
const debug = Boolean(process.env.TAURI_DEBUG);

export default defineConfig({
  envDir: ['1', 'true'].includes(process.env.LUMEN_PERSONAL_BUILD ?? '') ? false : process.cwd(),
  plugins: [react(), tailwindcss()],
  resolve: {
    alias: { '@': path.resolve(__dirname, './src') },
    // Avoid two React copies (breaks Context) if a transitive dep resolves differently.
    dedupe: ['react', 'react-dom'],
  },
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    host: host ?? false,
    ...(host ? { hmr: { protocol: 'ws', host, port: 1421 } } : {}),
    watch: {
      ignored: ['**/src-tauri/**'],
    },
  },
  build: {
    target: ['es2022', 'chrome105', 'safari15'],
    minify: debug ? false : 'esbuild',
    sourcemap: debug,
    chunkSizeWarningLimit: 1200,
    rollupOptions: {
      output: {
        // Split heavy, rarely-changing vendor code so:
        //   1. The Pulse webview's cold start can reuse the same `react` /
        //      `react-router` chunks the main window already parsed (the
        //      WebView's HTTP cache is shared across windows in the same
        //      app session).
        //   2. App-code patches ship a smaller invalidating chunk while
        //      vendor stays cached across versions — material on Windows /
        //      Linux where WebView2 / WebKitGTK caches are smaller than
        //      macOS WKWebView's.
        // Anything not matched here stays in the default `index.*.js` bundle.
        manualChunks: {
          'vendor-react': ['react', 'react-dom', 'react/jsx-runtime'],
          'vendor-router': ['react-router-dom'],
          'vendor-tauri': [
            '@tauri-apps/api/core',
            '@tauri-apps/api/event',
            '@tauri-apps/api/webviewWindow',
            '@tauri-apps/api/window',
          ],
        },
      },
    },
  },
  define: {
    'import.meta.env.VITE_LUMEN_MANAGED_RELEASE': JSON.stringify(
      ['1', 'true', 'TRUE'].includes(process.env.LUMEN_MANAGED_RELEASE ?? '') ? 'true' : 'false'
    ),
  },
});
