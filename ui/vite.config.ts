import { svelte } from '@sveltejs/vite-plugin-svelte'
import { defineConfig } from 'vite'

// https://vite.dev/config/
export default defineConfig({
  plugins: [svelte()],
  // Porta fixa: é a `devUrl` do tauri.conf.json.
  // `fs.allow`: a abertura importa a logo animada de `docs/logo`, fora de `ui`.
  server: { port: 1420, strictPort: true, fs: { allow: ['..'] } },
  clearScreen: false,
})
