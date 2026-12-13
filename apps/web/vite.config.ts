import { defineConfig } from 'vite';
import react from '@vitejs/plugin-react';

const gateway = process.env.GATEWAY_HOST ?? '127.0.0.1:8080';

export default defineConfig({
  plugins: [react()],
  server: {
    port: 5173,
    proxy: {
      '/auth': {
        target: `http://${gateway}`,
        changeOrigin: true,
      },
      '/api': {
        target: `http://${gateway}`,
        changeOrigin: true,
      },
      '/ws': {
        target: `ws://${gateway}`,
        ws: true,
        changeOrigin: true,
      },
    },
  },
});
