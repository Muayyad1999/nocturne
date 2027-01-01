/// <reference types="vitest/config" />
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import react from '@vitejs/plugin-react';
import { defineConfig } from 'vite';

const pkg = JSON.parse(readFileSync(new URL('./package.json', import.meta.url), 'utf8')) as {
  version: string;
};

/** Dev server port. Non-default so several checkouts can run side by side. */
const port = Number(process.env.NOCTURNE_UI_PORT ?? 5273);

/**
 * Optional backend for browser development, e.g.
 * `NOCTURNE_API_URL=http://127.0.0.1:8787 pnpm dev`. Without it, use `?mock`.
 */
const apiUrl = process.env.NOCTURNE_API_URL;

export default defineConfig({
  // Relative asset URLs: the same build is served from tauri://, file:// and http.
  base: './',
  cacheDir: '.vite',
  plugins: [react()],
  resolve: {
    // `tsconfigPaths` reads `@/*` out of tsconfig.json, which is what the
    // editor and the build follow. Vitest resolves a test file's imports
    // through Node's own resolver, which does not consult it and reports
    // `@/lib/net` as a missing *package*, so the alias is also spelled out
    // here. Both must agree with tsconfig.json.
    tsconfigPaths: true,
    alias: {
      '@': fileURLToPath(new URL('./src', import.meta.url)),
    },
  },
  define: {
    __APP_VERSION__: JSON.stringify(pkg.version),
  },
  css: {
    modules: {
      localsConvention: 'camelCaseOnly',
    },
  },
  server: {
    host: '127.0.0.1',
    port,
    strictPort: true,
    proxy: apiUrl ? { '/api': { target: apiUrl, changeOrigin: true, ws: true } } : undefined,
  },
  preview: {
    host: '127.0.0.1',
    port: port + 1,
    strictPort: true,
  },
  build: {
    // WebView2 (evergreen), WKWebView 16.4+ and current browsers for server mode.
    target: ['chrome111', 'safari16.4', 'firefox115'],
    sourcemap: false,
  },
  test: {
    // Pure logic runs in Node; tests that need a DOM start with
    // `// @vitest-environment happy-dom`.
    environment: 'node',
    include: ['src/**/*.test.{ts,tsx}'],
    restoreMocks: true,
    unstubGlobals: true,
    // The component tests click through whole pages. On a shared machine with
    // other jobs beside them some need more than the usual 5 s, and one that is
    // only slow must not read as one that is broken.
    testTimeout: 20_000,
  },
});
