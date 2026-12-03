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
    outDir: '../src-tauri/assets',
    emptyOutDir: true,
    sourcemap: true,
  },
  server: {
    port: 1420,
    strictPort: true,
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