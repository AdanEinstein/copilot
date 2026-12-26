import { svelte } from '@sveltejs/vite-plugin-svelte'
import { defineConfig } from 'vite'

// https://vite.dev/config/
export default defineConfig({
  plugins: [svelte()],
  // Porta fixa: é a `devUrl` do tauri.conf.json.
  server: { port: 1420, strictPort: true },
  clearScreen: false,
})
