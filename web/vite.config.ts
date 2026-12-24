import react from '@vitejs/plugin-react'
import tailwindcss from '@tailwindcss/vite'
import { defineConfig } from 'vite'
import { readFileSync } from 'node:fs'

// The headers the brain sends with every answer (community/web.rs reads the
// same file), so the built app is checked under them in the preview too.
const headers: Record<string, string> = JSON.parse(readFileSync(new URL('./security-headers.json', import.meta.url), 'utf8'))

// The API runs on 127.0.0.1:4361 (MB_API_ADDR); the dev server proxies to it.
const api = process.env.MB_API ?? 'http://127.0.0.1:4361'

export default defineConfig({
  plugins: [react(), tailwindcss()],
  server: {
    host: '127.0.0.1',
    port: 4360,
    strictPort: true,
    proxy: { '/api': { target: api, ws: true }, '/site.js': { target: api } },
  },
  preview: { host: '127.0.0.1', port: 4360, strictPort: true, headers },
})
