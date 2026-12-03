import { defineConfig } from 'vite'
import react from '@vitejs/plugin-react'
import path from 'path'

export default defineConfig({
  plugins: [react()],
  resolve: {
    alias: {
      '@': path.resolve(__dirname, './src'),
    },
  },
  build: {
    outDir: './src-tauri/assets',
    emptyOutDir: true,
    sourcemap: true,
  },
  server: {
    host: '127.0.0.1',
    port: 1420,
    strictPort: true,
    watch: {
      ignored: [
        '**/target/**',
        '**/src-tauri/**',
        '**/crates/**',
        '**/data/**',
        '**/dist/**',
        '**/dist-e2e/**',
      ],
    },
  },
  // Pre-bundle all runtime deps at server start so the first browser request does
  // not trigger an on-demand "new dependencies optimized, reloading" full-page
  // reload (which detaches the frame and breaks Playwright E2E page.goto).
  optimizeDeps: {
    include: [
      'react',
      'react-dom',
      'react-dom/client',
      'zustand',
      'lucide-react',
      '@tauri-apps/api/core',
    ],
  },
})