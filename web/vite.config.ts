import react from '@vitejs/plugin-react'
import tailwindcss from '@tailwindcss/vite'
import { defineConfig } from 'vite'

// The API runs on 127.0.0.1:4361 (MB_API_ADDR); the dev server proxies to it.
const api = process.env.MB_API ?? 'http://127.0.0.1:4361'

export default defineConfig({
  plugins: [react(), tailwindcss()],
  server: {
    host: '127.0.0.1',
    port: 4360,
    strictPort: true,
    proxy: { '/api': { target: api, ws: true } },
  },
  preview: { host: '127.0.0.1', port: 4360, strictPort: true },
})
