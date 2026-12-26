import { mount } from 'svelte'
import './app.css'
import App from './App.svelte'

// Fora do Tauri (navegador, em desenvolvimento) a UI roda contra dados de exemplo.
if (import.meta.env.DEV && !('__TAURI_INTERNALS__' in window)) await import('./mock')

const app = mount(App, {
  target: document.getElementById('app')!,
})

export default app
