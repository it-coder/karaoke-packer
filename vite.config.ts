import { defineConfig } from 'vite';
import react from '@vitejs/plugin-react';

export default defineConfig({
  plugins: [react()],
  // 单测需要 DOM 环境；vitest 会读取此配置。
  test: { environment: 'jsdom' },
  clearScreen: false,
  server: {
    port: 5173,
    strictPort: true,
  },
});
