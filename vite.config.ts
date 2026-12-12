import { fileURLToPath, URL } from 'node:url';

import tailwindcss from '@tailwindcss/vite';
import react from '@vitejs/plugin-react';
import { defineConfig } from 'vitest/config';

// Configuration Vite adaptée à Tauri : port fixe, aucun accès réseau extérieur,
// et cibles alignées sur les WebView réellement utilisées (WebView2 / WebKitGTK).
const host = process.env.TAURI_DEV_HOST;

export default defineConfig({
  plugins: [react(), tailwindcss()],
  resolve: {
    alias: {
      '@': fileURLToPath(new URL('./src', import.meta.url)),
    },
  },
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    // Écoute uniquement en local, sauf si Tauri fournit explicitement un hôte (développement mobile, hors périmètre).
    host: host ?? '127.0.0.1',
    // WebSocket du rechargement à chaud (option `server.ws` de Vite 8 ; `server.hmr.*` est déprécié).
    ws: host ? { protocol: 'ws', host, port: 1421 } : undefined,
    watch: {
      ignored: ['**/src-tauri/**', '**/target/**'],
    },
  },
  envPrefix: ['VITE_', 'TAURI_ENV_'],
  build: {
    target: process.env.TAURI_ENV_PLATFORM === 'windows' ? 'chrome111' : 'safari15',
    minify: !process.env.TAURI_ENV_DEBUG,
    sourcemap: Boolean(process.env.TAURI_ENV_DEBUG),
    // Jamais de police intégrée en `data:` : la CSP (`font-src 'self'`) la bloquerait. Les petits
    // sous-ensembles de polices restent donc des fichiers servis par l'application.
    assetsInlineLimit: (file: string) => (/\.(woff2?|ttf|otf)$/i.test(file) ? false : undefined),
  },
  test: {
    globals: true,
    environment: 'jsdom',
    setupFiles: ['./src/test/setup.ts'],
    include: ['src/**/*.test.{ts,tsx}', 'tests/**/*.test.ts'],
    restoreMocks: true,
  },
});
